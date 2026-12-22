use pumpkin_data::packet::serverbound::play::SET_GAME_RULE;
use pumpkin_macros::java_packet;

use crate::{
    ServerPacket,
    codec::var_int::VarInt,
    ser::{NetworkReadExt, NetworkReadSliceExt, ReadingError},
};
use pumpkin_util::version::JavaMinecraftVersion;

/// Vanilla's `minecraft:game_rule` registry in id order. Since 26.4.1 the packet names a rule by this id.
const GAME_RULE_REGISTRY: [&str; 59] = [
    "advance_time",
    "advance_weather",
    "allow_entering_nether_using_portals",
    "block_drops",
    "block_explosion_drop_decay",
    "command_blocks_work",
    "command_block_output",
    "drowning_damage",
    "elytra_movement_check",
    "ender_pearls_vanish_on_death",
    "entity_drops",
    "fall_damage",
    "fire_damage",
    "fire_spread_radius_around_player",
    "forgive_dead_players",
    "freeze_damage",
    "global_sound_events",
    "immediate_respawn",
    "keep_inventory",
    "lava_source_conversion",
    "limited_crafting",
    "locator_bar",
    "log_admin_commands",
    "max_block_modifications",
    "max_command_forks",
    "max_command_sequence_length",
    "max_entity_cramming",
    "max_minecart_speed",
    "max_snow_accumulation_height",
    "mob_drops",
    "mob_explosion_drop_decay",
    "mob_griefing",
    "natural_health_regeneration",
    "player_movement_check",
    "players_nether_portal_creative_delay",
    "players_nether_portal_default_delay",
    "players_sleeping_percentage",
    "projectiles_can_break_blocks",
    "pvp",
    "raids",
    "random_tick_speed",
    "reduced_debug_info",
    "respawn_radius",
    "send_command_feedback",
    "show_advancement_messages",
    "show_death_messages",
    "spawner_blocks_work",
    "spawn_mobs",
    "spawn_monsters",
    "spawn_patrols",
    "spawn_phantoms",
    "spawn_wandering_traders",
    "spawn_wardens",
    "spectators_generate_chunks",
    "spread_vines",
    "tnt_explodes",
    "tnt_explosion_drop_decay",
    "universal_anger",
    "water_source_conversion",
];

pub struct GameRuleEntry<'a> {
    pub game_rule_key: &'a str,
    pub value: &'a str,
}

#[java_packet(SET_GAME_RULE)]
pub struct SSetGameRule<'a> {
    pub entries: Vec<GameRuleEntry<'a>>,
}

impl<'a> ServerPacket<'a> for SSetGameRule<'a> {
    fn read(bytebuf: &mut &'a [u8], version: &JavaMinecraftVersion) -> Result<Self, ReadingError> {
        let count = bytebuf.get_var_int()?.0 as usize;
        // Vanilla puts no limit on this count, so only the pre-allocation is capped.
        let mut entries =
            Vec::with_capacity(count.min(pumpkin_data::game_rules::GameRule::all().len()));
        for _ in 0..count {
            let game_rule_key = if *version >= JavaMinecraftVersion::V_26_4_1 {
                let id = bytebuf.get_var_int()?.0;
                usize::try_from(id)
                    .ok()
                    .and_then(|id| GAME_RULE_REGISTRY.get(id).copied())
                    .ok_or_else(|| ReadingError::Message(format!("unknown game rule id {id}")))?
            } else {
                bytebuf.get_str_borrowed()?
            };
            let value = bytebuf.get_str_borrowed()?;
            entries.push(GameRuleEntry {
                game_rule_key,
                value,
            });
        }
        Ok(Self { entries })
    }
}

impl crate::ClientPacket for SSetGameRule<'_> {
    fn write_packet_data(
        &self,
        mut write: impl std::io::Write,
        version: &JavaMinecraftVersion,
    ) -> Result<(), crate::ser::WritingError> {
        use crate::ser::NetworkWriteExt;
        write.write_var_int(&VarInt(self.entries.len() as i32))?;
        for entry in &self.entries {
            if *version >= JavaMinecraftVersion::V_26_4_1 {
                let key = entry.game_rule_key.trim_start_matches("minecraft:");
                let id = GAME_RULE_REGISTRY
                    .iter()
                    .position(|name| *name == key)
                    .ok_or_else(|| {
                        crate::ser::WritingError::Message(format!("unknown game rule {key}"))
                    })?;
                write.write_var_int(&VarInt(id as i32))?;
            } else {
                write.write_string(entry.game_rule_key)?;
            }
            write.write_string(entry.value)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ClientPacket;

    #[test]
    fn registry_names_are_the_server_game_rules() {
        let mut ours: Vec<String> = pumpkin_data::game_rules::GameRule::all()
            .iter()
            .map(ToString::to_string)
            .collect();
        ours.sort();
        let mut vanilla = GAME_RULE_REGISTRY.map(str::to_string).to_vec();
        vanilla.sort();
        assert_eq!(ours, vanilla);
    }

    #[test]
    fn both_wire_forms_round_trip() {
        let packet = SSetGameRule {
            entries: vec![GameRuleEntry {
                game_rule_key: "keep_inventory",
                value: "true",
            }],
        };
        for version in [JavaMinecraftVersion::V_26_4, JavaMinecraftVersion::V_26_4_1] {
            let mut bytes = Vec::new();
            packet
                .write_packet_data(&mut bytes, &version)
                .expect("writes");
            let read = SSetGameRule::read(&mut bytes.as_slice(), &version).expect("reads");
            assert_eq!(read.entries[0].game_rule_key, "keep_inventory");
            assert_eq!(read.entries[0].value, "true");
        }
    }
}
