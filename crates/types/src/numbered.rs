/// `name`, a name or a path, with the number a copy gets when the name is
/// taken: `photo (2).jpg`, `README (2)`, `.env (2)`. A directory's name has
/// no extension: `v1.2 (2)`. Itself for 1.
pub fn numbered(name: &str, n: u32, dir: bool) -> String {
    if n == 1 {
        return name.to_string();
    }
    let base = name.rfind('/').map_or(0, |i| i + 1);
    match name[base..].rfind('.') {
        Some(i) if i > 0 && !dir => {
            let (stem, ext) = name.split_at(base + i);
            format!("{stem} ({n}){ext}")
        }
        _ => format!("{name} ({n})"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_number_goes_before_the_extension() {
        for (name, n, want) in [
            ("photo.jpg", 1, "photo.jpg"),
            ("photo.jpg", 2, "photo (2).jpg"),
            ("a.tar.gz", 3, "a.tar (3).gz"),
            ("README", 2, "README (2)"),
            (".env", 2, ".env (2)"),
            ("v1.2/README", 2, "v1.2/README (2)"),
            ("v1.2/.env", 2, "v1.2/.env (2)"),
            ("v1.2/a.txt", 2, "v1.2/a (2).txt"),
        ] {
            assert_eq!(numbered(name, n, false), want);
        }
        assert_eq!(numbered("to/v1.2", 2, true), "to/v1.2 (2)");
    }
}
