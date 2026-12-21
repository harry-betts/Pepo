//! Entities (and their passengers), saved entity fields of the player included.

use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};

use super::nbt::{
    block_pos, compound_mut, for_each_compound, list_mut, namespaced, number, rename, take,
    take_compound, take_list, take_number, take_string, truthy, xyz,
};
use super::{attributes, block, effects, item, text};

const DEFAULT_DROP_CHANCE: f32 = 0.085;

/// Upgrades one entity saved with version `v`.
pub(super) fn fix(entity: &mut NbtCompound, v: i32) {
    for_each_compound(entity, "Passengers", |passenger| fix(passenger, v));
    if let Some(id) = entity.get_string("id") {
        let mut id = namespaced(id);
        rename_entity(entity, &mut id, v);
        specific(entity, &id, v);
        entity.put_string("id", id);
    }
    living(entity, v);
}

/// `ThrownPotionSplitFix` (4306), `BoatSplitFix` (4067).
fn rename_entity(entity: &NbtCompound, id: &mut String, v: i32) {
    if v < 4306 && id == "minecraft:potion" {
        let lingering = entity
            .get_compound("Item")
            .or_else(|| entity.get_compound("Potion"))
            .and_then(|i| i.get_string("id"))
            == Some("minecraft:lingering_potion");
        *id = if lingering {
            "minecraft:lingering_potion".to_string()
        } else {
            "minecraft:splash_potion".to_string()
        };
    }
    if v < 4067 && (id == "minecraft:boat" || id == "minecraft:chest_boat") {
        let chest = id == "minecraft:chest_boat";
        let wood = entity.get_string("Type").unwrap_or("oak");
        let wood = match wood {
            "spruce" | "birch" | "jungle" | "acacia" | "cherry" | "dark_oak" | "mangrove" => wood,
            "bamboo" => "bamboo",
            _ => "oak",
        };
        let kind = match (wood, chest) {
            ("bamboo", false) => "raft",
            ("bamboo", true) => "chest_raft",
            (_, false) => "boat",
            (_, true) => "chest_boat",
        };
        *id = format!("minecraft:{wood}_{kind}");
    }
}

fn specific(entity: &mut NbtCompound, id: &str, v: i32) {
    let name = id.strip_prefix("minecraft:").unwrap_or(id);
    match name {
        "cat" => cat(entity, v),
        "frog" if v < 3087 => {
            if let Some(variant) = take_number(entity, "Variant") {
                let name = ["temperate", "warm", "cold"]
                    .get(variant as usize)
                    .unwrap_or(&"temperate");
                entity.put_string("variant", format!("minecraft:{name}"));
            }
        }
        "painting" if v < 3090 => {
            rename(entity, "Motive", "variant");
            rename(entity, "Facing", "facing");
        }
        "goat" if v < 3093 => {
            for horn in ["HasLeftHorn", "HasRightHorn"] {
                if !entity.has(horn) {
                    entity.put_bool(horn, true);
                }
            }
        }
        _ => {}
    }
    if v < 3568 {
        match name {
            "arrow" => effects::fix_list(entity, "CustomPotionEffects", "custom_potion_effects"),
            "area_effect_cloud" => effects::fix_list(entity, "Effects", "effects"),
            "mooshroom" => effects::fix_mooshroom(entity),
            _ => {}
        }
    }
    // `PrimedTntBlockStateFixer` (3683)
    if v < 3683 && name == "tnt" {
        rename(entity, "Fuse", "fuse");
        let mut state = NbtCompound::new();
        state.put_string("Name", "minecraft:tnt".to_string());
        entity.put_compound("block_state", state);
        take(entity, "BlockState");
    }
    if v < 3818 {
        match name {
            "arrow" | "spectral_arrow" | "trident" if v < 3685 => stored_item(entity, name),
            "area_effect_cloud" => cloud(entity),
            _ => {}
        }
    }
    if v < 3808 && matches!(name, "horse" | "llama" | "trader_llama") {
        horse_body_armor(entity, name);
    }
    if v < 3809 && matches!(name, "llama" | "trader_llama" | "mule" | "donkey") {
        for_each_compound(entity, "Items", |stack| {
            if let Some(slot) = number(stack, "Slot") {
                stack.put_byte("Slot", (slot as i32 - 2) as i8);
            }
        });
    }
    if v < 3812 && name == "wolf" {
        wolf_health(entity);
    }
    if v < 3813 {
        match name {
            "bee" => {
                block_pos(entity, "HivePos", "hive_pos");
                block_pos(entity, "FlowerPos", "flower_pos");
            }
            "end_crystal" => block_pos(entity, "BeamTarget", "beam_target"),
            "wandering_trader" => block_pos(entity, "WanderTarget", "wander_target"),
            "witch" | "ravager" | "pillager" | "illusioner" | "evoker" | "vindicator" => {
                block_pos(entity, "PatrolTarget", "patrol_target");
            }
            _ => {}
        }
        if let Some(leash) = take(entity, "Leash") {
            entity.put("leash", leash);
            block_pos(entity, "leash", "leash");
        }
    }
    if v < 4081 && name == "salmon" && !entity.has("type") {
        entity.put_string("type", "medium".to_string());
    }
    if v < 4173 && name == "tnt_minecart" {
        rename(entity, "TNTFuse", "fuse");
    }
    if v < 4296 && name == "area_effect_cloud" && !entity.has("potion_duration_scale") {
        entity.put_float("potion_duration_scale", 0.25);
    }
    if v < 4314 {
        inline_positions(entity, name);
    }
    // `CopperGolemWeatherStateFix` (4535)
    if v < 4535
        && name == "copper_golem"
        && let Some(state) = entity.get_string("weather_state")
    {
        let state = match state {
            "exposed" => Some("exposed"),
            "weathered" => Some("weathered"),
            "oxidized" => Some("oxidized"),
            _ => Some("unaffected"),
        };
        if let Some(state) = state {
            entity.put_string("weather_state", state.to_string());
        }
    }
    // `VillagerSetVillagerDataFinalized` (4763)
    if v < 4763 && matches!(name, "villager" | "zombie_villager") {
        entity.put_bool("VillagerDataFinalized", true);
    }
    // `RemoveBlockEntityTagFix` (4885)
    if v < 4885
        && name == "falling_block"
        && entity
            .get_compound("TileEntityData")
            .and_then(|d| d.get_string("id"))
            .map(namespaced)
            .as_deref()
            == Some("minecraft:bed")
    {
        take(entity, "TileEntityData");
    }
}

