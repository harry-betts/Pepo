use crate::block::entities::BlockEntity;
use crate::entity::EntityBase;
use crate::entity::ai::brain::memory::types;
use crate::world::World;
use crossbeam::atomic::AtomicCell;
use pumpkin_data::block_properties::HorizontalFacing;
use pumpkin_data::effect::StatusEffect;
use pumpkin_data::potion::Effect;
use pumpkin_data::sound::{Sound, SoundCategory};
use pumpkin_data::tag::Taggable;
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_util::math::boundingbox::BoundingBox;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector3::Vector3;
use std::any::Any;
use std::sync::{Arc, Mutex};

const SEARCH_RADIUS: f64 = 48.0;
const HEAR_BELL_RADIUS: f64 = 32.0;
const MIN_TICKS_BETWEEN_SEARCHES: i64 = 60;
const GLOW_DURATION: i32 = 60;

pub struct BellBlockEntity {
    pub position: BlockPos,
    pub last_side_hit: AtomicCell<Option<HorizontalFacing>>,
    pub ring_ticks: AtomicCell<i32>,
    pub ringing: AtomicCell<bool>,
    resonating: AtomicCell<bool>,
    resonate_time: AtomicCell<i32>,
    /// A ring happened since the last tick: refresh `nearby` (vanilla `triggerEvent` -> `updateEntities`).
    pending_search: AtomicCell<bool>,
    last_ring_timestamp: AtomicCell<i64>,
    nearby: Mutex<Option<Vec<Arc<dyn EntityBase>>>>,
}

impl BellBlockEntity {
    pub const ID: &'static str = "minecraft:bell";
    #[must_use]
    pub const fn new(position: BlockPos) -> Self {
        Self {
            position,
            last_side_hit: AtomicCell::new(None),
            ring_ticks: AtomicCell::new(0),
            resonate_time: AtomicCell::new(0),
            resonating: AtomicCell::new(false),
            ringing: AtomicCell::new(false),
            pending_search: AtomicCell::new(false),
            last_ring_timestamp: AtomicCell::new(0),
            nearby: Mutex::new(None),
        }
    }
    pub fn activate(&self, direction: HorizontalFacing) {
        self.last_side_hit.store(Some(direction));
        if self.ringing.load() {
            self.ring_ticks.store(0);
        } else {
            self.ringing.store(true);
        }
        self.resonate_time.store(0);
        self.pending_search.store(true);
    }

    /// Vanilla `updateEntities`: every living entity within 48 blocks (re-searched at most every 60 ticks); those within
    /// 32 blocks remember hearing the bell.
    fn update_entities(&self, world: &Arc<World>) {
        let now = world.get_world_age();
        let mut nearby = self
            .nearby
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if now <= self.last_ring_timestamp.load() + MIN_TICKS_BETWEEN_SEARCHES && nearby.is_some() {
            // Vanilla keeps the cached list but still notifies it below.
        } else {
            self.last_ring_timestamp.store(now);
            let center = self.position.to_centered_f64();
            let area = BoundingBox::new(
                Vector3::new(
                    f64::from(self.position.0.x) - SEARCH_RADIUS,
                    f64::from(self.position.0.y) - SEARCH_RADIUS,
                    f64::from(self.position.0.z) - SEARCH_RADIUS,
                ),
                Vector3::new(
                    f64::from(self.position.0.x) + 1.0 + SEARCH_RADIUS,
                    f64::from(self.position.0.y) + 1.0 + SEARCH_RADIUS,
                    f64::from(self.position.0.z) + 1.0 + SEARCH_RADIUS,
                ),
            );
            let _ = center;
            *nearby = Some(
                world
                    .get_entities_at_box(&area)
                    .into_iter()
                    .filter(|e| e.get_living_entity().is_some())
                    .collect(),
            );
        }
        if let Some(list) = nearby.as_ref() {
            for entity in list {
                if !self.alive_within(entity.as_ref(), HEAR_BELL_RADIUS) {
                    continue;
                }
                if let Some(mob) = entity.get_mob() {
                    mob.get_mob_entity()
                        .with_brain(mob, |brain| brain.set(types::HEARD_BELL_TIME, now));
                }
            }
        }
    }

