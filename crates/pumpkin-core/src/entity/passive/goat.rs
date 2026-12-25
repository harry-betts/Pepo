mod ai;

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use pumpkin_data::BlockState;
use pumpkin_data::attributes::Attributes;
use pumpkin_data::data_component_impl::InstrumentImpl;
use pumpkin_data::entity::EntityType;
use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::sound::{Sound, SoundCategory};
use pumpkin_data::tag::{self, Taggable};
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector3::Vector3;
use pumpkin_util::random::{RandomImpl, legacy_rand::LegacyRand};
use rand::RngExt;

use crate::entity::{
    Entity, EntityBase,
    ageable::{AgeableData, AgeableMob},
    ai::brain::{Brain, memory::PackedMemories},
    custom_sound::CustomSound,
    item::ItemEntity,
    mob::{
        Mob, MobEntity,
        spawn::{EntitySpawnReason, SpawnGroupData},
    },
    passive::animal::Animal,
    player::Player,
};
use crate::world::World;

/// Vanilla chance of a screaming goat, at spawn and from non-screaming parents.
const SCREAMING_CHANCE: f64 = 0.02;
/// Vanilla chance of an adult goat spawning with one horn.
const ONE_HORN_CHANCE: f32 = 0.1;

pub struct GoatEntity {
    pub mob_entity: MobEntity,
    pub ageable_data: AgeableData,
    pub is_screaming: AtomicBool,
    pub has_left_horn: AtomicBool,
    pub has_right_horn: AtomicBool,
}

impl GoatEntity {
    pub fn new(entity: Entity) -> Arc<Self> {
        let mob_entity = MobEntity::new(entity);
        let goat = Self {
            mob_entity,
            ageable_data: AgeableData::default(),
            is_screaming: AtomicBool::new(false),
            has_left_horn: AtomicBool::new(true),
            has_right_horn: AtomicBool::new(true),
        };
        Arc::new(goat)
    }

    #[must_use]
    pub fn is_screaming(&self) -> bool {
        self.is_screaming.load(Ordering::Relaxed)
    }

    pub fn set_screaming(&self, screaming: bool) {
        self.is_screaming.store(screaming, Ordering::Relaxed);
        let entity = self.get_entity();
        entity.set_synced_data(
            pumpkin_data::tracked_data::goat::DATA_IS_SCREAMING_GOAT,
            screaming,
        );
    }

    #[must_use]
    pub fn has_left_horn(&self) -> bool {
        self.has_left_horn.load(Ordering::Relaxed)
    }

    pub fn set_has_left_horn(&self, has_horn: bool) {
        self.has_left_horn.store(has_horn, Ordering::Relaxed);
        let entity = self.get_entity();
        entity.set_synced_data(
            pumpkin_data::tracked_data::goat::DATA_HAS_LEFT_HORN,
            has_horn,
        );
    }

    #[must_use]
    pub fn has_right_horn(&self) -> bool {
        self.has_right_horn.load(Ordering::Relaxed)
    }

    pub fn set_has_right_horn(&self, has_horn: bool) {
        self.has_right_horn.store(has_horn, Ordering::Relaxed);
        let entity = self.get_entity();
        entity.set_synced_data(
            pumpkin_data::tracked_data::goat::DATA_HAS_RIGHT_HORN,
            has_horn,
        );
    }

    /// Vanilla `Goat.dropHorn`: an adult loses one of its horns, which drops as an item.
    pub fn drop_horn(&self) -> bool {
        if self.mob_entity.living_entity.is_baby() {
            return false;
        }
        let left = self.has_left_horn();
        let right = self.has_right_horn();
        if !left && !right {
            return false;
        }
        let drop_left = if !left {
            false
        } else if !right {
            true
        } else {
            self.get_random().random::<bool>()
        };
        if drop_left {
            self.set_has_left_horn(false);
        } else {
            self.set_has_right_horn(false);
        }

        let entity = self.get_entity();
        let world = entity.world.load_full();
        let mut random = self.get_random();
        let velocity = Vector3::new(
            f64::from(random.random_range(-0.2f32..0.2)),
            f64::from(random.random_range(0.3f32..0.7)),
            f64::from(random.random_range(-0.2f32..0.2)),
        );
        let item = ItemEntity::new_with_velocity(
            Entity::new(world.clone(), entity.pos.load(), &EntityType::ITEM),
            self.create_horn(),
            velocity,
            0,
        );
        world.spawn_entity(Arc::new(item));
        true
    }

