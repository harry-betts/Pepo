//! Load-time upgrade of NBT written by older versions (a small subset of vanilla's DataFixer chain).
//!
//! Vanilla runs about one hundred fixers between 1.20 and the current version. Porting all of them is out of scope;
//! this module handles what can be done cheaply and exactly:
//!
//! * `DataVersion` guard: data written by a NEWER version is refused (the process stops with a clear error before
//!   anything is written), data of an OLDER version is upgraded and a single warning is logged per run.
//! * entity NBT: `HandItems` / `ArmorItems` / `HandDropChances` / `ArmorDropChances` / `ArmorItem` / `SaddleItem` /
//!   `Saddle` -> `equipment` + `drop_chances`, `CustomName` JSON string -> text component, `Attributes` ->
//!   `attributes` (without the `generic.` style prefixes), `ActiveEffects` with numeric ids -> `active_effects`.
//! * item stacks anywhere in the tree: `Count` + `tag` -> `count` + `components`.
//! * player NBT: armor and offhand slots of `Inventory` (100..103, -106) -> `equipment`.
//!
//! Not ported (see `docs/parity/DEVIATIONS.md` D171): item id renames, attribute modifiers of the old UUID form,
//! the item tags that become components other than the ones listed in [`upgrade_item`], block state renames,
//! structure and POI data, and everything else the other fixers do.

use std::sync::atomic::{AtomicBool, Ordering};

use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};
use pumpkin_util::text::TextComponent;
use pumpkin_util::version::JavaMinecraftVersion;
use tracing::{error, warn};

/// The `DataVersion` this build writes.
pub const CURRENT_DATA_VERSION: i32 = pumpkin_data::game_version::WORLD_VERSION;

/// `UnflattenTextComponentFix`: before this version a custom name is a JSON string.
const TEXT_COMPONENT_NBT_VERSION: i32 = 4290;

static OLD_DATA_WARNED: AtomicBool = AtomicBool::new(false);

/// Logs the one prominent warning about old data (once per run).
pub fn warn_old_data(version: i32, what: &str) {
    if !OLD_DATA_WARNED.swap(true, Ordering::Relaxed) {
        warn!(
            "================================================================================"
        );
        warn!(
            "This world contains {what} saved by an older version (DataVersion {version}, this server is {CURRENT_DATA_VERSION})."
        );
        warn!(
            "Only a small part of the vanilla DataFixer chain is ported: equipment, item counts/components, custom names, attributes and effects are upgraded while loading; everything else is read as it is. Back up the world and open it once with the vanilla version it was made for if it matters."
        );
        warn!(
            "================================================================================"
        );
    }
}

/// What to do with data of a given `DataVersion`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VersionCheck {
    /// Same version: nothing to do.
    Current,
    /// Older (or without a version): upgrade while loading.
    Older(i32),
}

/// Checks the `DataVersion` of a loaded root compound. A newer version stops the server: reading it as a default
/// would regenerate or overwrite data that this version cannot interpret.
#[must_use]
pub fn check_version(root: &NbtCompound, what: &str) -> VersionCheck {
    let Some(version) = root.get_int("DataVersion") else {
        // no version at all: the oldest form, upgrade everything
        return VersionCheck::Older(0);
    };
    if version > CURRENT_DATA_VERSION {
        refuse_newer(version, what);
    }
    if version < CURRENT_DATA_VERSION {
        VersionCheck::Older(version)
    } else {
        VersionCheck::Current
    }
}

/// Logs the error and exits without touching any file.
pub fn refuse_newer(version: i32, what: &str) -> ! {
    error!(
        "Refusing to load {what}: it was saved by a NEWER version of the game (DataVersion {version}, this server supports up to {CURRENT_DATA_VERSION}). Nothing was written. Use the newer server, or restore a backup made by this version."
    );
    // flush the log lines of the worker threads before the process goes away
    std::thread::sleep(std::time::Duration::from_millis(200));
    std::process::exit(1);
}

