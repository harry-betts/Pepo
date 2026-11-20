//! Runtime tag overlay: tags defined by data packs (vanilla's `tags/<registry>/*.json` of other namespaces).
//!
//! The generated tables stay the fast path; `get_tag_values` / `get_tag_ids` only consult this overlay when the
//! static lookup misses, and the overlay is skipped entirely (one relaxed atomic load) while no data pack tag exists.
use std::collections::HashMap;
use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, Ordering};

/// Resolved tag: member names (bare for `minecraft:`, full otherwise) and registry ids (empty for registries without ids).
pub type Entry = (&'static [&'static str], &'static [u16]);

static ACTIVE: AtomicBool = AtomicBool::new(false);
static OVERLAY: RwLock<Vec<HashMap<String, Entry>>> = RwLock::new(Vec::new());

/// Replaces the overlay. `tags` holds `(registry index (`RegistryKey as usize`), tag id like "parity:pb", names, ids)`.
pub fn install(tags: Vec<(usize, String, Vec<String>, Vec<u16>)>) {
    let mut table: Vec<HashMap<String, Entry>> = Vec::new();
    for (registry, id, names, ids) in tags {
        if table.len() <= registry {
            table.resize_with(registry + 1, HashMap::new);
        }
        let names: Vec<&'static str> = names
            .into_iter()
            .map(|n| &*Box::leak(n.into_boxed_str()))
            .collect();
        let entry: Entry = (
            &*Box::leak(names.into_boxed_slice()),
            &*Box::leak(ids.into_boxed_slice()),
        );
        table[registry].insert(id, entry);
    }
    let active = table.iter().any(|m| !m.is_empty());
    *OVERLAY
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = table;
    ACTIVE.store(active, Ordering::Release);
}

/// The overlay entry of `tag` (full id, `#` already stripped) in registry `registry`, when one exists.
#[must_use]
pub fn lookup(registry: usize, tag: &str) -> Option<Entry> {
    if !ACTIVE.load(Ordering::Acquire) {
        return None;
    }
    let guard = OVERLAY
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    guard.get(registry)?.get(tag).copied()
}

/// Whether any data pack tag is installed.
#[must_use]
pub fn is_active() -> bool {
    ACTIVE.load(Ordering::Acquire)
}

/// All overlay tags of a registry as `(tag id, registry ids)`, for the `update_tags` packet.
#[must_use]
pub fn entries(registry: usize) -> Vec<(&'static str, &'static [u16])> {
    if !ACTIVE.load(Ordering::Acquire) {
        return Vec::new();
    }
    let guard = OVERLAY
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    guard.get(registry).map_or_else(Vec::new, |m| {
        m.iter()
            .map(|(k, v)| (&*Box::leak(k.clone().into_boxed_str()), v.1))
            .collect()
    })
}
