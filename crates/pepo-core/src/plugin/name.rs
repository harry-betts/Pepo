use std::{
    fs, io,
    path::{Path, PathBuf},
};

use thiserror::Error;

/// Longest plugin name the server accepts.
pub const MAX_PLUGIN_NAME_LEN: usize = 64;

/// Why a plugin name was refused.
#[derive(Error, Debug, PartialEq, Eq)]
pub enum PluginNameError {
    #[error("the name is empty")]
    Empty,
    #[error("the name is longer than {MAX_PLUGIN_NAME_LEN} characters")]
    TooLong,
    #[error("the name may only hold lower-case letters, digits, '-' and '_'")]
    InvalidCharacter,
    #[error("the name must start with a lower-case letter or a digit")]
    InvalidStart,
    #[error("the name is reserved by the operating system")]
    Reserved,
}

/// Checks a name a plugin gave itself. The name becomes a folder name, a configuration key and a
/// permission namespace, so it is limited to `[a-z0-9_-]` and has to start with a letter or digit.
pub fn validate_plugin_name(name: &str) -> Result<(), PluginNameError> {
    let Some(first) = name.bytes().next() else {
        return Err(PluginNameError::Empty);
    };
    if name.len() > MAX_PLUGIN_NAME_LEN {
        return Err(PluginNameError::TooLong);
    }
    if !name
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
    {
        return Err(PluginNameError::InvalidCharacter);
    }
    if !(first.is_ascii_lowercase() || first.is_ascii_digit()) {
        return Err(PluginNameError::InvalidStart);
    }
    if is_reserved_device_name(name) {
        return Err(PluginNameError::Reserved);
    }
    Ok(())
}

/// Windows device names, which cannot be used as folder names there.
fn is_reserved_device_name(name: &str) -> bool {
    matches!(name, "con" | "prn" | "aux" | "nul")
        || (name.len() == 4
            && (name.starts_with("com") || name.starts_with("lpt"))
            && name.as_bytes()[3].is_ascii_digit())
}

/// Returns the data folder of the plugin called `name` below `base`, creating it when missing.
///
/// Fails when the name is not a valid plugin name or when the folder does not resolve to a
/// direct child of `base`.
pub fn data_folder_in(base: &Path, name: &str) -> io::Result<PathBuf> {
    validate_plugin_name(name)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error.to_string()))?;
    let path = base.join(name);
    fs::create_dir_all(&path)?;
    let canonical_base = base.canonicalize()?;
    if path.canonicalize()?.parent() != Some(canonical_base.as_path()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "the data folder {} is not inside {}",
                path.display(),
                base.display()
            ),
        ));
    }
    Ok(path)
}

/// Whether `name` is already used by one of `taken`. Names differing only in case count as the
/// same, because they share a folder on case-insensitive file systems.
pub fn name_is_taken<'a>(taken: impl IntoIterator<Item = &'a str>, name: &str) -> bool {
    taken
        .into_iter()
        .any(|other| other.eq_ignore_ascii_case(name))
}

/// Splits `items` into those that keep their name and those whose name was already claimed, by
/// one of `taken` or by an earlier item.
pub fn split_duplicate_names<T>(
    items: Vec<T>,
    name_of: impl Fn(&T) -> &str,
    taken: &[String],
) -> (Vec<T>, Vec<T>) {
    let mut kept: Vec<T> = Vec::with_capacity(items.len());
    let mut refused = Vec::new();
    for item in items {
        let name = name_of(&item);
        if name_is_taken(taken.iter().map(String::as_str), name)
            || name_is_taken(kept.iter().map(&name_of), name)
        {
            refused.push(item);
        } else {
            kept.push(item);
        }
    }
    (kept, refused)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_from_the_default_plugin_workflow_are_accepted() {
        for name in [
            "my-plugin",
            "my_plugin",
            "a",
            "2fa",
            "x".repeat(64).as_str(),
        ] {
            assert_eq!(validate_plugin_name(name), Ok(()), "{name}");
        }
    }

    #[test]
    fn names_that_are_not_a_plain_folder_name_are_refused() {
        for name in [
            "",
            ".",
            "..",
            "../..",
            "../../etc",
            "/etc",
            "a/b",
            "a\\b",
            "C:",
            "a.b",
            "a b",
            "My-Plugin",
            "-a",
            "_a",
            "a\0",
            "a\n",
            "é",
            "nul",
            "com1",
            "x".repeat(65).as_str(),
        ] {
            assert!(validate_plugin_name(name).is_err(), "{name:?}");
        }
    }

    #[test]
    fn data_folder_stays_below_its_base() {
        let root = tempfile::tempdir().unwrap();
        let base = root.path().join("plugins").join("data");
        fs::create_dir_all(&base).unwrap();

        let folder = data_folder_in(&base, "my-plugin").unwrap();
        assert_eq!(folder, base.join("my-plugin"));
        assert!(folder.is_dir());

        for name in ["..", "../..", "../../outside", "/", "a/../../.."] {
            assert!(data_folder_in(&base, name).is_err(), "{name:?}");
        }
        let absolute = root.path().join("outside");
        assert!(data_folder_in(&base, absolute.to_str().unwrap()).is_err());
        assert!(!absolute.exists());
    }

    #[cfg(unix)]
    #[test]
    fn data_folder_that_links_elsewhere_is_refused() {
        let root = tempfile::tempdir().unwrap();
        let base = root.path().join("data");
        let outside = root.path().join("outside");
        fs::create_dir_all(&base).unwrap();
        fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, base.join("linked")).unwrap();

        assert!(data_folder_in(&base, "linked").is_err());
    }

    #[test]
    fn a_name_is_taken_whatever_its_case() {
        assert!(name_is_taken(["economy", "chat"], "chat"));
        assert!(name_is_taken(["economy"], "Economy"));
        assert!(!name_is_taken(["economy"], "economy2"));
    }

    #[test]
    fn the_first_plugin_keeps_a_name_and_later_ones_are_refused() {
        let files = vec![
            ("economy", "a.wasm"),
            ("chat", "b.wasm"),
            ("economy", "c.wasm"),
            ("Chat", "d.wasm"),
            ("loaded", "e.wasm"),
        ];
        let (kept, refused) =
            split_duplicate_names(files, |(name, _)| name, &["loaded".to_string()]);
        assert_eq!(kept, [("economy", "a.wasm"), ("chat", "b.wasm")]);
        assert_eq!(
            refused,
            [
                ("economy", "c.wasm"),
                ("Chat", "d.wasm"),
                ("loaded", "e.wasm")
            ]
        );
    }
}