/// Upgrades one entity compound (and its passengers) saved with `version`.
pub fn upgrade_entity(entity: &mut NbtCompound, version: i32) {
    upgrade_entity_fields(entity, version);
    if let Some(NbtTag::List(passengers)) = entity.child_tags.get_mut("Passengers") {
        for passenger in passengers {
            if let NbtTag::Compound(passenger) = passenger {
                upgrade_entity(passenger, version);
            }
        }
    }
    upgrade_items_in(entity, version);
}

fn upgrade_entity_fields(entity: &mut NbtCompound, version: i32) {
    upgrade_equipment(entity);
    if version < TEXT_COMPONENT_NBT_VERSION {
        upgrade_custom_name(entity);
    }
    upgrade_attributes(entity);
    upgrade_effects(entity);
}

fn empty_item(tag: &NbtTag) -> bool {
    match tag {
        NbtTag::Compound(c) => c.is_empty() || c.get_string("id").is_none(),
        _ => true,
    }
}

/// `EntityEquipmentToArmorAndHandFix` + `DropChancesFormatFix` + `SaddleEquipmentSlotFix` + `EquipmentFormatFix`.
fn upgrade_equipment(entity: &mut NbtCompound) {
    const HAND: [&str; 2] = ["mainhand", "offhand"];
    const ARMOR: [&str; 4] = ["feet", "legs", "chest", "head"];
    let mut equipment = entity
        .child_tags
        .remove("equipment")
        .and_then(|tag| match tag {
            NbtTag::Compound(c) => Some(c),
            _ => None,
        })
        .unwrap_or_default();
    for (key, names) in [("HandItems", &HAND[..]), ("ArmorItems", &ARMOR[..])] {
        if let Some(tag) = entity.child_tags.remove(key) {
            if let NbtTag::List(items) = tag {
                for (item, name) in items.into_iter().zip(names) {
                    if !empty_item(&item) && !equipment.has(name) {
                        equipment.put(name, item);
                    }
                }
            }
        }
    }
    if let Some(item) = entity.child_tags.remove("ArmorItem") {
        if !empty_item(&item) {
            equipment.put("body", item);
        }
    }
    if let Some(item) = entity.child_tags.remove("SaddleItem") {
        if !empty_item(&item) {
            equipment.put("saddle", item);
        }
    }
    if let Some(saddle) = entity.child_tags.remove("Saddle") {
        let saddled = match saddle {
            NbtTag::Byte(b) => b != 0,
            NbtTag::Int(i) => i != 0,
            _ => false,
        };
        if saddled && !equipment.has("saddle") {
            let mut item = NbtCompound::new();
            item.put_string("id", "minecraft:saddle".to_string());
            item.put_byte("Count", 1);
            equipment.put("saddle", NbtTag::Compound(item));
        }
    }
    if !equipment.is_empty() {
        entity.put("equipment", NbtTag::Compound(equipment));
    }

    // drop chances: only values that differ from the default are written
    let hand = entity.child_tags.remove("HandDropChances");
    let armor = entity.child_tags.remove("ArmorDropChances");
    let body = entity.child_tags.remove("body_armor_drop_chance");
    if hand.is_some() || armor.is_some() || body.is_some() {
        let mut chances = entity
            .child_tags
            .remove("drop_chances")
            .and_then(|tag| match tag {
                NbtTag::Compound(c) => Some(c),
                _ => None,
            })
            .unwrap_or_default();
        for (tag, names) in [(hand, &HAND[..]), (armor, &ARMOR[..])] {
            if let Some(NbtTag::List(values)) = tag {
                for (value, name) in values.iter().zip(names) {
                    let chance = value.as_numeric_double().map_or(0.085_f32, |v| v as f32);
                    if (chance - 0.085_f32).abs() > f32::EPSILON {
                        chances.put_float(name, chance);
                    }
                }
            }
        }
        if let Some(chance) = body.as_ref().and_then(NbtTag::as_numeric_double) {
            let chance = chance as f32;
            if (chance - 0.085_f32).abs() > f32::EPSILON {
                chances.put_float("body", chance);
            }
        }
        if !chances.is_empty() {
            entity.put("drop_chances", NbtTag::Compound(chances));
        }
    }
}