fn cat(entity: &mut NbtCompound, v: i32) {
    if v < 3086
        && let Some(variant) = take_number(entity, "CatType")
    {
        const CATS: [&str; 11] = [
            "tabby",
            "black",
            "red",
            "siamese",
            "british",
            "calico",
            "persian",
            "ragdoll",
            "white",
            "jellie",
            "all_black",
        ];
        let name = CATS.get(variant as usize).unwrap_or(&"tabby");
        entity.put_string("variant", format!("minecraft:{name}"));
    }
    if v < 3097 && entity.get_string("variant") == Some("minecraft:british") {
        entity.put_string("variant", "minecraft:british_shorthair".to_string());
    }
}

/// `FixProjectileStoredItem` (3685).
fn stored_item(entity: &mut NbtCompound, name: &str) {
    let mut stack = NbtCompound::new();
    let id = match name {
        "trident" => {
            if let Some(trident) = take_compound(entity, "Trident") {
                entity.put_compound("item", trident);
            }
            return;
        }
        "spectral_arrow" => "minecraft:spectral_arrow",
        _ => {
            let potion = entity
                .get_string("Potion")
                .is_some_and(|p| p != "minecraft:empty");
            if potion || entity.has("custom_potion_effects") {
                let mut tag = NbtCompound::new();
                for (from, to) in [("Potion", "Potion"), ("Color", "CustomPotionColor")] {
                    if let Some(value) = entity.get(from) {
                        tag.put(to, value.clone());
                    }
                }
                if let Some(effects) = take(entity, "custom_potion_effects") {
                    tag.put("custom_potion_effects", effects);
                }
                stack.put_compound("tag", tag);
                "minecraft:tipped_arrow"
            } else {
                "minecraft:arrow"
            }
        }
    };
    stack.put_string("id", id.to_string());
    stack.put_byte("Count", 1);
    entity.put_compound("item", stack);
}

/// `AreaEffectCloudPotionFix` and `ParticleUnflatteningFix` (3818).
fn cloud(entity: &mut NbtCompound) {
    let mut contents = NbtCompound::new();
    if let Some(potion) = take_string(entity, "Potion")
        && potion != "minecraft:empty"
    {
        contents.put_string("potion", namespaced(&potion));
    }
    if let Some(color) = take(entity, "Color") {
        contents.put("custom_color", color);
    }
    if let Some(effects) = take(entity, "effects") {
        contents.put("custom_effects", effects);
    }
    if !contents.is_empty() {
        entity.put_compound("potion_contents", contents);
    }
    if let Some(particle) = take_string(entity, "Particle")
        && let Some(particle) = parse_particle(&particle)
    {
        entity.put_compound("custom_particle", particle);
    }
}

