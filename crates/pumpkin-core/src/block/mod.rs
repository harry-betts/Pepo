use pumpkin_data::tag::{self, Taggable};
use pumpkin_data::{Block, BlockId, BlockState};

use pumpkin_data::BlockStateId;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::random::{RandomGenerator, get_seed, xoroshiro128::Xoroshiro};

use crate::entity::experience_orb::ExperienceOrbEntity;
use crate::entity::player::Player;
use crate::world::World;
use crate::world::loot::LootContextParameters;
use std::sync::Arc;

pub mod blocks;
pub mod container_meta;
pub mod entities;
pub mod fluid;
pub mod registry;
pub mod viewer;

use crate::block::registry::BlockActionResult;
use crate::entity::EntityBase;
use crate::server::Server;
use pumpkin_data::BlockDirection;
use pumpkin_data::block_rotation::{Mirror, Rotation};
use pumpkin_data::data_component_impl::EquipmentSlot;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_inventory::screen_handler::ScreenHandlerFactory;
use pumpkin_protocol::java::server::play::SUseItemOn;
use pumpkin_util::math::boundingbox::BoundingBox;
use pumpkin_util::math::vector3::Vector3;
use pumpkin_world::world::{BlockAccessor, BlockFlags};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathComputationType {
    Land,
    Water,
    Air,
}

pub trait BlockMetadata {
    fn ids() -> Box<[BlockId]>;
}

pub trait FluidMetadata {
    fn ids() -> Box<[u16]>;
}

pub(crate) fn stop_vertical_movement_after_fall(entity: &dyn EntityBase) {
    let entity = entity.get_entity();
    let mut velocity = entity.velocity.load();
    velocity.y = 0.0;
    entity.velocity.store(velocity);
}

pub(crate) fn bounce_entity_after_fall(entity: &dyn EntityBase, bounce_multiplier: f64) {
    let base_entity = entity.get_entity();
    let mut velocity = base_entity.velocity.load();

    if base_entity.is_sneaking() {
        velocity.y = 0.0;
    } else if velocity.y < 0.0 {
        let entity_factor = if entity.get_living_entity().is_some() {
            1.0
        } else {
            0.8
        };
        velocity.y = -velocity.y * bounce_multiplier * entity_factor;
    }

    base_entity.velocity.store(velocity);
}

pub trait BlockBehaviour: Send + Sync {
    fn is_valid_bonemeal_target(&self, _args: BonemealArgs<'_>) -> bool {
        false
    }

    fn is_bonemeal_success(&self, _args: BonemealArgs<'_>) -> bool {
        true
    }

