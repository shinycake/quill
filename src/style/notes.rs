//! What a person who wrote a style file should know about it. A note never
//! stops the file from being used.

/// The most notes shown for one file; the rest are counted.
const SHOWN: usize = 50;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum NoteKind {
    /// Perhaps from a newer Quill: ignored, the file keeps it.
    UnknownName,
    UnknownQualifier {
        qualifier: String,
    },
    WrongKind {
        wants: String,
    },
    OutsideLimits {
        used: String,
        wants: String,
    },
    /// References that lead back to where they began.
    Circle,
    TooManySteps,
    SetTwice,
    Renamed {
        to: &'static str,
    },
    /// Once a token, no longer drawn.
    Removed,
    /// The value belongs to the frame of the other base.
    OnlyForBase {
        base: &'static str,
    },
    /// Changed so that something fits in it.
    Adjusted {
        used: String,
        why: &'static str,
    },
    FontNotInstalled {
        font: String,
    },
}

/// One thing about a file, with the line it is about.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Note {
    pub line: Option<u32>,
    pub name: String,
    pub kind: NoteKind,
}

impl std::fmt::Display for Note {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let Some(line) = self.line {
            write!(f, "line {line}: ")?;
        }
        let name: String = self.name.chars().take(super::file::NAME_LIMIT).collect();
        match &self.kind {
            NoteKind::UnknownName => write!(f, "{name} is not a value this Quill knows; ignored"),
            NoteKind::UnknownQualifier { qualifier } => {
                let qualifier: String = qualifier.chars().take(super::file::NAME_LIMIT).collect();
                write!(
                    f,
                    "{name}: @{qualifier} is not a case this Quill knows; ignored"
                )
            }
            NoteKind::WrongKind { wants } => {
                write!(f, "{name} takes {wants}; the base's value is used")
            }
            NoteKind::OutsideLimits { used, wants } => {
                write!(f, "{name} takes {wants}; used {used}")
            }
            NoteKind::Circle => write!(
                f,
                "{name} leads back to itself through other names; the base's value is used"
            ),
            NoteKind::TooManySteps => write!(
                f,
                "{name} goes through too many other names; the base's value is used"
            ),
            NoteKind::SetTwice => {
                write!(f, "{name} is set again further down; this one is ignored")
            }
            NoteKind::Renamed { to } => write!(f, "{name} is now called {to}"),
            NoteKind::Removed => write!(f, "{name} no longer changes anything; ignored"),
            NoteKind::OnlyForBase { base } => {
                write!(f, "{name} works only with \"base: {base};\"; ignored")
            }
            NoteKind::Adjusted { used, why } => write!(f, "{name} is {used}: {why}"),
            NoteKind::FontNotInstalled { font } => write!(f, "{name}: font not installed: {font}"),
        }
    }
}

/// The notes one per line, at most [`SHOWN`].
pub fn listed(notes: &[Note]) -> String {
    let mut out = String::new();
    for note in notes.iter().take(SHOWN) {
        out.push_str(&format!("\n  {note}"));
    }
    if let Some(more) = notes.len().checked_sub(SHOWN).filter(|more| *more > 0) {
        out.push_str(&format!("\n  and {more} more"));
    }
    out
}
