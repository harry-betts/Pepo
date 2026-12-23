use super::BlockEntity;
use crate::entity::mob::Mob;
use crate::world::World;
use pumpkin_data::HorizontalFacingExt as _;
use pumpkin_data::block_properties::BeeNestLikeProperties;
use pumpkin_data::sound::{Sound, SoundCategory};
use pumpkin_data::tag::Taggable as _;
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_nbt::tag::NbtTag;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector3::Vector3;
use pumpkin_world::world::BlockFlags;
use std::sync::{Arc, Mutex};
use uuid::Uuid;

/// Vanilla `BeehiveBlockEntity.BeeReleaseStatus`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BeeReleaseStatus {
    HoneyDelivered,
    BeeReleased,
    Emergency,
}

const MAX_OCCUPANTS: usize = 3;
const MIN_OCCUPATION_TICKS_NECTAR: i32 = 2400;
const MIN_OCCUPATION_TICKS_NECTARLESS: i32 = 600;
const IGNORED_BEE_TAGS: [&str; 7] = [
    "Air",
    "drowned",
    "FallDistance",
    "fall_distance",
    "Brain",
    "Passengers",
    "Leash",
];

pub struct BeehiveBlockEntity {
    pub position: BlockPos,
    pub bees: Mutex<Option<Vec<NbtTag>>>,
    pub flower_pos: Mutex<Option<BlockPos>>,
}

