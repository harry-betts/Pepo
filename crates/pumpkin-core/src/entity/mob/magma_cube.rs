use std::sync::Arc;
use std::sync::atomic::Ordering;

use pumpkin_data::{attributes::Attributes, sound::Sound};

use crate::entity::{
    Entity, EntityBase,
    custom_sound::CustomSound,
    mob::{Mob, MobEntity, slime::SlimeEntity},
};

pub struct MagmaCubeEntity {
    pub slime: Arc<SlimeEntity>,
}

impl MagmaCubeEntity {
    pub fn new(entity: Entity) -> Arc<Self> {
        let slime = SlimeEntity::new(entity);
        let size = slime.get_size();
        {
            let mut attributes = slime
                .get_mob_entity()
                .living_entity
                .attributes
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(damage) = attributes.get_mut(&Attributes::ATTACK_DAMAGE.id) {
                damage.base_value = (size + 2) as f64;
                damage.dirty.store(true, Ordering::Relaxed);
            }
            if let Some(armor) = attributes.get_mut(&Attributes::ARMOR.id) {
                armor.base_value = (size * 3) as f64;
                armor.dirty.store(true, Ordering::Relaxed);
            }
        }
        Arc::new(Self { slime })
    }
}

impl CustomSound for MagmaCubeEntity {
    fn sound_volume(&self) -> f32 {
        0.4 * self.slime.get_size() as f32
    }

    fn death_sound(&self) -> Option<Sound> {
        let size = self.slime.get_size();
        Some(if size == 1 {
            Sound::EntityMagmaCubeDeathSmall
        } else {
            Sound::EntityMagmaCubeDeath
        })
    }
    fn hurt_sound(&self) -> Option<Sound> {
        let size = self.slime.get_size();
        Some(if size == 1 {
            Sound::EntityMagmaCubeHurtSmall
        } else {
            Sound::EntityMagmaCubeHurt
        })
    }
}

impl Mob for MagmaCubeEntity {
    fn finalize_spawn(
        &self,
        world: &Arc<crate::world::World>,
        _reason: crate::entity::mob::spawn::EntitySpawnReason,
        group_data: Option<crate::entity::mob::spawn::SpawnGroupData>,
    ) -> Option<crate::entity::mob::spawn::SpawnGroupData> {
        self.slime.randomize_size();
        // `set_size` applies slime attribute values; restore the magma cube ones.
        let size = self.slime.get_size();
        {
            let mut attributes = self
                .slime
                .get_mob_entity()
                .living_entity
                .attributes
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(damage) = attributes.get_mut(&Attributes::ATTACK_DAMAGE.id) {
                damage.base_value = f64::from(size + 2);
                damage.dirty.store(true, Ordering::Relaxed);
            }
            if let Some(armor) = attributes.get_mut(&Attributes::ARMOR.id) {
                armor.base_value = f64::from(size * 3);
                armor.dirty.store(true, Ordering::Relaxed);
            }
        }
        self.default_finalize_spawn(world, group_data)
    }

    fn xp_reward(&self) -> u32 {
        self.slime.xp_reward()
    }

    fn get_mob_entity(&self) -> &MobEntity {
        self.slime.get_mob_entity()
    }

    fn mob_passenger_attachment_point(
        &self,
        passenger: &dyn crate::entity::EntityBase,
        index: usize,
    ) -> Option<pumpkin_util::math::vector3::Vector3<f64>> {
        self.slime.mob_passenger_attachment_point(passenger, index)
    }

    fn mob_metadata(&self) -> Option<crate::entity::mob::MobMetadata> {
        self.slime.mob_metadata()
    }

    fn as_custom_sound(&self) -> Option<&dyn CustomSound> {
        Some(self)
    }

    /// Vanilla `MagmaCube.jumpFromGround`: bigger cubes jump higher.
    fn on_jump_from_ground(&self) {
        let entity = &self.slime.get_mob_entity().living_entity.entity;
        let velocity = entity.velocity.load();
        entity
            .velocity
            .store(pumpkin_util::math::vector3::Vector3::new(
                velocity.x,
                velocity.y + f64::from(self.slime.get_size() as f32 * 0.1),
                velocity.z,
            ));
    }

    fn mob_tick(&self, caller: &dyn EntityBase) {
        self.slime.mob_tick(caller);
    }

    fn mob_write_nbt(&self, nbt: &mut pumpkin_nbt::compound::NbtCompound) {
        self.slime.mob_write_nbt(nbt);
    }

    fn mob_read_nbt(&self, nbt: &pumpkin_nbt::compound::NbtCompound) {
        self.slime.mob_read_nbt(nbt);
        // `set_size` applies slime attribute values; restore the magma cube ones.
        let size = self.slime.get_size();
        let mut attributes = self
            .slime
            .get_mob_entity()
            .living_entity
            .attributes
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(damage) = attributes.get_mut(&Attributes::ATTACK_DAMAGE.id) {
            damage.base_value = f64::from(size + 2);
            damage.dirty.store(true, Ordering::Relaxed);
        }
        if let Some(armor) = attributes.get_mut(&Attributes::ARMOR.id) {
            armor.base_value = f64::from(size * 3);
            armor.dirty.store(true, Ordering::Relaxed);
        }
    }

    fn post_tick(&self) {
        self.slime.post_tick();
    }

    fn mob_receives_player_touch(&self) -> bool {
        true
    }

    fn mob_player_collision(&self, player: &Arc<crate::entity::player::Player>) {
        self.slime.deal_damage(player);
    }
}