    fn perform_bonemeal(&self, _args: BonemealArgs<'_>) {}

    fn normal_use(&self, _args: NormalUseArgs<'_>) -> BlockActionResult {
        BlockActionResult::Pass
    }

    fn get_screen_handler_factory(
        &self,
        _args: GetScreenHandlerFactoryArgs<'_>,
    ) -> Option<Box<dyn ScreenHandlerFactory>> {
        None
    }

    fn use_with_item(&self, _args: UseWithItemArgs<'_>) -> BlockActionResult {
        BlockActionResult::PassToDefaultBlockAction
    }

    fn on_entity_collision(&self, _args: OnEntityCollisionArgs<'_>) {}

    fn on_projectile_hit(&self, _args: OnProjectileHitArgs<'_>) {}

    /// Called when an entity is standing on / walking over the top face of this block.
    fn on_entity_step(&self, _args: OnEntityStepArgs<'_>) {}

    fn should_drop_items_on_explosion(&self) -> bool {
        true
    }

    fn explode(&self, _args: ExplodeArgs<'_>) {}

    /// The part of vanilla `getDrops` that needs the block entity: an explosion is about to destroy the block.
    /// `cause` is the explosion's direct source entity here, `indirect` its indirect one.
    fn before_exploded(
        &self,
        _args: ExplodeArgs<'_>,
        _indirect: Option<&Arc<dyn crate::entity::EntityBase>>,
    ) {
    }

    /// Vanilla `Block.playerWillDestroy` / `playerDestroy`: a player is about to break the block; it and its block
    /// entity are still in the world. A state change made here is what the loot table sees.
    fn player_will_destroy(&self, _args: BrokenArgs<'_>) {}

    /// Vanilla `onExplosionHit` for explosions that only trigger blocks (wind charges): buttons, levers, bells.
    fn on_trigger_explosion_hit(&self, _args: ExplodeArgs<'_>) {}

    /// Handles the block event, which is an event specific to a block with an integer ID and data.
    ///
    /// returns whether the event was handled successfully
    fn on_synced_block_event(&self, _args: OnSyncedBlockEventArgs<'_>) -> bool {
        false
    }

    /// getPlacementState in source code
    fn on_place(&self, args: OnPlaceArgs<'_>) -> BlockStateId {
        args.block.default_state.id
    }

    fn random_tick(&self, _args: RandomTickArgs<'_>) {}

    fn can_place_at(&self, _args: CanPlaceAtArgs<'_>) -> bool {
        true
    }

    fn can_update_at(&self, _args: CanUpdateAtArgs<'_>) -> bool {
        false
    }

    /// onBlockAdded in source code
    fn placed(&self, _args: PlacedArgs<'_>) {}

    fn player_placed(&self, _args: PlayerPlacedArgs<'_>) {}

    fn on_landed_upon(&self, args: OnLandedUponArgs<'_>) {
        if let Some(living) = args.entity.get_living_entity() {
            let reduced_fall_distance =
                args.fall_distance * f64::from(1.0 - args.block.fall_distance_reduction);
            living.handle_fall_damage(args.entity, reduced_fall_distance, 1.0);
        }
    }

    fn update_entity_movement_after_fall_on(&self, args: UpdateEntityMovementAfterFallOnArgs<'_>) {
        if args.block.bounce_restitution > 0.0 {
            bounce_entity_after_fall(args.entity, f64::from(args.block.bounce_restitution));
        } else {
            stop_vertical_movement_after_fall(args.entity);
        }
    }

    /// Called when a player starts digging this block, except in creative.
    fn attack(&self, _args: AttackArgs<'_>) {}

    fn broken(&self, _args: BrokenArgs<'_>) {}

    fn on_neighbor_update(&self, _args: OnNeighborUpdateArgs<'_>) {}

    /// Called if a block state is replaced or it replaces another state
    fn prepare(&self, _args: PrepareArgs<'_>) {}

    fn get_state_for_neighbor_update(
        &self,
        args: GetStateForNeighborUpdateArgs<'_>,
    ) -> BlockStateId {
        args.state_id
    }

    fn on_scheduled_tick(&self, _args: OnScheduledTickArgs<'_>) {}

    fn on_state_replaced(&self, _args: OnStateReplacedArgs<'_>) {}

    // --- Redstone/Comparator Methods ---

    /// Sides where redstone connects to
    fn emits_redstone_power(&self, _args: EmitsRedstonePowerArgs<'_>) -> bool {
        false
    }

    /// Weak redstone power, aka. block that should be powered needs to be directly next to the source block
    fn get_weak_redstone_power(&self, _args: GetRedstonePowerArgs<'_>) -> u8 {
        0
    }

    /// Strong redstone power. this can power a block that then gives power
    fn get_strong_redstone_power(&self, _args: GetRedstonePowerArgs<'_>) -> u8 {
        0
    }

    fn get_comparator_output(&self, _args: GetComparatorOutputArgs<'_>) -> Option<u8> {
        None
    }

    fn get_inside_collision_shape(&self, _args: GetInsideCollisionShapeArgs<'_>) -> BoundingBox {
        BoundingBox::full_block()
    }

    fn mirror(&self, block: &Block, state_id: BlockStateId, mirror: Mirror) -> &'static BlockState {
        block.mirror(state_id, mirror)
    }

    fn rotate(
        &self,
        block: &Block,
        state_id: BlockStateId,
        rotation: Rotation,
    ) -> &'static BlockState {
        block.rotate(state_id, rotation)
    }

    fn is_pathfindable(&self, state: &BlockState, computation_type: PathComputationType) -> bool {
        match computation_type {
            PathComputationType::Water => {
                World::get_fluid_from_state_id(state.id).has_tag(&tag::Fluid::MINECRAFT_WATER)
            }
            PathComputationType::Land | PathComputationType::Air => !state.is_full_cube(),
        }
    }
}

#[derive(Clone, Copy)]
pub struct BonemealArgs<'a> {
    pub world: &'a Arc<World>,
    pub block: &'a Block,
    pub position: &'a BlockPos,
    pub state_id: BlockStateId,
}

pub struct NormalUseArgs<'a> {
    pub server: &'a Server,
    pub world: &'a Arc<World>,
    pub block: &'a Block,
    pub position: &'a BlockPos,
    pub player: &'a Arc<Player>,
    pub hit: &'a BlockHitResult<'a>,
}

#[derive(Clone, Copy)]
pub struct GetScreenHandlerFactoryArgs<'a> {
    pub server: &'a Server,
    pub world: &'a Arc<World>,
    pub block: &'a Block,
    pub position: &'a BlockPos,
    pub player: &'a Arc<Player>,
}

pub struct UseWithItemArgs<'a> {
    pub server: &'a Server,
    pub world: &'a Arc<World>,
    pub block: &'a Block,
    pub position: &'a BlockPos,
    pub player: &'a Arc<Player>,
    pub hit: &'a BlockHitResult<'a>,
    pub item_stack: &'a mut ItemStack,
    pub equipment_slot: &'a EquipmentSlot,
}

pub struct BlockHitResult<'a> {
    pub face: &'a BlockDirection,
    pub cursor_pos: &'a Vector3<f32>,
}

pub struct OnEntityCollisionArgs<'a> {
    pub server: &'a Server,
    pub world: &'a Arc<World>,
    pub block: &'a Block,
    pub state: &'a BlockState,
    pub position: &'a BlockPos,
    pub entity: &'a dyn EntityBase,
}

pub struct OnProjectileHitArgs<'a> {
    pub server: &'a Server,
    pub world: &'a Arc<World>,
    pub block: &'a Block,
    pub state: &'a BlockState,
    pub position: &'a BlockPos,
    pub projectile: &'a dyn EntityBase,
    pub hit_pos: &'a Vector3<f64>,
}

pub struct OnEntityStepArgs<'a> {
    pub world: &'a Arc<World>,
    pub block: &'a Block,
    pub state: &'a BlockState,
    pub position: &'a BlockPos,
    pub entity: &'a dyn EntityBase,
    pub below_supporting_block: bool,
}

pub struct ExplodeArgs<'a> {
    /// Vanilla `Explosion.getIndirectSourceEntity`.
    pub cause: Option<&'a Arc<dyn crate::entity::EntityBase>>,
    pub world: &'a Arc<World>,
    pub block: &'a Block,
    pub position: &'a BlockPos,
}

pub struct OnSyncedBlockEventArgs<'a> {
    pub world: &'a Arc<World>,
    pub block: &'a Block,
    pub position: &'a BlockPos,
    pub r#type: u8,
    pub data: u8,
}

pub struct OnPlaceArgs<'a> {
    pub server: &'a Server,
    pub world: &'a World,
    pub block: &'a Block,
    pub position: &'a BlockPos,
    pub direction: BlockDirection,
    pub player: &'a Player,
    pub replacing: BlockIsReplacing,
    pub use_item_on: &'a SUseItemOn,
}

pub struct RandomTickArgs<'a> {
    pub world: &'a Arc<World>,
    pub block: &'a Block,
    pub position: &'a BlockPos,
}

pub struct CanPlaceAtArgs<'a> {
    pub server: Option<&'a Server>,
    pub world: Option<&'a World>,
    pub block_accessor: &'a dyn BlockAccessor,
    pub block: &'a Block,
    pub state: &'a BlockState,
    pub position: &'a BlockPos,
    pub direction: Option<BlockDirection>,
    pub player: Option<&'a Player>,
    pub use_item_on: Option<&'a SUseItemOn>,
}

pub struct CanUpdateAtArgs<'a> {
    pub world: &'a World,
    pub block: &'a Block,
    pub state_id: BlockStateId,
    pub position: &'a BlockPos,
    pub direction: BlockDirection,
    pub player: &'a Player,
    pub use_item_on: &'a SUseItemOn,
}

