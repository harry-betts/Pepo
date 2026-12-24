//! Symbolic links in a world folder.
//!
//! A world is data that may come from somewhere else, and a link in it makes the server read or write a file the
//! world does not contain. Vanilla refuses such a world since 1.20 (`DirectoryValidator`,
//! `ContentValidationException`) unless the target of the link is listed in `allowed_symlinks.txt` in the server
//! folder. This does the same: [`validate_world_folder`] is called before anything in the world is read, and the
//! code that upgrades a world or writes its data files checks each path again with [`check_inside`].
//!
//! Of the entry kinds of `allowed_symlinks.txt` only path prefixes are read: a line is a prefix of the target of the
//! link, as it is written in the link or with links resolved, optionally marked `[prefix]`. Empty lines and lines
//! starting with `#` are skipped. `[glob]` and `[regex]` entries are reported and allow nothing.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use tracing::warn;

/// The file in the server folder that lists the link targets a world may have.
pub const ALLOWED_SYMLINKS_FILE: &str = "allowed_symlinks.txt";

/// The prefixes of the last [`validate_world_folder`], for [`check_inside`].
static ALLOWED: RwLock<Vec<String>> = RwLock::new(Vec::new());

/// The link targets that are allowed.
#[derive(Debug, Default, Clone)]
pub struct AllowedLinks {
    prefixes: Vec<String>,
}

impl AllowedLinks {
    /// Reads the list at `path`. No file means no link is allowed.
    #[must_use]
    pub fn read(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .map(|text| Self::parse(&text))
            .unwrap_or_default()
    }

    #[must_use]
    pub fn parse(text: &str) -> Self {
        let mut prefixes = Vec::new();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let prefix = if let Some(rest) = line.strip_prefix('[') {
                let Some(("prefix", prefix)) = rest.split_once(']') else {
                    warn!(
                        "{ALLOWED_SYMLINKS_FILE}: only [prefix] entries are supported, ignoring '{line}'"
                    );
                    continue;
                };
                prefix
            } else {
                line
            };
            if !prefix.is_empty() {
                prefixes.push(prefix.to_string());
            }
        }
        Self { prefixes }
    }

    fn allows(&self, path: &Path) -> bool {
        let path = path.to_string_lossy();
        self.prefixes
            .iter()
            .any(|prefix| path.starts_with(prefix.as_str()))
    }

    /// Whether the link at `link` may be in a world.
    fn allows_link(&self, link: &Path) -> bool {
        if self.prefixes.is_empty() {
            return false;
        }
        let Ok(target) = std::fs::read_link(link) else {
            return false;
        };
        self.allows(&target)
            || link
                .canonicalize()
                .is_ok_and(|resolved| self.allows(&resolved))
    }
}

impl AllowedLinks {
    /// The list the last [`validate_world_folder`] read.
    #[must_use]
    pub fn current() -> Self {
        Self {
            prefixes: ALLOWED
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone(),
        }
    }
}

/// Fails for a path that is a symbolic link, whatever it points to.
pub fn check_not_a_link(path: &Path) -> io::Result<()> {
    if std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink()) {
        return Err(refused(path, "is a symbolic link"));
    }
    Ok(())
}

/// The links below `root` that `allowed` does not cover. `root` itself may be a link: where the world folder is
/// kept is the choice of whoever runs the server. Links that are allowed are not followed.
pub fn forbidden_links(root: &Path, allowed: &AllowedLinks) -> io::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        let entries = match std::fs::read_dir(&folder) {
            Ok(entries) => entries,
            Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
            Err(err) => return Err(err),
        };
        for entry in entries {
            let entry = entry?;
            let kind = entry.file_type()?;
            if kind.is_symlink() {
                if !allowed.allows_link(&entry.path()) {
                    found.push(entry.path());
                }
            } else if kind.is_dir() {
                folders.push(entry.path());
            }
        }
    }
    found.sort();
    Ok(found)
}

/// Refuses a world folder that contains symbolic links other than the ones `allowed_file` lists.
pub fn validate_world_folder(root: &Path, allowed_file: &Path) -> io::Result<()> {
    let allowed = AllowedLinks::read(allowed_file);
    ALLOWED
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone_from(&allowed.prefixes);
    refuse_links(root, &allowed, allowed_file)
}

/// Fails when `root` contains links that `allowed` does not cover.
pub fn refuse_links(root: &Path, allowed: &AllowedLinks, allowed_file: &Path) -> io::Result<()> {
    let found = forbidden_links(root, allowed)?;
    if found.is_empty() {
        return Ok(());
    }
    let shown: Vec<String> = found
        .iter()
        .take(10)
        .map(|path| path.display().to_string())
        .collect();
    Err(io::Error::new(
        io::ErrorKind::PermissionDenied,
        format!(
            "the world folder {} contains {} symbolic link(s): {}. Links in a world can make the server read and write files outside it, so the world is not loaded. Remove them, or list the targets you trust in {}",
            root.display(),
            found.len(),
            shown.join(", "),
            allowed_file.display()
        ),
    ))
}

fn refused(path: &Path, why: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        format!("{} {why}", path.display()),
    )
}