/// The `/particle` argument string of old area effect clouds as particle options.
fn parse_particle(text: &str) -> Option<NbtCompound> {
    let (kind, args) = text.split_once(' ').unwrap_or((text, ""));
    let kind = namespaced(kind);
    let mut out = NbtCompound::new();
    out.put_string("type", kind.clone());
    let numbers: Vec<f32> = args
        .split_whitespace()
        .filter_map(|a| a.parse().ok())
        .collect();
    let floats = |n: &[f32]| NbtTag::List(n.iter().map(|&f| NbtTag::Float(f)).collect());
    match kind.strip_prefix("minecraft:").unwrap_or(&kind) {
        "dust" => {
            out.put("color", floats(numbers.get(..3)?));
            out.put_float("scale", *numbers.get(3)?);
        }
        "dust_color_transition" => {
            out.put("from_color", floats(numbers.get(..3)?));
            out.put_float("scale", *numbers.get(3)?);
            out.put("to_color", floats(numbers.get(4..7)?));
        }
        "block" | "block_marker" | "falling_dust" | "dust_pillar" => {
            let (name, properties) = args.split_once('[').unwrap_or((args, ""));
            let mut state = NbtCompound::new();
            state.put_string("Name", namespaced(name.trim()));
            let mut map = NbtCompound::new();
            for property in properties.trim_end_matches(']').split(',') {
                if let Some((key, value)) = property.split_once('=') {
                    map.put_string(key.trim(), value.trim().to_string());
                }
            }
            if !map.is_empty() {
                state.put_compound("Properties", map);
            }
            out.put_compound("block_state", state);
        }
        "item" => {
            let name = args.split(['{', '[']).next().unwrap_or(args);
            let mut stack = NbtCompound::new();
            stack.put_string("id", namespaced(name.trim()));
            out.put_compound("item", stack);
        }
        "sculk_charge" => out.put_float("roll", *numbers.first()?),
        "shriek" => out.put_int("delay", *numbers.first()? as i32),
        _ => {}
    }
    Some(out)
}

/// `HorseBodyArmorItemFix` (3808).
fn horse_body_armor(entity: &mut NbtCompound, name: &str) {
    let key = if name == "horse" {
        "ArmorItem"
    } else {
        "DecorItem"
    };
    if let Some(armor) = take(entity, key) {
        entity.put("body_armor_item", armor);
        entity.put_float("body_armor_drop_chance", 2.0);
    }
    // a horse also kept its armor in the chest slot of `ArmorItems`
    if name == "horse" {
        if let Some(slot) = list_mut(entity, "ArmorItems").and_then(|l| l.get_mut(2)) {
            *slot = NbtTag::Compound(NbtCompound::new());
        }
        if let Some(slot) = list_mut(entity, "ArmorDropChances").and_then(|l| l.get_mut(2)) {
            *slot = NbtTag::Float(DEFAULT_DROP_CHANCE);
        }
    }
}

/// `FixWolfHealth` (3812): tamed wolves went from 20 to 40 health.
fn wolf_health(entity: &mut NbtCompound) {
    let mut doubled = false;
    for_each_compound(entity, "Attributes", |a| {
        if a.get_string("Name").map(namespaced).as_deref() == Some("minecraft:generic.max_health")
            && number(a, "Base") == Some(20.0)
        {
            a.put_double("Base", 40.0);
            doubled = true;
        }
    });
    if doubled && let Some(health) = number(entity, "Health") {
        entity.put_float("Health", health as f32 * 2.0);
    }
}

/// `InlineBlockPosFormatFix` (4314) for entities.
fn inline_positions(entity: &mut NbtCompound, name: &str) {
    let mut inline = |keys: [&str; 3], to: &str| {
        if let Some(pos) = xyz(entity, keys[0], keys[1], keys[2]) {
            for key in keys {
                take(entity, key);
            }
            entity.put(to, pos);
        }
    };
    match name {
        "vex" => inline(["BoundX", "BoundY", "BoundZ"], "bound_pos"),
        "phantom" => inline(["AX", "AY", "AZ"], "anchor_pos"),
        "turtle" => inline(["HomePosX", "HomePosY", "HomePosZ"], "home_pos"),
        "item_frame" | "glow_item_frame" | "painting" | "leash_knot" => {
            inline(["TileX", "TileY", "TileZ"], "block_pos");
        }
        _ => {}
    }
    match name {
        "vex" => rename(entity, "LifeTicks", "life_ticks"),
        "phantom" => rename(entity, "Size", "size"),
        "turtle" => rename(entity, "HasEgg", "has_egg"),
        _ => {}
    }
}