pub struct PlacedArgs<'a> {
    pub world: &'a Arc<World>,
    pub block: &'a Block,
    pub state_id: BlockStateId,
    pub old_state_id: BlockStateId,
    pub position: &'a BlockPos,
    pub notify: bool,
}

pub struct PlayerPlacedArgs<'a> {
    pub world: &'a Arc<World>,
    pub block: &'a Block,
    pub state_id: BlockStateId,
    pub position: &'a BlockPos,
    pub direction: BlockDirection,
    pub player: &'a Player,
}

pub struct OnLandedUponArgs<'a> {
    pub world: &'a Arc<World>,
    pub block: &'a Block,
    pub fall_distance: f64,
    pub entity: &'a dyn EntityBase,
}

pub struct UpdateEntityMovementAfterFallOnArgs<'a> {
    pub block: &'a Block,
    pub entity: &'a dyn EntityBase,
}

pub struct AttackArgs<'a> {
    pub world: &'a Arc<World>,
    pub block: &'a Block,
    pub state: &'a BlockState,
    pub position: &'a BlockPos,
    pub player: &'a Arc<Player>,
}

pub struct BrokenArgs<'a> {
    pub block: &'a Block,
    pub player: &'a Arc<Player>,
    pub position: &'a BlockPos,
    pub server: &'a Server,
    pub world: &'a Arc<World>,
    pub state: &'a BlockState,
}

