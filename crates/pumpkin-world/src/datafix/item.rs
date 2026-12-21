//! Item stacks: id renames, the pre-componentization tag fixes, `ItemStackComponentizationFix` (3818) and the
//! component fixes of later versions, in version order.

use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};

use super::nbt::{
    block_pos, compound, compound_mut, for_each_compound, list_mut, namespaced, number, rename,
    string, take, take_compound, take_list, take_number, take_string,
};
use super::tables::{
    BANNER_PATTERNS, BLOCK_RENAMES, ENCHANTMENT_RENAMES, ITEM_RENAMES, MAP_DECORATIONS,
    SPAWN_EGG_ENTITIES, dye_color, rename_id, rename_pottery,
};
use super::{attributes, block, effects, entity, text};

/// The pre-1.20.5 form: `{id, Count, tag}`.
pub(super) fn is_old_stack(c: &NbtCompound) -> bool {
    c.get_string("id").is_some()
        && matches!(
            c.get("Count"),
            Some(NbtTag::Byte(_) | NbtTag::Short(_) | NbtTag::Int(_))
        )
        && !c.has("count")
}

/// Upgrades a tag that holds an item stack.
pub(super) fn fix_tag(tag: &mut NbtTag, v: i32) {
    if let NbtTag::Compound(item) = tag {
        fix(item, v);
    }
}

/// Upgrades the stack stored under `key`.
pub(super) fn fix_key(c: &mut NbtCompound, key: &str, v: i32) {
    if let Some(tag) = c.child_tags.get_mut(key) {
        fix_tag(tag, v);
    }
}

/// Upgrades a list of stacks.
pub(super) fn fix_list(c: &mut NbtCompound, key: &str, v: i32) {
    for_each_compound(c, key, |item| fix(item, v));
}

/// Upgrades one item stack saved with version `v`.
pub(super) fn fix(item: &mut NbtCompound, v: i32) {
    let Some(id) = item.get_string("id") else {
        return;
    };
    let mut id = namespaced(id);
    rename_pottery(&mut id, v);
    let old_form = is_old_stack(item);
    if old_form {
        componentize(item, &mut id, v);
    }
    if let Some(mut components) = take_compound(item, "components") {
        fix_components(&mut components, &mut id, v);
        if !old_form {
            fix_nested(&mut components, v);
        }
        if !components.is_empty() {
            item.put_compound("components", components);
        }
    }
    rename_id(ITEM_RENAMES, &mut id, v);
    item.put_string("id", id);
}

/// Data nested in the components of a stack that already has the component form.
fn fix_nested(c: &mut NbtCompound, v: i32) {
    for_each_compound(c, "minecraft:container", |slot| fix_key(slot, "item", v));
    fix_list(c, "minecraft:bundle_contents", v);
    fix_list(c, "minecraft:charged_projectiles", v);
    fix_key(c, "minecraft:use_remainder", v);
    for_each_compound(c, "minecraft:bees", |bee| {
        if let Some(data) = compound_mut(bee, "entity_data") {
            entity::fix(data, v);
        }
    });
    if let Some(data) = compound_mut(c, "minecraft:entity_data") {
        entity::fix(data, v);
    }
    if let Some(data) = compound_mut(c, "minecraft:block_entity_data") {
        block::fix_block_entity(data, v);
    }
}

/// The block entity type an item places, for a `BlockEntityTag` without `id`.
fn block_entity_of(item: &str) -> String {
    let name = item.strip_prefix("minecraft:").unwrap_or(item);
    let kind = if name.ends_with("_banner") || name == "shield" {
        "banner"
    } else if name.ends_with("shulker_box") {
        "shulker_box"
    } else if name.ends_with("_head") || name.ends_with("_skull") {
        "skull"
    } else if name.ends_with("_hanging_sign") {
        "hanging_sign"
    } else if name.ends_with("_sign") {
        "sign"
    } else if name.ends_with("campfire") {
        "campfire"
    } else if name == "bee_nest" {
        "beehive"
    } else if name.ends_with("_bed") {
        "bed"
    } else if name == "spawner" {
        "mob_spawner"
    } else {
        name
    };
    format!("minecraft:{kind}")
}

/// Fixes of the `tag` compound that predate the components.
fn fix_old_tag(tag: &mut NbtCompound, id: &mut String, v: i32) {
    if v < 3094
        && id == "minecraft:goat_horn"
        && let Some(variant) = take_number(tag, "SoundVariant")
    {
        const HORNS: [&str; 8] = [
            "ponder", "sing", "seek", "feel", "admire", "call", "yearn", "dream",
        ];
        let name = HORNS.get(variant as usize).unwrap_or(&HORNS[0]);
        tag.put_string("instrument", format!("minecraft:{name}_goat_horn"));
    }
    if v < 3097 {
        take(tag, "filtered_title");
        take(tag, "filtered_pages");
    }
    if v < 3209
        && id == "minecraft:pig_spawn_egg"
        && let Some(entity_id) = tag
            .get_compound("EntityTag")
            .and_then(|e| e.get_string("id"))
        && let Some(name) = entity_id.strip_prefix("minecraft:")
        && SPAWN_EGG_ENTITIES.contains(&name)
    {
        *id = format!("minecraft:{name}_spawn_egg");
    }
    if v < 3568 {
        effects::fix_item_tag(tag, id);
    }
    for key in ["Enchantments", "StoredEnchantments"] {
        for_each_compound(tag, key, |entry| {
            if let Some(name) = entry.get_string("id") {
                let mut name = namespaced(name);
                rename_id(ENCHANTMENT_RENAMES, &mut name, v);
                entry.put_string("id", name);
            }
        });
    }
    if v < 3813 {
        block_pos(tag, "LodestonePos", "LodestonePos");
    }
}

