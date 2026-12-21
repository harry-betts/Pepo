//! Id renames, each with the `DataVersion` that introduced it: data older than that still uses the old name.

/// `ItemRenameFix` entries since 1.18.
pub(super) const ITEM_RENAMES: &[(i32, &str, &str)] = &[
    (3692, "minecraft:grass", "minecraft:short_grass"),
    (3800, "minecraft:scute", "minecraft:turtle_scute"),
    (4541, "minecraft:chain", "minecraft:iron_chain"),
    (
        5012,
        "minecraft:ocean_explorer_map",
        "minecraft:ocean_monument_map",
    ),
    (
        5012,
        "minecraft:swamp_explorer_map",
        "minecraft:swamp_hut_map",
    ),
    (
        5012,
        "minecraft:trial_explorer_map",
        "minecraft:buried_trial_chambers_map",
    ),
    (
        5012,
        "minecraft:woodland_explorer_map",
        "minecraft:woodland_mansion_map",
    ),
    (
        5012,
        "minecraft:jungle_explorer_map",
        "minecraft:jungle_pyramid_map",
    ),
];

/// `LegacyBlockRenameFix` entries since 1.18.
pub(super) const BLOCK_RENAMES: &[(i32, &str, &str)] = &[
    (3692, "minecraft:grass", "minecraft:short_grass"),
    (4541, "minecraft:chain", "minecraft:iron_chain"),
];

