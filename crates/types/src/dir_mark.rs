//! How an empty folder syncs (D57): as the live entry of a file of zero
//! bytes, by a name of its own, in that folder. This version never writes
//! the file, it makes the folder. A version before 0.2.25 knows nothing of
//! this and writes the file, so it has the folder too.

/// The name of the entry.
pub const DIR_MARK: &str = ".syncmax-folder";

/// The path of the entry that stands for folder `dir`.
pub fn dir_mark(dir: &str) -> String {
    format!("{dir}/{DIR_MARK}")
}

/// The folder that the entry at `path` stands for; None for a file.
pub fn marked_dir(path: &str) -> Option<&str> {
    path.strip_suffix(DIR_MARK)?
        .strip_suffix('/')
        .filter(|dir| !dir.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mark_names_its_folder_and_a_file_does_not() {
        assert_eq!(marked_dir(&dir_mark("a/b c")), Some("a/b c"));
        for file in [DIR_MARK, "/.syncmax-folder", "a/x.syncmax-folder", "a/b"] {
            assert_eq!(marked_dir(file), None, "{file}");
        }
    }
}
