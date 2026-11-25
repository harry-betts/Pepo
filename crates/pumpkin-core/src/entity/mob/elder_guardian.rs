use std::sync::atomic::Ordering;
use std::sync::{Arc, Weak};

use pumpkin_data::damage::DamageType;
use pumpkin_data::effect::StatusEffect;
use pumpkin_data::entity::EntityType;
use pumpkin_data::potion::Effect;
use pumpkin_data::sound::Sound;
use pumpkin_protocol::java::client::play::{CGameEvent, GameEvent};
use pumpkin_util::GameMode;

use crate::entity::ai::behavior::hunting;
use crate::entity::mob::guardian::GUARDIAN_HUNTS;
use crate::entity::{
    Entity, EntityBase,
    ai::goal::{
        look_around::RandomLookAroundGoal, look_at_entity::LookAtEntityGoal, swim::SwimGoal,
        wander_around::WanderAroundGoal,
    },
    mob::{Mob, MobEntity},
};

const EFFECT_INTERVAL: i32 = 1200;

pub struct ElderGuardianEntity {
    pub mob_entity: MobEntity,
}

impl ElderGuardianEntity {
    pub fn new(entity: Entity) -> Arc<Self> {
        let mob_entity = MobEntity::new(entity);
        let guardian = Self { mob_entity };
        let mob_arc = Arc::new(guardian);
        let mob_weak: Weak<dyn Mob> = {
            let mob_arc: Arc<dyn Mob> = mob_arc.clone();
            Arc::downgrade(&mob_arc)
        };

        {
            let goal_selector = &mob_arc.mob_entity.goals_selector;

            goal_selector.add_goal(0, Box::new(SwimGoal::default()));
            goal_selector.add_goal(
                3,
                Box::new(crate::entity::ai::goal::guardian_attack::GuardianAttackGoal::new(true)),
            );
            goal_selector.add_goal(4, Box::new(WanderAroundGoal::new(1.0)));
            goal_selector.add_goal(
                5,
                LookAtEntityGoal::with_default(mob_weak.clone(), &EntityType::PLAYER, 8.0),
            );
            goal_selector.add_goal(6, Box::new(RandomLookAroundGoal::default()));

            let target_selector = &mob_arc.mob_entity.target_selector;
            hunting::apply(target_selector, &mob_arc.mob_entity, GUARDIAN_HUNTS);
        };

        mob_arc
    }
}

impl Mob for ElderGuardianEntity {
    fn get_mob_entity(&self) -> &MobEntity {
        &self.mob_entity
    }

    /// Vanilla `ElderGuardian.getAmbientSound`: the land variant out of water.
    fn get_ambient_sound(&self) -> Option<Sound> {
        Some(
            if self
                .mob_entity
                .living_entity
                .entity
                .touching_water
                .load(Ordering::Relaxed)
            {
                Sound::EntityElderGuardianAmbient
            } else {
                Sound::EntityElderGuardianAmbientLand
            },
        )
    }

    fn custom_server_ai_step(&self, caller: &dyn EntityBase) {
        let entity = &self.mob_entity.living_entity.entity;
        if !entity.is_alive() {
            return;
        }
        crate::entity::mob::guardian::flop_on_land(entity);

        // vanilla `ElderGuardian.customServerAiStep`: `MobEffectUtil.addEffectToPlayersAround` (survival / adventure players within
        // 50 blocks that are not allied, lack the effect, have a lower amplifier or less than 1200 ticks left)
        if (entity.tick_count.load(Ordering::Relaxed) + entity.entity_id) % EFFECT_INTERVAL == 0 {
            let pos = entity.pos.load();
            let world = entity.world.load();
            let players = world.get_nearby_players(pos, 50.0);
            let appearance = CGameEvent::new(
                GameEvent::PlayElderGuardianMobAppearance,
                if entity.is_silent() { 0.0 } else { 1.0 },
            );

            for player in players {
                if !matches!(
                    player.gamemode.load(),
                    GameMode::Survival | GameMode::Adventure
                ) || caller.is_allied_to(&*player)
                {
                    continue;
                }
                let applies = player
                    .living_entity
                    .get_effect(&StatusEffect::MINING_FATIGUE)
                    .is_none_or(|existing| {
                        existing.amplifier < 2 || existing.duration <= EFFECT_INTERVAL - 1
                    });
                if !applies {
                    continue;
                }
                player.living_entity.add_effect(Effect {
                    effect_type: &StatusEffect::MINING_FATIGUE,
                    duration: 6000,
                    amplifier: 2,
                    ambient: false,
                    show_particles: true,
                    show_icon: true,
                    blend: false,
                });
                player.try_send_client_packet(&appearance);
            }
        }
        if !self.mob_entity.has_position_target() {
            self.mob_entity.set_home_to(entity.block_pos.load(), 16);
        }
    }

    fn on_damage(&self, _damage_type: DamageType, source: Option<&dyn EntityBase>) {
        if let Some(src) = source
            && let Some(living) = src.get_living_entity()
        {
            let _ = living.damage(src, 2.0, DamageType::THORNS);
        }
    }
}
