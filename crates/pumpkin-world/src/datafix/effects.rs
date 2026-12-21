//! `MobEffectIdFix` (3568): numeric effect ids and the field renames that came with them.

use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};

use super::nbt::{for_each_compound, list_mut, number, rename, take, take_compound, take_list};
use super::tables::effect_name;

pub(super) fn effect(mut old: NbtCompound) -> Option<NbtCompound> {
    let id = match take(&mut old, "Id").or_else(|| take(&mut old, "id"))? {
        NbtTag::String(name) => name.to_string(),
        tag => effect_name(tag.as_numeric_double()? as i32)?,
    };
    for (from, to) in [
        ("Amplifier", "amplifier"),
        ("Duration", "duration"),
        ("ShowParticles", "show_particles"),
        ("ShowIcon", "show_icon"),
        ("Ambient", "ambient"),
    ] {
        rename(&mut old, from, to);
    }
    if let Some(hidden) = take_compound(&mut old, "HiddenEffect")
        && let Some(hidden) = effect(hidden)
    {
        old.put_compound("hidden_effect", hidden);
    }
    old.put_string("id", id);
    Some(old)
}

/// Rewrites a list of effects under `from` to `to`.
pub(super) fn fix_list(c: &mut NbtCompound, from: &str, to: &str) {
    let Some(old) = take_list(c, from) else {
        return;
    };
    let mut list = list_mut(c, to).map(std::mem::take).unwrap_or_default();
    list.extend(old.into_iter().filter_map(|t| match t {
        NbtTag::Compound(c) => effect(c).map(NbtTag::Compound),
        _ => None,
    }));
    if !list.is_empty() {
        c.put_list(to, list);
    }
}

/// A suspicious stew entry `{EffectId, EffectDuration}` -> `{id, duration}`.
fn stew_entry(c: &mut NbtCompound) {
    if let Some(id) = number(c, "EffectId")
        && let Some(name) = effect_name(id as i32)
    {
        take(c, "EffectId");
        c.put_string("id", name);
    }
    rename(c, "EffectDuration", "duration");
}

pub(super) fn fix_item_tag(tag: &mut NbtCompound, item: &str) {
    fix_list(tag, "CustomPotionEffects", "custom_potion_effects");
    if item == "minecraft:suspicious_stew" {
        rename(tag, "Effects", "effects");
        for_each_compound(tag, "effects", stew_entry);
    }
}

/// A mooshroom's single stew effect -> `stew_effects`.
pub(super) fn fix_mooshroom(entity: &mut NbtCompound) {
    if number(entity, "EffectId").is_none() {
        return;
    }
    let mut entry = NbtCompound::new();
    for key in ["EffectId", "EffectDuration"] {
        if let Some(tag) = take(entity, key) {
            entry.put(key, tag);
        }
    }
    stew_entry(&mut entry);
    entity.put_list("stew_effects", vec![NbtTag::Compound(entry)]);
}
