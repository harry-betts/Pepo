use pumpkin_data::Block;
use pumpkin_data::BlockState;
use pumpkin_data::BlockStateId;
use pumpkin_data::damage::DamageType;
use pumpkin_data::entity::EntityType;
use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::tag::{self, Taggable};
use pumpkin_protocol::bedrock::client::CUpdateBlock;
use pumpkin_protocol::java::client::play::CBlockUpdate;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector3::Vector3;
use pumpkin_world::world::BlockFlags;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicI32, Ordering},
};

/// Vanilla `Entity.getAirDrag()` (a float).
const AIR_DRAG: f64 = 0.98f32 as f64;

use crate::{
    block::{blocks::falling::FallingBlock, registry::can_replace_with_other_block},
    entity::{Entity, EntityBase, living::LivingEntity},
    server::Server,
    world::World,
};

pub struct FallingEntity {
    entity: Entity,
    /// Vanilla `blockState`: an anvil can become chipped/damaged on landing.
    block_state_id: std::sync::atomic::AtomicU16,
    /// Vanilla `time` (ticks alive), used for the 100/600 tick drop timeout.
    time: AtomicI32,
    /// Y at which the entity started falling (vanilla `fallDistance` is accumulated downward movement).
    start_y: AtomicF64Bits,
    /// Vanilla `cancelDrop` (a destroyed anvil does not drop).
    cancel_drop: AtomicBool,
    /// Vanilla `dropItem` (default true): a block that cannot be placed drops as an item.
    drop_item: AtomicBool,
    /// Vanilla `setHurtsEntities(perDistance, max)` of a falling stalactite tip: `f32` bits of the damage per block
    /// fallen and the maximum damage; 0 max = does not hurt.
    stalactite_damage: (std::sync::atomic::AtomicU32, AtomicI32),
    /// Vanilla `hurtEntities` (anvils and falling pointed dripstone tips, or the saved `HurtEntities` key).
    hurts: AtomicBool,
    /// Started by a block falling (`FallingBlockEntity.fall`), not summoned: observed on vanilla 26.3 (`tmp` probe next to
    /// `l3_block08_anvil_falling_damage`) that only these landings / breaks send the level events 1031 / 1029 / 1045.
    from_block: AtomicBool,
}

/// `f64` stored as bits for lock free access.
struct AtomicF64Bits(std::sync::atomic::AtomicU64);
impl AtomicF64Bits {
    const fn new(v: f64) -> Self {
        Self(std::sync::atomic::AtomicU64::new(v.to_bits()))
    }
    fn load(&self) -> f64 {
        f64::from_bits(self.0.load(Ordering::Relaxed))
    }
}

impl FallingEntity {
    pub fn new(mut entity: Entity, block_state_id: BlockStateId) -> Self {
        entity.blocks_building = true;
        let start_y = entity.pos.load().y;
        // vanilla `AnvilBlock.falling`: `setHurtsEntities(2.0F, 40)`
        let is_anvil = Block::from_state_id(block_state_id).has_tag(&tag::Block::MINECRAFT_ANVIL);
        let (per_distance, max) = if is_anvil { (2.0f32, 40) } else { (0.0f32, 0) };
        Self {
            entity,
            block_state_id: std::sync::atomic::AtomicU16::new(block_state_id.as_u16()),
            time: AtomicI32::new(0),
            start_y: AtomicF64Bits::new(start_y),
            cancel_drop: AtomicBool::new(false),
            drop_item: AtomicBool::new(true),
            stalactite_damage: (
                std::sync::atomic::AtomicU32::new(per_distance.to_bits()),
                AtomicI32::new(max),
            ),
            hurts: AtomicBool::new(is_anvil),
            from_block: AtomicBool::new(false),
        }
    }

    /// Replaced the current Block and Spawns a new Falling one (synchronous)
    pub fn replace_spawn(world: &Arc<World>, position: BlockPos, block_state: BlockStateId) {
        Self::replace_spawn_hurting(world, position, block_state, None);
    }

    /// [`Self::replace_spawn`] for `BrushableBlock.tick`: vanilla `disableDrop()`, the landed block breaks instead of being placed.
    pub fn replace_spawn_without_drop(
        world: &Arc<World>,
        position: BlockPos,
        block_state: BlockStateId,
    ) {
        Self::replace_spawn_with(world, position, block_state, None, true);
    }

