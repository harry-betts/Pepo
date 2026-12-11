use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

use pumpkin_data::damage::DamageType;
use pumpkin_data::entity::EntityStatus;
use pumpkin_protocol::bedrock::server::ActorEventID;

use crate::{
    entity::{Entity, EntityBase, projectile::owner::EntityReference},
    server::Server,
};

pub struct EvokerFangsEntity {
    pub entity: Entity,
    pub warmup_delay_ticks: AtomicI32,
    pub life_ticks: AtomicI32,
    pub owner: EntityReference,
    pub sent_spike_event: AtomicBool,
}

impl EvokerFangsEntity {
    #[must_use]
    pub fn new(entity: Entity, warmup_ticks: u32, yaw: f32, owner: Option<&Entity>) -> Self {
        // vanilla `EvokerFangs(level, x, y, z, yaw, ...)`: `setYRot(yaw * (180F / (float)Math.PI))`, the caller passes radians
        entity.set_rotation(yaw * 57.295_776, 0.0);
        Self {
            entity,
            warmup_delay_ticks: AtomicI32::new(warmup_ticks as i32),
            life_ticks: AtomicI32::new(22),
            owner: EntityReference::new(owner),
            sent_spike_event: AtomicBool::new(false),
        }
    }
}

impl EntityBase for EvokerFangsEntity {
    fn write_custom_nbt(&self, nbt: &mut pumpkin_nbt::compound::NbtCompound) {
        nbt.put_int("Warmup", self.warmup_delay_ticks.load(Ordering::Relaxed));
        self.owner.write_nbt(nbt, "Owner");
    }

    fn read_custom_nbt(&self, nbt: &pumpkin_nbt::compound::NbtCompound) {
        if let Some(warmup) = nbt.get_int("Warmup") {
            self.warmup_delay_ticks.store(warmup, Ordering::Relaxed);
        }
        self.owner.read_nbt(nbt, "Owner");
    }

    fn remove_custom_nbt(&self, removed: &[Box<str>]) {
        if removed.iter().any(|key| &**key == "Owner") {
            self.owner.clear();
        }
    }

    fn tick(&self, _caller: &dyn EntityBase, _server: &Server) {
        let entity = &self.entity;
        let world = entity.world.load();

        let warmup = self.warmup_delay_ticks.fetch_sub(1, Ordering::Relaxed) - 1;
        if warmup < 0 {
            if warmup == -8 {
                let bb = entity.bounding_box.load().expand(0.2, 0.0, 0.2);
                let mut candidates = world.get_entities_at_box(&bb);
                // Players are not in the entity index.
                candidates.extend(
                    world
                        .get_players_at_box(&bb)
                        .into_iter()
                        .map(|player| player as std::sync::Arc<dyn EntityBase>),
                );

                let owner = self.owner.get(&world);

                for cand in candidates {
                    let cand_ent = cand.get_entity();
                    if self.owner.matches(cand_ent)
                        // Vanilla `dealDamageTo`: allies of the owner are spared
                        || owner
                            .as_deref()
                            .is_some_and(|owner| owner.considers_entity_as_ally(cand.as_ref()))
                    {
                        continue;
                    }

                    if cand_ent.entity_id != entity.entity_id && cand.get_living_entity().is_some()
                    {
                        let damage_type = if owner.is_some() {
                            DamageType::INDIRECT_MAGIC
                        } else {
                            DamageType::MAGIC
                        };
                        let damaged = cand.damage_with_context(
                            cand.as_ref(),
                            6.0,
                            damage_type,
                            owner.as_ref().map(|_| entity.pos.load()),
                            // vanilla `EvokerFangs.dealDamageTo`: no owner -> `magic()` (no direct entity), an owner -> `indirectMagic(fangs, owner)`
                            owner.as_ref().map(|_| entity as &dyn EntityBase),
                            owner.as_deref(),
                        );
                        if damaged && let Some(owner) = owner.as_deref() {
                            crate::enchantment::EnchantmentHelper::do_post_attack_effects(
                                cand.as_ref(),
                                Some(owner),
                                Some(self),
                                DamageType::INDIRECT_MAGIC,
                            );
                        }
                    }
                }
            }

            if !self.sent_spike_event.swap(true, Ordering::SeqCst) {
                world.send_entity_status(
                    entity,
                    EntityStatus::StartAttacking,
                    ActorEventID::StartAttacking,
                );
                // vanilla plays the attack sound client side on entity event 4 (`EvokerFangs.handleEntityEvent`)
            }

            let life = self.life_ticks.fetch_sub(1, Ordering::Relaxed) - 1;
            if life < 0 {
                entity.remove();
            }
        }
    }

    fn get_entity(&self) -> &Entity {
        &self.entity
    }

    fn get_living_entity(&self) -> Option<&crate::entity::living::LivingEntity> {
        None
    }

    fn cast_any(&self) -> &dyn std::any::Any {
        self
    }
}