/// Fields any entity may carry.
fn living(entity: &mut NbtCompound, v: i32) {
    if v < 3568 {
        effects::fix_list(entity, "ActiveEffects", "active_effects");
    }
    attributes::fix_entity(entity, v);
    text::fix_key(entity, "CustomName", v);
    text::fix_key(entity, "text", v);
    block::fix_vibration_listener(entity, v);
    for key in [
        "Item",
        "item",
        "weapon",
        "Trident",
        "FireworksItem",
        "SelectedItem",
    ] {
        if entity.get_compound(key).is_some() {
            item::fix_key(entity, key, v);
        }
    }
    for key in [
        "ArmorItem",
        "SaddleItem",
        "DecorItem",
        "body_armor_item",
        "saddle",
    ] {
        item::fix_key(entity, key, v);
    }
    for key in [
        "Items",
        "Inventory",
        "EnderItems",
        "ArmorItems",
        "HandItems",
    ] {
        item::fix_list(entity, key, v);
    }
    if let Some(equipment) = compound_mut(entity, "equipment") {
        for tag in equipment.child_tags.values_mut() {
            item::fix_tag(tag, v);
        }
    }
    if let Some(offers) = compound_mut(entity, "Offers") {
        for_each_compound(offers, "Recipes", |recipe| {
            // `EmptyItemInVillagerTradeFix` (3828)
            if v < 3828
                && recipe.get_compound("buyB").is_some_and(|b| {
                    b.get_string("id") == Some("minecraft:air")
                        || b.is_empty()
                        || number(b, "Count") == Some(0.0)
                })
            {
                take(recipe, "buyB");
            }
            for key in ["buy", "buyB", "sell"] {
                item::fix_key(recipe, key, v);
            }
        });
    }
    for key in [
        "BlockState",
        "block_state",
        "DisplayState",
        "carriedBlockState",
        "inBlockState",
    ] {
        if let Some(state) = compound_mut(entity, key) {
            block::fix_state(state, v);
        }
    }
    if let Some(data) = compound_mut(entity, "TileEntityData") {
        // the id of a falling block's block entity is optional
        block::fix_block_entity(data, v);
    }
    if v < 4301 {
        equipment(entity, v);
    }
    if v < 4303
        && let Some(distance) = take_number(entity, "FallDistance")
    {
        entity.put_double("fall_distance", distance);
    }
}

fn empty_item(tag: &NbtTag) -> bool {
    match tag {
        NbtTag::Compound(c) => c.is_empty() || c.get_string("id").is_none(),
        _ => true,
    }
}

/// `DropChancesFormatFix` (4293), `SaddleEquipmentSlotFix` (4300), `EquipmentFormatFix` (4301).
fn equipment(entity: &mut NbtCompound, v: i32) {
    const HAND: [&str; 2] = ["mainhand", "offhand"];
    const ARMOR: [&str; 4] = ["feet", "legs", "chest", "head"];
    let mut equipment = take_compound(entity, "equipment").unwrap_or_default();
    let mut chances = take_compound(entity, "drop_chances").unwrap_or_default();
    for (key, names) in [("HandItems", &HAND[..]), ("ArmorItems", &ARMOR[..])] {
        if let Some(items) = take_list(entity, key) {
            for (stack, name) in items.into_iter().zip(names) {
                if !empty_item(&stack) && !equipment.has(name) {
                    equipment.put(name, stack);
                }
            }
        }
    }
    if let Some(stack) = take(entity, "body_armor_item").or_else(|| take(entity, "ArmorItem"))
        && !empty_item(&stack)
    {
        equipment.put("body", stack);
    }
    let saddle_item = take(entity, "saddle").or_else(|| take(entity, "SaddleItem"));
    let saddled = truthy(entity, "Saddle");
    take(entity, "Saddle");
    if v < 4300 {
        let stack = saddle_item.filter(|s| !empty_item(s)).or_else(|| {
            saddled.then(|| {
                let mut stack = NbtCompound::new();
                stack.put_string("id", "minecraft:saddle".to_string());
                stack.put_int("count", 1);
                NbtTag::Compound(stack)
            })
        });
        if let Some(stack) = stack
            && !equipment.has("saddle")
        {
            equipment.put("saddle", stack);
            chances.put_float("saddle", 2.0);
        }
    } else if let Some(stack) = saddle_item
        && !empty_item(&stack)
    {
        equipment.put("saddle", stack);
    }
    if !equipment.is_empty() {
        entity.put_compound("equipment", equipment);
    }

    // only values that differ from the default are written
    for (key, names) in [
        ("HandDropChances", &HAND[..]),
        ("ArmorDropChances", &ARMOR[..]),
    ] {
        if let Some(values) = take_list(entity, key) {
            for (value, name) in values.iter().zip(names) {
                let chance = value
                    .as_numeric_double()
                    .map_or(DEFAULT_DROP_CHANCE, |c| c as f32);
                if (chance - DEFAULT_DROP_CHANCE).abs() > f32::EPSILON {
                    chances.put_float(name, chance);
                }
            }
        }
    }
    if let Some(chance) = take_number(entity, "body_armor_drop_chance") {
        let chance = chance as f32;
        if (chance - DEFAULT_DROP_CHANCE).abs() > f32::EPSILON {
            chances.put_float("body", chance);
        }
    }
    if !chances.is_empty() {
        entity.put_compound("drop_chances", chances);
    }
}