/// Block renames before 1.18, for old structure templates.
pub(super) const LEGACY_BLOCK_RENAMES: &[(i32, &str, &str)] = &[
    (1802, "minecraft:stone_slab", "minecraft:smooth_stone_slab"),
    (1802, "minecraft:sign", "minecraft:oak_sign"),
    (1802, "minecraft:wall_sign", "minecraft:oak_wall_sign"),
    (2209, "minecraft:bee_hive", "minecraft:beehive"),
    (2508, "minecraft:warped_fungi", "minecraft:warped_fungus"),
    (2508, "minecraft:crimson_fungi", "minecraft:crimson_fungus"),
    (2528, "minecraft:soul_fire_torch", "minecraft:soul_torch"),
    (
        2528,
        "minecraft:soul_fire_lantern",
        "minecraft:soul_lantern",
    ),
    (
        2528,
        "minecraft:soul_fire_wall_torch",
        "minecraft:soul_wall_torch",
    ),
    (2680, "minecraft:grass_path", "minecraft:dirt_path"),
    (
        2690,
        "minecraft:weathered_copper_block",
        "minecraft:oxidized_copper_block",
    ),
    (
        2690,
        "minecraft:semi_weathered_copper_block",
        "minecraft:weathered_copper_block",
    ),
    (
        2690,
        "minecraft:lightly_weathered_copper_block",
        "minecraft:exposed_copper_block",
    ),
    (
        2690,
        "minecraft:weathered_cut_copper",
        "minecraft:oxidized_cut_copper",
    ),
    (
        2690,
        "minecraft:semi_weathered_cut_copper",
        "minecraft:weathered_cut_copper",
    ),
    (
        2690,
        "minecraft:lightly_weathered_cut_copper",
        "minecraft:exposed_cut_copper",
    ),
    (
        2690,
        "minecraft:weathered_cut_copper_stairs",
        "minecraft:oxidized_cut_copper_stairs",
    ),
    (
        2690,
        "minecraft:semi_weathered_cut_copper_stairs",
        "minecraft:weathered_cut_copper_stairs",
    ),
    (
        2690,
        "minecraft:lightly_weathered_cut_copper_stairs",
        "minecraft:exposed_cut_copper_stairs",
    ),
    (
        2690,
        "minecraft:weathered_cut_copper_slab",
        "minecraft:oxidized_cut_copper_slab",
    ),
    (
        2690,
        "minecraft:semi_weathered_cut_copper_slab",
        "minecraft:weathered_cut_copper_slab",
    ),
    (
        2690,
        "minecraft:lightly_weathered_cut_copper_slab",
        "minecraft:exposed_cut_copper_slab",
    ),
    (
        2690,
        "minecraft:waxed_semi_weathered_copper",
        "minecraft:waxed_weathered_copper",
    ),
    (
        2690,
        "minecraft:waxed_lightly_weathered_copper",
        "minecraft:waxed_exposed_copper",
    ),
    (
        2690,
        "minecraft:waxed_semi_weathered_cut_copper",
        "minecraft:waxed_weathered_cut_copper",
    ),
    (
        2690,
        "minecraft:waxed_lightly_weathered_cut_copper",
        "minecraft:waxed_exposed_cut_copper",
    ),
    (
        2690,
        "minecraft:waxed_semi_weathered_cut_copper_stairs",
        "minecraft:waxed_weathered_cut_copper_stairs",
    ),
    (
        2690,
        "minecraft:waxed_lightly_weathered_cut_copper_stairs",
        "minecraft:waxed_exposed_cut_copper_stairs",
    ),
    (
        2690,
        "minecraft:waxed_semi_weathered_cut_copper_slab",
        "minecraft:waxed_weathered_cut_copper_slab",
    ),
    (
        2690,
        "minecraft:waxed_lightly_weathered_cut_copper_slab",
        "minecraft:waxed_exposed_cut_copper_slab",
    ),
    (
        2691,
        "minecraft:waxed_copper",
        "minecraft:waxed_copper_block",
    ),
    (
        2691,
        "minecraft:oxidized_copper_block",
        "minecraft:oxidized_copper",
    ),
    (
        2691,
        "minecraft:weathered_copper_block",
        "minecraft:weathered_copper",
    ),
    (
        2691,
        "minecraft:exposed_copper_block",
        "minecraft:exposed_copper",
    ),
    (2696, "minecraft:grimstone", "minecraft:deepslate"),
    (
        2696,
        "minecraft:grimstone_slab",
        "minecraft:cobbled_deepslate_slab",
    ),
    (
        2696,
        "minecraft:grimstone_stairs",
        "minecraft:cobbled_deepslate_stairs",
    ),
    (
        2696,
        "minecraft:grimstone_wall",
        "minecraft:cobbled_deepslate_wall",
    ),
    (
        2696,
        "minecraft:polished_grimstone",
        "minecraft:polished_deepslate",
    ),
    (
        2696,
        "minecraft:polished_grimstone_slab",
        "minecraft:polished_deepslate_slab",
    ),
    (
        2696,
        "minecraft:polished_grimstone_stairs",
        "minecraft:polished_deepslate_stairs",
    ),
    (
        2696,
        "minecraft:polished_grimstone_wall",
        "minecraft:polished_deepslate_wall",
    ),
    (
        2696,
        "minecraft:grimstone_tiles",
        "minecraft:deepslate_tiles",
    ),
    (
        2696,
        "minecraft:grimstone_tile_slab",
        "minecraft:deepslate_tile_slab",
    ),
    (
        2696,
        "minecraft:grimstone_tile_stairs",
        "minecraft:deepslate_tile_stairs",
    ),
    (
        2696,
        "minecraft:grimstone_tile_wall",
        "minecraft:deepslate_tile_wall",
    ),
    (
        2696,
        "minecraft:grimstone_bricks",
        "minecraft:deepslate_bricks",
    ),
    (
        2696,
        "minecraft:grimstone_brick_slab",
        "minecraft:deepslate_brick_slab",
    ),
    (
        2696,
        "minecraft:grimstone_brick_stairs",
        "minecraft:deepslate_brick_stairs",
    ),
    (
        2696,
        "minecraft:grimstone_brick_wall",
        "minecraft:deepslate_brick_wall",
    ),
    (
        2696,
        "minecraft:chiseled_grimstone",
        "minecraft:chiseled_deepslate",
    ),
    (2700, "minecraft:cave_vines_head", "minecraft:cave_vines"),
    (
        2700,
        "minecraft:cave_vines_body",
        "minecraft:cave_vines_plant",
    ),
    (
        2717,
        "minecraft:azalea_leaves_flowers",
        "minecraft:flowering_azalea_leaves",
    ),
];