    /// [`Self::replace_spawn`] with vanilla `setHurtsEntities(perDistance, max)` (falling pointed dripstone tip).
    pub fn replace_spawn_hurting(
        world: &Arc<World>,
        position: BlockPos,
        block_state: BlockStateId,
        hurts: Option<(f32, i32)>,
    ) {
        Self::replace_spawn_with(world, position, block_state, hurts, false);
    }

    fn replace_spawn_with(
        world: &Arc<World>,
        position: BlockPos,
        block_state: BlockStateId,
        hurts: Option<(f32, i32)>,
        cancel_drop: bool,
    ) {
        // vanilla `FallingBlockEntity.fall`: the cell becomes the block's fluid (a waterlogged block leaves water)
        let leftover = if world.get_block_state(&position).is_waterlogged() {
            Block::WATER.default_state.id
        } else {
            Block::AIR.default_state.id
        };
        world.set_block_state(&position, leftover, BlockFlags::NOTIFY_ALL);
        // vanilla `FallingBlockEntity.fall` clears `waterlogged` from the entity's state (it lands dry unless it lands in source water)
        let block_state = block_state
            .to_state()
            .set_waterlogged(false)
            .map_or(block_state, |s| s.id);

        let position = position.0.to_f64().add_raw(0.5, 0.0, 0.5);
        let entity = Entity::new(world.clone(), position, &EntityType::FALLING_BLOCK);
        entity
            .data
            .store(i32::from(block_state.as_u16()), Ordering::Relaxed);
        let entity = Self::new(entity, block_state);
        entity.from_block.store(true, Ordering::Relaxed);
        // `BrushableBlock.tick` is the only vanilla spawner of these two: it always calls `disableDrop()`
        let brushable = matches!(
            Block::from_state_id(block_state),
            b if b == &Block::SUSPICIOUS_SAND || b == &Block::SUSPICIOUS_GRAVEL
        );
        entity
            .cancel_drop
            .store(cancel_drop || brushable, Ordering::Relaxed);
        if let Some((per_distance, max)) = hurts {
            entity
                .stalactite_damage
                .0
                .store(per_distance.to_bits(), Ordering::Relaxed);
            entity.stalactite_damage.1.store(max, Ordering::Relaxed);
            entity.hurts.store(true, Ordering::Relaxed);
        }
        world.spawn_entity_non_save(Arc::new(entity));
    }
}

impl FallingEntity {
    /// Vanilla `FallingBlockEntity.causeFallDamage`. Only anvils set `hurtEntities` here (`AnvilBlock.falling`:
    /// 2 per block, at most 40); falling pointed dripstone damage is not ported. Every living, non-creative,
    /// non-spectator entity in the falling block's box is hurt, then a landing anvil is damaged with probability
    /// `0.05 + i * 0.05` (a damaged anvil that is damaged again is destroyed without dropping).
    fn cause_fall_damage(&self, caller: &dyn EntityBase, state_id: &mut BlockStateId) {
        let block = Block::from_state_id(*state_id);
        let is_anvil = block.has_tag(&tag::Block::MINECRAFT_ANVIL);
        if !self.hurts.load(Ordering::Relaxed) {
            return;
        }
        let per_distance = f32::from_bits(self.stalactite_damage.0.load(Ordering::Relaxed));
        let max_damage = self.stalactite_damage.1.load(Ordering::Relaxed);
        // vanilla `Fallable.getFallDamageSource`: anvil, pointed dripstone, else `fallingBlock`
        // observed on vanilla 26.3 (`l3_block08_anvil_falling_damage`): an anvil's landing hurt is reported with the
        // `falling_block` type id although `AnvilBlock.getFallDamageSource` reads `anvil()` in the bytecode
        let damage_type = if block == &Block::POINTED_DRIPSTONE {
            DamageType::FALLING_STALACTITE
        } else {
            DamageType::FALLING_BLOCK
        };
        let fall_distance = (self.start_y.load() - self.entity.pos.load().y).max(0.0);
        let i = (fall_distance - 1.0).ceil() as i32;
        if i < 0 {
            return;
        }
        let damage = ((i as f32 * per_distance).floor() as i32).min(max_damage) as f32;
        let world = self.entity.world.load_full();
        let own_id = self.entity.entity_id;
        for target in world.get_all_at_box(&self.entity.bounding_box.load()) {
            let target_entity = target.get_entity();
            if target_entity.entity_id == own_id || !target_entity.is_alive() {
                continue;
            }
            let Some(living) = target.get_living_entity() else {
                continue;
            };
            if living.is_dead_or_dying() {
                continue;
            }
            if let Some(player) = target.get_player()
                && matches!(
                    player.gamemode.load(),
                    pumpkin_util::GameMode::Creative | pumpkin_util::GameMode::Spectator
                )
            {
                continue;
            }
            target.damage_with_context(
                target.as_ref(),
                damage,
                damage_type,
                None,
                Some(caller),
                Some(caller),
            );
        }
        if is_anvil && damage > 0.0 && rand::random::<f32>() < 0.05 + i as f32 * 0.05 {
            if let Some(damaged) = crate::block::blocks::anvil::AnvilBlock::damage(*state_id) {
                *state_id = damaged;
                self.block_state_id
                    .store(damaged.as_u16(), Ordering::Relaxed);
            } else {
                self.cancel_drop.store(true, Ordering::Relaxed);
                *state_id = Block::AIR.default_state.id;
                self.block_state_id
                    .store(Block::AIR.default_state.id.as_u16(), Ordering::Relaxed);
            }
        }
    }
}

