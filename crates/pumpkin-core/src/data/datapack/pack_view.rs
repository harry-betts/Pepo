//! The `overlays` and `filter` sections of `pack.mcmeta`.
//!
//! `pack.mcmeta` `overlays` and `filter` sections (vanilla `OverlayMetadataSection`,
//! `ResourceFilterSection`), the loaders walk real directories; the files that vanilla would not see (shadowed by an
//! overlay of the same pack, or blocked by the filter of a higher pack) are collected up front
//! and skipped by [`read_dir`]. Packs without overlays and without filters above them cost
//! nothing: their files are not walked a second time.

use std::cell::RefCell;
use std::collections::HashSet;
use std::fs::{self, DirEntry};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use regex::Regex;
use serde_json::Value;
use tracing::warn;

/// Data pack format of the supported version (`version.json` `data_major`, `data_minor`).
pub const DATA_PACK_FORMAT: (u64, u64) =
    (pumpkin_data::game_version::DATA_PACK_FORMAT_MAJOR as u64, 0);

/// One `filter.block` entry. A missing part matches everything; patterns match substrings
/// (`java.util.regex.Pattern.asPredicate`).
#[derive(Clone, Debug)]
pub struct IdentifierPattern {
    namespace: Option<Regex>,
    path: Option<Regex>,
}

impl IdentifierPattern {
    /// `path` is relative to the namespace and keeps the folder and extension.
    #[must_use]
    pub fn matches(&self, namespace: &str, path: &str) -> bool {
        self.namespace
            .as_ref()
            .is_none_or(|regex| regex.is_match(namespace))
            && self.path.as_ref().is_none_or(|regex| regex.is_match(path))
    }
}

#[derive(Default, Debug)]
pub struct PackSections {
    /// Directories of the overlays that apply to this version, lowest priority first.
    pub overlays: Vec<String>,
    pub filter: Vec<IdentifierPattern>,
}

/// A format bound: `n` or `[major]` or `[major, minor]`.
fn parse_format(value: &Value, default_minor: u64) -> Option<(u64, u64)> {
    if let Some(major) = value.as_u64() {
        return Some((major, default_minor));
    }
    let parts = value.as_array()?;
    let major = parts.first()?.as_u64()?;
    let minor = match parts.get(1) {
        Some(minor) => minor.as_u64()?,
        None => default_minor,
    };
    Some((major, minor))
}

fn overlay_applies(entry: &Value) -> Option<bool> {
    let (min, max) =
        if let (Some(min), Some(max)) = (entry.get("min_format"), entry.get("max_format")) {
            (parse_format(min, 0)?, parse_format(max, u64::MAX)?)
        } else {
            // Pre-minor-version form: `n`, `[min, max]` or `{min_inclusive, max_inclusive}`.
            let formats = entry.get("formats")?;
            let (min, max) = if let Some(n) = formats.as_u64() {
                (n, n)
            } else if let Some(range) = formats.as_array() {
                (range.first()?.as_u64()?, range.get(1)?.as_u64()?)
            } else {
                (
                    formats.get("min_inclusive")?.as_u64()?,
                    formats.get("max_inclusive")?.as_u64()?,
                )
            };
            ((min, 0), (max, u64::MAX))
        };
    Some(min <= DATA_PACK_FORMAT && DATA_PACK_FORMAT <= max)
}

fn valid_overlay_directory(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

#[must_use]
pub fn parse_pack_sections(mcmeta: &Value) -> PackSections {
    let mut sections = PackSections::default();

    if let Some(entries) = mcmeta
        .get("overlays")
        .and_then(|o| o.get("entries"))
        .and_then(Value::as_array)
    {
        for entry in entries {
            let directory = entry.get("directory").and_then(Value::as_str);
            match (directory, overlay_applies(entry)) {
                (Some(directory), Some(applies)) if valid_overlay_directory(directory) => {
                    if applies {
                        sections.overlays.push(directory.to_owned());
                    }
                }
                _ => warn!("Unknown or broken overlay entry {entry}"),
            }
        }
    }

    if let Some(block) = mcmeta
        .get("filter")
        .and_then(|f| f.get("block"))
        .and_then(Value::as_array)
    {
        let compile = |entry: &Value, key: &str| -> Result<Option<Regex>, ()> {
            entry.get(key).map_or_else(
                || Ok(None),
                |value| {
                    value
                        .as_str()
                        .and_then(|pattern| Regex::new(pattern).ok())
                        .map(Some)
                        .ok_or(())
                },
            )
        };
        let patterns: Result<Vec<_>, ()> = block
            .iter()
            .map(|entry| {
                Ok(IdentifierPattern {
                    namespace: compile(entry, "namespace")?,
                    path: compile(entry, "path")?,
                })
            })
            .collect();
        // Vanilla rejects the whole section when one pattern does not compile.
        if let Ok(patterns) = patterns {
            sections.filter = patterns;
        } else {
            warn!("Broken pack filter section, ignoring it");
        }
    }

    sections
}

#[must_use]
pub fn read_pack_sections(pack_path: &Path) -> PackSections {
    fs::read_to_string(pack_path.join("pack.mcmeta"))
        .ok()
        .and_then(|content| serde_json::from_str::<Value>(&content).ok())
        .map(|value| parse_pack_sections(&value))
        .unwrap_or_default()
}

/// The directories holding a `data` folder for this pack, lowest priority first.
#[must_use]
pub fn pack_roots(pack_path: &Path, sections: &PackSections) -> Vec<PathBuf> {
    let mut roots = vec![pack_path.to_path_buf()];
    roots.extend(
        sections
            .overlays
            .iter()
            .map(|directory| pack_path.join(directory))
            .filter(|root| root.is_dir()),
    );
    roots
}

/// The files of `roots` that must not be loaded.
#[must_use]
pub fn hidden_files(roots: &[PathBuf], higher_filters: &[IdentifierPattern]) -> HashSet<PathBuf> {
    let mut hidden = HashSet::new();
    if roots.len() < 2 && higher_filters.is_empty() {
        return hidden;
    }
    let mut seen = HashSet::new();
    for root in roots.iter().rev() {
        let data = root.join("data");
        let mut pending = vec![data.clone()];
        while let Some(dir) = pending.pop() {
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    pending.push(path);
                    continue;
                }
                let Ok(relative) = path.strip_prefix(&data) else {
                    continue;
                };
                let relative = relative.to_string_lossy().replace('\\', "/");
                let Some((namespace, rest)) = relative.split_once('/') else {
                    continue;
                };
                let blocked = higher_filters
                    .iter()
                    .any(|pattern| pattern.matches(namespace, rest));
                if blocked || !seen.insert(relative) {
                    hidden.insert(path);
                }
            }
        }
    }
    hidden
}