/// `ItemStackComponentizationFix`: `Count` + `tag` -> `count` + `components`.
fn componentize(item: &mut NbtCompound, id: &mut String, v: i32) {
    let count = take_number(item, "Count").map_or(1, |c| c as i32);
    item.put_int("count", count);
    let Some(mut tag) = take_compound(item, "tag") else {
        return;
    };
    let mut out = take_compound(item, "components").unwrap_or_default();
    fix_old_tag(&mut tag, id, v);

    if let Some(data) = compound_mut(&mut tag, "EntityTag") {
        entity::fix(data, v);
    }
    if let Some(data) = compound_mut(&mut tag, "BlockEntityTag") {
        let had_id = data.has("id");
        if !had_id {
            data.put_string("id", block_entity_of(id));
        }
        // the lock becomes its own component; `LockComponentPredicateFix` (4068) converts it there
        let lock = take(data, "Lock");
        block::fix_block_entity(data, v);
        if let Some(lock) = lock {
            data.put("Lock", lock);
        }
        if !had_id {
            take(data, "id");
        }
    }
    if id == "minecraft:bundle" {
        fix_list(&mut tag, "Items", v);
    }
    fix_list(&mut tag, "ChargedProjectiles", v);

    let hide = take_number(&mut tag, "HideFlags").map_or(0, |h| h as i64);
    let hidden = |bit: i64| hide & bit != 0;
    let with_visibility = |mut c: NbtCompound, bit: i64| {
        if hidden(bit) {
            c.put_bool("show_in_tooltip", false);
        }
        c
    };

    for (from, to) in [
        ("Damage", "minecraft:damage"),
        ("RepairCost", "minecraft:repair_cost"),
    ] {
        if let Some(value) = take_number(&mut tag, from)
            && value as i32 != 0
        {
            out.put_int(to, value as i32);
        }
    }
    if let Some(value) = take(&mut tag, "CustomModelData") {
        out.put("minecraft:custom_model_data", value);
    }
    if let Some(mut state) = take_compound(&mut tag, "BlockStateTag") {
        stringify_properties(&mut state);
        out.put_compound("minecraft:block_state", state);
    }
    if let Some(data) = take(&mut tag, "EntityTag") {
        out.put("minecraft:entity_data", data);
    }
    if let Some(mut data) = take_compound(&mut tag, "BlockEntityTag") {
        let kind = data
            .get_string("id")
            .map_or_else(|| block_entity_of(id), namespaced);
        split_block_entity_tag(&mut data, &kind, &mut out);
        if !(data.is_empty() || data.child_tags.len() == 1 && data.has("id")) {
            out.put_compound("minecraft:block_entity_data", data);
        }
    }
    if take_number(&mut tag, "Unbreakable").is_some_and(|u| u != 0.0) {
        out.put_compound(
            "minecraft:unbreakable",
            with_visibility(NbtCompound::new(), 4),
        );
    }
    enchantments(
        &mut tag,
        "Enchantments",
        "minecraft:enchantments",
        hidden(1),
        &mut out,
    );
    if id == "minecraft:enchanted_book" {
        enchantments(
            &mut tag,
            "StoredEnchantments",
            "minecraft:stored_enchantments",
            hidden(32),
            &mut out,
        );
    }
    display(&mut tag, id, hidden(64), &mut out);
    for (from, to, bit) in [
        ("CanDestroy", "minecraft:can_break", 8),
        ("CanPlaceOn", "minecraft:can_place_on", 16),
    ] {
        if let Some(list) = take_list(&mut tag, from) {
            let predicates: Vec<NbtTag> = list
                .into_iter()
                .map(|p| match p {
                    NbtTag::String(s) => NbtTag::Compound(block_predicate(&s)),
                    other => other,
                })
                .collect();
            let c = compound([("predicates", NbtTag::List(predicates))]);
            out.put_compound(to, with_visibility(c, bit));
        }
    }
    if let Some(list) = take_list(&mut tag, "AttributeModifiers") {
        let modifiers = list.into_iter().filter_map(modifier).collect();
        let c = compound([("modifiers", NbtTag::List(modifiers))]);
        out.put_compound("minecraft:attribute_modifiers", with_visibility(c, 2));
    }
    if let Some(trim) = take_compound(&mut tag, "Trim") {
        out.put_compound("minecraft:trim", with_visibility(trim, 128));
    }
    if hidden(32) {
        out.put_compound("minecraft:hide_additional_tooltip", NbtCompound::new());
    }
    item_specific(&mut tag, id, &mut out);

    if !tag.is_empty() {
        out.put_compound("minecraft:custom_data", tag);
    }
    if !out.is_empty() {
        item.put_compound("components", out);
    }
}

