//! `GameRuleRegistryFix` (4658): the camelCase string rules of `level.dat` -> typed `minecraft:` rules.

use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};

/// `(old, new)` boolean rules; `true` in the third column inverts the value.
const BOOLEANS: &[(&str, &str, bool)] = &[
    (
        "allowEnteringNetherUsingPortals",
        "allow_entering_nether_using_portals",
        false,
    ),
    ("announceAdvancements", "show_advancement_messages", false),
    (
        "blockExplosionDropDecay",
        "block_explosion_drop_decay",
        false,
    ),
    ("commandBlockOutput", "command_block_output", false),
    ("enableCommandBlocks", "command_blocks_work", false),
    ("commandBlocksEnabled", "command_blocks_work", false),
    ("disableElytraMovementCheck", "elytra_movement_check", true),
    ("disablePlayerMovementCheck", "player_movement_check", true),
    ("disableRaids", "raids", true),
    ("doDaylightCycle", "advance_time", false),
    ("doEntityDrops", "entity_drops", false),
    ("doImmediateRespawn", "immediate_respawn", false),
    ("doInsomnia", "spawn_phantoms", false),
    ("doLimitedCrafting", "limited_crafting", false),
    ("doMobLoot", "mob_drops", false),
    ("doMobSpawning", "spawn_mobs", false),
    ("doPatrolSpawning", "spawn_patrols", false),
    ("doTileDrops", "block_drops", false),
    ("doTraderSpawning", "spawn_wandering_traders", false),
    ("doVinesSpread", "spread_vines", false),
    ("doWardenSpawning", "spawn_wardens", false),
    ("doWeatherCycle", "advance_weather", false),
    ("drowningDamage", "drowning_damage", false),
    (
        "enderPearlsVanishOnDeath",
        "ender_pearls_vanish_on_death",
        false,
    ),
    ("fallDamage", "fall_damage", false),
    ("fireDamage", "fire_damage", false),
    ("forgiveDeadPlayers", "forgive_dead_players", false),
    ("freezeDamage", "freeze_damage", false),
    ("globalSoundEvents", "global_sound_events", false),
    ("keepInventory", "keep_inventory", false),
    ("lavaSourceConversion", "lava_source_conversion", false),
    ("locatorBar", "locator_bar", false),
    ("logAdminCommands", "log_admin_commands", false),
    ("mobExplosionDropDecay", "mob_explosion_drop_decay", false),
    ("mobGriefing", "mob_griefing", false),
    ("naturalRegeneration", "natural_health_regeneration", false),
    (
        "projectilesCanBreakBlocks",
        "projectiles_can_break_blocks",
        false,
    ),
    ("pvp", "pvp", false),
    ("reducedDebugInfo", "reduced_debug_info", false),
    ("sendCommandFeedback", "send_command_feedback", false),
    ("showDeathMessages", "show_death_messages", false),
    ("spawnMonsters", "spawn_monsters", false),
    ("spawnerBlocksEnabled", "spawner_blocks_work", false),
    (
        "spectatorsGenerateChunks",
        "spectators_generate_chunks",
        false,
    ),
    ("tntExplodes", "tnt_explodes", false),
    ("tntExplosionDropDecay", "tnt_explosion_drop_decay", false),
    ("universalAnger", "universal_anger", false),
    ("waterSourceConversion", "water_source_conversion", false),
];

const INTEGERS: &[(&str, &str)] = &[
    ("commandModificationBlockLimit", "max_block_modifications"),
    ("maxCommandChainLength", "max_command_sequence_length"),
    ("maxCommandForkCount", "max_command_forks"),
    ("maxEntityCramming", "max_entity_cramming"),
    ("minecartMaxSpeed", "max_minecart_speed"),
    (
        "playersNetherPortalCreativeDelay",
        "players_nether_portal_creative_delay",
    ),
    (
        "playersNetherPortalDefaultDelay",
        "players_nether_portal_default_delay",
    ),
    ("playersSleepingPercentage", "players_sleeping_percentage"),
    ("randomTickSpeed", "random_tick_speed"),
    ("snowAccumulationHeight", "max_snow_accumulation_height"),
    ("spawnRadius", "respawn_radius"),
];

/// The `data` compound of `game_rules.dat` for the `GameRules` of an old `level.dat`.
pub(super) fn upgrade(old: &NbtCompound) -> NbtCompound {
    let flag = |key: &str| old.get_string(key).map(|v| v == "true");
    let mut out = NbtCompound::new();
    for (from, to, invert) in BOOLEANS {
        if let Some(value) = flag(from) {
            out.put_bool(&format!("minecraft:{to}"), value != *invert);
        }
    }
    for (from, to) in INTEGERS {
        if let Some(value) = old.get_string(from).and_then(|v| v.parse::<i32>().ok()) {
            out.put_int(&format!("minecraft:{to}"), value);
        }
    }
    // `doFireTick` + `allowFireTicksAwayFromPlayer` -> a radius: 0 off, -1 everywhere, else around players
    if flag("doFireTick") == Some(false) {
        out.put("minecraft:fire_spread_radius_around_player", NbtTag::Int(0));
    } else if flag("allowFireTicksAwayFromPlayer") == Some(true) {
        out.put(
            "minecraft:fire_spread_radius_around_player",
            NbtTag::Int(-1),
        );
    }
    out
}
