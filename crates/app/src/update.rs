//! Checks GitHub Releases for a version newer than this build, and (on
//! request) downloads and hands off the matching installer to the OS.
//!
//! **Nothing downloaded is opened unless it's signed.** Every release file
//! has a minisign signature next to it (`<file>.minisig`, made by the
//! release workflow with a key only the maintainer holds). Its trusted
//! comment names the file and version (`file:<name> version:<x.y.z>`), so a
//! validly signed file can't be swapped in under another name or passed
//! off as a newer version. The matching public key is compiled in from
//! `update-signing.pub`; a build without a real key can still check for
//! updates but only offers the release page (see `can_install`).
//! Packaged builds that update through their store (Flatpak) set
//! `ABYSSAL_THREAD_NO_SELF_UPDATE` at build time to turn all of it off.
//!
//! Everything here does a blocking network round trip, so every public
//! entry point spawns a background thread and hands its result back
//! through a `mpsc::Receiver` - `GoblinApp` polls that non-blockingly
//! (`try_recv`) once per frame (see `poll_update_check`/`poll_download` in
//! `gui/mod.rs`). This is the same "fire a thread, poll a channel" pattern
//! any one-shot background task needs in an immediate-mode GUI that has no
//! async runtime of its own.

use minisign_verify::{PublicKey, Signature};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::thread;

/// `owner/repo`, taken from `Cargo.toml`'s `repository` field rather than
/// hardcoded again here - see `Cargo.toml`'s `workspace.package.repository`.
const REPO: &str = env!("CARGO_PKG_REPOSITORY");
const USER_AGENT: &str = concat!("abyssal-thread-updater/", env!("CARGO_PKG_VERSION"));

/// The release signing public key, in minisign's `.pub` format. Holds a
/// placeholder until a key is made (docs/RELEASING.md).
const SIGNING_KEY: &str = include_str!("../update-signing.pub");

/// A signature file is a few hundred bytes; refuse anything much bigger.
const MAX_SIGNATURE_BYTES: u64 = 4096;

/// Whether this build checks for and offers updates at all. Off in store
/// builds (Flatpak), which update through the store instead.
pub fn self_update_enabled() -> bool {
    option_env!("ABYSSAL_THREAD_NO_SELF_UPDATE").is_none()
}

fn signing_key() -> Option<PublicKey> {
    PublicKey::decode(SIGNING_KEY.trim()).ok()
}

/// Whether "Download & Install" can be offered: only when downloads can be
/// verified against a real signing key.
pub fn can_install() -> bool {
    self_update_enabled() && signing_key().is_some()
}

#[derive(Debug, Clone)]
pub struct ReleaseAsset {
    pub name: String,
    pub download_url: String,
}

#[derive(Debug, Clone)]
pub struct ReleaseInfo {
    /// The release version with any leading `v` stripped, e.g. `"0.2.7"`.
    pub version: String,
    /// The release's GitHub page - what "Open release page" opens.
    pub html_url: String,
    pub assets: Vec<ReleaseAsset>,
}

#[derive(serde::Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
}

#[derive(serde::Deserialize)]
struct GithubRelease {
    tag_name: String,
    html_url: String,
    assets: Vec<GithubAsset>,
}

fn api_url() -> anyhow::Result<String> {
    let slug = REPO
        .strip_prefix("https://github.com/")
        .ok_or_else(|| anyhow::anyhow!("unexpected repository URL: {REPO}"))?;
    Ok(format!(
        "https://api.github.com/repos/{slug}/releases/latest"
    ))
}

fn fetch_latest_release() -> anyhow::Result<GithubRelease> {
    let url = api_url()?;
    let mut response = ureq::get(&url).header("User-Agent", USER_AGENT).call()?;
    Ok(response.body_mut().read_json()?)
}

/// `Some(ReleaseInfo)` if the latest GitHub release is newer than
/// `current_version` (this build's `CARGO_PKG_VERSION`); `None` if
/// already up to date or ahead of it (a local/dev build).
fn check(current_version: &str) -> anyhow::Result<Option<ReleaseInfo>> {
    let release = fetch_latest_release()?;
    let latest_str = release.tag_name.trim_start_matches('v');
    let latest = semver::Version::parse(latest_str)?;
    let current = semver::Version::parse(current_version)?;
    if latest <= current {
        return Ok(None);
    }
    Ok(Some(ReleaseInfo {
        version: latest_str.to_string(),
        html_url: release.html_url,
        assets: release
            .assets
            .into_iter()
            .map(|a| ReleaseAsset {
                name: a.name,
                download_url: a.browser_download_url,
            })
            .collect(),
    }))
}

/// Spawns the update check on a background thread. Poll the returned
/// receiver with `try_recv()` once per frame - never `recv()` (that would
/// block the GUI thread).
pub fn check_async(current_version: String) -> Receiver<anyhow::Result<Option<ReleaseInfo>>> {
    let (tx, rx) = channel();
    thread::spawn(move || {
        let _ = tx.send(check(&current_version));
    });
    rx
}