fn move_tag(tag: &mut NbtCompound, from: &str, out: &mut NbtCompound, to: &str) {
    if let Some(value) = take(tag, from) {
        out.put(to, value);
    }
}

/// The parts of `tag` that only some items have.
fn item_specific(tag: &mut NbtCompound, id: &str, out: &mut NbtCompound) {
    match id {
        "minecraft:crossbow" => {
            take(tag, "Charged");
            if let Some(list) = take_list(tag, "ChargedProjectiles")
                && !list.is_empty()
            {
                out.put_list("minecraft:charged_projectiles", list);
            }
        }
        "minecraft:bundle" => {
            if let Some(list) = take_list(tag, "Items")
                && !list.is_empty()
            {
                out.put_list("minecraft:bundle_contents", list);
            }
        }
        "minecraft:filled_map" => {
            move_tag(tag, "map", out, "minecraft:map_id");
            if let Some(list) = take_list(tag, "Decorations") {
                let mut decorations = NbtCompound::new();
                for decoration in list {
                    let NbtTag::Compound(d) = decoration else {
                        continue;
                    };
                    let kind = number(&d, "type").map_or(0, |t| t as usize);
                    let name = MAP_DECORATIONS.get(kind).unwrap_or(&"player");
                    let mut new = NbtCompound::new();
                    new.put_string("type", (*name).to_string());
                    new.put_double("x", number(&d, "x").unwrap_or(0.0));
                    new.put_double("z", number(&d, "z").unwrap_or(0.0));
                    new.put_float("rotation", number(&d, "rot").unwrap_or(0.0) as f32);
                    decorations.put_compound(d.get_string("id").unwrap_or(""), new);
                }
                if !decorations.is_empty() {
                    out.put_compound("minecraft:map_decorations", decorations);
                }
            }
        }
        "minecraft:potion"
        | "minecraft:splash_potion"
        | "minecraft:lingering_potion"
        | "minecraft:tipped_arrow" => {
            let mut contents = NbtCompound::new();
            if let Some(potion) = take_string(tag, "Potion")
                && potion != "minecraft:empty"
                && potion != "empty"
            {
                contents.put_string("potion", namespaced(&potion));
            }
            move_tag(tag, "CustomPotionColor", &mut contents, "custom_color");
            move_tag(
                tag,
                "custom_potion_effects",
                &mut contents,
                "custom_effects",
            );
            if !contents.is_empty() {
                out.put_compound("minecraft:potion_contents", contents);
            }
        }
        "minecraft:writable_book" => {
            let pages = book_pages(tag);
            if !pages.is_empty() {
                let mut content = NbtCompound::new();
                content.put_list("pages", pages);
                out.put_compound("minecraft:writable_book_content", content);
            }
        }
        "minecraft:written_book" => {
            let pages = book_pages(tag);
            let title = take_string(tag, "title").unwrap_or_default();
            let filtered = take_string(tag, "filtered_title");
            let mut content = NbtCompound::new();
            content.put_compound("title", filterable(string(title), filtered));
            move_tag(tag, "author", &mut content, "author");
            move_tag(tag, "resolved", &mut content, "resolved");
            move_tag(tag, "generation", &mut content, "generation");
            content.put_list("pages", pages);
            out.put_compound("minecraft:written_book_content", content);
        }
        "minecraft:suspicious_stew" => {
            move_tag(tag, "effects", out, "minecraft:suspicious_stew_effects");
        }
        "minecraft:debug_stick" => {
            move_tag(tag, "DebugProperty", out, "minecraft:debug_stick_state");
        }
        "minecraft:pufferfish_bucket"
        | "minecraft:salmon_bucket"
        | "minecraft:cod_bucket"
        | "minecraft:tropical_fish_bucket"
        | "minecraft:axolotl_bucket"
        | "minecraft:tadpole_bucket" => {
            let mut data = NbtCompound::new();
            for key in [
                "NoAI",
                "Silent",
                "NoGravity",
                "Glowing",
                "Invulnerable",
                "Health",
                "Age",
                "Variant",
                "HuntingCooldown",
                "BucketVariantTag",
            ] {
                move_tag(tag, key, &mut data, key);
            }
            if !data.is_empty() {
                out.put_compound("minecraft:bucket_entity_data", data);
            }
        }
        "minecraft:goat_horn" => move_tag(tag, "instrument", out, "minecraft:instrument"),
        "minecraft:knowledge_book" => move_tag(tag, "Recipes", out, "minecraft:recipes"),
        "minecraft:compass" => lodestone(tag, out),
        "minecraft:firework_rocket" => {
            if let Some(fireworks) = compound_mut(tag, "Fireworks") {
                let explosions = take_list(fireworks, "Explosions")
                    .unwrap_or_default()
                    .into_iter()
                    .filter_map(|e| match e {
                        NbtTag::Compound(e) => Some(NbtTag::Compound(explosion(e))),
                        _ => None,
                    })
                    .collect();
                let mut new = NbtCompound::new();
                new.put_list("explosions", explosions);
                new.put_byte(
                    "flight_duration",
                    take_number(fireworks, "Flight").map_or(0, |f| f as i32 as i8),
                );
                out.put_compound("minecraft:fireworks", new);
                if fireworks.is_empty() {
                    take(tag, "Fireworks");
                }
            }
        }
        "minecraft:firework_star" => {
            if let Some(star) = take_compound(tag, "Explosion") {
                out.put_compound("minecraft:firework_explosion", explosion(star));
            }
        }
        "minecraft:player_head" => {
            if let Some(owner) = take(tag, "SkullOwner")
                && let Some(profile) = block::profile(owner)
            {
                out.put_compound("minecraft:profile", profile);
            }
        }
        _ => {}
    }
}