impl EntityBase for FallingEntity {
    /// Vanilla `FallingBlockEntity.addAdditionalSaveData`.
    fn write_custom_nbt(&self, nbt: &mut pumpkin_nbt::compound::NbtCompound) {
        let state_id = BlockStateId::new_or_air(self.block_state_id.load(Ordering::Relaxed));
        nbt.put(
            "BlockState",
            pumpkin_world::block::BlockStateCodec::state_to_tag(state_id),
        );
        nbt.put_int("Time", self.time.load(Ordering::Relaxed));
        nbt.put_bool("DropItem", self.drop_item.load(Ordering::Relaxed));
        let hurts = self.hurts.load(Ordering::Relaxed);
        let amount = f32::from_bits(self.stalactite_damage.0.load(Ordering::Relaxed));
        let max = self.stalactite_damage.1.load(Ordering::Relaxed);
        nbt.put_bool("HurtEntities", hurts);
        nbt.put_float("FallHurtAmount", amount);
        nbt.put_int("FallHurtMax", max);
        nbt.put_bool("CancelDrop", self.cancel_drop.load(Ordering::Relaxed));
    }

    /// Vanilla `FallingBlockEntity.readAdditionalSaveData`.
    fn read_custom_nbt(&self, nbt: &pumpkin_nbt::compound::NbtCompound) {
        // `BlockState.CODEC` of 26.4: a bare id string or a compound with `id` (and `properties`); anything else (the old `Name`
        // compound included) is unreadable and the entity falls back to sand (`DEFAULT_BLOCK_STATE`).
        let state = nbt
            .get("BlockState")
            .filter(|tag| match tag {
                pumpkin_nbt::tag::NbtTag::Compound(compound) => compound.get("id").is_some(),
                pumpkin_nbt::tag::NbtTag::String(_) => true,
                _ => false,
            })
            .and_then(pumpkin_world::block::BlockStateCodec::state_from_tag)
            .unwrap_or(Block::SAND.default_state.id);
        self.block_state_id.store(state.as_u16(), Ordering::Relaxed);
        self.time
            .store(nbt.get_int("Time").unwrap_or(0), Ordering::Relaxed);
        let is_anvil = Block::from_state_id(BlockStateId::new_or_air(
            self.block_state_id.load(Ordering::Relaxed),
        ))
        .has_tag(&tag::Block::MINECRAFT_ANVIL);
        self.hurts.store(
            nbt.get_bool("HurtEntities").unwrap_or(is_anvil),
            Ordering::Relaxed,
        );
        let amount = nbt.get_numeric_float("FallHurtAmount").unwrap_or(0.0);
        let max = nbt.get_int("FallHurtMax").unwrap_or(40);
        self.stalactite_damage
            .0
            .store(amount.to_bits(), Ordering::Relaxed);
        self.stalactite_damage.1.store(max, Ordering::Relaxed);
        self.drop_item
            .store(nbt.get_bool("DropItem").unwrap_or(true), Ordering::Relaxed);
        self.cancel_drop.store(
            nbt.get_bool("CancelDrop").unwrap_or(false),
            Ordering::Relaxed,
        );
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    fn tick(&self, caller: &dyn EntityBase, _server: &Server) {
        let entity = &self.entity;
        self.time.fetch_add(1, Ordering::Relaxed);
        let mut velo = entity.velocity.load();
        if !entity.has_no_gravity() {
            velo.y -= self.get_gravity();
        }

        entity.velocity.store(velo);

        entity.move_entity(caller, velo);
        entity.tick_block_collisions(caller);
        // vanilla `FallingBlockEntity.tick`: concrete powder that is inside a water cell lands at once
        let current_pos = {
            let p = entity.pos.load();
            BlockPos::floored(p.x, p.y, p.z)
        };
        let concrete_in_water = Block::from_state_id(BlockStateId::new_or_air(
            self.block_state_id.load(Ordering::Relaxed),
        ))
        .has_tag(&tag::Block::MINECRAFT_CONCRETE_POWDERS)
            && FallingBlock::can_solidify(entity.world.load().get_block_state(&current_pos));
        if entity.on_ground.load(Ordering::Relaxed) || concrete_in_water {
            entity
                .velocity
                .store(entity.velocity.load().multiply(0.7, -0.5, 0.7));
            let world = entity.world.load();
            let landing_pos = if concrete_in_water {
                current_pos
            } else {
                self.entity.block_pos.load()
            };
            let (current_block, current_state) = world.get_block_and_state(&landing_pos);
            // Vanilla waits until a piston has finished moving a block through the landing cell.
            if current_block != &Block::MOVING_PISTON {
                let mut state_id =
                    BlockStateId::new_or_air(self.block_state_id.load(Ordering::Relaxed));
                self.cause_fall_damage(caller, &mut state_id);
                let block = Block::from_state_id(state_id);
                // Vanilla `BrushableBlock.tick` disables the drop, and the landed suspicious sand/gravel
                // breaks (`onBrokenAfterFall`): nothing is placed and nothing drops.
                // `cancelDrop` (set by `BrushableBlock.tick` through `disableDrop`, or by `CancelDrop` in the entity data): the falling block
                // breaks, `callOnBrokenAfterFall` runs `BrushableBlock.onBrokenAfterFall`.
                if (block == &Block::SUSPICIOUS_SAND || block == &Block::SUSPICIOUS_GRAVEL)
                    && self.cancel_drop.load(Ordering::Relaxed)
                {
                    // Vanilla `BrushableBlock.onBrokenAfterFall`: the destroy event at the entity's box centre (particles
                    // only when the entity is silent: `LevelEvent.playParticlesAndSoundDestroyBlock`) and `BLOCK_DESTROY`.
                    let bounding_box = entity.bounding_box.load();
                    let center = Vector3::new(
                        f64::midpoint(bounding_box.min.x, bounding_box.max.x),
                        f64::midpoint(bounding_box.min.y, bounding_box.max.y),
                        f64::midpoint(bounding_box.min.z, bounding_box.max.z),
                    );
                    world.sync_world_event(
                        if entity.is_silent() {
                            pumpkin_data::world::WorldEvent::ParticlesDestroyBlock
                        } else {
                            pumpkin_data::world::WorldEvent::ParticlesAndSoundDestroyBlock
                        },
                        BlockPos::floored_v(center),
                        i32::from(state_id.as_u16()),
                    );
                    world.emit_game_event_with_context(
                        pumpkin_data::game_event::GameEvent::BlockDestroy.name(),
                        center,
                        &crate::world::game_event::GameEventContext {
                            source_entity: Some(caller),
                        },
                    );
                    self.entity.remove();
                    return;
                }
                let (below_block, below_state) = world.get_block_and_state(&landing_pos.down());
                // Vanilla bubble columns are `replaceable` and hold water.
                let landing_in_water =
                    world.fluid_state_has_tag(&landing_pos, &tag::Fluid::MINECRAFT_WATER);
                // Vanilla waterlogs with `getFluidState().is(Fluids.WATER)`: only the source fluid, not flowing water.
                let landing_in_water_source =
                    world.get_fluid_and_fluid_state(&landing_pos).1.is_source && landing_in_water;
                let may_replace = can_replace_with_other_block(current_block, current_state)
                    || current_block == &Block::BUBBLE_COLUMN;
                // vanilla: concrete powder inside a water cell never counts the cell below as free
                let would_continue_falling =
                    FallingBlock::can_fall_through(below_state, below_block) && !concrete_in_water;
                let would_survive = world.block_registry.can_place_at(
                    None,
                    Some(&**world),
                    &**world,
                    None,
                    block,
                    state_id.to_state(),
                    &landing_pos,
                    None,
                    None,
                ) && !would_continue_falling;
                if may_replace && would_survive {
                    if block.has_tag(&tag::Block::MINECRAFT_CONCRETE_POWDERS)
                        && (landing_in_water
                            || FallingBlock::should_solidify(&**world, &landing_pos))
                        && let Some(name) = block.name.strip_suffix("_powder")
                        && let Some(concrete) = Block::from_name(name)
                    {
                        state_id = concrete.default_state.id;
                    }
                    // Vanilla keeps a waterloggable block waterlogged when it lands in water.
                    if landing_in_water_source
                        && let Some(waterlogged) = state_id.to_state().set_waterlogged(true)
                    {
                        state_id = waterlogged.id;
                    }
                    world.set_block_state(&landing_pos, state_id, BlockFlags::NOTIFY_ALL);
                    // block updates to watchers before the despawn, else a invisible block gap until the tick flush.
                    let placed = world.get_block_state_id(&landing_pos);
                    world.send_to_tracking_players_editioned(
                        entity,
                        &CBlockUpdate::new(landing_pos, i32::from(placed.as_u16()).into()),
                        &CUpdateBlock::new(landing_pos, BlockState::to_be_network_id(placed)),
                    );
                    // Vanilla `AnvilBlock.onLand`: level event 1031 unless the falling block is silent
                    if block.has_tag(&tag::Block::MINECRAFT_ANVIL)
                        && !entity.is_silent()
                        && self.from_block.load(Ordering::Relaxed)
                    {
                        world.sync_world_event(
                            pumpkin_data::world::WorldEvent::SoundAnvilLand,
                            landing_pos,
                            0,
                        );
                    }
                } else if world.level_info.load().game_rules.entity_drops
                    && !self.cancel_drop.load(Ordering::Relaxed)
                    && self.drop_item.load(Ordering::Relaxed)
                    && let Some(item) = Item::from_id(block.item_id)
                {
                    // Vanilla `callOnBrokenAfterFall`: `AnvilBlock` 1029, `PointedDripstoneBlock` 1045 (unless silent)
                    if !entity.is_silent() && self.from_block.load(Ordering::Relaxed) {
                        if block.has_tag(&tag::Block::MINECRAFT_ANVIL) {
                            world.sync_world_event(
                                pumpkin_data::world::WorldEvent::SoundAnvilBroken,
                                landing_pos,
                                0,
                            );
                        } else if block == &Block::POINTED_DRIPSTONE {
                            world.sync_world_event(
                                pumpkin_data::world::WorldEvent::SoundPointedDripstoneLand,
                                landing_pos,
                                0,
                            );
                        }
                    }
                    entity.spawn_at_location(ItemStack::new(1, item));
                }
                self.entity.remove();
            }
        } else {
            // Vanilla: a block falling for more than 100 ticks outside the world, or 600 ticks anywhere, drops as an item.
            let time = self.time.load(Ordering::Relaxed);
            let world = entity.world.load();
            let y = entity.block_pos.load().0.y;
            if (time > 100 && (y <= world.min_y || y > world.get_top_y())) || time > 600 {
                let block = Block::from_state_id(BlockStateId::new_or_air(
                    self.block_state_id.load(Ordering::Relaxed),
                ));
                if world.level_info.load().game_rules.entity_drops
                    && let Some(item) = Item::from_id(block.item_id)
                {
                    entity.spawn_at_location(ItemStack::new(1, item));
                }
                entity.remove();
            }
        }

        entity.velocity.store(
            entity
                .velocity
                .load()
                .multiply(AIR_DRAG, AIR_DRAG, AIR_DRAG),
        );
    }

    fn init_data_tracker(&self) {
        self.entity.set_synced_data(
            pumpkin_data::tracked_data::falling_block::START_POS,
            self.entity.block_pos.load(),
        );
    }

    fn get_entity(&self) -> &Entity {
        &self.entity
    }

    fn get_living_entity(&self) -> Option<&LivingEntity> {
        None
    }
    fn damage(&self, _caller: &dyn EntityBase, _amount: f32, _damage_type: DamageType) -> bool {
        false
    }

    fn get_gravity(&self) -> f64 {
        0.04
    }

    fn entity_bedrock_spawn_metadata(
        &self,
    ) -> Option<pumpkin_protocol::bedrock::client::set_actor_data::SyncedActorDataList> {
        let mut meta =
            pumpkin_protocol::bedrock::client::set_actor_data::SyncedActorDataList::new();
        let runtime_id = BlockState::to_be_network_id(BlockStateId::new_or_air(
            self.block_state_id.load(Ordering::Relaxed),
        ));
        meta.set(
            pumpkin_protocol::bedrock::client::set_actor_data::entity_data_key::VARIANT,
            pumpkin_protocol::bedrock::client::set_actor_data::MetadataValue::Int(
                runtime_id as i32,
            ),
        );
        Some(meta)
    }

    fn bedrock_y_offset(&self) -> f64 {
        0.49
    }

    fn cast_any(&self) -> &dyn std::any::Any {
        self
    }
}