    /// Vanilla `Goat.createHorn`: the instrument is fixed per goat, picked by its UUID.
    fn create_horn(&self) -> ItemStack {
        let bits = self.get_entity().entity_uuid.as_u128();
        let folded = (bits >> 64) as u64 ^ bits as u64;
        let hash = (folded >> 32) as i32 ^ folded as i32;
        let instruments = if self.is_screaming() {
            tag::Instrument::MINECRAFT_SCREAMING_GOAT_HORNS.names()
        } else {
            tag::Instrument::MINECRAFT_REGULAR_GOAT_HORNS.names()
        };
        let mut random = LegacyRand::from_seed(i64::from(hash) as u64);
        let name = instruments[random.next_bounded_i32(instruments.len() as i32) as usize];
        let name = name.strip_prefix("minecraft:").unwrap_or(name);
        let mut horn = ItemStack::new(1, &Item::GOAT_HORN);
        horn.set_data_component(InstrumentImpl {
            instrument: format!("minecraft:{name}").into(),
        });
        horn
    }

    /// The spawn rolls shared by both finalize paths: screaming, a missing horn and the cooldowns.
    fn roll_spawn_traits(&self) {
        let mut random = self.get_random();
        self.set_screaming(random.random::<f64>() < SCREAMING_CHANCE);
        self.mob_entity
            .with_brain(self, |brain| ai::init_memories(brain, self));
        self.apply_age_attributes();
        if !self.mob_entity.living_entity.is_baby() && random.random::<f32>() < ONE_HORN_CHANCE {
            if random.random::<bool>() {
                self.set_has_left_horn(false);
            } else {
                self.set_has_right_horn(false);
            }
        }
    }

    /// Vanilla `Goat.ageBoundaryReached`: babies hit half as hard.
    fn apply_age_attributes(&self) {
        let damage = if self.mob_entity.living_entity.is_baby() {
            1.0
        } else {
            2.0
        };
        self.mob_entity
            .living_entity
            .set_attribute_base(&Attributes::ATTACK_DAMAGE, damage);
    }
}

impl AgeableMob for GoatEntity {
    fn get_ageable_data(&self) -> &AgeableData {
        &self.ageable_data
    }

    fn age_boundary_reached(&self) {
        self.apply_age_attributes();
    }
}

impl CustomSound for GoatEntity {
    fn death_sound(&self) -> Option<Sound> {
        Some(if self.is_screaming() {
            Sound::EntityGoatScreamingDeath
        } else {
            Sound::EntityGoatDeath
        })
    }

    fn hurt_sound(&self) -> Option<Sound> {
        Some(if self.is_screaming() {
            Sound::EntityGoatScreamingHurt
        } else {
            Sound::EntityGoatHurt
        })
    }
}

impl Animal for GoatEntity {
    fn play_eating_sound(&self) {
        let sound = if self.is_screaming() {
            Sound::EntityGoatScreamingEat
        } else {
            Sound::EntityGoatEat
        };
        let pitch = 0.8 + self.get_random().random::<f32>() * 0.4;
        self.play_entity_sound(sound, 1.0, pitch);
    }

    fn is_food(&self, item_stack: &ItemStack) -> bool {
        item_stack.item.has_tag(&tag::Item::MINECRAFT_GOAT_FOOD)
    }

    /// Vanilla `Goat.getBreedOffspring`: a screaming parent, picked at random, passes it on.
    fn get_breed_offspring(&self, partner: &dyn EntityBase) -> Arc<dyn EntityBase> {
        let entity = self.get_entity();
        let baby = Self::new(Entity::new(
            entity.world.load_full(),
            entity.pos.load(),
            entity.entity_type,
        ));
        baby.mob_entity.with_brain(baby.as_ref(), |brain| {
            ai::init_memories(brain, baby.as_ref());
        });
        let mut random = self.get_random();
        let parent_screams = if random.random::<bool>() {
            self.is_screaming()
        } else {
            partner
                .cast_any()
                .downcast_ref::<Self>()
                .is_some_and(Self::is_screaming)
        };
        baby.set_screaming(parent_screams || random.random::<f64>() < SCREAMING_CHANCE);
        baby
    }
}

impl Mob for GoatEntity {
    fn calculate_fall_damage(&self, fall_distance: f64, damage_modifier: f32) -> i32 {
        self.mob_entity
            .living_entity
            .base_fall_damage(fall_distance, damage_modifier)
            - 10
    }