fn explosion(mut old: NbtCompound) -> NbtCompound {
    let shape = match take_number(&mut old, "Type").map_or(0, |t| t as i32) {
        1 => "large_ball",
        2 => "star",
        3 => "creeper",
        4 => "burst",
        _ => "small_ball",
    };
    old.put_string("shape", shape.to_string());
    for (from, to) in [
        ("Colors", "colors"),
        ("FadeColors", "fade_colors"),
        ("Trail", "has_trail"),
        ("Flicker", "has_twinkle"),
    ] {
        rename(&mut old, from, to);
    }
    old
}

fn lodestone(tag: &mut NbtCompound, out: &mut NbtCompound) {
    let pos = tag.get("LodestonePos").cloned();
    let dimension = tag.get("LodestoneDimension").cloned();
    if pos.is_none() && dimension.is_none() {
        return;
    }
    take(tag, "LodestonePos");
    take(tag, "LodestoneDimension");
    let tracked = take_number(tag, "LodestoneTracked").is_none_or(|t| t != 0.0);
    let mut tracker = NbtCompound::new();
    if let (Some(pos), Some(dimension)) = (pos, dimension) {
        tracker.put_compound("target", compound([("pos", pos), ("dimension", dimension)]));
    }
    if !tracked {
        tracker.put_bool("tracked", false);
    }
    out.put_compound("minecraft:lodestone_tracker", tracker);
}

fn filterable(raw: NbtTag, filtered: Option<String>) -> NbtCompound {
    let mut out = compound([("raw", raw)]);
    if let Some(filtered) = filtered {
        out.put_string("filtered", filtered);
    }
    out
}

fn book_pages(tag: &mut NbtCompound) -> Vec<NbtTag> {
    let pages = take_list(tag, "pages").unwrap_or_default();
    let filtered = take_compound(tag, "filtered_pages").unwrap_or_default();
    pages
        .into_iter()
        .enumerate()
        .map(|(i, page)| {
            let filtered = filtered.get_string(&i.to_string()).map(str::to_string);
            NbtTag::Compound(filterable(page, filtered))
        })
        .collect()
}

fn enchantments(tag: &mut NbtCompound, from: &str, to: &str, hidden: bool, out: &mut NbtCompound) {
    let Some(list) = take_list(tag, from) else {
        return;
    };
    let mut levels = NbtCompound::new();
    for entry in &list {
        if let NbtTag::Compound(entry) = entry
            && let Some(id) = entry.get_string("id")
            && let Some(level) = number(entry, "lvl")
            && level > 0.0
        {
            levels.put_int(&namespaced(id), (level as i32).clamp(0, 255));
        }
    }
    let no_levels = levels.is_empty();
    if !no_levels || hidden {
        let mut c = NbtCompound::new();
        c.put_compound("levels", levels);
        if hidden {
            c.put_bool("show_in_tooltip", false);
        }
        out.put_compound(to, c);
    }
    if no_levels && !list.is_empty() {
        out.put_bool("minecraft:enchantment_glint_override", true);
    }
}

fn display(tag: &mut NbtCompound, id: &str, hide_dye: bool, out: &mut NbtCompound) {
    let mut display = take_compound(tag, "display").unwrap_or_default();
    move_tag(&mut display, "Name", out, "minecraft:custom_name");
    if let Some(lore) = take_list(&mut display, "Lore") {
        out.put_list("minecraft:lore", lore);
    }
    let color = take_number(&mut display, "color");
    if color.is_some() || hide_dye {
        let mut dye = NbtCompound::new();
        dye.put_int("rgb", color.map_or(10_511_680, |c| c as i32));
        if hide_dye {
            dye.put_bool("show_in_tooltip", false);
        }
        out.put_compound("minecraft:dyed_color", dye);
    }
    if let Some(name) = take_string(&mut display, "LocName") {
        let mut translate = NbtCompound::new();
        translate.put_string("translate", name);
        out.put_compound("minecraft:item_name", translate);
    }
    if id == "minecraft:filled_map" {
        move_tag(&mut display, "MapColor", out, "minecraft:map_color");
    }
    if !display.is_empty() {
        tag.put_compound("display", display);
    }
}