/// `EntityCustomNameToComponentFix` + `UnflattenTextComponentFix`: a JSON string name becomes a text component.
fn upgrade_custom_name(entity: &mut NbtCompound) {
    if let Some(NbtTag::String(name)) = entity.child_tags.get("CustomName") {
        let converted = json_to_component_tag(name);
        entity.put("CustomName", converted);
    }
}

/// Converts a legacy JSON text (or a plain string) to the component tag of the current format.
#[must_use]
pub fn json_to_component_tag(json: &str) -> NbtTag {
    let component = serde_json::from_str::<TextComponent>(json)
        .unwrap_or_else(|_| TextComponent::text(json.to_string()));
    component.to_nbt_tag_for_version(&JavaMinecraftVersion::V_26_4)
}

/// `AttributeIdPrefixFix` (+ the key renames of `AttributesRenameLegacy`): `Attributes` `[{Name, Base}]` becomes
/// `attributes` `[{id, base}]` and the `generic.`, `player.`, `horse.` and `zombie.` prefixes of the ids are dropped.
/// Modifiers of the old UUID form are not converted.
fn upgrade_attributes(entity: &mut NbtCompound) {
    let Some(NbtTag::List(old)) = entity.child_tags.remove("Attributes") else {
        return;
    };
    let mut list = match entity.child_tags.remove("attributes") {
        Some(NbtTag::List(l)) => l,
        _ => Vec::new(),
    };
    for tag in old {
        let NbtTag::Compound(old) = tag else {
            continue;
        };
        let Some(name) = old.get_string("Name") else {
            continue;
        };
        let name = name.strip_prefix("minecraft:").unwrap_or(name);
        let name = ["generic.", "player.", "horse.", "zombie."]
            .iter()
            .find_map(|prefix| name.strip_prefix(prefix))
            .unwrap_or(name);
        let mut new = NbtCompound::new();
        new.put_string("id", format!("minecraft:{name}"));
        new.put_double("base", old.get("Base").and_then(NbtTag::as_numeric_double).unwrap_or(0.0));
        list.push(NbtTag::Compound(new));
    }
    entity.put_list("attributes", list);
}

/// `MobEffectIdFix` + the field renames of 1.20.5: `ActiveEffects` `[{Id: 1b, ...}]` -> `active_effects`.
fn upgrade_effects(entity: &mut NbtCompound) {
    let Some(NbtTag::List(old)) = entity.child_tags.remove("ActiveEffects") else {
        return;
    };
    let mut list = Vec::new();
    for tag in old {
        if let NbtTag::Compound(effect) = tag {
            if let Some(new) = upgrade_effect(effect) {
                list.push(NbtTag::Compound(new));
            }
        }
    }
    if !list.is_empty() {
        entity.put_list("active_effects", list);
    }
}

fn upgrade_effect(mut old: NbtCompound) -> Option<NbtCompound> {
    let id = match old.child_tags.remove("Id") {
        Some(NbtTag::String(name)) => name.to_string(),
        Some(tag) => legacy_effect_name(tag.as_numeric_double()? as i32)?.to_string(),
        None => return None,
    };
    let mut new = NbtCompound::new();
    new.put_string("id", id);
    let renames = [
        ("Amplifier", "amplifier"),
        ("Duration", "duration"),
        ("ShowParticles", "show_particles"),
        ("ShowIcon", "show_icon"),
        ("Ambient", "ambient"),
    ];
    for (from, to) in renames {
        if let Some(tag) = old.child_tags.remove(from) {
            new.put(to, tag);
        }
    }
    if let Some(NbtTag::Compound(hidden)) = old.child_tags.remove("HiddenEffect")
        && let Some(hidden) = upgrade_effect(hidden)
    {
        new.put("hidden_effect", NbtTag::Compound(hidden));
    }
    Some(new)
}