/// Item renames before 1.18, for old structure templates.
pub(super) const LEGACY_ITEM_RENAMES: &[(i32, &str, &str)] = &[
    (1800, "minecraft:rose_red", "minecraft:red_dye"),
    (1800, "minecraft:cactus_green", "minecraft:green_dye"),
    (1800, "minecraft:dandelion_yellow", "minecraft:yellow_dye"),
    (1802, "minecraft:stone_slab", "minecraft:smooth_stone_slab"),
    (1802, "minecraft:sign", "minecraft:oak_sign"),
    (2209, "minecraft:bee_hive", "minecraft:beehive"),
    (2508, "minecraft:warped_fungi", "minecraft:warped_fungus"),
    (2508, "minecraft:crimson_fungi", "minecraft:crimson_fungus"),
    (
        2509,
        "minecraft:zombie_pigman_spawn_egg",
        "minecraft:zombified_piglin_spawn_egg",
    ),
    (2528, "minecraft:soul_fire_torch", "minecraft:soul_torch"),
    (
        2528,
        "minecraft:soul_fire_lantern",
        "minecraft:soul_lantern",
    ),
    (
        2528,
        "minecraft:soul_fire_wall_torch",
        "minecraft:soul_wall_torch",
    ),
    (2680, "minecraft:grass_path", "minecraft:dirt_path"),
    (
        2690,
        "minecraft:weathered_copper_block",
        "minecraft:oxidized_copper_block",
    ),
    (
        2690,
        "minecraft:semi_weathered_copper_block",
        "minecraft:weathered_copper_block",
    ),
    (
        2690,
        "minecraft:lightly_weathered_copper_block",
        "minecraft:exposed_copper_block",
    ),
    (
        2690,
        "minecraft:weathered_cut_copper",
        "minecraft:oxidized_cut_copper",
    ),
    (
        2690,
        "minecraft:semi_weathered_cut_copper",
        "minecraft:weathered_cut_copper",
    ),
    (
        2690,
        "minecraft:lightly_weathered_cut_copper",
        "minecraft:exposed_cut_copper",
    ),
    (
        2690,
        "minecraft:weathered_cut_copper_stairs",
        "minecraft:oxidized_cut_copper_stairs",
    ),
    (
        2690,
        "minecraft:semi_weathered_cut_copper_stairs",
        "minecraft:weathered_cut_copper_stairs",
    ),
    (
        2690,
        "minecraft:lightly_weathered_cut_copper_stairs",
        "minecraft:exposed_cut_copper_stairs",
    ),
    (
        2690,
        "minecraft:weathered_cut_copper_slab",
        "minecraft:oxidized_cut_copper_slab",
    ),
    (
        2690,
        "minecraft:semi_weathered_cut_copper_slab",
        "minecraft:weathered_cut_copper_slab",
    ),
    (
        2690,
        "minecraft:lightly_weathered_cut_copper_slab",
        "minecraft:exposed_cut_copper_slab",
    ),
    (
        2690,
        "minecraft:waxed_semi_weathered_copper",
        "minecraft:waxed_weathered_copper",
    ),
    (
        2690,
        "minecraft:waxed_lightly_weathered_copper",
        "minecraft:waxed_exposed_copper",
    ),
    (
        2690,
        "minecraft:waxed_semi_weathered_cut_copper",
        "minecraft:waxed_weathered_cut_copper",
    ),
    (
        2690,
        "minecraft:waxed_lightly_weathered_cut_copper",
        "minecraft:waxed_exposed_cut_copper",
    ),
    (
        2690,
        "minecraft:waxed_semi_weathered_cut_copper_stairs",
        "minecraft:waxed_weathered_cut_copper_stairs",
    ),
    (
        2690,
        "minecraft:waxed_lightly_weathered_cut_copper_stairs",
        "minecraft:waxed_exposed_cut_copper_stairs",
    ),
    (
        2690,
        "minecraft:waxed_semi_weathered_cut_copper_slab",
        "minecraft:waxed_weathered_cut_copper_slab",
    ),
    (
        2690,
        "minecraft:waxed_lightly_weathered_cut_copper_slab",
        "minecraft:waxed_exposed_cut_copper_slab",
    ),
    (
        2691,
        "minecraft:waxed_copper",
        "minecraft:waxed_copper_block",
    ),
    (
        2691,
        "minecraft:oxidized_copper_block",
        "minecraft:oxidized_copper",
    ),
    (
        2691,
        "minecraft:weathered_copper_block",
        "minecraft:weathered_copper",
    ),
    (
        2691,
        "minecraft:exposed_copper_block",
        "minecraft:exposed_copper",
    ),
    (2696, "minecraft:grimstone", "minecraft:deepslate"),
    (
        2696,
        "minecraft:grimstone_slab",
        "minecraft:cobbled_deepslate_slab",
    ),
    (
        2696,
        "minecraft:grimstone_stairs",
        "minecraft:cobbled_deepslate_stairs",
    ),
    (
        2696,
        "minecraft:grimstone_wall",
        "minecraft:cobbled_deepslate_wall",
    ),
    (
        2696,
        "minecraft:polished_grimstone",
        "minecraft:polished_deepslate",
    ),
    (
        2696,
        "minecraft:polished_grimstone_slab",
        "minecraft:polished_deepslate_slab",
    ),
    (
        2696,
        "minecraft:polished_grimstone_stairs",
        "minecraft:polished_deepslate_stairs",
    ),
    (
        2696,
        "minecraft:polished_grimstone_wall",
        "minecraft:polished_deepslate_wall",
    ),
    (
        2696,
        "minecraft:grimstone_tiles",
        "minecraft:deepslate_tiles",
    ),
    (
        2696,
        "minecraft:grimstone_tile_slab",
        "minecraft:deepslate_tile_slab",
    ),
    (
        2696,
        "minecraft:grimstone_tile_stairs",
        "minecraft:deepslate_tile_stairs",
    ),
    (
        2696,
        "minecraft:grimstone_tile_wall",
        "minecraft:deepslate_tile_wall",
    ),
    (
        2696,
        "minecraft:grimstone_bricks",
        "minecraft:deepslate_bricks",
    ),
    (
        2696,
        "minecraft:grimstone_brick_slab",
        "minecraft:deepslate_brick_slab",
    ),
    (
        2696,
        "minecraft:grimstone_brick_stairs",
        "minecraft:deepslate_brick_stairs",
    ),
    (
        2696,
        "minecraft:grimstone_brick_wall",
        "minecraft:deepslate_brick_wall",
    ),
    (
        2696,
        "minecraft:chiseled_grimstone",
        "minecraft:chiseled_deepslate",
    ),
    (2700, "minecraft:cave_vines_head", "minecraft:cave_vines"),
    (
        2700,
        "minecraft:cave_vines_body",
        "minecraft:cave_vines_plant",
    ),
    (
        2717,
        "minecraft:azalea_leaves_flowers",
        "minecraft:flowering_azalea_leaves",
    ),
];