impl BlockEntity for BeehiveBlockEntity {
    fn resource_location(&self) -> &'static str {
        Self::ID
    }

    fn get_position(&self) -> BlockPos {
        self.position
    }

    fn from_nbt(nbt: &pumpkin_nbt::compound::NbtCompound, position: BlockPos) -> Self
    where
        Self: Sized,
    {
        let bees = nbt
            .get_list("bees")
            .or_else(|| nbt.get_list("Bees"))
            .map(<[_]>::to_vec);
        let flower_pos = nbt
            .get_int_array("flower_pos")
            .and_then(|arr| (arr.len() == 3).then(|| BlockPos::new(arr[0], arr[1], arr[2])))
            .or_else(|| {
                nbt.get_compound("flower_pos")
                    .or_else(|| nbt.get_compound("FlowerPos"))
                    .map(|c| {
                        BlockPos::new(
                            c.get_int("X").or_else(|| c.get_int("x")).unwrap_or(0),
                            c.get_int("Y").or_else(|| c.get_int("y")).unwrap_or(0),
                            c.get_int("Z").or_else(|| c.get_int("z")).unwrap_or(0),
                        )
                    })
            });
        Self {
            position,
            bees: Mutex::new(bees),
            flower_pos: Mutex::new(flower_pos),
        }
    }

    /// Vanilla `BeehiveBlockEntity.serverTick` / `tickOccupants`: occupants age and leave once past their minimum time
    /// (unless bees stay in the hive, or the front is blocked).
    fn tick(&self, world: &Arc<World>) {
        // Only the lock-protected list is touched here; world access happens after it is released.
        let stay = world.bees_stay_in_hive(&self.position);
        let mut due: Vec<(NbtCompound, i32)> = Vec::new();
        let mut released_idx: Vec<usize> = Vec::new();
        {
            let mut guard = self
                .bees
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(bees) = guard.as_mut() else {
                return;
            };
            if bees.is_empty() {
                return;
            }
            for (i, bee) in bees.iter_mut().enumerate() {
                let NbtTag::Compound(c) = bee else {
                    continue;
                };
                let ticks = c.get_int("ticks_in_hive").unwrap_or(0);
                let min = c.get_int("min_ticks_in_hive").unwrap_or(0);
                c.put_int("ticks_in_hive", ticks.saturating_add(1));
                if ticks > min
                    && !stay
                    && let Some(data) = c.get_compound("entity_data")
                {
                    due.push((data.clone(), ticks));
                    released_idx.push(i);
                }
            }
        }
        if due.is_empty() {
            return;
        }
        let block = world.get_block(&self.position);
        if !(block.id == pumpkin_data::Block::BEEHIVE.id
            || block.id == pumpkin_data::Block::BEE_NEST.id)
        {
            return;
        }
        let flower_pos = *self
            .flower_pos
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut removed: Vec<usize> = Vec::new();
        for ((data, ticks), idx) in due.into_iter().zip(released_idx) {
            let status = if data.get_bool("HasNectar").unwrap_or(false) {
                BeeReleaseStatus::HoneyDelivered
            } else {
                BeeReleaseStatus::BeeReleased
            };
            if Self::release_occupant(
                world,
                &self.position,
                &data,
                ticks,
                status,
                flower_pos,
                None,
            ) {
                removed.push(idx);
            }
        }
        if !removed.is_empty() {
            let mut guard = self
                .bees
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(bees) = guard.as_mut() {
                for idx in removed.into_iter().rev() {
                    if idx < bees.len() {
                        bees.remove(idx);
                    }
                }
            }
        }
    }

    fn write_nbt(&self, nbt: &mut NbtCompound) {
        // Vanilla always saves the (possibly empty) `bees` list.
        match self.bees.lock() {
            Ok(b) => nbt.put_list("bees", b.as_ref().cloned().unwrap_or_default()),
            Err(_) => nbt.put_list("bees", Vec::new()),
        }
        if let Ok(fp) = self.flower_pos.lock()
            && let Some(fp) = fp.as_ref()
        {
            nbt.put(
                "flower_pos",
                pumpkin_nbt::tag::NbtTag::IntArray(vec![fp.0.x, fp.0.y, fp.0.z]),
            );
        }
    }

    fn chunk_data_nbt(&self) -> Option<NbtCompound> {
        let mut nbt = NbtCompound::new();
        if let Ok(bees) = self.bees.try_lock()
            && let Some(ref b) = *bees
        {
            nbt.put_list("bees", b.clone());
        }
        if let Ok(flower_pos) = self.flower_pos.try_lock()
            && let Some(ref fp) = *flower_pos
        {
            nbt.put(
                "flower_pos",
                pumpkin_nbt::tag::NbtTag::IntArray(vec![fp.0.x, fp.0.y, fp.0.z]),
            );
        }
        Some(nbt)
    }

    fn collect_item_components(&self, stack: &mut pumpkin_data::item_stack::ItemStack) {
        if let Ok(bees) = self.bees.lock()
            && let Some(bees) = bees.as_ref()
            && !bees.is_empty()
        {
            stack.set_data_component(pumpkin_data::data_component_impl::BeesImpl {
                bees: bees.clone(),
            });
        }
    }

    fn apply_item_components(&self, stack: &pumpkin_data::item_stack::ItemStack) {
        if let Some(bees) =
            stack.get_data_component::<pumpkin_data::data_component_impl::BeesImpl>()
            && !bees.bees.is_empty()
        {
            *self
                .bees
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(bees.bees.clone());
        }
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

impl BeehiveBlockEntity {
    /// Vanilla `BeehiveBlockEntity.releaseOccupant`. Returns whether the bee left the hive.
    /// `angry_at` makes the released bee hostile to that player (emergency release by a bottle/shears user).
    pub fn release_occupant(
        world: &Arc<World>,
        pos: &BlockPos,
        entity_data: &NbtCompound,
        ticks_in_hive: i32,
        status: BeeReleaseStatus,
        flower_pos: Option<BlockPos>,
        angry_at: Option<Uuid>,
    ) -> bool {
        if status != BeeReleaseStatus::Emergency && world.bees_stay_in_hive(pos) {
            return false;
        }
        let state_id = world.get_block_state_id(pos);
        let block = world.get_block(pos);
        if !(block.id == pumpkin_data::Block::BEEHIVE.id
            || block.id == pumpkin_data::Block::BEE_NEST.id)
        {
            return false;
        }
        let mut props = BeeNestLikeProperties::from_state_id(state_id);
        let offset = props.facing.to_block_direction().to_offset();
        let front = pos.offset(offset);
        let front_blocked = !world.get_block_state(&front).collision_shapes.is_empty();
        if front_blocked && status != BeeReleaseStatus::Emergency {
            return false;
        }
        let mut data = entity_data.clone();
        for key in IGNORED_BEE_TAGS {
            data.child_tags.remove(key);
        }
        if status == BeeReleaseStatus::HoneyDelivered {
            // Vanilla `Bee.dropOffNectar`.
            data.put_bool("HasNectar", false);
            data.put_int("CropsGrownSincePollination", 0);
        }
        // Vanilla `Occupant.createEntity`: `bee.setHivePos(pos)` then `setBeeReleaseData`.
        data.put(
            "hive_pos",
            NbtTag::IntArray(vec![pos.0.x, pos.0.y, pos.0.z]),
        );
        Self::apply_bee_release_data(&mut data, ticks_in_hive);
        if let Some(target) = angry_at {
            let end = world.get_world_age() + rand::random_range(400..=780);
            data.put_long("anger_end_time", end);
            data.put_uuid("angry_at", target);
        }
        if let Some(fp) = flower_pos
            && !data.has("flower_pos")
            && rand::random::<f32>() < 0.9
        {
            data.put("flower_pos", NbtTag::IntArray(vec![fp.0.x, fp.0.y, fp.0.z]));
        }
        let center = pos.to_centered_f64();
        let Some(entity) = crate::entity::r#type::load_entity_from_nbt(&data, center, world) else {
            return false;
        };
        let width = f64::from(entity.get_entity().entity_type.dimension[0]);
        let height = f64::from(entity.get_entity().entity_type.dimension[1]);
        let d = if front_blocked {
            0.0
        } else {
            0.55 + width / 2.0
        };
        let position = Vector3::new(
            center.x + f64::from(offset.x) * d,
            center.y - height / 2.0,
            center.z + f64::from(offset.z) * d,
        );
        entity.get_entity().set_pos(position);
        if status == BeeReleaseStatus::HoneyDelivered && props.honey_level < 5 {
            let mut increase: u8 = if rand::random_range(0..100) == 0 {
                2
            } else {
                1
            };
            if props.honey_level + increase > 5 {
                increase -= 1;
            }
            props.honey_level += increase;
            world.set_block_state(pos, props.to_state_id(block), BlockFlags::NOTIFY_ALL);
        }
        world.play_sound(
            Sound::BlockBeehiveExit,
            SoundCategory::Blocks,
            &pos.to_centered_f64(),
        );
        // vanilla `releaseOccupant`: `BLOCK_CHANGE` with the released bee as the source, before it is added
        world.emit_game_event_with_context(
            pumpkin_data::game_event::GameEvent::BlockChange.name(),
            pos.to_centered_f64(),
            &crate::world::game_event::GameEventContext {
                source_entity: Some(&*entity),
            },
        );
        world.spawn_entity(entity)
    }

    /// Vanilla `Occupant.setBeeReleaseData` / `updateBeeAge`: time spent in the hive counts as growth and love time.
    fn apply_bee_release_data(data: &mut NbtCompound, ticks_in_hive: i32) {
        if !data.get_bool("AgeLocked").unwrap_or(false) {
            let age = data.get_int("Age").unwrap_or(0);
            if age < 0 {
                data.put_int("Age", 0.min(age.saturating_add(ticks_in_hive)));
            } else if age > 0 {
                data.put_int("Age", 0.max(age.saturating_sub(ticks_in_hive)));
            }
        }
        let in_love = data.get_int("InLove").unwrap_or(0);
        data.put_int("InLove", 0.max(in_love.saturating_sub(ticks_in_hive)));
    }

    /// Vanilla `BeehiveBlockEntity.getOccupantCount`.
    #[must_use]
    pub fn occupant_count(&self) -> usize {
        self.bees
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .map_or(0, Vec::len)
    }

    /// Vanilla `BeehiveBlockEntity.isFull`.
    #[must_use]
    pub fn is_full(&self) -> bool {
        self.bees
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .is_some_and(|b| b.len() >= MAX_OCCUPANTS)
    }

    /// Vanilla `BeehiveBlockEntity.isFireNearby`: a `FireBlock` in the 3x3x3 around the hive.
    #[must_use]
    pub fn is_fire_nearby(&self, world: &Arc<World>) -> bool {
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let p = self.position.offset(Vector3::new(dx, dy, dz));
                    if world
                        .get_block(&p)
                        .has_tag(&pumpkin_data::tag::Block::MINECRAFT_FIRE)
                    {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Vanilla `BeehiveBlockEntity.addOccupant`: the bee is stored (`Occupant.of`) and discarded.
    pub fn add_occupant(&self, world: &Arc<World>, bee: &dyn Mob) {
        if self.is_full() {
            return;
        }
        let mut entity_data = NbtCompound::new();
        bee.write_nbt(&mut entity_data);
        for key in IGNORED_BEE_TAGS {
            entity_data.child_tags.remove(key);
        }
        let has_nectar = entity_data.get_bool("HasNectar").unwrap_or(false);
        let bee_flower = entity_data
            .get_int_array("flower_pos")
            .and_then(|a| (a.len() == 3).then(|| BlockPos::new(a[0], a[1], a[2])));
        let mut occupant = NbtCompound::new();
        occupant.put("entity_data", NbtTag::Compound(entity_data));
        occupant.put_int("ticks_in_hive", 0);
        occupant.put_int(
            "min_ticks_in_hive",
            if has_nectar {
                MIN_OCCUPATION_TICKS_NECTAR
            } else {
                MIN_OCCUPATION_TICKS_NECTARLESS
            },
        );
        self.bees
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get_or_insert_with(Vec::new)
            .push(NbtTag::Compound(occupant));
        if let Some(bee_flower) = bee_flower {
            let mut flower = self
                .flower_pos
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if flower.is_none() || rand::random::<bool>() {
                *flower = Some(bee_flower);
            }
        }
        world.play_sound(
            Sound::BlockBeehiveEnter,
            SoundCategory::Blocks,
            &self.position.to_centered_f64(),
        );
        // vanilla `addOccupant`: `BLOCK_CHANGE` with the bee as the source before it is discarded
        world.emit_game_event_with_context(
            pumpkin_data::game_event::GameEvent::BlockChange.name(),
            self.position.to_centered_f64(),
            &crate::world::game_event::GameEventContext {
                source_entity: Some(bee),
            },
        );
        bee.get_entity().remove();
    }

    /// Vanilla `BeehiveBlockEntity.emptyAllLivingFromHive` with `EMERGENCY`: every occupant leaves, hostile to `player`.
    pub fn release_all_emergency(&self, world: &Arc<World>, player: Option<Uuid>) {
        self.release_all(world, BeeReleaseStatus::Emergency, player);
    }

    /// Vanilla `emptyAllLivingFromHive`: occupants the status does not let out stay in the hive.
    pub fn release_all(&self, world: &Arc<World>, status: BeeReleaseStatus, player: Option<Uuid>) {
        let taken: Vec<NbtTag> = self
            .bees
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_mut()
            .map(std::mem::take)
            .unwrap_or_default();
        let flower_pos = *self
            .flower_pos
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut kept = Vec::new();
        for bee in taken {
            let NbtTag::Compound(c) = &bee else {
                continue;
            };
            let ticks = c.get_int("ticks_in_hive").unwrap_or(0);
            let released = c.get_compound("entity_data").is_none_or(|data| {
                Self::release_occupant(
                    world,
                    &self.position,
                    data,
                    ticks,
                    status,
                    flower_pos,
                    player,
                )
            });
            if !released && status != BeeReleaseStatus::Emergency {
                kept.push(bee);
            }
        }
        if !kept.is_empty() {
            self.bees
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .get_or_insert_with(Vec::new)
                .append(&mut kept);
        }
    }

    pub const ID: &'static str = "minecraft:beehive";
    #[must_use]
    pub const fn new(position: BlockPos) -> Self {
        Self {
            position,
            bees: Mutex::new(None),
            flower_pos: Mutex::new(None),
        }
    }
}