fn legacy_effect_name(id: i32) -> Option<&'static str> {
    Some(match id {
        1 => "minecraft:speed",
        2 => "minecraft:slowness",
        3 => "minecraft:haste",
        4 => "minecraft:mining_fatigue",
        5 => "minecraft:strength",
        6 => "minecraft:instant_health",
        7 => "minecraft:instant_damage",
        8 => "minecraft:jump_boost",
        9 => "minecraft:nausea",
        10 => "minecraft:regeneration",
        11 => "minecraft:resistance",
        12 => "minecraft:fire_resistance",
        13 => "minecraft:water_breathing",
        14 => "minecraft:invisibility",
        15 => "minecraft:blindness",
        16 => "minecraft:night_vision",
        17 => "minecraft:hunger",
        18 => "minecraft:weakness",
        19 => "minecraft:poison",
        20 => "minecraft:wither",
        21 => "minecraft:health_boost",
        22 => "minecraft:absorption",
        23 => "minecraft:saturation",
        24 => "minecraft:glowing",
        25 => "minecraft:levitation",
        26 => "minecraft:luck",
        27 => "minecraft:unluck",
        28 => "minecraft:slow_falling",
        29 => "minecraft:conduit_power",
        30 => "minecraft:dolphins_grace",
        31 => "minecraft:bad_omen",
        32 => "minecraft:hero_of_the_village",
        33 => "minecraft:darkness",
        _ => return None,
    })
}

/// Upgrades every item stack found anywhere below `root` (`Items`, `Inventory`, `Offers`, `Item`, block entity
/// contents, ...): a compound with an `id` string and a `Count` is an old stack.
pub fn upgrade_items_in(root: &mut NbtCompound, version: i32) {
    for tag in root.child_tags.values_mut() {
        upgrade_items_tag(tag, version);
    }
    if is_old_item(root) {
        upgrade_item(root, version);
    }
}

fn upgrade_items_tag(tag: &mut NbtTag, version: i32) {
    match tag {
        NbtTag::Compound(compound) => upgrade_items_in(compound, version),
        NbtTag::List(list) => {
            for tag in list {
                upgrade_items_tag(tag, version);
            }
        }
        _ => {}
    }
}

fn is_old_item(compound: &NbtCompound) -> bool {
    compound.get_string("id").is_some()
        && matches!(
            compound.get("Count"),
            Some(NbtTag::Byte(_) | NbtTag::Short(_) | NbtTag::Int(_))
        )
        && !compound.has("count")
}

/// `ItemStackComponentizationFix` for the tags that map one to one: `Count` -> `count`, `tag.Damage`, `RepairCost`,
/// `Unbreakable`, `Enchantments` / `StoredEnchantments`, `display.Name` / `Lore` / `color`. Every other tag moves to
/// `minecraft:custom_data` unchanged so that nothing is lost (vanilla converts many of them to components).
pub fn upgrade_item(item: &mut NbtCompound, version: i32) {
    let count = item
        .child_tags
        .remove("Count")
        .and_then(|tag| tag.as_numeric_double())
        .map_or(1, |c| c as i32);
    item.put_int("count", count);
    let Some(NbtTag::Compound(mut tag)) = item.child_tags.remove("tag") else {
        return;
    };
    let mut components = match item.child_tags.remove("components") {
        Some(NbtTag::Compound(c)) => c,
        _ => NbtCompound::new(),
    };
    if let Some(damage) = tag.child_tags.remove("Damage").and_then(|t| t.as_numeric_double())
        && damage as i32 > 0
    {
        components.put_int("minecraft:damage", damage as i32);
    }
    if let Some(cost) = tag.child_tags.remove("RepairCost").and_then(|t| t.as_numeric_double()) {
        components.put_int("minecraft:repair_cost", cost as i32);
    }
    if tag
        .child_tags
        .remove("Unbreakable")
        .and_then(|t| t.as_numeric_double())
        .is_some_and(|v| v != 0.0)
    {
        components.put_compound("minecraft:unbreakable", NbtCompound::new());
    }
    for (old, new) in [
        ("Enchantments", "minecraft:enchantments"),
        ("StoredEnchantments", "minecraft:stored_enchantments"),
    ] {
        if let Some(NbtTag::List(list)) = tag.child_tags.remove(old) {
            let mut levels = NbtCompound::new();
            for entry in list {
                if let NbtTag::Compound(entry) = entry
                    && let Some(id) = entry.get_string("id")
                {
                    let level = entry
                        .get("lvl")
                        .and_then(NbtTag::as_numeric_double)
                        .map_or(1, |l| l as i32)
                        .clamp(1, 255);
                    let id = if id.contains(':') {
                        id.to_string()
                    } else {
                        format!("minecraft:{id}")
                    };
                    levels.put_int(&id, level);
                }
            }
            if !levels.is_empty() {
                components.put_compound(new, levels);
            }
        }
    }
    if let Some(NbtTag::Compound(mut display)) = tag.child_tags.remove("display") {
        if let Some(NbtTag::String(name)) = display.child_tags.remove("Name") {
            let name = if version < TEXT_COMPONENT_NBT_VERSION {
                json_to_component_tag(&name)
            } else {
                NbtTag::String(name)
            };
            components.put("minecraft:custom_name", name);
        }
        if let Some(NbtTag::List(lore)) = display.child_tags.remove("Lore") {
            let lines = lore
                .into_iter()
                .map(|line| match line {
                    NbtTag::String(s) if version < TEXT_COMPONENT_NBT_VERSION => {
                        json_to_component_tag(&s)
                    }
                    other => other,
                })
                .collect();
            components.put_list("minecraft:lore", lines);
        }
        if let Some(color) = display.child_tags.remove("color").and_then(|t| t.as_numeric_double()) {
            components.put_int("minecraft:dyed_color", color as i32);
        }
        if !display.is_empty() {
            tag.put_compound("display", display);
        }
    }
    if !tag.is_empty() {
        components.put_compound("minecraft:custom_data", tag);
    }
    if !components.is_empty() {
        item.put_compound("components", components);
    }
}