fn modifier(old: NbtTag) -> Option<NbtTag> {
    let NbtTag::Compound(mut old) = old else {
        return None;
    };
    let mut new = NbtCompound::new();
    new.put_string("name", take_string(&mut old, "Name").unwrap_or_default());
    new.put_double("amount", take_number(&mut old, "Amount").unwrap_or(0.0));
    let operation = take_number(&mut old, "Operation").map_or(0, |o| o as i32);
    new.put_string(
        "operation",
        attributes::operation_name(operation).to_string(),
    );
    for (from, to) in [
        ("AttributeName", "type"),
        ("Slot", "slot"),
        ("UUID", "uuid"),
    ] {
        if let Some(value) = take(&mut old, from) {
            new.put(to, value);
        }
    }
    Some(NbtTag::Compound(new))
}

/// `minecraft:oak_stairs[facing=east]{nbt}` of `CanDestroy` / `CanPlaceOn` as a block predicate.
fn block_predicate(text: &str) -> NbtCompound {
    let mut bracket = text.find('[');
    let mut brace = text.find('{');
    let mut end = bracket.unwrap_or(text.len());
    if let Some(i) = brace {
        end = end.min(i);
    }
    if bracket.is_some_and(|b| brace.is_some_and(|c| c < b)) {
        bracket = None;
    }
    let mut blocks = text[..end].trim().to_string();
    if !blocks.starts_with('#') {
        blocks = namespaced(&blocks);
        rename_id(BLOCK_RENAMES, &mut blocks, 0);
    }
    let mut out = NbtCompound::new();
    out.put_string("blocks", blocks);
    if let Some(open) = bracket
        && let Some(close) = text[open..].find(']').map(|i| i + open)
    {
        let mut state = NbtCompound::new();
        for property in text[open + 1..close].split(',') {
            if let Some((key, value)) = property.split_once('=') {
                state.put_string(key.trim(), value.trim().to_string());
            }
        }
        out.put_compound("state", state);
        if brace.is_some_and(|b| b < close) {
            brace = text[close..].find('{').map(|i| i + close);
        }
    }
    if let Some(open) = brace
        && let Some(close) = text.rfind('}')
        && close > open
    {
        out.put_string("nbt", text[open..=close].to_string());
    }
    out
}

/// Numeric or byte values of boolean block state properties become `"true"` / `"false"`.
fn stringify_properties(state: &mut NbtCompound) {
    for tag in state.child_tags.values_mut() {
        match tag {
            NbtTag::Byte(b) if *b == 0 || *b == 1 => {
                *tag = string(if *b == 1 { "true" } else { "false" });
            }
            NbtTag::Byte(b) => *tag = string(b.to_string()),
            NbtTag::Int(i) => *tag = string(i.to_string()),
            _ => {}
        }
    }
}

/// The parts of `BlockEntityTag` that became their own components.
fn split_block_entity_tag(data: &mut NbtCompound, kind: &str, out: &mut NbtCompound) {
    move_tag(data, "Lock", out, "minecraft:lock");
    if let Some(table) = take(data, "LootTable") {
        let mut loot = compound([("loot_table", table)]);
        if let Some(seed) = take(data, "LootTableSeed").and_then(|t| t.as_numeric_double())
            && seed != 0.0
        {
            loot.put_long("seed", seed as i64);
        }
        out.put_compound("minecraft:container_loot", loot);
    }
    let kind = kind.strip_prefix("minecraft:").unwrap_or(kind);
    match kind {
        "skull" => move_tag(data, "note_block_sound", out, "minecraft:note_block_sound"),
        "decorated_pot" => {
            move_tag(data, "sherds", out, "minecraft:pot_decorations");
            if let Some(item) = take(data, "item") {
                let mut slot = NbtCompound::new();
                slot.put_int("slot", 0);
                slot.put("item", item);
                out.put_list("minecraft:container", vec![NbtTag::Compound(slot)]);
            }
        }
        "banner" => {
            move_tag(data, "patterns", out, "minecraft:banner_patterns");
            if let Some(base) = take_number(data, "Base") {
                out.put_string("minecraft:base_color", dye_color(base as i32).to_string());
            }
        }
        "shulker_box" | "chest" | "trapped_chest" | "furnace" | "ender_chest" | "dispenser"
        | "dropper" | "brewing_stand" | "hopper" | "barrel" | "smoker" | "blast_furnace"
        | "campfire" | "chiseled_bookshelf" | "crafter" => {
            let slots: Vec<NbtTag> = take_list(data, "Items")
                .unwrap_or_default()
                .into_iter()
                .filter_map(|t| {
                    let NbtTag::Compound(mut item) = t else {
                        return None;
                    };
                    let slot = take_number(&mut item, "Slot").map_or(0, |s| s as i32 & 255);
                    let mut out = NbtCompound::new();
                    out.put_int("slot", slot);
                    out.put_compound("item", item);
                    Some(NbtTag::Compound(out))
                })
                .collect();
            if !slots.is_empty() {
                out.put_list("minecraft:container", slots);
            }
        }
        "beehive" => move_tag(data, "bees", out, "minecraft:bees"),
        _ => {}
    }
}

