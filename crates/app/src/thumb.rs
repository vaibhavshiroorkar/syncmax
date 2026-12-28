//! Thumbnails on Windows (D39). Windows makes them, for every kind of file
//! Explorer shows one for, and keeps them in its own cache in the user's
//! profile, so nothing of them lands in a synced folder.

use std::path::Path;

/// The thumbnail of a file as an encoded image about `px` wide or high, or
/// None if Windows has only an icon for it.
#[cfg(windows)]
pub fn thumbnail(file: &Path, px: u32) -> crate::Result<Option<Vec<u8>>> {
    read(file, px).map_err(|e| crate::Error::State(format!("thumbnail: {}", e.message())))
}

#[cfg(windows)]
fn read(file: &Path, px: u32) -> windows::core::Result<Option<Vec<u8>>> {
    use windows::Storage::FileProperties::{ThumbnailMode, ThumbnailType};
    use windows::Storage::Streams::DataReader;

    let thumb = open(file)?
        .GetThumbnailAsyncOverloadDefaultOptions(ThumbnailMode::SingleItem, px)?
        .join()?;
    if thumb.Type()? != ThumbnailType::Image {
        return Ok(None);
    }
    let size = thumb.Size()? as u32;
    let reader = DataReader::CreateDataReader(&thumb.GetInputStreamAt(0)?)?;
    let got = reader.LoadAsync(size)?.join()?;
    let mut bytes = vec![0; got as usize];
    reader.ReadBytes(&mut bytes)?;
    Ok(Some(bytes))
}

/// The longest path Windows takes here, in UTF-16 units. Only a path given
/// as one text has this limit: a step from a folder to a name in it has
/// not, so a longer path is walked from its last folder that fits.
#[cfg(windows)]
const MAX_PATH: usize = 259;

#[cfg(windows)]
fn open(file: &Path) -> windows::core::Result<windows::Storage::StorageFile> {
    use windows::Storage::{StorageFile, StorageFolder};
    use windows::core::HSTRING;

    let whole = HSTRING::from(file);
    let near = file
        .ancestors()
        .find(|p| HSTRING::from(*p).len() <= MAX_PATH);
    let (Some(near), Some(name)) = (near.filter(|n| *n != file), file.file_name()) else {
        return StorageFile::GetFileFromPathAsync(&whole)?.join();
    };
    let mut dir = StorageFolder::GetFolderFromPathAsync(&HSTRING::from(near))?.join()?;
    let between = file.parent().and_then(|p| p.strip_prefix(near).ok());
    for step in between.into_iter().flatten() {
        dir = dir.GetFolderAsync(&HSTRING::from(step))?.join()?;
    }
    dir.GetFileAsync(&HSTRING::from(name))?.join()
}

#[cfg(not(windows))]
pub fn thumbnail(_file: &Path, _px: u32) -> crate::Result<Option<Vec<u8>>> {
    Ok(None)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    /// A 40 by 30 picture, all one color, as an uncompressed BMP.
    fn bmp() -> Vec<u8> {
        let (w, h) = (40u32, 30u32);
        let mut b = b"BM".to_vec();
        for n in [
            54 + w * h * 4,
            0,
            54,
            40,
            w,
            h,
            1 | 32 << 16,
            0,
            0,
            0,
            0,
            0,
            0,
        ] {
            b.extend(n.to_le_bytes());
        }
        b.extend([30, 90, 200, 255].repeat((w * h) as usize));
        b
    }

    #[test]
    fn a_picture_has_a_thumbnail_and_a_text_file_has_none() {
        let tmp = tempfile::tempdir().unwrap();
        let pic = tmp.path().join("caf\u{e9} 1.bmp");
        std::fs::write(&pic, bmp()).unwrap();
        let got = thumbnail(&pic, 96).unwrap().expect("a thumbnail");
        assert!(
            got.starts_with(b"BM") || got.starts_with(b"\x89PNG") || got.starts_with(b"\xff\xd8"),
            "{:?}",
            &got[..8]
        );
        let note = tmp.path().join("note.xyz");
        std::fs::write(&note, b"hello").unwrap();
        assert_eq!(thumbnail(&note, 96).unwrap(), None);
        assert!(thumbnail(&tmp.path().join("gone.jpg"), 96).is_err());
    }

    /// Windows takes no path of 260 characters or more here, but a synced
    /// file may well have one. The folder is in `target`, as the limit did
    /// not show under AppData in every shell.
    #[test]
    fn a_picture_with_a_long_path_has_a_thumbnail() {
        let target = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
        let tmp = tempfile::tempdir_in(std::path::absolute(target).unwrap()).unwrap();
        let long = |dir: &Path, total: usize| {
            let used = dir.as_os_str().len() + 1;
            dir.join(format!("{}.bmp", "a".repeat(total - used - 4)))
        };
        let deep = tmp.path().join("d".repeat(120)).join("e".repeat(120));
        std::fs::create_dir_all(&deep).unwrap();
        for pic in [
            long(tmp.path(), 259),
            long(tmp.path(), 260),
            long(tmp.path(), 263),
            deep.join("deep.bmp"),
        ] {
            std::fs::write(&pic, bmp()).unwrap();
            let len = pic.as_os_str().len();
            let got = thumbnail(&pic, 96).unwrap_or_else(|e| panic!("{len} characters: {e}"));
            assert!(got.is_some(), "{len} characters");
        }
    }
}