/// `RenameEnchantmentsFix`.
pub(super) const ENCHANTMENT_RENAMES: &[(i32, &str, &str)] =
    &[(3803, "minecraft:sweeping", "minecraft:sweeping_edge")];

/// Renames `id` in place when data of version `v` predates the rename.
pub(super) fn rename_id(table: &[(i32, &str, &str)], id: &mut String, v: i32) {
    for &(version, from, to) in table {
        if v < version && id == from {
            *id = to.to_string();
        }
    }
}

/// Pottery shards were renamed twice (3438: `pottery_shard_x` -> `x_pottery_shard`, 3447: -> `x_pottery_sherd`).
pub(super) fn rename_pottery(id: &mut String, v: i32) {
    if v >= 3447 {
        return;
    }
    let name = id.strip_prefix("minecraft:").unwrap_or(id);
    let kind = name
        .strip_prefix("pottery_shard_")
        .or_else(|| name.strip_suffix("_pottery_shard"));
    if let Some(kind) = kind {
        *id = format!("minecraft:{kind}_pottery_sherd");
    }
}

pub(super) const DYE_COLORS: [&str; 16] = [
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
];

pub(super) fn dye_color(id: i32) -> &'static str {
    usize::try_from(id)
        .ok()
        .and_then(|i| DYE_COLORS.get(i))
        .copied()
        .unwrap_or("white")
}