/// The component fixes after the componentization, in version order.
fn fix_components(c: &mut NbtCompound, id: &mut String, v: i32) {
    if v < 3820
        && let Some(mut old) = take_compound(c, "minecraft:lodestone_target")
    {
        let mut tracker = NbtCompound::new();
        let pos = take(&mut old, "pos");
        let dimension = take(&mut old, "dimension");
        if let (Some(pos), Some(dimension)) = (pos, dimension) {
            tracker.put_compound("target", compound([("pos", pos), ("dimension", dimension)]));
        }
        if let Some(tracked) = take(&mut old, "tracked") {
            tracker.put("tracked", tracked);
        }
        c.put_compound("minecraft:lodestone_tracker", tracker);
    }
    // text components first: the fixes below read the unflattened form (and `show_item` stacks are upgraded in any)
    fix_texts(c, v);
    if v < 3825 {
        let ominous = translate_key(c, "minecraft:custom_name")
            == Some("block.minecraft.ominous_banner".to_string());
        let map = id == "minecraft:filled_map"
            && translate_key(c, "minecraft:custom_name")
                .is_some_and(|k| k.starts_with("filled_map."));
        if (id == "minecraft:white_banner" && ominous) || map {
            rename(c, "minecraft:custom_name", "minecraft:item_name");
        }
    }
    if v < 3945 {
        match c.child_tags.get_mut("minecraft:attribute_modifiers") {
            Some(NbtTag::Compound(wrapper)) => {
                if let Some(list) = list_mut(wrapper, "modifiers") {
                    attributes::fix_modifier_ids(list);
                }
            }
            Some(NbtTag::List(list)) => attributes::fix_modifier_ids(list),
            _ => {}
        }
    }
    if v < 4054
        && id == "minecraft:white_banner"
        && translate_key(c, "minecraft:item_name").as_deref()
            == Some("block.minecraft.ominous_banner")
    {
        let name = compound([("translate", string("block.minecraft.ominous_banner"))]);
        c.put_compound("minecraft:item_name", name);
        c.put_string("minecraft:rarity", "uncommon".to_string());
    }
    if v < 4055 {
        let fix_types = |list: &mut Vec<NbtTag>| {
            for tag in list {
                if let NbtTag::Compound(m) = tag
                    && let Some(kind) = m.get_string("type")
                {
                    let kind = attributes::strip_prefix(kind);
                    m.put_string("type", kind);
                }
            }
        };
        match c.child_tags.get_mut("minecraft:attribute_modifiers") {
            Some(NbtTag::Compound(wrapper)) => {
                if let Some(list) = list_mut(wrapper, "modifiers") {
                    fix_types(list);
                }
            }
            Some(NbtTag::List(list)) => fix_types(list),
            _ => {}
        }
    }
    if v < 4059 {
        food_to_consumable(c);
    }
    if v < 4064 && take(c, "minecraft:fire_resistant").is_some() {
        let mut resistant = NbtCompound::new();
        resistant.put_string("types", "#minecraft:is_fire".to_string());
        c.put_compound("minecraft:damage_resistant", resistant);
    }
    if v < 4068
        && let Some(lock) = take_string(c, "minecraft:lock")
        && let Some(lock) = block::lock_predicate(&lock)
    {
        c.put_compound("minecraft:lock", lock);
    }
    if v < 4175 {
        if let Some(value) = c
            .get("minecraft:custom_model_data")
            .and_then(NbtTag::as_numeric_double)
        {
            let mut new = NbtCompound::new();
            new.put_list("floats", vec![NbtTag::Float(value as f32)]);
            c.put_compound("minecraft:custom_model_data", new);
        }
        if let Some(equippable) = compound_mut(c, "minecraft:equippable") {
            rename(equippable, "model", "asset_id");
        }
    }
    if v < 4176
        && c.get_compound("minecraft:lock")
            .is_some_and(block::is_broken_lock)
    {
        take(c, "minecraft:lock");
    }
    if v < 4299 {
        entity_variants(c, id);
    }
    if v < 4307 {
        tooltip_display(c);
    }
    if v < 4649
        && let Some(consumable) = compound_mut(c, "minecraft:consumable")
        && consumable.get_string("animation") == Some("spear")
    {
        consumable.put_string("animation", "trident".to_string());
    }
    if v < 4885
        && c.get_compound("minecraft:block_entity_data")
            .and_then(|d| d.get_string("id"))
            .is_some_and(|i| namespaced(i) == "minecraft:bed")
    {
        take(c, "minecraft:block_entity_data");
    }
    if v < 4888
        && let Some(NbtTag::List(list)) = c.child_tags.get_mut("minecraft:attribute_modifiers")
    {
        for tag in list {
            if let NbtTag::Compound(m) = tag
                && m.get_string("type") == Some("minecraft:nameplate_distance")
            {
                m.put_string("type", "minecraft:name_tag_distance".to_string());
            }
        }
    }
    if v < 4996
        && let Some(NbtTag::List(sherds)) = c.child_tags.get("minecraft:pot_decorations")
    {
        let new = block::pot_decorations(sherds, v);
        c.put_compound("minecraft:pot_decorations", new);
    }
    if v < 5007
        && let Some(swing) = take(c, "minecraft:swing_animation")
    {
        c.put("minecraft:attack_animation", swing.clone());
        c.put("minecraft:interact_animation", swing);
    }
    if v < 5008 {
        explorer_map(c, id);
        take(c, "minecraft:map_color");
    }
    if v < 5014 {
        take(c, "minecraft:block_transformer");
    }
    if v < 5016
        && id == "minecraft:map"
        && translate_key(c, "minecraft:item_name").as_deref() == Some("filled_map.buried_treasure")
        && let Some(name) = compound_mut(c, "minecraft:item_name")
    {
        name.put_string(
            "translate",
            "item.minecraft.buried_treasure_map".to_string(),
        );
    }
    if v < 5125 {
        if let Some(equippable) = compound_mut(c, "minecraft:equippable") {
            for (key, sound) in [
                ("equip_sound", "minecraft:item.armor.equip_generic"),
                ("shearing_sound", "minecraft:item.shears.snip"),
            ] {
                if !equippable.has(key) {
                    equippable.put_string(key, sound.to_string());
                }
            }
        }
        if let Some(consumable) = compound_mut(c, "minecraft:consumable")
            && !consumable.has("sound")
        {
            consumable.put_string("sound", "minecraft:entity.generic.eat".to_string());
        }
    }
}