pub struct OnNeighborUpdateArgs<'a> {
    pub world: &'a Arc<World>,
    pub block: &'a Block,
    pub position: &'a BlockPos,
    pub source_block: &'a Block,
    pub notify: bool,
}

pub struct PrepareArgs<'a> {
    pub world: &'a Arc<World>,
    pub block: &'a Block,
    pub state_id: BlockStateId,
    pub position: &'a BlockPos,
    pub flags: BlockFlags,
}

pub struct GetStateForNeighborUpdateArgs<'a> {
    pub world: &'a World,
    pub block: &'a Block,
    pub state_id: BlockStateId,
    pub position: &'a BlockPos,
    pub direction: BlockDirection,
    pub neighbor_position: &'a BlockPos,
    pub neighbor_state_id: BlockStateId,
}

pub struct OnScheduledTickArgs<'a> {
    pub world: &'a Arc<World>,
    pub block: &'a Block,
    pub position: &'a BlockPos,
}

pub struct OnStateReplacedArgs<'a> {
    pub world: &'a Arc<World>,
    pub block: &'a Block,
    pub old_state_id: BlockStateId,
    pub position: &'a BlockPos,
    pub moved: bool,
}

pub struct EmitsRedstonePowerArgs<'a> {
    pub block: &'a Block,
    pub state: &'a BlockState,
    pub direction: BlockDirection,
}

pub struct GetRedstonePowerArgs<'a> {
    pub world: &'a World,
    pub block: &'a Block,
    pub state: &'a BlockState,
    pub position: &'a BlockPos,
    pub direction: BlockDirection,
}

pub struct GetComparatorOutputArgs<'a> {
    pub world: &'a World,
    pub block: &'a Block,
    pub state: &'a BlockState,
    pub position: &'a BlockPos,
    /// Face of this block that the reading comparator sits against.
    pub direction: BlockDirection,
}

pub struct GetInsideCollisionShapeArgs<'a> {
    pub world: &'a World,
    pub block: &'a Block,
    pub state: &'a BlockState,
    pub position: &'a BlockPos,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct BlockEvent {
    pub pos: BlockPos,
    /// The block that was at `pos` when the event was queued. The event is dropped when another block is there
    /// by the time it runs (vanilla `ServerLevel.doBlockEvent`).
    pub block: u16,
    pub r#type: u8,
    pub data: u8,
}

/// Pending block events in the order they were queued. An identical pending event is ignored (vanilla keeps an
/// ordered set).
#[derive(Default)]
pub struct BlockEventQueue {
    order: std::collections::VecDeque<BlockEvent>,
    pending: std::collections::HashSet<BlockEvent>,
}

impl BlockEventQueue {
    pub fn push(&mut self, event: BlockEvent) {
        if self.pending.insert(event) {
            self.order.push_back(event);
        }
    }

    pub fn pop(&mut self) -> Option<BlockEvent> {
        let event = self.order.pop_front()?;
        self.pending.remove(&event);
        Some(event)
    }

    pub fn retain(&mut self, mut keep: impl FnMut(&BlockEvent) -> bool) {
        self.order.retain(|event| keep(event));
        self.pending.retain(|event| keep(event));
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }
}

