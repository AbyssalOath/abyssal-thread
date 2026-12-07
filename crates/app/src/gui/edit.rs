//! Selection and clipboard commands shared by the chart editor
//! (`crossstitch_grid.rs`) and the crochet colorwork grid
//! (`colorwork_grid.rs`): the command list, their keyboard shortcuts, the
//! button row shown while selecting, and the Edit menu's entries.

use eframe::egui;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditCommand {
    Copy,
    Cut,
    Delete,
    Paste,
    SelectAll,
    FlipHorizontal,
    FlipVertical,
    Rotate,
    Deselect,
}

impl EditCommand {
    /// Button/menu label and shortcut hint.
    pub fn label(self) -> (&'static str, &'static str) {
        match self {
            EditCommand::Copy => ("Copy", "Ctrl+C"),
            EditCommand::Cut => ("Cut", "Ctrl+X"),
            EditCommand::Paste => ("Paste", "Ctrl+V"),
            EditCommand::Delete => ("Delete", "Del"),
            EditCommand::FlipHorizontal => ("Flip left/right", ""),
            EditCommand::FlipVertical => ("Flip top/bottom", ""),
            EditCommand::Rotate => ("Rotate", ""),
            EditCommand::SelectAll => ("Select all", "Ctrl+A"),
            EditCommand::Deselect => ("Deselect", "Esc"),
        }
    }

    /// The order commands appear in the button row and the Edit menu.
    pub const ALL: [EditCommand; 8] = [
        EditCommand::Copy,
        EditCommand::Cut,
        EditCommand::Paste,
        EditCommand::Delete,
        EditCommand::FlipHorizontal,
        EditCommand::FlipVertical,
        EditCommand::Rotate,
        EditCommand::SelectAll,
    ];
}

/// What the editor currently allows, for enabling buttons/menu items.
#[derive(Debug, Clone, Copy, Default)]
pub struct EditState {
    pub has_selection: bool,
    pub pasting: bool,
    pub can_paste: bool,
}

impl EditState {
    pub fn enabled(self, cmd: EditCommand) -> bool {
        match cmd {
            EditCommand::Copy | EditCommand::Cut | EditCommand::Delete => self.has_selection,
            EditCommand::Paste => self.can_paste,
            EditCommand::FlipHorizontal | EditCommand::FlipVertical | EditCommand::Rotate => {
                self.has_selection || self.pasting
            }
            EditCommand::SelectAll | EditCommand::Deselect => true,
        }
    }
}

/// The command this frame's keyboard input asks for, if any. Nothing
/// while a text field has focus (it handles its own copy/paste). Ctrl+C/
/// X/V can arrive as clipboard events rather than key presses depending
/// on the platform, so both count.
pub fn from_keyboard(ctx: &egui::Context) -> Option<EditCommand> {
    if ctx.wants_keyboard_input() {
        return None;
    }
    ctx.input(|i| {
        let cmd = i.modifiers.command;
        let event = |want: &egui::Event| i.events.iter().any(|e| e == want);
        let paste_event = i.events.iter().any(|e| matches!(e, egui::Event::Paste(_)));
        if event(&egui::Event::Copy) || (cmd && i.key_pressed(egui::Key::C)) {
            Some(EditCommand::Copy)
        } else if event(&egui::Event::Cut) || (cmd && i.key_pressed(egui::Key::X)) {
            Some(EditCommand::Cut)
        } else if paste_event || (cmd && i.key_pressed(egui::Key::V)) {
            Some(EditCommand::Paste)
        } else if cmd && i.key_pressed(egui::Key::A) {
            Some(EditCommand::SelectAll)
        } else if i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace) {
            Some(EditCommand::Delete)
        } else if i.key_pressed(egui::Key::Escape) {
            Some(EditCommand::Deselect)
        } else {
            None
        }
    })
}

/// The row of selection buttons shown while the Select tool is active.
/// `size` is the selection's size, `note` feedback from the last command.
pub fn toolbar(
    ui: &mut egui::Ui,
    state: EditState,
    size: Option<(usize, usize)>,
    note: &str,
) -> Option<EditCommand> {
    let mut clicked = None;
    ui.horizontal_wrapped(|ui| {
        for cmd in EditCommand::ALL {
            let (label, hint) = cmd.label();
            let hint = if cmd == EditCommand::Rotate {
                "A quarter turn clockwise"
            } else {
                hint
            };
            let mut b = ui.add_enabled(state.enabled(cmd), egui::Button::new(label));
            if !hint.is_empty() {
                b = b.on_hover_text(hint);
            }
            if b.clicked() {
                clicked = Some(cmd);
            }
        }
        if let Some((w, h)) = size {
            ui.weak(format!("{w} x {h} selected"));
        }
        if !note.is_empty() {
            ui.weak(note);
        }
    });
    clicked
}
