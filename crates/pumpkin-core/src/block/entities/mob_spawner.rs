use std::sync::{
    Arc, Mutex,
    atomic::{AtomicI32, Ordering},
};

use crossbeam::atomic::AtomicCell;
use pumpkin_data::{
    data_component_impl::EquipmentSlot,
    entity::{EntityStatus, EntityType},
    game_event::GameEvent,
    world::WorldEvent,
};
use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};
use pumpkin_util::{
    Difficulty,
    math::{boundingbox::BoundingBox, position::BlockPos, vector3::Vector3},
};

use crate::{
    block::entities::BlockEntity,
    entity::mob::spawn::finalize_spawn,
    entity::{EntityBase, r#type::self_and_passengers},
    world::{World, game_event::GameEventContext},
};

pub struct MobSpawnerBlockEntity {
    pub position: BlockPos,
    pub delay: AtomicI32,
    pub max_delay: i32,
    pub min_delay: i32,
    pub spawn_count: i32,
    pub spawn_range: i32,
    pub max_nearby_entities: i32,
    pub required_player_range: i32,
    pub entity_type: AtomicCell<Option<&'static EntityType>>,
    /// The id of the spawner minecart that owns this spawner (`-1`: a spawner block).
    pub owner_entity_id: AtomicI32,
    /// Keep the complete vanilla weighted spawn entries. They are selected when
    /// the spawner resets its delay and must survive subsequent saves.
    spawn_potentials: Vec<NbtTag>,
    /// Retain custom entity NBT and spawn rules from vanilla's current `SpawnData`.
    spawn_data: Mutex<Option<NbtCompound>>,
}

impl MobSpawnerBlockEntity {
    pub const ID: &'static str = "minecraft:mob_spawner";
    pub const DEFAULT_DELAY: i32 = 20;
    pub const DEFAULT_MAX_SPAWN_DELAY: i32 = 800;
    pub const DEFAULT_MIN_SPAWN_DELAY: i32 = 200;
    pub const DEFAULT_SPAWN_COUNT: i32 = 4;
    pub const DEFAULT_SPAWN_RANGE: i32 = 4;
    pub const DEFAULT_MAX_NEARBY_ENTITIES: i32 = 6;
    pub const DEFAULT_REQUIRED_PLAYER_RANGE: i32 = 16;

    #[must_use]
    pub const fn new(position: BlockPos, entity_type: Option<&'static EntityType>) -> Self {
        Self {
            position,
            delay: AtomicI32::new(Self::DEFAULT_DELAY),
            max_delay: Self::DEFAULT_MAX_SPAWN_DELAY,
            min_delay: Self::DEFAULT_MIN_SPAWN_DELAY,
            spawn_count: Self::DEFAULT_SPAWN_COUNT,
            spawn_range: Self::DEFAULT_SPAWN_RANGE,
            max_nearby_entities: Self::DEFAULT_MAX_NEARBY_ENTITIES,
            required_player_range: Self::DEFAULT_REQUIRED_PLAYER_RANGE,
            entity_type: AtomicCell::new(entity_type),
            owner_entity_id: AtomicI32::new(-1),
            spawn_potentials: Vec::new(),
            spawn_data: Mutex::new(None),
        }
    }

    pub fn write_spawner_nbt(&self, nbt: &mut NbtCompound) {
        nbt.put_short("Delay", self.delay.load(Ordering::Relaxed) as i16);
        nbt.put_short("MinSpawnDelay", self.min_delay as i16);
        nbt.put_short("MaxSpawnDelay", self.max_delay as i16);
        nbt.put_short("SpawnCount", self.spawn_count as i16);
        nbt.put_short("SpawnRange", self.spawn_range as i16);
        nbt.put_short("MaxNearbyEntities", self.max_nearby_entities as i16);
        nbt.put_short("RequiredPlayerRange", self.required_player_range as i16);
        nbt.put_list("SpawnPotentials", self.spawn_potentials.clone());

        if let Some(spawn_data) = self.spawn_data_nbt() {
            nbt.put_compound("SpawnData", spawn_data);
        }
    }

    /// The spawn data (`SpawnData`) as it is saved, for the owners that keep only a part of the spawner state.
    #[must_use]
    pub fn current_spawn_data(&self) -> Option<NbtCompound> {
        self.spawn_data_nbt()
    }

    fn spawn_data_nbt(&self) -> Option<NbtCompound> {
        let entity_type = self.entity_type.load();
        let saved_spawn_data = self
            .spawn_data
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        if entity_type.is_none() && saved_spawn_data.is_none() {
            return None;
        }
        let mut spawn_data = saved_spawn_data.unwrap_or_default();
        if let Some(entity_type) = entity_type {
            let mut entity = spawn_data
                .get_compound("entity")
                .cloned()
                .unwrap_or_default();
            entity.put_string("id", format!("minecraft:{}", entity_type.resource_name));
            spawn_data.put_compound("entity", entity);
        }
        Some(spawn_data)
    }
}

impl MobSpawnerBlockEntity {
    fn update_spawns(&self, world: &Arc<World>) {
        let min_delay = self.min_delay;
        let max_delay = self.max_delay;

        self.delay.store(
            if max_delay <= min_delay {
                min_delay
            } else {
                min_delay.saturating_add(rand::random_range(0..max_delay.saturating_sub(min_delay)))
            },
            Ordering::Relaxed,
        );
        let total_weight = self
            .spawn_potentials
            .iter()
            .filter_map(spawn_potential_weight)
            .sum::<u64>();
        if total_weight > 0 {
            let roll = rand::random_range(0..total_weight);
            if let Some(entity_type) = select_spawn_potential(&self.spawn_potentials, roll) {
                self.entity_type.store(Some(entity_type.0));
                *self
                    .spawn_data
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(entity_type.1);
            }
        }
        let owner = self.owner_entity_id.load(Ordering::Relaxed);
        if owner >= 0
            && let Some(owner) = world.get_entity_by_id(owner)
        {
            // `MinecartSpawner`: `broadcastEntityEvent(minecart, 1)` instead of the block event
            world.send_entity_status(
                owner.get_entity(),
                EntityStatus::Jump,
                pumpkin_protocol::bedrock::server::ActorEventID::None,
            );
        } else {
            world.add_synced_block_event(self.position, 1, 0);
        }
    }

    pub fn set_entity_type(&self, entity_type: &'static EntityType) {
        self.entity_type.store(Some(entity_type));
    }
}

/// Most mobs one spawner tries to place in one activation; `SpawnCount` itself is kept as saved.
const MAX_SPAWN_ATTEMPTS: i32 = 256;

const fn spawn_attempts(spawn_count: i32) -> i32 {
    if spawn_count > MAX_SPAWN_ATTEMPTS {
        MAX_SPAWN_ATTEMPTS
    } else {
        spawn_count
    }
}

fn spawn_potential_weight(tag: &NbtTag) -> Option<u64> {
    let potential = tag.extract_compound()?;
    let weight = potential.get_int("weight").unwrap_or(1);
    (weight > 0).then_some(weight as u64)
}

/// Resolve the entity type selected by the vanilla weighted list for a given
/// zero-based roll. `update_spawns` supplies a random roll; this pure helper
/// keeps the weighted boundaries easy to verify.
fn select_spawn_potential(
    potentials: &[NbtTag],
    mut roll: u64,
) -> Option<(&'static EntityType, NbtCompound)> {
    for potential in potentials {
        let Some(potential) = potential.extract_compound() else {
            continue;
        };
        let weight = potential.get_int("weight").unwrap_or(1);
        if weight <= 0 {
            continue;
        }
        let weight = weight as u64;
        if roll >= weight {
            roll -= weight;
            continue;
        }

        let data = potential.get_compound("data");
        let id = data
            .and_then(|data| {
                data.get_compound("entity")
                    .and_then(|entity| entity.get_string("id"))
                    .or_else(|| data.get_string("id"))
            })
            .or_else(|| {
                potential
                    .get_compound("entity")
                    .and_then(|entity| entity.get_string("id"))
            })
            .or_else(|| potential.get_string("id"))?;
        let entity_type = EntityType::from_name(id)?;
        let mut spawn_data = data.cloned().unwrap_or_default();
        if spawn_data.get_compound("entity").is_none() {
            let mut entity = NbtCompound::new();
            entity.put_string("id", id.to_owned());
            spawn_data.put_compound("entity", entity);
        }
        return Some((entity_type, spawn_data));
    }
    None
}

impl BlockEntity for MobSpawnerBlockEntity {
    fn resource_location(&self) -> &'static str {
        Self::ID
    }

    fn get_position(&self) -> BlockPos {
        self.position
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    fn tick(&self, world: &Arc<World>) {
        // vanilla `BaseSpawner.serverTick`: nothing happens while the `spawner_blocks_work` game rule is off
        if !world.level_info.load().game_rules.spawner_blocks_work {
            return;
        }
        if self.entity_type.load().is_none() {
            // vanilla `BaseSpawner.serverTick` has no entity check before the countdown: a spawner without an entity (a bare
            // spawner minecart) still counts its delay down next to a player and, at zero, only re-arms the delay
            let center = self.position.to_centered_f64();
            let max_player_dist_sq = (self.required_player_range as f64).powi(2);
            if !world.players.load().iter().any(|p| {
                let entity = p.get_entity();
                player_activates_spawner(
                    entity.is_alive(),
                    p.is_spectator(),
                    entity.pos.load().squared_distance_to_vec(&center),
                    max_player_dist_sq,
                )
            }) {
                return;
            }
            if self.delay.load(Ordering::Relaxed) > 0 {
                self.delay.fetch_sub(1, Ordering::Relaxed);
            } else {
                self.update_spawns(world);
            }
            return;
        }
        if let Some(entity_type) = &self.entity_type.load() {
            let center = self.position.to_centered_f64();
            let max_player_dist_sq = (self.required_player_range as f64).powi(2);
            let player_nearby = world.players.load().iter().any(|p| {
                let entity = p.get_entity();
                player_activates_spawner(
                    entity.is_alive(),
                    p.is_spectator(),
                    entity.pos.load().squared_distance_to_vec(&center),
                    max_player_dist_sq,
                )
            });

            if !player_nearby {
                return;
            }

            if self.delay.load(Ordering::Relaxed) < 0 {
                self.update_spawns(world);
                return;
            }
            if self.delay.load(Ordering::Relaxed) > 0 {
                self.delay.fetch_sub(1, Ordering::Relaxed);
                return;
            }

            let spawn_data = self.spawn_data_nbt();
            let custom_spawn_rules = spawn_data
                .as_ref()
                .and_then(|data| data.get_compound("custom_spawn_rules"))
                .cloned();
            let equipment_loot_table = spawn_data
                .as_ref()
                .and_then(|data| data.get_compound("equipment"))
                .and_then(|equipment| equipment.get_string("loot_table"))
                .map(ToOwned::to_owned);
            let equipment_slot_drop_chances = spawn_data
                .as_ref()
                .and_then(|data| data.get_compound("equipment"))
                .and_then(|equipment| equipment.get("slot_drop_chances"))
                .cloned();
            let spawn_nbt = spawn_data
                .and_then(|data| data.get_compound("entity").cloned())
                .unwrap_or_else(|| {
                    let mut nbt = NbtCompound::new();
                    nbt.put_string("id", format!("minecraft:{}", entity_type.resource_name));
                    nbt
                });
            let spawn_range = self.spawn_range;
            let mut spawned_any = false;
            let mut cancelled_any = false;
            for _ in 0..spawn_attempts(self.spawn_count) {
                let pos = self.position.0;

                let spawn_pos = Vector3::new(
                    pos.x as f64
                        + (rand::random::<f64>() - rand::random::<f64>()) * spawn_range as f64
                        + 0.5,
                    (pos.y + rand::random_range(0..3) - 1) as f64,
                    pos.z as f64
                        + (rand::random::<f64>() - rand::random::<f64>()) * spawn_range as f64
                        + 0.5,
                );
                let spawn_block_pos = BlockPos::floored_v(spawn_pos);
                let spawn_rules_allow = custom_spawn_rules.as_ref().map_or_else(
                    || {
                        crate::entity::r#type::check_spawn_rules(
                            entity_type,
                            world,
                            &spawn_block_pos,
                            world.is_thundering(),
                            crate::entity::mob::spawn::EntitySpawnReason::Spawner,
                        )
                    },
                    |rules| {
                        (entity_type.category.is_friendly
                            || world.level_info.load().difficulty != Difficulty::Peaceful)
                            && custom_spawn_rules_allow(rules, world, &spawn_block_pos)
                    },
                );
                if !world.is_space_empty(entity_type.get_spawn_bounding_box(
                    spawn_pos.x,
                    spawn_pos.y,
                    spawn_pos.z,
                )) || !spawn_rules_allow
                {
                    continue;
                }
                let Some(entity) =
                    crate::entity::r#type::load_entity_from_nbt(&spawn_nbt, spawn_pos, world)
                else {
                    // Vanilla resets the delay and exits the whole tick if recursive
                    // SpawnData loading fails; retrying the remaining attempts every
                    // tick would leave an invalid spawner permanently hot.
                    self.update_spawns(world);
                    return;
                };
                // Vanilla's EntityType.loadEntityRecursive loads the saved entity
                // data, then the spawner's processor places the result at this roll's
                // position and rotation.
                entity.get_entity().set_pos(spawn_pos);
                if self.nearby_entity_count(world, entity_type) >= self.max_nearby_entities {
                    self.update_spawns(world);
                    return;
                }
                let yaw = rand::random::<f32>() * 360.0;
                entity.get_entity().set_rotation(yaw, 0.0);
                if entity
                    .get_mob()
                    .is_some_and(|mob| !mob.check_spawn_obstruction(world))
                {
                    continue;
                }
                // Vanilla only runs Mob.finalizeSpawn for the bare `{id}` case.
                // Custom entity data is treated as fully specified and skips it.
                if should_finalize_spawn_data(&spawn_nbt) {
                    finalize_spawn(
                        &entity,
                        world,
                        crate::entity::mob::spawn::EntitySpawnReason::Spawner,
                        None,
                    );
                }

                let mut event =
                    crate::plugin::api::events::entity::spawner_spawn::SpawnerSpawnEvent::new(
                        entity.get_entity().entity_id,
                        self.position,
                    );
                if let Some(server) = world.server.upgrade() {
                    server.plugin_manager.fire_blocking(&server, &mut event);
                }
                if event.cancelled {
                    // Count a cancelled spawn as a completed attempt so the
                    // spawner goes on its normal cooldown instead of retrying
                    // every tick for as long as a plugin keeps cancelling.
                    cancelled_any = true;
                    continue;
                }

                if let Some(loot_table_id) = &equipment_loot_table
                    && let Some(loot_table) = world.get_loot_table(loot_table_id)
                    && entity.get_mob().is_some()
                    && let Some(living) = entity.get_living_entity()
                {
                    let seed = rand::random::<i64>();
                    let items = loot_table.generate_loot_with_context(
                        seed,
                        &crate::world::loot::LootContextParameters {
                            world: Some(world),
                            this_entity: Some(entity.get_entity()),
                            position: Some(spawn_pos),
                            ..Default::default()
                        },
                    );
                    let mut equipment = living
                        .entity_equipment
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    let mut drop_chances = living
                        .equipment_drop_chances
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    let mut changes = Vec::new();
                    for item in items {
                        let slot = item
                            .get_data_component::<
                                pumpkin_data::data_component_impl::EquippableImpl,
                            >()
                            .map_or(
                                pumpkin_data::data_component_impl::EquipmentSlot::MAIN_HAND,
                                |equippable| equippable.slot.clone(),
                            );
                        equipment.put(&slot, item.clone());
                        if let Some(chance) =
                            equipment_drop_chance(equipment_slot_drop_chances.as_ref(), &slot)
                        {
                            drop_chances.insert(slot.clone(), chance);
                        }
                        changes.push((slot, item));
                    }
                    drop(drop_chances);
                    drop(equipment);
                    living.send_equipment_changes(&changes);
                }

                let mut added = true;
                for spawned_entity in self_and_passengers(&entity) {
                    if !world.spawn_entity(spawned_entity) {
                        added = false;
                        break;
                    }
                }
                if !added {
                    cancelled_any = true;
                    continue;
                }
                world.sync_world_event(WorldEvent::ParticlesMobblockSpawn, self.position, 0);
                world.emit_game_event_with_context(
                    GameEvent::EntityPlace.name(),
                    spawn_block_pos.to_centered_f64(),
                    &GameEventContext {
                        source_entity: Some(entity.as_ref()),
                    },
                );
                if entity.get_mob().is_some() {
                    world.send_entity_status(
                        entity.get_entity(),
                        EntityStatus::SilverfishMergeAnim,
                        pumpkin_protocol::bedrock::server::ActorEventID::None,
                    );
                }
                spawned_any = true;
            }
            if spawned_any || cancelled_any {
                self.update_spawns(world);
            }
        }
    }

    fn from_nbt(nbt: &pumpkin_nbt::compound::NbtCompound, position: BlockPos) -> Self
    where
        Self: Sized,
    {
        let get_num = |name: &str| {
            nbt.get_short(name)
                .map(i32::from)
                .or_else(|| nbt.get_int(name))
                .or_else(|| nbt.get_byte(name).map(i32::from))
        };

        let delay = get_num("Delay").unwrap_or(Self::DEFAULT_DELAY);
        let min_delay = get_num("MinSpawnDelay").unwrap_or(Self::DEFAULT_MIN_SPAWN_DELAY);
        let max_delay = get_num("MaxSpawnDelay").unwrap_or(Self::DEFAULT_MAX_SPAWN_DELAY);
        let spawn_count = get_num("SpawnCount").unwrap_or(Self::DEFAULT_SPAWN_COUNT);
        let spawn_range = get_num("SpawnRange").unwrap_or(Self::DEFAULT_SPAWN_RANGE);
        let max_nearby_entities =
            get_num("MaxNearbyEntities").unwrap_or(Self::DEFAULT_MAX_NEARBY_ENTITIES);
        let required_player_range =
            get_num("RequiredPlayerRange").unwrap_or(Self::DEFAULT_REQUIRED_PLAYER_RANGE);
        let spawn_potentials = nbt.get_list("SpawnPotentials").map_or_else(
            || default_spawn_potentials(nbt.get_compound("SpawnData")),
            <[NbtTag]>::to_vec,
        );

        let entity_type = nbt
            .get_compound("SpawnData")
            .and_then(|data| {
                data.get_compound("entity")
                    .and_then(|entity| entity.get_string("id"))
                    .or_else(|| data.get_string("id"))
            })
            .or_else(|| {
                nbt.get_list("SpawnPotentials")
                    .and_then(|list| list.first())
                    .and_then(|tag| tag.extract_compound())
                    .and_then(|entry| {
                        entry
                            .get_compound("data")
                            .and_then(|data| {
                                data.get_compound("entity")
                                    .and_then(|entity| entity.get_string("id"))
                                    .or_else(|| data.get_string("id"))
                            })
                            .or_else(|| {
                                entry
                                    .get_compound("entity")
                                    .and_then(|entity| entity.get_string("id"))
                            })
                    })
            })
            .or_else(|| nbt.get_string("EntityId"))
            .and_then(EntityType::from_name);

        Self {
            position,
            delay: AtomicI32::new(delay),
            max_delay,
            min_delay,
            spawn_count,
            spawn_range,
            max_nearby_entities,
            required_player_range,
            entity_type: AtomicCell::new(entity_type),
            owner_entity_id: AtomicI32::new(-1),
            spawn_potentials,
            spawn_data: Mutex::new(nbt.get_compound("SpawnData").cloned()),
        }
    }

    fn write_nbt(&self, nbt: &mut NbtCompound) {
        self.write_spawner_nbt(nbt);
    }

    fn chunk_data_nbt(&self) -> Option<NbtCompound> {
        let mut final_nbt = NbtCompound::new();
        final_nbt.put_short("Delay", self.delay.load(Ordering::Relaxed) as i16);
        final_nbt.put_short("MinSpawnDelay", self.min_delay as i16);
        final_nbt.put_short("MaxSpawnDelay", self.max_delay as i16);
        final_nbt.put_short("SpawnCount", self.spawn_count as i16);
        final_nbt.put_short("SpawnRange", self.spawn_range as i16);
        final_nbt.put_short("MaxNearbyEntities", self.max_nearby_entities as i16);
        final_nbt.put_short("RequiredPlayerRange", self.required_player_range as i16);
        // vanilla `SpawnerBlockEntity.getUpdateTag` removes `SpawnPotentials` (the client never reads it)
        if let Some(spawn_data) = self.spawn_data_nbt() {
            final_nbt.put_compound("SpawnData", spawn_data);
        }
        Some(final_nbt)
    }

    fn bedrock_block_actor_data(
        &self,
        _state_id: pumpkin_data::BlockStateId,
    ) -> Option<NbtCompound> {
        let entity_id = self.entity_type.load().map_or_else(String::new, |et| {
            super::bedrock::bedrock_item_name(et.resource_name)
        });
        Some(
            super::bedrock::BedrockBlockActorBuilder::new("MobSpawner", self.position)
                .movable(false)
                .put_string("EntityIdentifier", entity_id)
                .put_short("Delay", self.delay.load(Ordering::Relaxed) as i16)
                .put_short("MinSpawnDelay", self.min_delay as i16)
                .put_short("MaxSpawnDelay", self.max_delay as i16)
                .put_short("SpawnCount", self.spawn_count as i16)
                .put_short("MaxNearbyEntities", self.max_nearby_entities as i16)
                .put_short("RequiredPlayerRange", self.required_player_range as i16)
                .put_short("SpawnRange", self.spawn_range as i16)
                .put_float("DisplayEntityWidth", 0.8)
                .put_float("DisplayEntityHeight", 1.8)
                .put_float("DisplayEntityScale", 1.0)
                .finish(),
        )
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

fn default_spawn_potentials(spawn_data: Option<&NbtCompound>) -> Vec<NbtTag> {
    let mut potential = NbtCompound::new();
    potential.put_int("weight", 1);
    potential.put_compound("data", spawn_data.cloned().unwrap_or_default());
    vec![NbtTag::Compound(potential)]
}

fn equipment_drop_chance(value: Option<&NbtTag>, slot: &EquipmentSlot) -> Option<f32> {
    match value {
        Some(NbtTag::Float(chance)) => Some(*chance),
        Some(NbtTag::Compound(chances)) => chances.get_float(slot.to_name().as_ref()),
        _ => None,
    }
}

impl MobSpawnerBlockEntity {
    fn nearby_entity_count(&self, world: &World, entity_type: &'static EntityType) -> i32 {
        let bounds = nearby_spawn_bounds(self.position, self.spawn_range);
        world
            .entities
            .load()
            .iter()
            .filter(|existing| {
                let existing = existing.get_entity();
                existing.entity_type.id == entity_type.id
                    && bounds.intersects(&existing.bounding_box.load())
            })
            .count() as i32
    }
}

fn nearby_spawn_bounds(position: BlockPos, spawn_range: i32) -> BoundingBox {
    let range = f64::from(spawn_range);
    let position = position.0;
    BoundingBox::new(
        Vector3::new(
            f64::from(position.x),
            f64::from(position.y),
            f64::from(position.z),
        ),
        Vector3::new(
            f64::from(position.x + 1),
            f64::from(position.y + 1),
            f64::from(position.z + 1),
        ),
    )
    .expand(range, range, range)
}

fn custom_spawn_rules_allow(rules: &NbtCompound, world: &World, pos: &BlockPos) -> bool {
    let block_light = i32::from(world.get_block_light_level(pos).unwrap_or(0));
    let sky_light = world.get_effective_sky_brightness(pos);
    nbt_light_range_contains(rules.get("block_light_limit"), block_light)
        && nbt_light_range_contains(rules.get("sky_light_limit"), sky_light)
}

fn nbt_light_range_contains(range: Option<&NbtTag>, value: i32) -> bool {
    let (min, max) = match range {
        None => (0, 15),
        Some(NbtTag::Int(value)) => (*value, *value),
        Some(NbtTag::Compound(range)) => (
            range.get_int("min_inclusive").unwrap_or(0),
            range.get_int("max_inclusive").unwrap_or(15),
        ),
        _ => return false,
    };
    (0..=15).contains(&min) && (0..=15).contains(&max) && min <= value && value <= max
}

fn should_finalize_spawn_data(entity_nbt: &NbtCompound) -> bool {
    entity_nbt.child_tags.len() == 1 && entity_nbt.get_string("id").is_some()
}

fn player_activates_spawner(
    alive: bool,
    spectator: bool,
    distance_squared: f64,
    range_squared: f64,
) -> bool {
    alive && !spectator && (range_squared < 0.0 || distance_squared < range_squared)
}

#[cfg(test)]
mod tests {
    use super::{
        BlockEntity, MobSpawnerBlockEntity, nbt_light_range_contains, nearby_spawn_bounds,
        player_activates_spawner, select_spawn_potential, should_finalize_spawn_data,
        spawn_attempts,
    };
    use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};
    use pumpkin_util::math::{position::BlockPos, vector3::Vector3};

    #[test]
    fn a_huge_spawn_count_is_not_looped_over() {
        assert_eq!(spawn_attempts(4), 4);
        assert_eq!(spawn_attempts(i32::MAX), 256);
    }

    #[test]
    fn custom_spawn_potentials_survive_load_and_save() {
        let mut entity = NbtCompound::new();
        entity.put_string("id", "minecraft:zombie".to_owned());
        entity.put_int("CustomName", 42);

        let mut data = NbtCompound::new();
        data.put_compound("entity", entity);

        let mut potential = NbtCompound::new();
        potential.put_compound("data", data.clone());
        potential.put_int("weight", 7);

        let original = vec![NbtTag::Compound(potential)];
        let mut input = NbtCompound::new();
        input.put_list("SpawnPotentials", original.clone());
        input.put_compound("SpawnData", data.clone());

        let spawner = MobSpawnerBlockEntity::from_nbt(&input, BlockPos::new(1, 2, 3));
        let mut saved = NbtCompound::new();
        spawner.write_spawner_nbt(&mut saved);
        assert_eq!(saved.get_list("SpawnPotentials"), Some(original.as_slice()));
        assert_eq!(saved.get_compound("SpawnData"), Some(&data));

        let chunk_data = spawner.chunk_data_nbt().expect("spawner has chunk data");
        // vanilla `getUpdateTag` removes `SpawnPotentials` (the client never reads it)
        assert_eq!(chunk_data.get_list("SpawnPotentials"), None);
        assert_eq!(chunk_data.get_compound("SpawnData"), Some(&data));
    }

    #[test]
    fn new_spawner_serializes_empty_spawn_potentials() {
        let spawner = MobSpawnerBlockEntity::new(BlockPos::new(0, 0, 0), None);
        let mut saved = NbtCompound::new();
        spawner.write_spawner_nbt(&mut saved);
        assert_eq!(saved.get_list("SpawnPotentials"), Some([].as_slice()));
    }

    #[test]
    fn weighted_spawn_potential_boundaries_follow_entry_weights() {
        let potential = |entity_id: &str, weight| {
            let mut entity = NbtCompound::new();
            entity.put_string("id", entity_id.to_owned());
            let mut data = NbtCompound::new();
            data.put_compound("entity", entity);
            let mut potential = NbtCompound::new();
            potential.put_compound("data", data);
            potential.put_int("weight", weight);
            NbtTag::Compound(potential)
        };

        let potentials = vec![
            potential("minecraft:zombie", 2),
            potential("minecraft:skeleton", 3),
        ];
        assert_eq!(
            select_spawn_potential(&potentials, 0).map(|(entity, _)| entity.resource_name),
            Some("zombie")
        );
        assert_eq!(
            select_spawn_potential(&potentials, 1).map(|(entity, _)| entity.resource_name),
            Some("zombie")
        );
        assert_eq!(
            select_spawn_potential(&potentials, 2).map(|(entity, _)| entity.resource_name),
            Some("skeleton")
        );
        assert_eq!(
            select_spawn_potential(&potentials, 4).map(|(entity, _)| entity.resource_name),
            Some("skeleton")
        );
        let (_, selected_data) = select_spawn_potential(&potentials, 4).expect("weighted entry");
        assert_eq!(
            selected_data
                .get_compound("entity")
                .and_then(|entity| entity.get_string("id")),
            Some("minecraft:skeleton")
        );
        assert_eq!(select_spawn_potential(&potentials, 5), None);
    }

    #[test]
    fn custom_spawn_light_ranges_match_inclusive_bounds_and_defaults() {
        let mut range = NbtCompound::new();
        range.put_int("min_inclusive", 4);
        range.put_int("max_inclusive", 8);
        let range = NbtTag::Compound(range);

        assert!(nbt_light_range_contains(None, 0));
        assert!(nbt_light_range_contains(None, 15));
        assert!(nbt_light_range_contains(Some(&NbtTag::Int(6)), 6));
        assert!(!nbt_light_range_contains(Some(&NbtTag::Int(6)), 5));
        assert!(nbt_light_range_contains(Some(&range), 4));
        assert!(nbt_light_range_contains(Some(&range), 8));
        assert!(!nbt_light_range_contains(Some(&range), 9));
    }

    #[test]
    fn only_bare_entity_id_spawn_data_runs_finalize_spawn() {
        let mut bare = NbtCompound::new();
        bare.put_string("id", "minecraft:zombie".to_owned());
        assert!(should_finalize_spawn_data(&bare));

        bare.put_int("Health", 10);
        assert!(!should_finalize_spawn_data(&bare));
        assert!(!should_finalize_spawn_data(&NbtCompound::new()));
    }

    #[test]
    fn nearby_spawn_bounds_expand_the_block_cube_by_spawn_range() {
        let bounds = nearby_spawn_bounds(BlockPos::new(0, 0, 0), 4);
        assert_eq!(bounds.min, Vector3::new(-4.0, -4.0, -4.0));
        assert_eq!(bounds.max, Vector3::new(5.0, 5.0, 5.0));
    }

    #[test]
    fn spawner_activation_requires_a_living_non_spectator_inside_strict_range() {
        assert!(player_activates_spawner(true, false, 15.0, 16.0));
        assert!(!player_activates_spawner(true, false, 16.0, 16.0));
        assert!(!player_activates_spawner(false, false, 0.0, 16.0));
        assert!(!player_activates_spawner(true, true, 0.0, 16.0));
    }
}