/// `MobEffectIdFix`: numeric effect ids 1..=33.
pub(super) const EFFECTS: [&str; 33] = [
    "speed",
    "slowness",
    "haste",
    "mining_fatigue",
    "strength",
    "instant_health",
    "instant_damage",
    "jump_boost",
    "nausea",
    "regeneration",
    "resistance",
    "fire_resistance",
    "water_breathing",
    "invisibility",
    "blindness",
    "night_vision",
    "hunger",
    "weakness",
    "poison",
    "wither",
    "health_boost",
    "absorption",
    "saturation",
    "glowing",
    "levitation",
    "luck",
    "unluck",
    "slow_falling",
    "conduit_power",
    "dolphins_grace",
    "bad_omen",
    "hero_of_the_village",
    "darkness",
];

pub(super) fn effect_name(id: i32) -> Option<String> {
    let index = usize::try_from(id).ok()?.checked_sub(1)?;
    EFFECTS.get(index).map(|name| format!("minecraft:{name}"))
}

/// Map decoration types 0..=33 of the old numeric form.
pub(super) const MAP_DECORATIONS: [&str; 34] = [
    "player",
    "frame",
    "red_marker",
    "blue_marker",
    "target_x",
    "target_point",
    "player_off_map",
    "player_off_limits",
    "mansion",
    "monument",
    "banner_white",
    "banner_orange",
    "banner_magenta",
    "banner_light_blue",
    "banner_yellow",
    "banner_lime",
    "banner_pink",
    "banner_gray",
    "banner_light_gray",
    "banner_cyan",
    "banner_purple",
    "banner_blue",
    "banner_brown",
    "banner_green",
    "banner_red",
    "banner_black",
    "red_x",
    "village_desert",
    "village_plains",
    "village_savanna",
    "village_snowy",
    "village_taiga",
    "jungle_temple",
    "swamp_hut",
];

/// `BannerPatternFormatFix`: hash codes -> pattern ids.
pub(super) const BANNER_PATTERNS: &[(&str, &str)] = &[
    ("b", "base"),
    ("bl", "square_bottom_left"),
    ("br", "square_bottom_right"),
    ("tl", "square_top_left"),
    ("tr", "square_top_right"),
    ("bs", "stripe_bottom"),
    ("ts", "stripe_top"),
    ("ls", "stripe_left"),
    ("rs", "stripe_right"),
    ("cs", "stripe_center"),
    ("ms", "stripe_middle"),
    ("drs", "stripe_downright"),
    ("dls", "stripe_downleft"),
    ("ss", "small_stripes"),
    ("cr", "cross"),
    ("sc", "straight_cross"),
    ("bt", "triangle_bottom"),
    ("tt", "triangle_top"),
    ("bts", "triangles_bottom"),
    ("tts", "triangles_top"),
    ("ld", "diagonal_left"),
    ("rd", "diagonal_up_right"),
    ("lud", "diagonal_up_left"),
    ("rud", "diagonal_right"),
    ("mc", "circle"),
    ("mr", "rhombus"),
    ("vh", "half_vertical"),
    ("hh", "half_horizontal"),
    ("vhr", "half_vertical_right"),
    ("hhb", "half_horizontal_bottom"),
    ("bo", "border"),
    ("cbo", "curly_border"),
    ("gra", "gradient"),
    ("gru", "gradient_up"),
    ("bri", "bricks"),
    ("glb", "globe"),
    ("cre", "creeper"),
    ("sku", "skull"),
    ("flo", "flower"),
    ("moj", "mojang"),
    ("pig", "piglin"),
];