#[cfg(test)]
mod block_event_tests {
    use super::{BlockEvent, BlockEventQueue};
    use pumpkin_util::math::position::BlockPos;

    #[test]
    fn identical_pending_events_are_queued_once() {
        let event = BlockEvent {
            pos: BlockPos::new(1, 2, 3),
            block: 4,
            r#type: 1,
            data: 0,
        };
        let other_block = BlockEvent { block: 5, ..event };
        let mut queue = BlockEventQueue::default();
        queue.push(event);
        queue.push(other_block);
        queue.push(event);
        assert!(queue.pop() == Some(event));
        // once it has run, the same event can be queued again
        queue.push(event);
        assert!(queue.pop() == Some(other_block));
        assert!(queue.pop() == Some(event));
        assert!(queue.is_empty());
    }
}

/// Generates the loot of `block` at `pos` without spawning it (vanilla `BlockState.getDrops`; stacks whose count ended
/// at 0 stay in the list as empty stacks).
pub fn block_loot_stacks(
    world: &Arc<World>,
    block: &Block,
    pos: &BlockPos,
    params: &LootContextParameters,
) -> Vec<ItemStack> {
    let Some(loot_table) = block.loot_table.and_then(|key| world.get_loot_table(key)) else {
        return Vec::new();
    };
    // Vanilla exposes the block entity's components to the loot function before
    // evaluating drops. Applying them afterwards would bypass include/exclude
    // filters (for example, decorated pots copy decorations, not contents).
    let block_entity_components = params.block_entity_components.clone().or_else(|| {
        let entity = world.get_block_entity(pos)?;
        let item = pumpkin_data::item::Item::from_id(block.item_id)?;
        let mut source = ItemStack::new(1, item);
        entity.collect_item_components(&mut source);
        Some(Arc::new(
            source
                .patch
                .into_iter()
                .filter_map(|(id, value)| value.map(|v| (id, v)))
                .collect(),
        ))
    });
    let params = LootContextParameters {
        world: Some(world),
        block_entity_components,
        tool: Some(
            params
                .tool
                .clone()
                .unwrap_or_else(|| ItemStack::EMPTY.clone()),
        ),
        ..params.clone()
    };
    crate::world::loot::generate_loot_from_handle_with_empty(&loot_table, 0, &params)
}

pub fn drop_loot(
    world: &Arc<World>,
    block: &Block,
    pos: &BlockPos,
    experience: bool,
    params: &LootContextParameters,
) {
    // vanilla `Block.popResource` / `popExperience` only spawn when the `block_drops` rule is on
    let drops_enabled = world.level_info.load().game_rules.block_drops;
    {
        let items = if drops_enabled {
            block_loot_stacks(world, block, pos, params)
        } else {
            Vec::new()
        };
        if !items.is_empty() {
            let mut event = crate::plugin::block::block_drop_item::BlockDropItemEvent {
                block_pos: *pos,
                world: world.clone(),
                player: None,
                items,
                cancelled: false,
            };
            if let Some(server) = world.server.upgrade() {
                server.plugin_manager.fire_blocking(&server, &mut event);
            }
            if !event.cancelled {
                for stack in event.items {
                    world.drop_stack(pos, stack);
                }
            }
        }
    }

    // vanilla `InfestedBlock.spawnAfterBreak`: `!EnchantmentHelper.hasTag(tool, PREVENTS_INFESTED_SPAWNS)`, part of every
    // `dropResources` (player, command, explosion)
    let prevents_infested = params.tool.as_ref().is_some_and(|tool| {
        crate::enchantment::EnchantmentHelper::has_tag(
            tool,
            &pumpkin_data::tag::Enchantment::MINECRAFT_PREVENTS_INFESTED_SPAWNS,
        )
    });
    if blocks::infested::is_infested(block)
        && world.level_info.load().game_rules.block_drops
        && !prevents_infested
    {
        blocks::infested::spawn_infestation(world, pos);
    }

    if experience
        && drops_enabled
        && let Some(experience) = &block.experience
    {
        let mut random = RandomGenerator::Xoroshiro(Xoroshiro::from_seed(get_seed()));
        let mut amount = experience.experience.get(&mut random);
        // vanilla `EnchantmentHelper.processBlockExperience`: the tool's `block_experience` effects (Silk Touch sets 0)
        if let Some(tool) = params.tool.as_ref() {
            amount = crate::enchantment::engine::modify_block_experience(
                tool,
                Some(world),
                amount as f32,
            )
            .max(0.0) as i32;
        }
        if amount > 0 {
            let mut event = crate::plugin::block::block_exp::BlockExpEvent {
                block_pos: *pos,
                world: world.clone(),
                exp: amount,
            };
            if let Some(server) = world.server.upgrade() {
                server.plugin_manager.fire_blocking(&server, &mut event);
            }
            if event.exp > 0 {
                ExperienceOrbEntity::spawn(world, pos.to_f64(), event.exp as u32);
            }
        }
    }
}