#[derive(Default)]
struct ActivePack {
    roots: Vec<PathBuf>,
    hidden: Arc<HashSet<PathBuf>>,
}

thread_local! {
    static ACTIVE: RefCell<ActivePack> = RefCell::default();
}

/// Makes `roots` / `hidden` the pack being loaded on this thread until dropped.
pub struct ActiveGuard(());

#[must_use]
#[expect(clippy::implicit_hasher, reason = "the maps are the default hasher's")]
pub fn activate(roots: Vec<PathBuf>, hidden: Arc<HashSet<PathBuf>>) -> ActiveGuard {
    ACTIVE.set(ActivePack { roots, hidden });
    ActiveGuard(())
}

impl Drop for ActiveGuard {
    fn drop(&mut self) {
        ACTIVE.take();
    }
}

/// `fs::read_dir` without the hidden files of the active pack.
pub fn read_dir(
    dir: &Path,
) -> std::io::Result<impl Iterator<Item = std::io::Result<DirEntry>> + use<>> {
    Ok(fs::read_dir(dir)?.filter(|entry| {
        entry.as_ref().map_or(true, |entry| {
            ACTIVE.with_borrow(|active| {
                active.hidden.is_empty() || !active.hidden.contains(&entry.path())
            })
        })
    }))
}

/// Finds `data/<relative>` in the active pack, highest priority first. `fallback_data` is used
/// when no pack is active.
#[must_use]
pub fn find_data_file(fallback_data: &Path, relative: &Path) -> Option<PathBuf> {
    ACTIVE.with_borrow(|active| {
        if active.roots.is_empty() {
            return Some(fallback_data.join(relative));
        }
        active
            .roots
            .iter()
            .rev()
            .map(|root| root.join("data").join(relative))
            .find(|file| file.is_file() && !active.hidden.contains(file))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(root: &Path, relative: &str) -> PathBuf {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().expect("parent")).expect("dirs");
        fs::write(&path, "x").expect("write");
        path
    }

    #[test]
    fn overlay_ranges_and_directory_names() {
        let sections = parse_pack_sections(&serde_json::json!({"overlays": {"entries": [
            {"directory": "new", "min_format": 129, "max_format": 129},
            {"directory": "range", "min_format": [100, 0], "max_format": [130]},
            {"directory": "old", "formats": [48, 81]},
            {"directory": "later", "min_format": [129, 1], "max_format": 130},
            {"directory": "../escape", "min_format": 1, "max_format": 200},
        ]}}));
        assert_eq!(sections.overlays, ["new", "range"]);
    }

    #[test]
    fn filter_matches_substrings_of_both_parts() {
        let sections = parse_pack_sections(&serde_json::json!({"filter": {"block": [
            {"namespace": "^foo$", "path": "recipe/"},
        ]}}));
        let pattern = &sections.filter[0];
        assert!(pattern.matches("foo", "recipe/a.json"));
        assert!(!pattern.matches("food", "recipe/a.json"));
        assert!(!pattern.matches("foo", "function/a.mcfunction"));
    }

    #[test]
    fn overlay_shadows_and_filter_blocks() {
        let temp = tempfile::tempdir().expect("tempdir");
        let base = temp.path().to_path_buf();
        let overlay = base.join("over");
        let shadowed = write(&base, "data/ns/function/a.mcfunction");
        let kept = write(&base, "data/ns/function/b.mcfunction");
        let top = write(&overlay, "data/ns/function/a.mcfunction");
        let blocked = write(&overlay, "data/ns/function/c.mcfunction");
        let sections = parse_pack_sections(
            &serde_json::json!({"filter": {"block": [{"path": "function/c"}]}}),
        );

        let roots = vec![base.clone(), overlay];
        let hidden = hidden_files(&roots, &sections.filter);
        assert_eq!(hidden.len(), 2);
        assert!(hidden.contains(&shadowed) && hidden.contains(&blocked));
        assert!(!hidden.contains(&kept) && !hidden.contains(&top));

        let guard = activate(roots, Arc::new(hidden));
        let names: Vec<PathBuf> = read_dir(&base.join("data/ns/function"))
            .expect("read")
            .flatten()
            .map(|entry| entry.path())
            .collect();
        assert_eq!(names, [kept]);
        drop(guard);
    }
}