fn fix_texts(c: &mut NbtCompound, v: i32) {
    text::fix_key(c, "minecraft:custom_name", v);
    text::fix_key(c, "minecraft:item_name", v);
    text::fix_list(c, "minecraft:lore", v);
    if let Some(book) = compound_mut(c, "minecraft:written_book_content") {
        for_each_compound(book, "pages", |page| {
            text::fix_key(page, "raw", v);
            text::fix_key(page, "filtered", v);
        });
    }
}

fn translate_key(c: &NbtCompound, key: &str) -> Option<String> {
    c.get_compound(key)
        .and_then(|name| name.get_string("translate"))
        .map(str::to_string)
}

fn food_to_consumable(c: &mut NbtCompound) {
    let Some(food) = compound_mut(c, "minecraft:food") else {
        return;
    };
    let seconds = take_number(food, "eat_seconds").map_or(1.6, |s| s as f32);
    let effects = take_list(food, "effects").unwrap_or_default();
    let remainder = take(food, "using_converts_to");
    if let Some(remainder) = remainder {
        c.put("minecraft:use_remainder", remainder);
    }
    let effects = effects
        .into_iter()
        .filter_map(|t| {
            let NbtTag::Compound(mut entry) = t else {
                return None;
            };
            let mut new = NbtCompound::new();
            new.put_string("type", "minecraft:apply_effects".to_string());
            new.put_list("effects", vec![take(&mut entry, "effect")?]);
            new.put_float(
                "probability",
                take_number(&mut entry, "probability").map_or(1.0, |p| p as f32),
            );
            Some(NbtTag::Compound(new))
        })
        .collect();
    let mut consumable = NbtCompound::new();
    consumable.put_float("consume_seconds", seconds);
    consumable.put_list("on_consume_effects", effects);
    c.put_compound("minecraft:consumable", consumable);
}

/// Tropical fish pattern names by shape and index.
const PATTERNS: [[&str; 6]; 2] = [
    ["kob", "sunstreak", "snooper", "dasher", "brinely", "spotty"],
    [
        "flopper",
        "stripey",
        "glitter",
        "blockfish",
        "betty",
        "clayfish",
    ],
];

/// `EntitySpawnerItemVariantComponentFix`.
fn entity_variants(c: &mut NbtCompound, id: &str) {
    match id {
        "minecraft:tropical_fish_bucket" => {
            if let Some(data) = compound_mut(c, "minecraft:bucket_entity_data")
                && let Some(variant) = take_number(data, "BucketVariantTag")
            {
                let variant = variant as i64;
                let shape = (variant & 255) as usize;
                let index = ((variant >> 8) & 255) as usize;
                let pattern = PATTERNS
                    .get(shape)
                    .and_then(|p| p.get(index))
                    .unwrap_or(&"kob");
                c.put_string("minecraft:tropical_fish/pattern", (*pattern).to_string());
                c.put_string(
                    "minecraft:tropical_fish/base_color",
                    dye_color(((variant >> 16) & 255) as i32).to_string(),
                );
                c.put_string(
                    "minecraft:tropical_fish/pattern_color",
                    dye_color(((variant >> 24) & 255) as i32).to_string(),
                );
            }
        }
        "minecraft:axolotl_bucket" => {
            if let Some(data) = compound_mut(c, "minecraft:bucket_entity_data")
                && let Some(variant) = take_number(data, "Variant")
            {
                let name = ["lucy", "wild", "gold", "cyan", "blue"]
                    .get(variant as usize)
                    .unwrap_or(&"lucy");
                c.put_string("minecraft:axolotl/variant", (*name).to_string());
            }
        }
        "minecraft:salmon_bucket" => {
            if let Some(data) = compound_mut(c, "minecraft:bucket_entity_data")
                && let Some(size) = take(data, "type")
            {
                c.put("minecraft:salmon/size", size);
            }
        }
        "minecraft:painting" => {
            if let Some(data) = compound_mut(c, "minecraft:entity_data")
                && data.get_string("id").map(namespaced).as_deref() == Some("minecraft:painting")
            {
                let variant = take(data, "variant");
                if data.child_tags.len() == 1 {
                    take(c, "minecraft:entity_data");
                }
                if let Some(variant) = variant {
                    c.put("minecraft:painting/variant", variant);
                }
            }
        }
        _ => {}
    }
}