pub fn calc_block_breaking(player: &Player, state: &BlockState, block: &'static Block) -> f32 {
    crate::entity::mining::destroy_progress(
        player.get_mining_speed(block),
        state.hardness,
        player.can_harvest(state, block),
    )
}

#[derive(PartialEq, Eq, Debug)]
pub enum BlockIsReplacing {
    Itself(BlockStateId),
    Water(u8),
    Other,
    None,
}

impl BlockIsReplacing {
    #[must_use]
    /// Returns true if the block was a water source block.
    pub const fn water_source(&self) -> bool {
        match self {
            // Level 0 means the water is a source block
            Self::Water(level) => *level == 0,
            _ => false,
        }
    }
}

/// Vanilla `Block.isExceptionForConnection`.
#[must_use]
pub fn is_exception_for_connection(block: &Block) -> bool {
    block.has_tag(&tag::Block::MINECRAFT_LEAVES)
        || block == &Block::BARRIER
        || block == &Block::CARVED_PUMPKIN
        || block == &Block::JACK_O_LANTERN
        || block == &Block::MELON
        || block == &Block::PUMPKIN
        || block.has_tag(&tag::Block::MINECRAFT_SHULKER_BOXES)
}

/// Vanilla `Block.canSupportCenter`.
#[must_use]
pub fn can_support_center(
    block_accessor: &dyn BlockAccessor,
    pos: &BlockPos,
    direction: BlockDirection,
) -> bool {
    let (block, state) = block_accessor.get_block_and_state(pos);
    if direction == BlockDirection::Down
        && block.has_tag(&tag::Block::MINECRAFT_UNSTABLE_BOTTOM_CENTER)
    {
        return false;
    }
    state.is_center_solid(direction)
}

/// Vanilla `AbstractContainerMenu.getRedstoneSignalFromBlockEntity`: read a block
/// entity's own inventory as a comparator would.
#[must_use]
pub fn container_comparator_output(args: &GetComparatorOutputArgs<'_>) -> Option<u8> {
    let entity = args.world.get_block_entity(args.position)?;
    entity.unpack_loot_for_access(args.world);
    let inventory = entity.get_inventory()?;
    Some(calculate_comparator_output(inventory.as_ref()))
}

pub fn calculate_comparator_output(inventory: &dyn pumpkin_inventory::Inventory) -> u8 {
    let size = inventory.size();
    if size == 0 {
        return 0;
    }
    let mut fill_sum = 0.0;
    let mut non_empty_count = 0;
    for i in 0..size {
        let stack = inventory.get_stack(i);
        if !stack.is_empty() {
            let max_stack = stack.get_max_stack_size() as f32;
            let count = stack.item_count as f32;
            fill_sum += count / max_stack;
            non_empty_count += 1;
        }
    }
    if non_empty_count == 0 {
        return 0;
    }
    let percentage = fill_sum / (size as f32);
    let output = 1.0 + percentage * 14.0;
    output.floor() as u8
}

