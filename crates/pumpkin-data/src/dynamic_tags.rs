//! Runtime tag overlay: tags defined or changed by data packs (vanilla's `tags/<registry>/*.json`).
//!
//! The generated tables stay the fast path. While no data pack touched a tag, [`is_active`] is false (one
//! relaxed atomic load) and every lookup reads the compiled-in table. Once a data pack added a tag or extended /
//! replaced a built-in one (`minecraft:` or any other namespace), the overlay is consulted first: string lookups
//! go through [`lookup`], compiled-in `Tag` constants through [`override_of`] (by the tag's slot).
//!
//! Each [`install`] leaks one small table plus the entries of the tags it contains; `/reload` replaces the table,
//! so the leak is bounded by the size of the pack tags per reload.
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

use crate::tag::RegistryKey;

/// Resolved tag: member names (bare for `minecraft:`, full otherwise) and registry ids (empty for registries without ids).
pub type Entry = (&'static [&'static str], &'static [u16]);

struct Table {
    /// Overrides of compiled-in tags, sorted by slot.
    by_slot: Vec<(u16, Entry)>,
    /// Every installed tag by registry then full id.
    by_name: Vec<HashMap<String, Entry>>,
    /// Installed tags the compiled-in tables do not have, per registry (for the `update_tags` packet).
    extras: Vec<Vec<(&'static str, &'static [u16])>>,
}

static ACTIVE: AtomicBool = AtomicBool::new(false);
static TABLE: AtomicPtr<Table> = AtomicPtr::new(std::ptr::null_mut());

/// Replaces the overlay. `tags` holds `(registry, tag id like "parity:pb" or "minecraft:logs", names, ids)`.
pub fn install(tags: Vec<(RegistryKey, String, Vec<String>, Vec<u16>)>) {
    let mut by_slot: Vec<(u16, Entry)> = Vec::new();
    let mut by_name: Vec<HashMap<String, Entry>> = Vec::new();
    let mut extras: Vec<Vec<(&'static str, &'static [u16])>> = Vec::new();
    for (key, id, names, ids) in tags {
        let registry = key as usize;
        if by_name.len() <= registry {
            by_name.resize_with(registry + 1, HashMap::new);
            extras.resize_with(registry + 1, Vec::new);
        }
        let names: Vec<&'static str> = names
            .into_iter()
            .map(|n| &*Box::leak(n.into_boxed_str()))
            .collect();
        let entry: Entry = (
            &*Box::leak(names.into_boxed_slice()),
            &*Box::leak(ids.into_boxed_slice()),
        );
        let compiled_in = crate::tag::get_latest_map(key).get(id.as_str());
        if let Some(tag) = compiled_in {
            by_slot.push((tag.slot, entry));
        }
        // The packet writer sends the compiled-in `minecraft:` tags itself (through `Tag::ids`); every other overlay tag,
        // including a data pack's change of a compiled-in `c:` tag, is an extra.
        if compiled_in.is_none() || !id.starts_with("minecraft:") {
            let leaked_id: &'static str = Box::leak(id.clone().into_boxed_str());
            extras[registry].push((leaked_id, entry.1));
        }
        by_name[registry].insert(id, entry);
    }
    by_slot.sort_unstable_by_key(|(slot, _)| *slot);
    let active = by_name.iter().any(|m| !m.is_empty());
    let table: *mut Table = if active {
        Box::into_raw(Box::new(Table {
            by_slot,
            by_name,
            extras,
        }))
    } else {
        std::ptr::null_mut()
    };
    // The previous table stays allocated: `Entry` references into it were handed out as `'static`.
    TABLE.store(table, Ordering::Release);
    ACTIVE.store(active, Ordering::Release);
}

fn table() -> Option<&'static Table> {
    let ptr = TABLE.load(Ordering::Acquire);
    // SAFETY: tables are leaked, never freed or mutated after publication.
    unsafe { ptr.as_ref() }
}

/// The overlay entry of `tag` (full id, `#` already stripped) in registry `registry`, when one exists.
#[must_use]
pub fn lookup(registry: usize, tag: &str) -> Option<Entry> {
    if !ACTIVE.load(Ordering::Acquire) {
        return None;
    }
    table()?.by_name.get(registry)?.get(tag).copied()
}

/// The data pack's replacement of the compiled-in tag with this slot, when one exists.
#[inline]
#[must_use]
pub fn override_of(slot: u16) -> Option<Entry> {
    let table = table()?;
    table
        .by_slot
        .binary_search_by_key(&slot, |(s, _)| *s)
        .ok()
        .map(|i| table.by_slot[i].1)
}

/// Whether any data pack tag is installed.
#[inline]
#[must_use]
pub fn is_active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

/// The overlay tags of a registry that the compiled-in tables do not have, as `(tag id, registry ids)`, for the
/// `update_tags` packet (changed compiled-in tags are written from the `Tag` itself, which sees its override).
#[must_use]
pub fn entries(registry: usize) -> Vec<(&'static str, &'static [u16])> {
    if !ACTIVE.load(Ordering::Acquire) {
        return Vec::new();
    }
    table()
        .and_then(|t| t.extras.get(registry))
        .cloned()
        .unwrap_or_default()
}