/// Picks the release asset matching this build's OS, using the naming
/// convention `.github/workflows/release.yml`'s "Rename assets" step
/// produces (`Abyssal-Thread_<version>_<arch>[-suffix].<ext>`). Prefers
/// the NSIS `-setup.exe` over the `.msi` on Windows (no elevation prompt
/// in the common per-user-install case) and the `.AppImage` over the
/// `.deb` on Linux (runs directly - no package-manager handoff needed).
pub fn pick_asset(assets: &[ReleaseAsset]) -> Option<&ReleaseAsset> {
    let suffixes: &[&str] = if cfg!(target_os = "windows") {
        &["-setup.exe", ".msi"]
    } else if cfg!(target_os = "macos") {
        &[".dmg"]
    } else {
        &[".AppImage", ".deb"]
    };
    suffixes
        .iter()
        .find_map(|suffix| assets.iter().find(|a| a.name.ends_with(suffix)))
}

/// The signature file published for `asset`, if the release has one.
pub fn signature_for<'a>(
    assets: &'a [ReleaseAsset],
    asset: &ReleaseAsset,
) -> Option<&'a ReleaseAsset> {
    let name = format!("{}.minisig", asset.name);
    assets.iter().find(|a| a.name == name)
}

/// Checks that `signature` (a `.minisig` file's text) is `key`'s
/// signature of the file at `path`, made for exactly this file name and
/// version.
fn verify_file(
    path: &Path,
    signature: &str,
    file_name: &str,
    version: &str,
    key: &PublicKey,
) -> anyhow::Result<()> {
    let sig = Signature::decode(signature)
        .map_err(|e| anyhow::anyhow!("the update's signature file is damaged ({e})"))?;
    let mut tokens = sig.trusted_comment().split_whitespace();
    let has = |want: String, tokens: &mut std::str::SplitWhitespace| tokens.any(|t| t == want);
    if !has(format!("file:{file_name}"), &mut tokens.clone())
        || !has(format!("version:{version}"), &mut tokens)
    {
        anyhow::bail!("the update's signature is for a different file or version");
    }
    let mut verifier = key.verify_stream(&sig).map_err(|e| {
        anyhow::anyhow!("the update's signature doesn't match the release key ({e})")
    })?;
    let mut file = std::fs::File::open(path)?;
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        verifier.update(&buf[..n]);
    }
    verifier
        .finalize()
        .map_err(|_| anyhow::anyhow!("the downloaded update failed its signature check"))
}

/// Downloads `asset` and its signature, verifies it, and returns its path.
/// The file goes in a temp file named after the asset itself (so the OS's
/// file-type handling - icon, which installer runs - matches a manual
/// download). A file that fails verification is deleted.
fn download(release: &ReleaseInfo, asset: &ReleaseAsset) -> anyhow::Result<PathBuf> {
    let key = signing_key().ok_or_else(|| {
        anyhow::anyhow!("this build can't verify downloads - use the release page")
    })?;
    let sig_asset = signature_for(&release.assets, asset)
        .ok_or_else(|| anyhow::anyhow!("this release isn't signed - use the release page"))?;
    let mut signature = String::new();
    ureq::get(&sig_asset.download_url)
        .header("User-Agent", USER_AGENT)
        .call()?
        .body_mut()
        .as_reader()
        .take(MAX_SIGNATURE_BYTES)
        .read_to_string(&mut signature)?;

    let mut path = std::env::temp_dir();
    path.push(&asset.name);
    let mut response = ureq::get(&asset.download_url)
        .header("User-Agent", USER_AGENT)
        .call()?;
    {
        let mut file = std::fs::File::create(&path)?;
        std::io::copy(&mut response.body_mut().as_reader(), &mut file)?;
    }
    if let Err(e) = verify_file(&path, &signature, &asset.name, &release.version, &key) {
        let _ = std::fs::remove_file(&path);
        return Err(e);
    }
    Ok(path)
}