/// Vanilla `Projectile.mayInteract` and `Projectile.mayBreak`: an impact projectile with `projectilesCanBreakBlocks` on whose owner may break the
/// block (`ownerCanBreakBlock`: the projectile's `can_break` predicate, else no owner -> the server's default game mode
/// is not adventure, a player owner -> not in adventure mode, any other owner -> `mobGriefing`).
pub(crate) fn projectile_may_break(
    world: &World,
    projectile: &dyn EntityBase,
    pos: &BlockPos,
) -> bool {
    let rules = world.level_info.load();
    if !projectile
        .get_entity()
        .entity_type
        .has_tag(&pumpkin_data::tag::EntityType::MINECRAFT_IMPACT_PROJECTILES)
        || !rules.game_rules.projectiles_can_break_blocks
    {
        return false;
    }
    // `Projectile.mayInteract` (every caller asks it together with `mayBreak`): a player owner needs
    // `Player.mayInteract` (outside spawn protection), any other owner `mobGriefing`
    if let Some(owner) = projectile.get_owner_entity() {
        if let Some(player) = owner.get_player() {
            if world.is_in_spawn_protection(player, pos)
                || !world
                    .worldborder
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .contains_block(pos.0.x, pos.0.z)
            {
                return false;
            }
        } else if !rules.game_rules.mob_griefing {
            return false;
        }
    }
    // `Projectile.canBreak`: from the entity data (`can_break`) or the `can_break` of the item it was made from
    let block = world.get_block(pos);
    let from_entity_data = projectile
        .get_projectile_owner()
        .and_then(crate::entity::projectile::owner::ProjectileOwner::can_break)
        .and_then(|tag| pumpkin_data::data_component_impl::CanBreakImpl::read_data(&tag))
        .is_some_and(|can_break| can_break.matches_block(block));
    let from_item = projectile.get_projectile_item().is_some_and(|stack| {
        stack
            .get_data_component::<pumpkin_data::data_component_impl::CanBreakImpl>()
            .is_some_and(|can_break| can_break.matches_block(block))
    });
    if from_entity_data || from_item {
        return true;
    }
    match projectile.get_owner_entity() {
        None => world.server.upgrade().is_none_or(|server| {
            server.basic_config.default_gamemode != pumpkin_util::GameMode::Adventure
        }),
        Some(owner) => owner
            .get_player()
            .map_or(rules.game_rules.mob_griefing, |player| {
                player.gamemode.load() != pumpkin_util::GameMode::Adventure
            }),
    }
}

pub fn push_entities_up(
    world: &World,
    old_state: &BlockState,
    new_state: &BlockState,
    pos: &BlockPos,
) {
    // Shapes.join(old, new, ONLY_SECOND). Block shapes are boxes, so an old box under a new
    // box's whole footprint only raises that box's floor.
    let origin = pos.0.to_f64();
    let added: Vec<BoundingBox> = new_state
        .get_block_collision_shapes()
        .filter_map(|mut shape| {
            for old in old_state.get_block_collision_shapes() {
                if old.min.x <= shape.min.x
                    && old.max.x >= shape.max.x
                    && old.min.z <= shape.min.z
                    && old.max.z >= shape.max.z
                    && old.min.y <= shape.min.y
                    && old.max.y > shape.min.y
                {
                    shape.min.y = old.max.y;
                }
            }
            (shape.max.y > shape.min.y).then(|| shape.shift(origin))
        })
        .collect();
    let Some(bounds) = added.iter().copied().reduce(|a, b| {
        BoundingBox::new(
            Vector3::new(
                a.min.x.min(b.min.x),
                a.min.y.min(b.min.y),
                a.min.z.min(b.min.z),
            ),
            Vector3::new(
                a.max.x.max(b.max.x),
                a.max.y.max(b.max.y),
                a.max.z.max(b.max.z),
            ),
        )
    }) else {
        return;
    };

    let entities = world.get_entities_at_box(&bounds).into_iter().chain(
        world
            .get_players_at_box(&bounds)
            .into_iter()
            .map(|player| player as Arc<dyn EntityBase>),
    );
    for entity in entities {
        let raised = entity
            .get_entity()
            .bounding_box
            .load()
            .shift(Vector3::new(0.0, 1.0, 0.0));
        let offset = added
            .iter()
            .filter(|shape| {
                shape.min.x < raised.max.x
                    && shape.max.x > raised.min.x
                    && shape.min.z < raised.max.z
                    && shape.max.z > raised.min.z
                    && shape.max.y <= raised.min.y
            })
            .map(|shape| shape.max.y - raised.min.y)
            .fold(-1.0f64, f64::max);
        let target = entity.get_entity().pos.load() + Vector3::new(0.0, 1.0 + offset, 0.0);
        let entity_world = entity.get_entity().world.load_full();
        entity.teleport(target, None, None, entity_world);
    }
}