    fn make_brain(&self, packed: &PackedMemories) -> Brain {
        ai::make_brain(self, packed)
    }

    fn custom_server_ai_step(&self, _caller: &dyn EntityBase) {
        self.mob_entity.tick_brain(self);
        self.mob_entity.with_brain(self, |brain| {
            ai::update_activity(brain);
        });
    }

    fn finalize_spawn(
        &self,
        _world: &Arc<World>,
        _reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        let group_data = self.finalize_spawn_super(group_data);
        self.roll_spawn_traits();
        group_data
    }

    fn finalize_spawn_in_biome(&self, _biome: &'static pumpkin_data::chunk::Biome) {
        self.roll_spawn_traits();
    }

    fn get_max_head_rotation(&self) -> f32 {
        15.0
    }

    fn get_ambient_sound(&self) -> Option<Sound> {
        Some(if self.is_screaming() {
            Sound::EntityGoatScreamingAmbient
        } else {
            Sound::EntityGoatAmbient
        })
    }

    fn as_custom_sound(&self) -> Option<&dyn CustomSound> {
        Some(self)
    }

    fn mob_play_step_sound(&self, _pos: &BlockPos, _state: &BlockState) {
        self.play_entity_sound(Sound::EntityGoatStep, 0.15, 1.0);
    }

    fn as_ageable(&self) -> Option<&dyn AgeableMob> {
        Some(self)
    }

    fn as_animal(&self) -> Option<&dyn Animal> {
        Some(self)
    }

    fn mob_write_nbt(&self, nbt: &mut NbtCompound) {
        nbt.put_bool("IsScreamingGoat", self.is_screaming());
        nbt.put_bool("HasLeftHorn", self.has_left_horn());
        nbt.put_bool("HasRightHorn", self.has_right_horn());
    }

    fn mob_read_nbt(&self, nbt: &NbtCompound) {
        if let Some(screaming) = nbt.get_bool("IsScreamingGoat") {
            self.set_screaming(screaming);
        }
        if let Some(left) = nbt.get_bool("HasLeftHorn") {
            self.set_has_left_horn(left);
        }
        if let Some(right) = nbt.get_bool("HasRightHorn") {
            self.set_has_right_horn(right);
        }
    }

    fn get_mob_entity(&self) -> &MobEntity {
        &self.mob_entity
    }

    fn mob_init_data_tracker(&self) {
        let entity = self.get_entity();
        let is_baby = entity.age.load(Ordering::Relaxed) < 0;
        // Vanilla defaults: only sent once they change.
        entity
            .synched_data
            .define(pumpkin_data::tracked_data::goat::DATA_BABY_ID, false);
        entity.synched_data.define(
            pumpkin_data::tracked_data::goat::DATA_IS_SCREAMING_GOAT,
            false,
        );
        entity
            .synched_data
            .define(pumpkin_data::tracked_data::goat::DATA_HAS_LEFT_HORN, true);
        entity
            .synched_data
            .define(pumpkin_data::tracked_data::goat::DATA_HAS_RIGHT_HORN, true);
        if is_baby {
            entity.set_synced_data(pumpkin_data::tracked_data::goat::DATA_BABY_ID, true);
        }
        entity.set_synced_data(
            pumpkin_data::tracked_data::goat::DATA_IS_SCREAMING_GOAT,
            self.is_screaming(),
        );
        entity.set_synced_data(
            pumpkin_data::tracked_data::goat::DATA_HAS_LEFT_HORN,
            self.has_left_horn(),
        );
        entity.set_synced_data(
            pumpkin_data::tracked_data::goat::DATA_HAS_RIGHT_HORN,
            self.has_right_horn(),
        );
    }

    fn mob_interact(&self, player: &Arc<Player>, item_stack: &mut ItemStack) -> bool {
        let item = item_stack.get_item();
        if item == &Item::BUCKET && !self.is_baby() {
            let entity = self.get_entity();
            let world = entity.world.load();
            let sound = if self.is_screaming() {
                Sound::EntityGoatScreamingMilk
            } else {
                Sound::EntityGoatMilk
            };
            // vanilla `Goat.mobInteract`: `player.playSound(..)` (the other players hear it) and the bucket becomes a milk bucket
            world.play_sound_expect(player, sound, SoundCategory::Players, &player.position());
            crate::item::items::bucket::fill_bucket_stack(item_stack, player, &Item::MILK_BUCKET);
            return true;
        }

        self.animal_interact(player, item_stack)
    }
}
