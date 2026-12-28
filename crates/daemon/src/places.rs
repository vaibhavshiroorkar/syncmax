//! Where new folders go by default: `Documents/Syncmax/<folder name>` on a
//! desktop (D26). The phone's default lives in the app's Android code: the
//! system picker opens at `Documents/Syncmax` there.
//!
//! [`default_parent`] is the one place that answers "where does Syncmax
//! put things on this PC"; received quick-send files (0.4) go to its
//! `Received` folder.

use std::path::{Path, PathBuf};

use percent_encoding::percent_decode_str;

use syncmax_fs::names::{check_safe, check_windows};

use crate::{Error, Result};

/// The folder under Documents (or the home) that holds Syncmax's folders.
pub const DIR: &str = "Syncmax";

/// The folder name a received folder gets when its own name cannot be a
/// folder name here.
const FALLBACK_NAME: &str = "Shared folder";

/// Where new folders go, and why it is not `Documents/Syncmax` when it is
/// not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parent {
    pub path: PathBuf,
    /// One line for the user when Documents could not be used.
    pub note: Option<String>,
}

/// A folder another sync tool keeps in step with its cloud.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncRoot {
    pub tool: &'static str,
    pub path: PathBuf,
}

/// This device's default parent: `Documents/Syncmax`, from the OS's
/// Documents known folder (`FOLDERID_Documents` on Windows), or
/// `<home>/Syncmax` when another sync tool already syncs Documents.
pub fn default_parent() -> Result<Parent> {
    choose(
        dirs::document_dir().as_deref(),
        dirs::home_dir().as_deref(),
        &sync_roots(),
    )
}

/// The rule behind [`default_parent`], without the OS lookups.
pub fn choose(documents: Option<&Path>, home: Option<&Path>, roots: &[SyncRoot]) -> Result<Parent> {
    let synced_by = documents.and_then(|d| synced_by(d, roots));
    match (documents, synced_by, home) {
        (Some(d), None, _) => Ok(Parent {
            path: d.join(DIR),
            note: None,
        }),
        (Some(_), Some(tool), Some(h)) => {
            let path = h.join(DIR);
            let note = format!(
                "Documents is in {tool}, so new folders go in {}: two sync tools \
                 on the same files fight over them.",
                path.display()
            );
            Ok(Parent {
                path,
                note: Some(note),
            })
        }
        (None, _, Some(h)) => Ok(Parent {
            path: h.join(DIR),
            note: Some(format!(
                "Windows did not say where Documents is, so new folders go in {}.",
                h.join(DIR).display()
            )),
        }),
        (_, _, None) => Err(Error::Config(
            "cannot find this user's Documents or home folder".into(),
        )),
    }
}

/// The sync tool whose folder holds `dir`, if any: one of `roots`, or a
/// folder named like OneDrive's own ("OneDrive", "OneDrive - Contoso"),
/// which also catches a second OneDrive account the env vars leave out.
pub fn synced_by(dir: &Path, roots: &[SyncRoot]) -> Option<&'static str> {
    if let Some(r) = roots.iter().find(|r| inside(dir, &r.path)) {
        return Some(r.tool);
    }
    dir.components()
        .any(|c| {
            let n = c.as_os_str().to_string_lossy().to_lowercase();
            n == "onedrive" || n.starts_with("onedrive - ")
        })
        .then_some("OneDrive")
}

/// Whether `dir` is `root` or under it, ignoring case as Windows does.
fn inside(dir: &Path, root: &Path) -> bool {
    let low = |p: &Path| -> Vec<String> {
        p.components()
            .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
            .collect()
    };
    let (d, r) = (low(dir), low(root));
    !r.is_empty() && d.starts_with(&r)
}

/// The sync tools' folders this user has: OneDrive from the env vars its
/// client sets at sign-in, Dropbox from its `info.json`.
pub fn sync_roots() -> Vec<SyncRoot> {
    let mut roots: Vec<SyncRoot> = ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"]
        .iter()
        .filter_map(std::env::var_os)
        .filter(|v| !v.is_empty())
        .map(|v| SyncRoot {
            tool: "OneDrive",
            path: PathBuf::from(v),
        })
        .collect();
    for var in ["APPDATA", "LOCALAPPDATA"] {
        let Some(base) = std::env::var_os(var) else {
            continue;
        };
        let info = PathBuf::from(base).join("Dropbox").join("info.json");
        // A missing file is the usual case: no Dropbox.
        if let Ok(text) = std::fs::read_to_string(&info) {
            roots.extend(dropbox_roots(&text).into_iter().map(|path| SyncRoot {
                tool: "Dropbox",
                path,
            }));
        }
    }
    roots
}