/// `TooltipDisplayComponentFix`: the `show_in_tooltip` flags move into `tooltip_display`.
fn tooltip_display(c: &mut NbtCompound) {
    const ADDITIONAL: [&str; 17] = [
        "banner_patterns",
        "bees",
        "block_entity_data",
        "block_state",
        "bundle_contents",
        "charged_projectiles",
        "container",
        "container_loot",
        "firework_explosion",
        "fireworks",
        "instrument",
        "map_id",
        "painting/variant",
        "pot_decorations",
        "potion_contents",
        "tropical_fish/pattern",
        "written_book_content",
    ];
    let mut hidden: Vec<String> = Vec::new();
    for (name, unwrap) in [
        ("trim", None),
        ("unbreakable", None),
        ("dyed_color", Some("rgb")),
        ("attribute_modifiers", Some("modifiers")),
        ("enchantments", Some("levels")),
        ("stored_enchantments", Some("levels")),
        ("jukebox_playable", Some("song")),
        ("can_break", Some("predicates")),
        ("can_place_on", Some("predicates")),
    ] {
        let key = format!("minecraft:{name}");
        let Some(NbtTag::Compound(component)) = c.child_tags.get_mut(key.as_str()) else {
            continue;
        };
        if take_number(component, "show_in_tooltip") == Some(0.0) {
            hidden.push(key.clone());
        }
        match unwrap {
            Some("predicates") => {
                let value = take(component, "predicates").unwrap_or_else(|| {
                    NbtTag::List(vec![NbtTag::Compound(std::mem::take(component))])
                });
                c.put(&key, value);
            }
            Some(field) => {
                if let Some(value) = take(component, field) {
                    c.put(&key, value);
                }
            }
            None => {}
        }
    }
    let hide_all = take(c, "minecraft:hide_tooltip").is_some();
    if take(c, "minecraft:hide_additional_tooltip").is_some() {
        for name in ADDITIONAL {
            let key = format!("minecraft:{name}");
            if c.has(&key) && !hidden.contains(&key) {
                hidden.push(key);
            }
        }
    }
    if hide_all || !hidden.is_empty() {
        let mut display = NbtCompound::new();
        display.put_bool("hide_tooltip", hide_all);
        display.put_list(
            "hidden_components",
            hidden.into_iter().map(string).collect(),
        );
        c.put_compound("minecraft:tooltip_display", display);
    }
}

/// `ExplorerMapItemFix`: a filled map with a structure marker is its own item.
fn explorer_map(c: &mut NbtCompound, id: &mut String) {
    if id != "minecraft:filled_map" {
        return;
    }
    let Some(kind) = c
        .get_compound("minecraft:map_decorations")
        .and_then(|d| d.get_compound("+"))
        .and_then(|d| d.get_string("type"))
        .map(namespaced)
    else {
        return;
    };
    let (item, name) = match kind.strip_prefix("minecraft:").unwrap_or(&kind) {
        "mansion" => ("woodland_explorer_map", "mansion"),
        "monument" => ("ocean_explorer_map", "monument"),
        "trial_chambers" => ("trial_explorer_map", "trial_chambers"),
        "jungle_temple" => ("jungle_explorer_map", "explorer_jungle"),
        "swamp_hut" => ("swamp_explorer_map", "explorer_swamp"),
        "village_desert" => ("desert_village_map", "village_desert"),
        "village_plains" => ("plains_village_map", "village_plains"),
        "village_savanna" => ("savanna_village_map", "village_savanna"),
        "village_snowy" => ("snowy_village_map", "village_snowy"),
        "village_taiga" => ("taiga_village_map", "village_taiga"),
        "red_x" => ("buried_treasure_map", "buried_treasure"),
        _ => return,
    };
    *id = format!("minecraft:{item}");
    if translate_key(c, "minecraft:item_name") == Some(format!("filled_map.{name}")) {
        take(c, "minecraft:item_name");
    }
}

/// `BannerPatternFormatFix` hash -> id.
pub(super) fn banner_pattern(hash: &str) -> Option<String> {
    BANNER_PATTERNS
        .iter()
        .find(|(h, _)| *h == hash)
        .map(|(_, id)| format!("minecraft:{id}"))
}

/// Component fixes for a `components` map that does not belong to a stack (block entities).
pub(super) fn fix_component_map(c: &mut NbtCompound, v: i32) {
    fix_components(c, &mut String::new(), v);
    fix_nested(c, v);
}