/// Spawns the download on a background thread - poll like `check_async`.
pub fn download_async(
    release: ReleaseInfo,
    asset: ReleaseAsset,
) -> Receiver<anyhow::Result<PathBuf>> {
    let (tx, rx) = channel();
    thread::spawn(move || {
        let _ = tx.send(download(&release, &asset));
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A throwaway test key and a signature it made of
    /// `b"fake installer bytes"` - not the release key.
    const TEST_KEY: &str = "RWQBAgMEBQYHCAOhB7/zzhC+HXDdGOdLwJln5NYwm6UNXx3chmQSVTG4";
    const TEST_SIG: &str = "untrusted comment: test signature
RUQBAgMEBQYHCNQ1Z92eKgu5U5wtwAg9t/QFqkDhZEtJqVkZYWndtGsug9zMd0MpBzIiN/WlIeMq5oqf9e8I7WySpQqbSiwkIw4=
trusted comment: file:Abyssal-Thread_9.9.9_amd64.AppImage version:9.9.9
ou1YIdYYaYViRcDGeke7IfI1SfnpVJ7KecDVQHKURHG6h35s6zpaGCbAYDXBTJz+XdyqIsV3DupoDWFPx0m0BQ==
";
    const NAME: &str = "Abyssal-Thread_9.9.9_amd64.AppImage";

    fn temp_file(tag: &str, bytes: &[u8]) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "abyssal-thread-update-test-{}-{tag}",
            std::process::id()
        ));
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn a_correctly_signed_download_verifies() {
        let key = PublicKey::from_base64(TEST_KEY).unwrap();
        let path = temp_file("good", b"fake installer bytes");
        let result = verify_file(&path, TEST_SIG, NAME, "9.9.9", &key);
        let _ = std::fs::remove_file(&path);
        result.unwrap();
    }

    #[test]
    fn tampered_renamed_or_downgraded_downloads_are_rejected() {
        let key = PublicKey::from_base64(TEST_KEY).unwrap();
        let path = temp_file("bad", b"fake installer bytes!");
        assert!(
            verify_file(&path, TEST_SIG, NAME, "9.9.9", &key).is_err(),
            "changed bytes"
        );
        let _ = std::fs::remove_file(&path);

        let path = temp_file("other", b"fake installer bytes");
        let other = "Abyssal-Thread_9.9.9_x64-setup.exe";
        assert!(
            verify_file(&path, TEST_SIG, other, "9.9.9", &key).is_err(),
            "other file"
        );
        assert!(
            verify_file(&path, TEST_SIG, NAME, "10.0.0", &key).is_err(),
            "other version"
        );
        assert!(verify_file(&path, "not a signature", NAME, "9.9.9", &key).is_err());
        let wrong_key =
            PublicKey::from_base64("RWQf6LRCGA9i53mlYecO4IzT51TGPpvWucNSCh1CBM0QTaLn73Y7GFO3")
                .unwrap();
        assert!(
            verify_file(&path, TEST_SIG, NAME, "9.9.9", &wrong_key).is_err(),
            "other key"
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn signature_files_are_matched_by_name() {
        let asset = |n: &str| ReleaseAsset {
            name: n.into(),
            download_url: String::new(),
        };
        let assets = vec![asset(NAME), asset(&format!("{NAME}.minisig"))];
        assert!(signature_for(&assets, &assets[0]).is_some());
        assert!(signature_for(&assets[..1], &assets[0]).is_none());
    }

    #[test]
    fn the_committed_signing_key_is_valid_or_the_placeholder() {
        let text = SIGNING_KEY.trim();
        assert!(
            signing_key().is_some() || text.ends_with("NONE"),
            "crates/app/update-signing.pub must be minisign's .pub format (two lines)"
        );
    }

    #[test]
    fn api_url_derives_the_github_api_endpoint_from_the_repository_field() {
        // Guards against `Cargo.toml`'s `repository` field ever changing
        // shape (e.g. gaining a trailing slash) in a way that would
        // silently break the API URL this builds.
        assert!(
            REPO.starts_with("https://github.com/"),
            "unexpected repository field: {REPO}"
        );
        let url = api_url().expect("api_url should succeed for a github.com repository URL");
        assert!(url.starts_with("https://api.github.com/repos/"));
        assert!(url.ends_with("/releases/latest"));
    }

    #[test]
    fn pick_asset_prefers_the_platform_appropriate_installer() {
        let assets = vec![
            ReleaseAsset {
                name: "Abyssal-Thread_0.2.7_x64-setup.exe".into(),
                download_url: String::new(),
            },
            ReleaseAsset {
                name: "Abyssal-Thread_0.2.7_x64_en-US.msi".into(),
                download_url: String::new(),
            },
            ReleaseAsset {
                name: "Abyssal-Thread_0.2.7_amd64.deb".into(),
                download_url: String::new(),
            },
            ReleaseAsset {
                name: "Abyssal-Thread_0.2.7_amd64.AppImage".into(),
                download_url: String::new(),
            },
            ReleaseAsset {
                name: "Abyssal-Thread_0.2.7_aarch64.dmg".into(),
                download_url: String::new(),
            },
        ];
        let picked =
            pick_asset(&assets).expect("one of the fixture assets should match this platform");
        if cfg!(target_os = "windows") {
            assert!(picked.name.ends_with("-setup.exe"));
        } else if cfg!(target_os = "macos") {
            assert!(picked.name.ends_with(".dmg"));
        } else {
            assert!(picked.name.ends_with(".AppImage"));
        }
    }

    #[test]
    fn pick_asset_returns_none_when_nothing_matches_this_platform() {
        let assets = vec![ReleaseAsset {
            name: "checksums.txt".into(),
            download_url: String::new(),
        }];
        assert!(pick_asset(&assets).is_none());
    }
}