/// Upgrades a player file: the equipment slots of the old `Inventory`, then the entity fields and the items.
pub fn upgrade_player(player: &mut NbtCompound, version: i32) {
    if let Some(NbtTag::List(inventory)) = player.child_tags.get_mut("Inventory") {
        let mut equipment = NbtCompound::new();
        inventory.retain_mut(|slot| {
            let NbtTag::Compound(stack) = slot else {
                return true;
            };
            let name = match stack.get_byte("Slot") {
                Some(100) => "feet",
                Some(101) => "legs",
                Some(102) => "chest",
                Some(103) => "head",
                Some(-106) => "offhand",
                _ => return true,
            };
            let mut stack = std::mem::take(stack);
            stack.child_tags.remove("Slot");
            equipment.put(name, NbtTag::Compound(stack));
            false
        });
        if !equipment.is_empty() && !player.has("equipment") {
            player.put("equipment", NbtTag::Compound(equipment));
        }
    }
    upgrade_entity(player, version);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, count: i8) -> NbtCompound {
        let mut c = NbtCompound::new();
        c.put_string("id", id.to_string());
        c.put_byte("Count", count);
        c
    }

    #[test]
    fn equipment_and_drop_chances_move() {
        let mut e = NbtCompound::new();
        e.put_list(
            "HandItems",
            vec![
                NbtTag::Compound(item("minecraft:iron_sword", 1)),
                NbtTag::Compound(NbtCompound::new()),
            ],
        );
        e.put_list(
            "ArmorItems",
            vec![
                NbtTag::Compound(NbtCompound::new()),
                NbtTag::Compound(NbtCompound::new()),
                NbtTag::Compound(NbtCompound::new()),
                NbtTag::Compound(item("minecraft:iron_helmet", 1)),
            ],
        );
        e.put_list("HandDropChances", vec![NbtTag::Float(0.5), NbtTag::Float(0.085)]);
        e.put_list("ArmorDropChances", vec![NbtTag::Float(0.085); 4]);
        upgrade_entity(&mut e, 3465);
        let eq = e.get_compound("equipment").unwrap();
        assert_eq!(
            eq.get_compound("mainhand").unwrap().get_int("count"),
            Some(1)
        );
        assert!(eq.get_compound("head").is_some());
        assert!(!eq.has("offhand"));
        assert!(!e.has("HandItems"));
        let drops = e.get_compound("drop_chances").unwrap();
        assert_eq!(drops.get_float("mainhand"), Some(0.5));
        assert_eq!(drops.child_tags.len(), 1);
    }

    #[test]
    fn items_get_count_and_components() {
        let mut stone = item("minecraft:stone", 5);
        let mut tag = NbtCompound::new();
        tag.put_int("Damage", 7);
        tag.put_int("Foo", 1);
        let mut ench = NbtCompound::new();
        ench.put_string("id", "minecraft:sharpness".to_string());
        ench.put_short("lvl", 3);
        tag.put_list("Enchantments", vec![NbtTag::Compound(ench)]);
        stone.put_compound("tag", tag);
        let mut root = NbtCompound::new();
        root.put_compound("Item", stone);
        upgrade_items_in(&mut root, 3465);
        let item = root.get_compound("Item").unwrap();
        assert_eq!(item.get_int("count"), Some(5));
        let components = item.get_compound("components").unwrap();
        assert_eq!(components.get_int("minecraft:damage"), Some(7));
        assert_eq!(
            components
                .get_compound("minecraft:enchantments")
                .unwrap()
                .get_int("minecraft:sharpness"),
            Some(3)
        );
        assert_eq!(
            components
                .get_compound("minecraft:custom_data")
                .unwrap()
                .get_int("Foo"),
            Some(1)
        );
    }

    #[test]
    fn name_attributes_effects_saddle() {
        let mut e = NbtCompound::new();
        e.put_string("CustomName", "{\"text\":\"Old Zed\"}".to_string());
        let mut attr = NbtCompound::new();
        attr.put_string("Name", "minecraft:generic.max_health".to_string());
        attr.put_double("Base", 30.0);
        e.put_list("Attributes", vec![NbtTag::Compound(attr)]);
        let mut fx = NbtCompound::new();
        fx.put_byte("Id", 1);
        fx.put_byte("Amplifier", 1);
        fx.put_int("Duration", 600);
        e.put_list("ActiveEffects", vec![NbtTag::Compound(fx)]);
        e.put_byte("Saddle", 1);
        upgrade_entity(&mut e, 3465);
        assert_eq!(e.get_string("CustomName"), Some("Old Zed"));
        let attrs = e.get_list("attributes").unwrap();
        let NbtTag::Compound(a) = &attrs[0] else { panic!() };
        assert_eq!(a.get_string("id"), Some("minecraft:max_health"));
        assert_eq!(a.get_double("base"), Some(30.0));
        let NbtTag::Compound(f) = &e.get_list("active_effects").unwrap()[0] else { panic!() };
        assert_eq!(f.get_string("id"), Some("minecraft:speed"));
        assert_eq!(f.get_int("duration"), Some(600));
        let saddle = e.get_compound("equipment").unwrap().get_compound("saddle").unwrap();
        assert_eq!(saddle.get_string("id"), Some("minecraft:saddle"));
        assert_eq!(saddle.get_int("count"), Some(1));
    }

    #[test]
    fn current_names_stay_literal() {
        let mut e = NbtCompound::new();
        e.put_string("CustomName", "{\"text\":\"j\"}".to_string());
        upgrade_entity(&mut e, CURRENT_DATA_VERSION);
        assert_eq!(e.get_string("CustomName"), Some("{\"text\":\"j\"}"));
    }

    #[test]
    fn player_armor_slots_move_to_equipment() {
        let mut p = NbtCompound::new();
        let mut helmet = item("minecraft:iron_helmet", 1);
        helmet.put_byte("Slot", 103);
        let mut stone = item("minecraft:stone", 3);
        stone.put_byte("Slot", 0);
        p.put_list("Inventory", vec![NbtTag::Compound(helmet), NbtTag::Compound(stone)]);
        upgrade_player(&mut p, 3465);
        assert!(p.get_compound("equipment").unwrap().get_compound("head").is_some());
        assert_eq!(p.get_list("Inventory").unwrap().len(), 1);
    }
}
