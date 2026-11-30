use crate::entity::effect::MobEffect;
use crate::entity::living::LivingEntity;

pub struct RaidOmenMobEffect;

impl MobEffect for RaidOmenMobEffect {
    fn should_apply_effect_tick(&self, duration: i32, _amplifier: u8) -> bool {
        duration == 1
    }

    fn apply_effect_tick(&self, living: &LivingEntity, amplifier: u8) {
        let world = living.entity.world.load();
        if !world.dimension.can_start_raid {
            return;
        }
        if let Some(entity) = world.get_entity_by_id(living.entity.entity_id)
            && let Some(player) = entity.get_player()
            && !player.is_spectator()
        {
            // vanilla `RaidOmenMobEffect`: only the position stored when Bad Omen turned into Raid Omen starts a raid (a Raid
            // Omen given by `/effect` has none, so it ends without a raid)
            let Some(raid_pos) = player.get_raid_omen_position() else {
                return;
            };
            let mut raids = world
                .raids
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            // vanilla `Raid.absorbRaidOmen`: the level grows by the Raid Omen amplifier plus one, and the trigger
            // statistic is only awarded while no wave has spawned yet
            let raid_id = raids.create_or_extend_raid(raid_pos, &world, Some(i32::from(amplifier)));
            let first_wave_spawned = raid_id
                .and_then(|id| raids.get(id))
                .is_some_and(|raid| raid.groups_spawned > 0);
            if raid_id.is_some() && !first_wave_spawned {
                player.increment_stat(
                    pumpkin_data::statistic::StatisticCategory::Custom,
                    pumpkin_data::statistic::CustomStatistic::RaidTrigger as i32,
                    1,
                );
            }
            player.clear_raid_omen_position();
        }
    }
}