/// `AttributeModifierIdFix`: modifiers whose UUID vanilla itself used.
pub(super) const MODIFIER_UUIDS: &[(&str, &str)] = &[
    (
        "736565d2-e1a7-403d-a3f8-1aeb3e302542",
        "creative_mode_block_range",
    ),
    (
        "98491ef6-97b1-4584-ae82-71a8cc85cf73",
        "creative_mode_entity_range",
    ),
    ("91aeaa56-376b-4498-935b-2f7f68070635", "effect.speed"),
    ("7107de5e-7ce8-4030-940e-514c1f160890", "effect.slowness"),
    ("af8b6e3f-3328-4c0a-aa36-5ba2bb9dbef3", "effect.haste"),
    (
        "55fced67-e92a-486e-9800-b47f202c4386",
        "effect.mining_fatigue",
    ),
    ("648d7064-6a60-4f59-8abe-c2c23a6dd7a9", "effect.strength"),
    ("c0105bf3-aef8-46b0-9ebc-92943757ccbe", "effect.jump_boost"),
    ("22653b89-116e-49dc-9b6b-9971489b5be5", "effect.weakness"),
    (
        "5d6f0ba2-1186-46ac-b896-c61c5cee99cc",
        "effect.health_boost",
    ),
    ("eae29cf0-701e-4ed6-883a-96f798f3dab5", "effect.absorption"),
    ("03c3c89d-7037-4b42-869f-b146bcb64d2e", "effect.luck"),
    ("cc5af142-2bd2-4215-b636-2605aed11727", "effect.unluck"),
    ("6555be74-63b3-41f1-a245-77833b3c2562", "evil"),
    ("1eaf83ff-7207-4596-b37a-d7a07b3ec4ce", "powder_snow"),
    ("662a6b8d-da3e-4c1c-8813-96ea6097278d", "sprinting"),
    ("020e0dfb-87ae-4653-9556-831010e291a0", "attacking"),
    ("766bfa64-11f3-11ea-8d71-362b9e155667", "baby"),
    ("7e0292f2-9434-48d5-a29f-9583af7df27f", "covered"),
    ("9e362924-01de-4ddd-a2b2-d0f7a405a174", "suffocating"),
    ("5cd17e52-a79a-43d3-a529-90fde04b181e", "drinking"),
    ("b9766b59-9566-4402-bc1f-2ee2a276d836", "baby"),
    ("49455a49-7ec5-45ba-b886-3b90b23a1718", "attacking"),
    ("845db27c-c624-495f-8c9f-6020a9a58b6b", "armor.boots"),
    ("d8499b04-0e66-4726-ab29-64469d734e0d", "armor.leggings"),
    ("9f3d476d-c118-4544-8365-64846904b48e", "armor.chestplate"),
    ("2ad3f246-fee1-4e67-b886-69fd380bb150", "armor.helmet"),
    ("c1c72771-8b8e-ba4a-ace0-81a93c8928b2", "armor.body"),
    (
        "b572ecd2-ac0c-4071-abde-9594af072a37",
        "enchantment.fire_protection",
    ),
    (
        "40a9968f-5c66-4e2f-b7f4-2ec2f4b3e450",
        "enchantment.blast_protection",
    ),
    (
        "07a65791-f64d-4e79-86c7-f83932f007ec",
        "enchantment.respiration",
    ),
    (
        "60b1b7db-fffd-4ad0-817c-d6c6a93d8a45",
        "enchantment.aqua_affinity",
    ),
    (
        "11dc269a-4476-46c0-aff3-9e17d7eb6801",
        "enchantment.depth_strider",
    ),
    (
        "87f46a96-686f-4796-b035-22e16ee9e038",
        "enchantment.soul_speed",
    ),
    (
        "b9716dbd-50df-4080-850e-70347d24e687",
        "enchantment.soul_speed",
    ),
    (
        "92437d00-c3a7-4f2e-8f6c-1f21585d5dd0",
        "enchantment.swift_sneak",
    ),
    (
        "5d3d087b-debe-4037-b53e-d84f3ff51f17",
        "enchantment.sweeping_edge",
    ),
    (
        "3ceb37c0-db62-46b5-bd02-785457b01d96",
        "enchantment.efficiency",
    ),
    ("cb3f55d3-645c-4f38-a497-9c13a33db5cf", "base_attack_damage"),
    ("fa233e1c-4180-4865-b01b-bcce9785aca3", "base_attack_speed"),
];

