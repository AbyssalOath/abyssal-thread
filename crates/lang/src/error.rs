/// A DSL error. Messages are written for the person typing the pattern:
/// they name the line, say what was expected, and where it helps, how to
/// fix it.
#[derive(Debug, thiserror::Error)]
pub enum ParseError {
    #[error("{}'{0}' isn't part of the pattern language{}", at_line(*.1), char_hint(*.0))]
    UnexpectedChar(char, usize),
    #[error("{}unexpected {0}", at_line(*.1))]
    UnexpectedToken(String, usize),
    /// Something specific was needed and something else was found.
    #[error("{}expected {what}, found {found}{}", at_line(*line), expected_hint(what, found))]
    Expected {
        what: &'static str,
        found: String,
        line: usize,
    },
    /// A problem best described in its own words.
    #[error("{}{0}", at_line(*.1))]
    Invalid(String, usize),
    #[error("unexpected end of input, expected {0}")]
    UnexpectedEof(&'static str),
    #[error("{}'{0}' isn't a valid number", at_line(*.1))]
    InvalidNumber(String, usize),
    #[error("'@{0}' attaches to a label that isn't defined yet - put '{0}!' before a stitch in an earlier round")]
    UnknownLabel(String),
    #[error("custom stitch '{0}' refers to itself (directly or through another DEF), so it would never end")]
    CyclicDefinition(String),
    #[error(
        "{}count {0} is over the limit of {2} for one stitch or repeat - \
         split it into several smaller repeats",
        at_line(*.1)
    )]
    CountTooLarge(u32, usize, u32),
    #[error(
        "the pattern would make at least {0} stitches, over the safety limit of {1} - check for \
         an accidentally large repeat count or custom-stitch invocation"
    )]
    PatternTooLarge(usize, usize),
}

impl ParseError {
    /// The 1-based source line the error is on, when known.
    pub fn line(&self) -> Option<usize> {
        match self {
            ParseError::UnexpectedChar(_, l)
            | ParseError::UnexpectedToken(_, l)
            | ParseError::Invalid(_, l)
            | ParseError::InvalidNumber(_, l)
            | ParseError::CountTooLarge(_, l, _) => (*l > 0).then_some(*l),
            ParseError::Expected { line, .. } => (*line > 0).then_some(*line),
            _ => None,
        }
    }
}

/// "line 3: " - or nothing for errors from a DEF body, which don't know
/// their line (reported as 0).
fn at_line(line: usize) -> String {
    if line == 0 {
        String::new()
    } else {
        format!("line {line}: ")
    }
}

fn char_hint(c: char) -> &'static str {
    match c {
        '[' | ']' | '%' => " (square brackets and % only work inside a DEF body)",
        ';' => " (separate stitches with commas, and start each round on a new line)",
        '{' | '}' => " (group repeats with round brackets: (sc, inc) * 6)",
        '-' => " (to decrease, write dec)",
        '+' => " (to increase, write inc)",
        _ => "",
    }
}

fn expected_hint(what: &str, found: &str) -> &'static str {
    if what.starts_with("',' or the end") && found.starts_with("the number") {
        " - separate stitches with commas, e.g. 6sc, 2dc"
    } else if what.starts_with("',' or the end") {
        " - separate stitches with commas"
    } else if what.starts_with("'*'") {
        " - a repeat group needs a count, e.g. (sc, inc) * 6"
    } else if what.starts_with("')'") {
        " - check the brackets are balanced"
    } else {
        ""
    }
}
