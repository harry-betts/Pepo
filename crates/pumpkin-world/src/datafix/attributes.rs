//! Attributes: `AttributeModifierIdFix` (3945), `AttributeIdPrefixFix` (4055), the legacy `Attributes` list.

use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};

use super::nbt::{list_mut, namespaced, number, rename, take, take_list, take_number, take_string};
use super::tables::{MODIFIER_NAMES, MODIFIER_UUIDS};

pub(super) const fn operation_name(operation: i32) -> &'static str {
    match operation {
        1 => "add_multiplied_base",
        2 => "add_multiplied_total",
        _ => "add_value",
    }
}

/// Drops the `generic.` / `player.` / `horse.` / `zombie.` prefixes of an attribute id.
pub(super) fn strip_prefix(id: &str) -> String {
    let id = namespaced(id);
    let Some(name) = id.strip_prefix("minecraft:") else {
        return id;
    };
    let name = ["generic.", "player.", "horse.", "zombie."]
        .iter()
        .find_map(|prefix| name.strip_prefix(prefix))
        .unwrap_or(name);
    format!("minecraft:{name}")
}

fn uuid_string(tag: &NbtTag) -> Option<String> {
    let NbtTag::IntArray(a) = tag else {
        return None;
    };
    let [a, b, c, d] = *a.first_chunk::<4>()?;
    let (a, b, c, d) = (a as u32, b as u32, c as u32, d as u32);
    Some(format!(
        "{a:08x}-{:04x}-{:04x}-{:04x}-{:04x}{d:08x}",
        b >> 16,
        b & 0xffff,
        c >> 16,
        c & 0xffff
    ))
}

/// `{uuid, name, amount, operation}` -> `{id, amount, operation}`; modifiers that map to one id are summed.
pub(super) fn fix_modifier_ids(list: &mut Vec<NbtTag>) {
    let mut out: Vec<NbtTag> = Vec::with_capacity(list.len());
    for tag in std::mem::take(list) {
        let NbtTag::Compound(mut m) = tag else {
            out.push(tag);
            continue;
        };
        if m.has("id") {
            out.push(NbtTag::Compound(m));
            continue;
        }
        let uuid = take(&mut m, "uuid").as_ref().and_then(uuid_string);
        let name = take_string(&mut m, "name").unwrap_or_default();
        let known = MODIFIER_NAMES
            .iter()
            .find(|(n, _)| *n == name)
            .or_else(|| {
                MODIFIER_UUIDS
                    .iter()
                    .find(|(u, _)| uuid.as_deref() == Some(*u))
            })
            .map(|(_, id)| format!("minecraft:{id}"));
        let id = known.or_else(|| uuid.map(|u| format!("minecraft:{u}")));
        let id = id.unwrap_or_else(|| "minecraft:unknown".to_string());
        let amount = number(&m, "amount").unwrap_or(0.0);
        let existing = out.iter_mut().find_map(|t| match t {
            NbtTag::Compound(o)
                if o.get_string("id") == Some(id.as_str())
                    && o.get_string("type") == m.get_string("type") =>
            {
                Some(o)
            }
            _ => None,
        });
        if let Some(existing) = existing {
            let sum = number(existing, "amount").unwrap_or(0.0) + amount;
            existing.put_double("amount", sum);
        } else {
            m.put_double("amount", amount);
            m.put_string("id", id);
            out.push(NbtTag::Compound(m));
        }
    }
    *list = out;
}

/// The attribute fixes of an entity or player saved with version `v`.
pub(super) fn fix_entity(entity: &mut NbtCompound, v: i32) {
    if let Some(old) = take_list(entity, "Attributes") {
        let mut list = take_list(entity, "attributes").unwrap_or_default();
        for tag in old {
            let NbtTag::Compound(mut a) = tag else {
                continue;
            };
            // snapshots between the two forms already use `id` / `base`
            let Some(name) = take_string(&mut a, "Name").or_else(|| take_string(&mut a, "id"))
            else {
                continue;
            };
            let mut new = NbtCompound::new();
            // `AttributesRenameLegacy` (3814)
            let name = match name.as_str() {
                "minecraft:horse.jump_strength" => "minecraft:generic.jump_strength",
                other => other,
            };
            new.put_string("id", namespaced(name));
            let base = take_number(&mut a, "Base").or_else(|| take_number(&mut a, "base"));
            new.put_double("base", base.unwrap_or(0.0));
            let modifiers =
                take_list(&mut a, "Modifiers").or_else(|| take_list(&mut a, "modifiers"));
            if let Some(modifiers) = modifiers {
                let modifiers = modifiers
                    .into_iter()
                    .filter_map(|t| {
                        let NbtTag::Compound(mut m) = t else {
                            return None;
                        };
                        for (from, to) in [("UUID", "uuid"), ("Name", "name"), ("Amount", "amount")]
                        {
                            rename(&mut m, from, to);
                        }
                        if let Some(op) = take_number(&mut m, "Operation") {
                            m.put_string("operation", operation_name(op as i32).to_string());
                        }
                        Some(NbtTag::Compound(m))
                    })
                    .collect();
                new.put_list("modifiers", modifiers);
            }
            list.push(NbtTag::Compound(new));
        }
        entity.put_list("attributes", list);
    }
    let kind = entity.get_string("id").map(namespaced).unwrap_or_default();
    let Some(list) = list_mut(entity, "attributes") else {
        return;
    };
    for tag in list {
        let NbtTag::Compound(a) = tag else {
            continue;
        };
        if v < 3945
            && let Some(modifiers) = list_mut(a, "modifiers")
        {
            fix_modifier_ids(modifiers);
        }
        let Some(mut id) = a.get_string("id").map(namespaced) else {
            continue;
        };
        if v < 4055 {
            id = strip_prefix(&id);
        }
        if v < 4888 && id == "minecraft:nameplate_distance" {
            id = "minecraft:name_tag_distance".to_string();
        }
        // `EntityAttributeBaseValueFix` (4187): follow ranges that were written with the wrong default
        if v < 4187
            && id == "minecraft:follow_range"
            && let Some(base) = number(a, "base")
        {
            let (from, to) = match kind.as_str() {
                "minecraft:villager" | "minecraft:bee" | "minecraft:allay" => (48.0, 16.0),
                "minecraft:llama" => (40.0, 16.0),
                "minecraft:piglin_brute" => (16.0, 12.0),
                "minecraft:warden" => (16.0, 24.0),
                _ => (f64::NAN, 0.0),
            };
            if base == from {
                a.put_double("base", to);
            }
        }
        a.put_string("id", id);
    }
}