/// `AttributeModifierIdFix`: modifiers recognised by name.
pub(super) const MODIFIER_NAMES: &[(&str, &str)] = &[
    ("Random spawn bonus", "random_spawn_bonus"),
    ("Random zombie-spawn bonus", "zombie_random_spawn_bonus"),
    ("Leader zombie bonus", "leader_zombie_bonus"),
    (
        "Zombie reinforcement callee charge",
        "reinforcement_callee_charge",
    ),
    (
        "Zombie reinforcement caller charge",
        "reinforcement_caller_charge",
    ),
];

/// `ItemStackSpawnEggFix`: `pig_spawn_egg` + `EntityTag.id` stood for another egg.
pub(super) const SPAWN_EGG_ENTITIES: &[&str] = &[
    "bat",
    "blaze",
    "cave_spider",
    "chicken",
    "cow",
    "creeper",
    "donkey",
    "elder_guardian",
    "ender_dragon",
    "enderman",
    "endermite",
    "ghast",
    "guardian",
    "horse",
    "husk",
    "iron_golem",
    "llama",
    "magma_cube",
    "mooshroom",
    "mule",
    "ocelot",
    "pufferfish",
    "parrot",
    "pig",
    "polar_bear",
    "rabbit",
    "sheep",
    "shulker",
    "silverfish",
    "skeleton",
    "skeleton_horse",
    "slime",
    "snow_golem",
    "spider",
    "squid",
    "stray",
    "turtle",
    "vex",
    "villager",
    "vindicator",
    "witch",
    "wither",
    "wither_skeleton",
    "wolf",
    "zombie",
    "zombie_horse",
    "zombie_villager",
    "zombie_pigman",
    "dolphin",
    "salmon",
    "cod",
    "tropical_fish",
    "drowned",
    "phantom",
];

/// The game event renames of 3084 (vibration listeners).
pub(super) const GAME_EVENT_RENAMES: &[(&str, &str)] = &[
    ("block_press", "block_activate"),
    ("block_switch", "block_activate"),
    ("block_unpress", "block_deactivate"),
    ("block_unswitch", "block_deactivate"),
    ("drinking_finish", "drink"),
    ("elytra_free_fall", "elytra_glide"),
    ("entity_damaged", "entity_damage"),
    ("entity_dying", "entity_die"),
    ("entity_killed", "entity_die"),
    ("mob_interact", "entity_interact"),
    ("ravager_roar", "entity_roar"),
    ("ring_bell", "block_change"),
    ("shulker_close", "container_close"),
    ("shulker_open", "container_open"),
    ("wolf_shaking", "entity_shake"),
];
