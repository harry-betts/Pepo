use std::sync::atomic::Ordering;
use std::sync::{Arc, Weak};

use pumpkin_data::damage::DamageType;
use pumpkin_data::effect::StatusEffect;
use pumpkin_data::potion::Effect;
use pumpkin_data::sound::Sound;
use pumpkin_protocol::java::client::play::{CGameEvent, GameEvent};
use pumpkin_util::GameMode;

use crate::entity::custom_sound::CustomSound;
use crate::entity::mob::guardian::{self, GuardianState};
use crate::entity::{
    Entity, EntityBase,
    mob::{Mob, MobEntity},
};
use crate::world::World;

const EFFECT_INTERVAL: i32 = 1200;

pub struct ElderGuardianEntity {
    pub mob_entity: MobEntity,
    pub(crate) state: GuardianState,
}

impl ElderGuardianEntity {
    pub fn new(entity: Entity) -> Arc<Self> {
        let mut mob_entity = MobEntity::new(entity);
        guardian::initialize_guardian_movement(&mut mob_entity);
        let elder = Self {
            mob_entity,
            state: GuardianState::default(),
        };
        let mob_arc = Arc::new(elder);
        let mob_weak: Weak<dyn Mob> = {
            let mob_arc: Arc<dyn Mob> = mob_arc.clone();
            Arc::downgrade(&mob_arc)
        };

        guardian::register_guardian_goals(&mob_arc.mob_entity, mob_weak, true);

        mob_arc
    }
}

impl CustomSound for ElderGuardianEntity {
    fn hurt_sound(&self) -> Option<Sound> {
        Some(
            if self.get_entity().touching_water.load(Ordering::Relaxed) {
                Sound::EntityElderGuardianHurt
            } else {
                Sound::EntityElderGuardianHurtLand
            },
        )
    }

    fn death_sound(&self) -> Option<Sound> {
        Some(
            if self.get_entity().touching_water.load(Ordering::Relaxed) {
                Sound::EntityElderGuardianDeath
            } else {
                Sound::EntityElderGuardianDeathLand
            },
        )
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
        guardian::flop_on_land(entity);
        if self.state.beam.load(Ordering::Relaxed) {
            entity.yaw.store(entity.head_yaw.load());
        }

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

    fn as_custom_sound(&self) -> Option<&dyn CustomSound> {
        Some(self)
    }

    fn get_ambient_sound_interval(&self) -> i32 {
        160
    }

    fn get_max_look_pitch_change(&self) -> f32 {
        180.0
    }

    fn check_spawn_obstruction(&self, world: &World) -> bool {
        world.is_unobstructed(self.get_entity())
    }

    fn travel_in_water(&self, caller: &dyn EntityBase, _gravity: f64, _falling: bool) {
        guardian::travel_in_water(self, caller, &self.state);
    }

    fn post_tick(&self) {
        let entity = &self.mob_entity.living_entity.entity;
        if entity.is_alive() && entity.touching_water.load(Ordering::Relaxed) {
            entity.set_air_supply(300);
        }
    }

    fn on_damage_with_context(
        &self,
        damage_type: DamageType,
        source: Option<&dyn EntityBase>,
        _cause: Option<&dyn EntityBase>,
    ) -> bool {
        guardian::guardian_hurt(self, &self.state, damage_type, source);
        true
    }
}