    fn alive_within(&self, entity: &dyn EntityBase, radius: f64) -> bool {
        let base = entity.get_entity();
        base.is_alive()
            && !base.is_removed()
            && base
                .pos
                .load()
                .squared_distance_to_vec(&self.position.to_centered_f64())
                < radius * radius
    }

    fn is_raider(entity: &dyn EntityBase) -> bool {
        entity
            .get_entity()
            .entity_type
            .has_tag(&pumpkin_data::tag::EntityType::MINECRAFT_RAIDERS)
    }

    pub fn raiders_hear_bell(&self) -> bool {
        self.nearby
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .is_some_and(|list| {
                list.iter().any(|e| {
                    self.alive_within(e.as_ref(), HEAR_BELL_RADIUS) && Self::is_raider(e.as_ref())
                })
            })
    }

    /// Vanilla `makeRaidersGlow`: raiders within 48 blocks glow for 60 ticks.
    fn make_raiders_glow(&self) {
        let list = self
            .nearby
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
            .unwrap_or_default();
        for entity in list {
            if self.alive_within(entity.as_ref(), SEARCH_RADIUS)
                && Self::is_raider(entity.as_ref())
                && let Some(living) = entity.get_living_entity()
            {
                living.add_effect(Effect {
                    effect_type: &StatusEffect::GLOWING,
                    duration: GLOW_DURATION,
                    amplifier: 0,
                    ambient: false,
                    show_particles: true,
                    show_icon: true,
                    blend: false,
                });
            }
        }
    }
}

impl BlockEntity for BellBlockEntity {
    fn write_nbt(&self, _nbt: &mut NbtCompound) {}

    fn from_nbt(_nbt: &NbtCompound, position: BlockPos) -> Self
    where
        Self: Sized,
    {
        Self::new(position)
    }

    fn tick(&self, world: &Arc<World>) {
        if self.pending_search.swap(false) {
            self.update_entities(world);
        }
        if self.ringing.load() {
            self.ring_ticks.fetch_add(1);
        }
        if self.ring_ticks.load() >= 50 {
            self.ringing.store(false);
            self.ring_ticks.store(0);
        }
        if self.ring_ticks.load() >= 5 && self.resonate_time.load() == 0 && self.raiders_hear_bell()
        {
            self.resonating.store(true);
            world.play_sound_fine(
                Sound::BlockBellResonate,
                SoundCategory::Blocks,
                &self.position.to_centered_f64(),
                1.0,
                1.0,
            );
        }

        if self.resonating.load() {
            if self.resonate_time.load() < 40 {
                self.resonate_time.fetch_add(1);
            } else {
                self.make_raiders_glow();
                self.resonating.store(false);
            }
        }
    }

    fn resource_location(&self) -> &'static str {
        Self::ID
    }

    fn get_position(&self) -> BlockPos {
        self.position
    }

    fn bedrock_block_actor_data(
        &self,
        _state_id: pumpkin_data::BlockStateId,
    ) -> Option<NbtCompound> {
        let direction = match self.last_side_hit.load() {
            Some(HorizontalFacing::South) => 0,
            Some(HorizontalFacing::West) => 1,
            Some(HorizontalFacing::North) => 2,
            Some(HorizontalFacing::East) => 3,
            None => 255,
        };
        Some(
            super::bedrock::BedrockBlockActorBuilder::new("Bell", self.position)
                .movable(false)
                .put_bool("Ringing", self.ringing.load())
                .put_int("Ticks", self.ring_ticks.load())
                .put_int("Direction", direction)
                .finish(),
        )
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
