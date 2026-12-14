//! Path rules.
//!
//! Two different checks:
//! - [`check_safe`]: a path from a peer is untrusted input. One that could
//!   escape the folder or touch Syncmax's own files is refused outright.
//! - [`check_windows`]: a safe path that cannot exist on Windows (rule 7) is
//!   held back with a message, never renamed silently.

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NameProblem {
    Empty,
    Absolute,
    EmptySegment,
    DotSegment,
    Nul,
    InMetaDir,
    ReservedName(String),
    TrailingDotOrSpace(String),
    BadChar(char),
    TooLong,
}

impl fmt::Display for NameProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => write!(f, "empty path"),
            Self::Absolute => write!(f, "absolute path"),
            Self::EmptySegment => write!(f, "empty path segment"),
            Self::DotSegment => write!(f, "'.' or '..' segment"),
            Self::Nul => write!(f, "NUL character"),
            Self::InMetaDir => write!(f, "inside Syncmax's own .syncmax folder"),
            Self::ReservedName(n) => write!(f, "'{n}' is a reserved name on Windows"),
            Self::TrailingDotOrSpace(n) => {
                write!(f, "'{n}' ends with a dot or space, which Windows drops")
            }
            Self::BadChar(c) => write!(f, "character {c:?} is not allowed on Windows"),
            Self::TooLong => write!(f, "path longer than Windows allows"),
        }
    }
}

/// Refuses paths that could escape the folder or reach `.syncmax/`.
pub fn check_safe(path: &str) -> Result<(), NameProblem> {
    if path.is_empty() {
        return Err(NameProblem::Empty);
    }
    if path.starts_with('/') {
        return Err(NameProblem::Absolute);
    }
    if path.contains('\0') {
        return Err(NameProblem::Nul);
    }
    for (i, seg) in path.split('/').enumerate() {
        match seg {
            "" => return Err(NameProblem::EmptySegment),
            "." | ".." => return Err(NameProblem::DotSegment),
            s if i == 0 && s.eq_ignore_ascii_case(crate::META_DIR) => {
                return Err(NameProblem::InMetaDir);
            }
            _ => {}
        }
    }
    Ok(())
}

const RESERVED: [&str; 4] = ["CON", "PRN", "AUX", "NUL"];

/// Windows file name rules, for a path that already passed [`check_safe`].
pub fn check_windows(path: &str) -> Result<(), NameProblem> {
    // MAX_PATH without the long-path prefix; the root adds more, so this is
    // a floor. Long paths are a follow-up.
    if path.len() > 240 {
        return Err(NameProblem::TooLong);
    }
    for seg in path.split('/') {
        if let Some(c) = seg
            .chars()
            .find(|c| (*c as u32) < 32 || "<>:\"\\|?*".contains(*c))
        {
            return Err(NameProblem::BadChar(c));
        }
        if seg.ends_with('.') || seg.ends_with(' ') {
            return Err(NameProblem::TrailingDotOrSpace(seg.to_string()));
        }
        let stem = seg.split('.').next().unwrap_or("").trim_end();
        let upper = stem.to_ascii_uppercase();
        let numbered = upper.len() == 4
            && (upper.starts_with("COM") || upper.starts_with("LPT"))
            && upper.as_bytes()[3].is_ascii_digit()
            && upper.as_bytes()[3] != b'0';
        if RESERVED.contains(&upper.as_str()) || numbered {
            return Err(NameProblem::ReservedName(seg.to_string()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsafe_paths_are_refused() {
        for p in [
            "",
            "/etc/passwd",
            "a//b",
            "a/../b",
            "./a",
            ".syncmax/history/x",
            ".SyncMax/tmp",
            "a\0b",
        ] {
            assert!(check_safe(p).is_err(), "{p}");
        }
        assert!(check_safe("docs/a.txt").is_ok());
        assert!(check_safe("docs/.syncmax").is_ok());
    }

    #[test]
    fn windows_rules() {
        for p in [
            "CON",
            "con.txt",
            "a/LPT1.log",
            "COM9",
            "name.",
            "name ",
            "a:b",
            "a\\b",
            "q?",
        ] {
            assert!(check_windows(p).is_err(), "{p}");
        }
        for p in ["CONSOLE.txt", "COM0", "a/b.txt", "LPT", "x.con"] {
            assert!(check_windows(p).is_ok(), "{p}");
        }
    }
}