/// The folders in Dropbox's `info.json`: one object per account
/// ("personal", "business"), each with a "path".
pub fn dropbox_roots(info_json: &str) -> Vec<PathBuf> {
    let Ok(serde_json::Value::Object(accounts)) = serde_json::from_str(info_json) else {
        return Vec::new();
    };
    accounts
        .values()
        .filter_map(|a| a.get("path")?.as_str())
        .map(PathBuf::from)
        .collect()
}

/// Refuse a name that cannot be one folder's name on every OS Syncmax runs
/// on, with a sentence for the user.
pub fn check_name(name: &str) -> Result<()> {
    let problem = if name.contains(['/', '\\']) {
        Some("a folder name cannot hold / or \\".to_string())
    } else {
        check_safe(name)
            .and_then(|()| check_windows(name))
            .err()
            .map(|p| p.to_string())
    };
    match problem {
        None => Ok(()),
        Some(why) => Err(Error::Config(format!(
            "\"{name}\" cannot be a folder name: {why}"
        ))),
    }
}

/// The folder for a new folder the user named: `parent/name`, made if
/// missing. An existing folder is used as it is: the user saw its path.
pub fn new_folder_dir(parent: &Path, name: &str) -> Result<PathBuf> {
    check_name(name)?;
    let dir = parent.join(name);
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// The folder for a folder received in pairing, named after it: a new
/// or empty `parent/name`, else `name (2)`, `name (3)` and so on. The user
/// did not see this path before, so it never mixes the received files with
/// files already there.
pub fn received_dir(parent: &Path, name: &str) -> Result<PathBuf> {
    let name = if check_name(name).is_ok() {
        name
    } else {
        FALLBACK_NAME
    };
    for n in 1..=99 {
        let dir = if n == 1 {
            parent.join(name)
        } else {
            parent.join(format!("{name} ({n})"))
        };
        if !dir.exists() {
            std::fs::create_dir_all(&dir)?;
            return Ok(dir);
        }
        if dir.is_dir() && std::fs::read_dir(&dir)?.next().is_none() {
            return Ok(dir);
        }
    }
    Err(Error::Config(format!(
        "{} already holds 99 folders named {name}",
        parent.display()
    )))
}

/// The label a folder gets when the user gives none: its location's last
/// part, then ` (2)`, ` (3)` ... while another folder has that label. Both
/// add flows in the app pass no name, so a refusal here would be a dead end.
pub fn default_name(location: &Path, taken: impl Fn(&str) -> bool) -> String {
    let last = match saf_tree_id(&location.to_string_lossy()) {
        Some(id) => id.rsplit([':', '/']).next().unwrap_or_default().to_string(),
        None => location
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
    };
    let base = if last.is_empty() {
        "folder".into()
    } else {
        last
    };
    (1..)
        .map(|n| match n {
            1 => base.clone(),
            n => format!("{base} ({n})"),
        })
        .find(|name| !taken(name))
        .expect("an unbounded range always finds a free name")
}

/// Whether two folder locations are one place, however each is written.
pub fn same_place(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    let (tree_a, tree_b) = (a.to_string_lossy(), b.to_string_lossy());
    match (saf_tree_id(&tree_a), saf_tree_id(&tree_b)) {
        (Some(x), Some(y)) => {
            let provider = |s: &str| s.split("/tree/").next().map(str::to_string);
            x == y && provider(&tree_a) == provider(&tree_b)
        }
        (None, None) => {
            // A place that is not there holds no other folder.
            matches!((a.canonicalize(), b.canonicalize()), (Ok(x), Ok(y)) if x == y)
        }
        _ => false,
    }
}

/// The decoded document id of an Android SAF tree URI:
/// `content://.../tree/primary%3ADocuments%2FSyncmax` gives
/// `primary:Documents/Syncmax` (volume, colon, path in that volume).
fn saf_tree_id(location: &str) -> Option<String> {
    let rest = location.strip_prefix("content://")?;
    let (_, tree) = rest.split_once("/tree/")?;
    let id = tree.split('/').next()?;
    Some(percent_decode_str(id).decode_utf8_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    const TREE: &str = "content://com.android.externalstorage.documents/tree/";

    fn free(name: &str) -> String {
        default_name(Path::new(name), |_| false)
    }

    #[test]
    fn a_phone_folder_is_named_after_its_last_part() {
        assert_eq!(
            free(&format!("{TREE}primary%3ADocuments%2FSyncmax")),
            "Syncmax"
        );
        assert_eq!(free(&format!("{TREE}primary%3ASyncmax")), "Syncmax");
        assert_eq!(
            free(&format!("{TREE}primary%3ADCIM%2FMy%20Photos")),
            "My Photos"
        );
        assert_eq!(free(&format!("{TREE}primary%3A")), "folder");
        assert_eq!(
            free(&PathBuf::from("home").join("docs").to_string_lossy()),
            "docs"
        );
    }

    #[test]
    fn a_taken_default_name_is_numbered() {
        let taken = ["Syncmax", "Syncmax (2)"];
        let name = default_name(
            Path::new(&format!("{TREE}primary%3ADownload%2FSyncmax")),
            |n| taken.contains(&n),
        );
        assert_eq!(name, "Syncmax (3)");
        let dotted = default_name(Path::new("My.Photos"), |n| n == "My.Photos");
        assert_eq!(dotted, "My.Photos (2)");
    }

    #[test]
    fn one_place_is_known_however_it_is_written() {
        let same = |a: &str, b: &str| same_place(Path::new(a), Path::new(b));
        let docs = format!("{TREE}primary%3ADocuments%2FSyncmax");
        assert!(same(&docs, &docs));
        assert!(same(&docs, &format!("{TREE}primary:Documents%2fSyncmax")));
        assert!(!same(&docs, &format!("{TREE}primary%3ADocuments")));
        assert!(!same(
            &docs,
            &format!("{TREE}1A2B-3C4D%3ADocuments%2FSyncmax")
        ));
        let other = docs.replace("externalstorage", "other");
        assert!(!same(&docs, &other));

        let t = tempfile::tempdir().unwrap();
        let (a, b) = (t.path().join("Photos"), t.path().join("Notes"));
        std::fs::create_dir(&a).unwrap();
        std::fs::create_dir(&b).unwrap();
        assert!(same_place(&a, &b.join("..").join("Photos")));
        assert!(!same_place(&a, &b));
        assert!(!same_place(&a, &t.path().join("gone")));
        #[cfg(windows)]
        assert!(same_place(&a, &t.path().join("PHOTOS")));
    }

    #[cfg(windows)]
    fn root(tool: &'static str, p: &str) -> SyncRoot {
        SyncRoot {
            tool,
            path: PathBuf::from(p),
        }
    }

    #[cfg(windows)]
    const HOME: &str = r"C:\Users\me";

    // Windows paths: these parse as one component elsewhere.
    #[cfg(windows)]
    #[test]
    fn documents_holds_syncmax() {
        let docs = Path::new(r"C:\Users\me\Documents");
        let p = choose(Some(docs), Some(Path::new(HOME)), &[]).unwrap();
        assert_eq!(p.path, docs.join("Syncmax"));
        assert_eq!(p.note, None);
    }

    #[cfg(windows)]
    #[test]
    fn documents_moved_to_another_drive_is_still_used() {
        let docs = Path::new(r"D:\Docs");
        let roots = [root("OneDrive", r"C:\Users\me\OneDrive")];
        let p = choose(Some(docs), Some(Path::new(HOME)), &roots).unwrap();
        assert_eq!(p.path, docs.join("Syncmax"));
    }

    #[cfg(windows)]
    #[test]
    fn onedrive_documents_moves_to_home() {
        let docs = Path::new(r"C:\Users\me\OneDrive\Documents");
        let roots = [root("OneDrive", r"c:\users\ME\onedrive")];
        let p = choose(Some(docs), Some(Path::new(HOME)), &roots).unwrap();
        assert_eq!(p.path, Path::new(HOME).join("Syncmax"));
        let note = p.note.unwrap();
        assert!(note.starts_with("Documents is in OneDrive"), "{note}");
    }

    #[cfg(windows)]
    #[test]
    fn a_second_onedrive_account_is_known_by_its_folder_name() {
        let docs = Path::new(r"C:\Users\me\OneDrive - Contoso\Documents");
        let p = choose(Some(docs), Some(Path::new(HOME)), &[]).unwrap();
        assert_eq!(p.path, Path::new(HOME).join("Syncmax"));
    }

    #[cfg(windows)]
    #[test]
    fn dropbox_backup_documents_moves_to_home() {
        let roots = dropbox_roots(r#"{"personal": {"path": "C:\\Users\\me\\Dropbox", "host": 1}}"#)
            .into_iter()
            .map(|path| SyncRoot {
                tool: "Dropbox",
                path,
            })
            .collect::<Vec<_>>();
        let docs = Path::new(r"C:\Users\me\Dropbox\My PC (DESK)\Documents");
        let p = choose(Some(docs), Some(Path::new(HOME)), &roots).unwrap();
        assert!(p.note.unwrap().contains("Dropbox"));
    }

    #[cfg(windows)]
    #[test]
    fn a_folder_only_named_like_a_root_is_not_inside_it() {
        assert!(!inside(
            Path::new(r"C:\Users\me\OneDriveStuff\Documents"),
            Path::new(r"C:\Users\me\OneDrive"),
        ));
        assert!(synced_by(Path::new(r"C:\Users\me\OneDriveStuff\Documents"), &[]).is_none());
    }

    #[cfg(windows)]
    #[test]
    fn no_documents_falls_back_to_home_and_says_so() {
        let p = choose(None, Some(Path::new(HOME)), &[]).unwrap();
        assert_eq!(p.path, Path::new(HOME).join("Syncmax"));
        assert!(p.note.is_some());
        assert!(choose(None, None, &[]).is_err());
    }

    #[test]
    fn broken_dropbox_info_gives_no_roots() {
        assert!(dropbox_roots("not json").is_empty());
        assert!(dropbox_roots(r#"{"personal": {}}"#).is_empty());
    }

    #[test]
    fn folder_names_follow_windows_rules() {
        assert!(check_name("Notes").is_ok());
        assert!(check_name("Photos 2026").is_ok());
        for bad in ["", "a/b", r"a\b", "..", "Notes:", "CON", "end.", ".syncmax"] {
            assert!(check_name(bad).is_err(), "{bad:?} passed");
        }
    }

    #[test]
    fn new_folder_dir_makes_or_reuses() {
        let t = tempfile::tempdir().unwrap();
        let parent = t.path().join("Syncmax");
        let a = new_folder_dir(&parent, "Notes").unwrap();
        assert!(a.is_dir());
        std::fs::write(a.join("x.txt"), "x").unwrap();
        assert_eq!(new_folder_dir(&parent, "Notes").unwrap(), a);
        assert!(new_folder_dir(&parent, "..").is_err());
    }

    #[test]
    fn received_dir_never_mixes_with_existing_files() {
        let t = tempfile::tempdir().unwrap();
        let parent = t.path();
        let first = received_dir(parent, "Notes").unwrap();
        assert_eq!(first, parent.join("Notes"));
        // Still empty: used again.
        assert_eq!(received_dir(parent, "Notes").unwrap(), first);
        std::fs::write(first.join("mine.txt"), "x").unwrap();
        assert_eq!(
            received_dir(parent, "Notes").unwrap(),
            parent.join("Notes (2)")
        );
        // A file in the way is skipped too.
        std::fs::write(parent.join("Report"), "x").unwrap();
        assert_eq!(
            received_dir(parent, "Report").unwrap(),
            parent.join("Report (2)")
        );
    }

    #[test]
    fn received_dir_replaces_a_name_that_cannot_be_a_folder() {
        let t = tempfile::tempdir().unwrap();
        let d = received_dir(t.path(), r"..\..\Windows").unwrap();
        assert_eq!(d, t.path().join(FALLBACK_NAME));
    }
}
