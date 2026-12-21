//! Small helpers for rewriting NBT in place.

use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};

pub(super) fn take(c: &mut NbtCompound, key: &str) -> Option<NbtTag> {
    c.child_tags.remove(key)
}

pub(super) fn take_compound(c: &mut NbtCompound, key: &str) -> Option<NbtCompound> {
    match take(c, key)? {
        NbtTag::Compound(inner) => Some(inner),
        _ => None,
    }
}

pub(super) fn take_list(c: &mut NbtCompound, key: &str) -> Option<Vec<NbtTag>> {
    match take(c, key)? {
        NbtTag::List(inner) => Some(inner),
        _ => None,
    }
}

pub(super) fn take_string(c: &mut NbtCompound, key: &str) -> Option<String> {
    match take(c, key)? {
        NbtTag::String(s) => Some(s.to_string()),
        _ => None,
    }
}

pub(super) fn take_number(c: &mut NbtCompound, key: &str) -> Option<f64> {
    take(c, key).and_then(|t| t.as_numeric_double())
}

pub(super) fn number(c: &NbtCompound, key: &str) -> Option<f64> {
    c.get(key).and_then(NbtTag::as_numeric_double)
}

pub(super) fn truthy(c: &NbtCompound, key: &str) -> bool {
    number(c, key).is_some_and(|v| v != 0.0)
}

pub(super) fn compound_mut<'a>(c: &'a mut NbtCompound, key: &str) -> Option<&'a mut NbtCompound> {
    match c.child_tags.get_mut(key) {
        Some(NbtTag::Compound(inner)) => Some(inner),
        _ => None,
    }
}

pub(super) fn list_mut<'a>(c: &'a mut NbtCompound, key: &str) -> Option<&'a mut Vec<NbtTag>> {
    match c.child_tags.get_mut(key) {
        Some(NbtTag::List(inner)) => Some(inner),
        _ => None,
    }
}

/// Calls `f` for every compound of the list `key`.
pub(super) fn for_each_compound(
    c: &mut NbtCompound,
    key: &str,
    mut f: impl FnMut(&mut NbtCompound),
) {
    if let Some(list) = list_mut(c, key) {
        for tag in list {
            if let NbtTag::Compound(inner) = tag {
                f(inner);
            }
        }
    }
}

/// Moves `from` to `to` (only when `from` is there).
pub(super) fn rename(c: &mut NbtCompound, from: &str, to: &str) {
    if let Some(tag) = take(c, from) {
        c.put(to, tag);
    }
}

pub(super) fn namespaced(id: &str) -> String {
    if id.contains(':') {
        id.to_string()
    } else {
        format!("minecraft:{id}")
    }
}

pub(super) fn compound(entries: impl IntoIterator<Item = (&'static str, NbtTag)>) -> NbtCompound {
    let mut out = NbtCompound::new();
    for (key, tag) in entries {
        out.put(key, tag);
    }
    out
}

pub(super) fn string(s: impl Into<String>) -> NbtTag {
    let s: String = s.into();
    NbtTag::String(s.into())
}

/// `{x, y, z}` compound (or three separate keys) -> int array.
pub(super) fn xyz(c: &NbtCompound, x: &str, y: &str, z: &str) -> Option<NbtTag> {
    let get = |k: &str| number(c, k).map(|v| v as i32);
    Some(NbtTag::IntArray(vec![get(x)?, get(y)?, get(z)?]))
}

/// Replaces a `{X,Y,Z}` compound under `from` with an int array under `to`.
pub(super) fn block_pos(c: &mut NbtCompound, from: &str, to: &str) {
    let Some(NbtTag::Compound(pos)) = c.get(from) else {
        return;
    };
    if let Some(array) = xyz(pos, "X", "Y", "Z").or_else(|| xyz(pos, "x", "y", "z")) {
        take(c, from);
        c.put(to, array);
    }
}