/// Refuses a path that leaves the world folder.
///
/// `path` is a file below the world folder `root` that is about to be read or written. It is refused when it is a
/// symbolic link, or when the folder it is in is, with links resolved, outside the world folder and outside every
/// allowed target.
pub fn check_inside(root: &Path, path: &Path) -> io::Result<()> {
    check_not_a_link(path)?;
    let Ok(root) = root.canonicalize() else {
        // nothing is there yet, so nothing in it is a link
        return Ok(());
    };
    // the folder may not exist yet: the nearest one that does decides where it will be made
    let mut folder = path.parent();
    while let Some(candidate) = folder {
        if std::fs::symlink_metadata(candidate).is_ok() {
            break;
        }
        folder = candidate.parent();
    }
    let folder = match folder {
        Some(folder) if !folder.as_os_str().is_empty() => folder,
        _ => Path::new("."),
    };
    let resolved = folder
        .canonicalize()
        .map_err(|err| refused(folder, &format!("cannot be resolved: {err}")))?;
    if resolved.starts_with(&root) {
        return Ok(());
    }
    if AllowedLinks::current().allows(&resolved) {
        return Ok(());
    }
    Err(refused(path, "is outside the world folder"))
}

/// Creates or empties the file at `path` after [`check_inside`].
pub fn create_file(root: &Path, path: &Path) -> io::Result<std::fs::File> {
    check_inside(root, path)?;
    std::fs::File::create(path)
}

/// Copies the file `from` to `to`, both below `root`, without reading or writing through a link. A file at `to` is
/// replaced.
pub fn copy_file(root: &Path, from: &Path, to: &Path) -> io::Result<()> {
    check_inside(root, from)?;
    check_inside(root, to)?;
    std::fs::copy(from, to).map(|_| ())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    /// The allowed targets are one list for the process.
    static LIST: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn world() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let world = dir.path().join("world");
        std::fs::create_dir_all(world.join("data")).unwrap();
        std::fs::create_dir(dir.path().join("outside")).unwrap();
        std::fs::write(world.join("level.dat"), b"level").unwrap();
        (dir, world)
    }

    #[test]
    fn a_world_without_links_is_accepted_also_through_a_linked_folder() {
        let _list = LIST
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (dir, world) = world();
        let list = dir.path().join(ALLOWED_SYMLINKS_FILE);
        validate_world_folder(&world, &list).unwrap();
        symlink("world", dir.path().join("link")).unwrap();
        validate_world_folder(&dir.path().join("link"), &list).unwrap();
        validate_world_folder(&dir.path().join("not there"), &list).unwrap();
    }

    #[test]
    fn a_world_with_a_link_is_refused_unless_its_target_is_listed() {
        let _list = LIST
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (dir, world) = world();
        let list = dir.path().join(ALLOWED_SYMLINKS_FILE);
        symlink("../../outside", world.join("data/maps")).unwrap();
        symlink("/nowhere/at/all", world.join("dangling")).unwrap();

        let error = validate_world_folder(&world, &list)
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("data/maps") && error.contains("dangling"),
            "{error}"
        );

        let outside = dir.path().join("outside").canonicalize().unwrap();
        std::fs::write(
            &list,
            format!("# trusted\n\n[prefix]{}\n[glob]**\n", outside.display()),
        )
        .unwrap();
        let error = validate_world_folder(&world, &list)
            .unwrap_err()
            .to_string();
        assert!(
            !error.contains("data/maps") && error.contains("dangling"),
            "{error}"
        );

        std::fs::write(&list, format!("{}\n/nowhere/\n", outside.display())).unwrap();
        validate_world_folder(&world, &list).unwrap();
        // what the list allows may be written through
        check_inside(&world, &world.join("data/maps/1.dat")).unwrap();
        validate_world_folder(&world, &dir.path().join("no list")).unwrap_err();
        check_inside(&world, &world.join("data/maps/1.dat")).unwrap_err();
    }

    #[test]
    fn paths_that_leave_the_world_are_refused() {
        let (dir, world) = world();
        check_inside(&world, &world.join("level.dat")).unwrap();
        check_inside(&world, &world.join("data/new/folder/file.dat")).unwrap();

        symlink("../outside", world.join("linked")).unwrap();
        symlink("../outside/file", world.join("level.dat_old")).unwrap();
        symlink("level.dat", world.join("inside_link")).unwrap();
        check_inside(&world, &world.join("linked/file.dat")).unwrap_err();
        check_inside(&world, &world.join("linked/new/file.dat")).unwrap_err();
        check_inside(&world, &world.join("level.dat_old")).unwrap_err();
        check_inside(&world, &world.join("inside_link")).unwrap_err();
        check_inside(&world, &world.join("../outside/file")).unwrap_err();
        create_file(&world, &world.join("level.dat_old")).unwrap_err();
        copy_file(&world, &world.join("level.dat"), &world.join("linked/copy")).unwrap_err();
        copy_file(&world, &world.join("inside_link"), &world.join("copy")).unwrap_err();
        assert_eq!(
            std::fs::read_dir(dir.path().join("outside"))
                .unwrap()
                .count(),
            0
        );
        copy_file(&world, &world.join("level.dat"), &world.join("copy")).unwrap();
    }
}
