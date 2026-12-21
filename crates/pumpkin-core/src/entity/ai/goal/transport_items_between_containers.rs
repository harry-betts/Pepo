use std::sync::{Arc, Weak};

use pumpkin_data::block_properties::{ChestLikeProperties, ChestType};
use pumpkin_data::data_component_impl::EquipmentSlot;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::sound::Sound;
use pumpkin_data::tag::{self, Taggable};
use pumpkin_data::{Block, BlockStateId};
use pumpkin_inventory::Inventory;
use pumpkin_inventory::double::DoubleInventory;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector2::Vector2;
use pumpkin_util::math::vector3::Vector3;
use rand::RngExt;

use super::{Controls, Goal};
use crate::block::container_meta::LockCode;
use crate::block::entities::BlockEntity;
use crate::block::entities::chest::ChestBlockEntity;
use crate::block::entities::trapped_chest::TrappedChestBlockEntity;
use crate::entity::ai::pathfinder::NavigatorGoal;
use crate::entity::mob::Mob;
use crate::entity::passive::copper_golem::{CopperGolemEntity, CopperGolemState};
use crate::world::World;

/// Vanilla `TransportItemsBetweenContainers.TARGET_INTERACTION_TIME`.
const TARGET_INTERACTION_TIME: i32 = 60;
const VISITED_POSITIONS_MEMORY_TIME: i64 = 6000;
const TRANSPORTED_ITEM_MAX_STACK_SIZE: u8 = 16;
const MAX_VISITED_POSITIONS: usize = 10;
const MAX_UNREACHABLE_POSITIONS: usize = 50;
const IDLE_COOLDOWN: i64 = 140;
const CLOSE_ENOUGH_TO_START_QUEUING_DISTANCE: f64 = 3.0;
const CLOSE_ENOUGH_TO_START_INTERACTING_WITH_TARGET_DISTANCE: f64 = 0.5;
const CLOSE_ENOUGH_TO_START_INTERACTING_WITH_TARGET_PATH_END_DISTANCE: f64 = 1.0;
const CLOSE_ENOUGH_TO_CONTINUE_INTERACTING_WITH_TARGET: f64 = 2.0;

// `CopperGolemAi` constants.
const SPEED_MULTIPLIER_WHEN_IDLING: f64 = 1.0;
const TRANSPORT_ITEM_HORIZONTAL_SEARCH_RADIUS: i32 = 32;
const TRANSPORT_ITEM_VERTICAL_SEARCH_RADIUS: i32 = 8;
const TICK_TO_START_ON_REACHED_INTERACTION: i32 = 1;
const TICK_TO_PLAY_ON_REACHED_SOUND: i32 = 9;

/// Navigation is only judged finished after this many ticks, so a path still being computed is not mistaken for a
/// failed one.
const PATH_SETTLE_TICKS: i64 = 5;
/// Safety net, vanilla has none: give up on a target that could not be reached in this long.
const MAX_TRAVEL_TICKS: i64 = 600;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum TransportItemState {
    Travelling,
    Queuing,
    Interacting,
}

/// Vanilla `TransportItemsBetweenContainers.ContainerInteractionState`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[expect(clippy::enum_variant_names, reason = "vanilla's names")]
enum ContainerInteractionState {
    PickupItem,
    PickupNoItem,
    PlaceItem,
    PlaceNoItem,
}

impl ContainerInteractionState {
    /// Vanilla `CopperGolemAi.getTargetReachedInteractions`: golem animation state and sound.
    const fn golem_reaction(self) -> (CopperGolemState, Sound) {
        match self {
            Self::PickupItem => (
                CopperGolemState::GettingItem,
                Sound::EntityCopperGolemNoItemGet,
            ),
            Self::PickupNoItem => (
                CopperGolemState::GettingNoItem,
                Sound::EntityCopperGolemNoItemNoGet,
            ),
            Self::PlaceItem => (
                CopperGolemState::DroppingItem,
                Sound::EntityCopperGolemItemDrop,
            ),
            Self::PlaceNoItem => (
                CopperGolemState::DroppingNoItem,
                Sound::EntityCopperGolemItemNoDrop,
            ),
        }
    }
}

/// Vanilla `TransportItemsBetweenContainers.TransportItemTarget`.
struct TransportItemTarget {
    pos: BlockPos,
    container: Arc<dyn Inventory>,
    block_entity: Arc<dyn BlockEntity>,
}

/// Vanilla `TRANSPORT_ITEM_SOURCE_BLOCK`: copper chests.
fn is_source_block(block: &Block) -> bool {
    block.has_tag(&tag::Block::MINECRAFT_COPPER_CHESTS)
}

/// Vanilla `TRANSPORT_ITEM_DESTINATION_BLOCK`: chests and trapped chests.
fn is_destination_block(block: &Block) -> bool {
    block.id == Block::CHEST.id || block.id == Block::TRAPPED_CHEST.id
}

fn is_chest_like(block: &Block) -> bool {
    is_source_block(block) || is_destination_block(block)
}

/// Vanilla `ChestBlock.getConnectedBlockPos`.
fn connected_pos(pos: &BlockPos, state_id: BlockStateId) -> Option<(BlockPos, ChestType)> {
    let props = ChestLikeProperties::from_state_id(state_id);
    match props.r#type {
        ChestType::Single => None,
        ChestType::Left => Some((
            pos.offset(props.facing.rotate_clockwise().to_offset()),
            ChestType::Left,
        )),
        ChestType::Right => Some((
            pos.offset(props.facing.rotate_counter_clockwise().to_offset()),
            ChestType::Right,
        )),
    }
}

fn viewer_count(block_entity: &Arc<dyn BlockEntity>) -> u16 {
    let any = block_entity.as_any();
    any.downcast_ref::<ChestBlockEntity>()
        .map(ChestBlockEntity::get_viewer_count)
        .or_else(|| {
            any.downcast_ref::<TrappedChestBlockEntity>()
                .map(TrappedChestBlockEntity::get_viewer_count)
        })
        .unwrap_or(0)
}

/// Vanilla `TransportItemTarget.tryCreatePossibleTarget` (with `ChestBlock.getContainer`, `ignoreBlocked = true`).
fn try_create_target(world: &World, pos: &BlockPos) -> Option<TransportItemTarget> {
    let (block, state_id) = world.get_block_and_state_id(pos);
    if !is_chest_like(block) {
        return None;
    }
    let block_entity = world.get_block_entity(pos)?;
    let first = block_entity.clone().get_inventory()?;
    let container = match connected_pos(pos, state_id) {
        Some((other_pos, chest_type)) => {
            match world
                .get_block_entity(&other_pos)
                .and_then(BlockEntity::get_inventory)
            {
                Some(second) => {
                    // Same ordering as the chest screen: the right half comes first.
                    if chest_type == ChestType::Right {
                        DoubleInventory::new(first, second) as Arc<dyn Inventory>
                    } else {
                        DoubleInventory::new(second, first) as Arc<dyn Inventory>
                    }
                }
                None => first,
            }
        }
        None => first,
    };
    Some(TransportItemTarget {
        pos: *pos,
        container,
        block_entity,
    })
}

/// The positions that belong to the target's container (both halves of a double chest).
fn target_positions(world: &World, target: &TransportItemTarget) -> Vec<BlockPos> {
    let state_id = world.get_block_state_id(&target.pos);
    let mut positions = vec![target.pos];
    if is_chest_like(world.get_block(&target.pos))
        && let Some((other, _)) = connected_pos(&target.pos, state_id)
    {
        positions.push(other);
    }
    positions
}

/// Vanilla `ChestBlock.isChestBlockedAt`, minus the sitting-cat check.
fn is_chest_blocked_at(world: &World, pos: &BlockPos) -> bool {
    world.get_block_state(&pos.up()).is_solid_block()
}

fn is_target_blocked(world: &World, target: &TransportItemTarget) -> bool {
    target_positions(world, target)
        .iter()
        .any(|pos| is_chest_blocked_at(world, pos))
}

fn is_another_mob_interacting_with_target(world: &World, target: &TransportItemTarget) -> bool {
    target_positions(world, target)
        .iter()
        .filter_map(|pos| world.get_block_entity(pos))
        .any(|block_entity| viewer_count(&block_entity) > 0)
}

/// Vanilla `isWithinTargetDistance`: the mob box centred on `center` against the target's collision bounds
/// (a chest is 14/16 wide and 14/16 tall) grown by `distance`.
fn is_within_target_distance(
    distance: f64,
    target: &TransportItemTarget,
    mob: &dyn Mob,
    center: Vector3<f64>,
) -> bool {
    let entity = mob.get_entity();
    let half_width = f64::from(entity.width()) / 2.0;
    let half_height = f64::from(entity.height()) / 2.0;

    let bx = f64::from(target.pos.0.x);
    let by = f64::from(target.pos.0.y);
    let bz = f64::from(target.pos.0.z);
    let (min_x, max_x) = (bx + 0.0625 - distance, bx + 0.9375 + distance);
    let (min_y, max_y) = (by - distance, by + 0.875 + distance);
    let (min_z, max_z) = (bz + 0.0625 - distance, bz + 0.9375 + distance);

    center.x + half_width > min_x
        && center.x - half_width < max_x
        && center.y + half_height > min_y
        && center.y - half_height < max_y
        && center.z + half_width > min_z
        && center.z - half_width < max_z
}

/// Vanilla `setMiddleYPosition`.
fn middle_position(mob: &dyn Mob) -> Vector3<f64> {
    let entity = mob.get_entity();
    let pos = entity.pos.load();
    Vector3::new(pos.x, pos.y + f64::from(entity.height()) / 2.0, pos.z)
}

/// Vanilla `TransportItemsBetweenContainers` as used by `CopperGolemAi`: the golem takes up to 16 items from a copper
/// chest and brings them to a chest that already holds the same item.
pub struct TransportItemsBetweenContainersGoal {
    golem: Weak<CopperGolemEntity>,
    speed: f64,
    horizontal_search_distance: i32,
    vertical_search_distance: i32,

    state: TransportItemState,
    interaction_state: Option<ContainerInteractionState>,
    target: Option<TransportItemTarget>,
    ticks_since_reaching_target: i32,

    /// World age before which the goal does not start (vanilla `TRANSPORT_ITEMS_COOLDOWN_TICKS`).
    cooldown_until: i64,
    /// The golem has not been evaluated yet: its first evaluation draws the constructor's cooldown (`nextInt(60, 100)`).
    initial_cooldown_pending: bool,
    /// Vanilla `VISITED_BLOCK_POSITIONS`, expiring as a whole.
    visited: Vec<BlockPos>,
    visited_expiry: i64,
    /// Vanilla `UNREACHABLE_TRANSPORT_BLOCK_POSITIONS`, expiring as a whole.
    unreachable: Vec<BlockPos>,
    unreachable_expiry: i64,

    /// World age at which the current walk was ordered, `None` until it is.
    walk_started: Option<i64>,
    /// The last `walkTowardsTarget` was issued while the golem stood on the ground (path creation needs it).
    walk_on_ground: bool,
    /// The container this golem is currently holding open (vanilla `startOpen`).
    opened: Option<Arc<dyn Inventory>>,
}

impl TransportItemsBetweenContainersGoal {
    #[must_use]
    pub fn new(golem: Weak<CopperGolemEntity>) -> Self {
        Self {
            golem,
            speed: SPEED_MULTIPLIER_WHEN_IDLING,
            horizontal_search_distance: TRANSPORT_ITEM_HORIZONTAL_SEARCH_RADIUS,
            vertical_search_distance: TRANSPORT_ITEM_VERTICAL_SEARCH_RADIUS,
            state: TransportItemState::Travelling,
            interaction_state: None,
            target: None,
            ticks_since_reaching_target: 0,
            cooldown_until: 0,
            initial_cooldown_pending: true,
            visited: Vec::new(),
            visited_expiry: 0,
            unreachable: Vec::new(),
            unreachable_expiry: 0,
            walk_started: None,
            walk_on_ground: false,
            opened: None,
        }
    }

    fn world_of(mob: &dyn Mob) -> Arc<World> {
        mob.get_entity().world.load_full()
    }

    fn now(world: &World) -> i64 {
        world.get_world_age()
    }

    fn cooldown_active(&self, world: &World) -> bool {
        Self::now(world) < self.cooldown_until
    }

    fn expire_memories(&mut self, world: &World) {
        let now = Self::now(world);
        if now >= self.visited_expiry {
            self.visited.clear();
        }
        if now >= self.unreachable_expiry {
            self.unreachable.clear();
        }
    }

    /// Vanilla `isPickingUpItems`: an empty main hand means the golem is looking for a source.
    fn is_picking_up_items(mob: &dyn Mob) -> bool {
        mob.get_mob_entity()
            .living_entity
            .held_item_from_equipment()
            .is_empty()
    }

    fn is_wanted_block(mob: &dyn Mob, block: &Block) -> bool {
        if Self::is_picking_up_items(mob) {
            is_source_block(block)
        } else {
            is_destination_block(block)
        }
    }

    fn held_item(mob: &dyn Mob) -> ItemStack {
        mob.get_mob_entity()
            .living_entity
            .held_item_from_equipment()
    }

    fn golem_set_state(&self, state: CopperGolemState) {
        if let Some(golem) = self.golem.upgrade() {
            golem.set_state(state);
        }
    }

    // ---- target search ----

    fn is_container_locked(target: &TransportItemTarget) -> bool {
        target.block_entity.container_lock() != LockCode::NO_LOCK
    }

    /// Vanilla `isPositionAlreadyVisited`.
    fn is_position_already_visited(&self, world: &World, target: &TransportItemTarget) -> bool {
        target_positions(world, target)
            .iter()
            .any(|pos| self.visited.contains(pos) || self.unreachable.contains(pos))
    }

    /// Vanilla `getTransportTarget`: the nearest valid chest in the search area.
    fn get_transport_target(&self, mob: &dyn Mob, world: &World) -> Option<TransportItemTarget> {
        let entity = mob.get_entity();
        let block_pos = entity.block_pos.load();
        let mob_pos = entity.pos.load();
        let horizontal = self.horizontal_search_distance;
        let vertical = self.vertical_search_distance;
        let chunk = block_pos.chunk_position();
        let chunk_radius = horizontal.div_euclid(16) + 1;

        let mut best: Option<(f64, TransportItemTarget)> = None;
        for dx in -chunk_radius..=chunk_radius {
            for dz in -chunk_radius..=chunk_radius {
                let chunk_pos = Vector2::new(chunk.x + dx, chunk.y + dz);
                // Collect first: the DashMap guard must not be held while querying the world.
                let positions: Vec<BlockPos> = world
                    .block_entities
                    .get(&chunk_pos)
                    .map(|map| map.keys().copied().collect())
                    .unwrap_or_default();
                for pos in positions {
                    // Vanilla `getTargetSearchArea.contains`.
                    if (pos.0.x - block_pos.0.x).abs() > horizontal
                        || (pos.0.z - block_pos.0.z).abs() > horizontal
                        || (pos.0.y - block_pos.0.y).abs() > vertical
                    {
                        continue;
                    }
                    let center = pos.to_centered_f64();
                    let dist = center.squared_distance_to_vec(&mob_pos);
                    if best
                        .as_ref()
                        .is_some_and(|(best_dist, _)| dist >= *best_dist)
                    {
                        continue;
                    }
                    if let Some(target) = self.is_target_valid_to_pick(mob, world, &pos) {
                        best = Some((dist, target));
                    }
                }
            }
        }
        best.map(|(_, target)| target)
    }

    /// Vanilla `isTargetValidToPick`.
    fn is_target_valid_to_pick(
        &self,
        mob: &dyn Mob,
        world: &World,
        pos: &BlockPos,
    ) -> Option<TransportItemTarget> {
        let block = world.get_block(pos);
        if !is_chest_like(block) || !Self::is_wanted_block(mob, block) {
            return None;
        }
        let target = try_create_target(world, pos)?;
        if self.is_position_already_visited(world, &target) || Self::is_container_locked(&target) {
            return None;
        }
        Some(target)
    }

    // ---- target validity ----

    /// Vanilla `hasValidTarget` (the travelling-path part is handled in `on_travel_to_target`).
    fn has_valid_target(&self, mob: &dyn Mob, world: &World) -> bool {
        let Some(target) = &self.target else {
            return false;
        };
        if !Self::is_wanted_block(mob, world.get_block(&target.pos)) {
            return false;
        }
        // `targetHasNotChanged`
        let unchanged = world
            .get_block_entity(&target.pos)
            .is_some_and(|current| Arc::ptr_eq(&current, &target.block_entity));
        unchanged && !is_target_blocked(world, target)
    }

    /// Vanilla `updateInvalidTarget`.
    fn update_invalid_target(&mut self, mob: &dyn Mob, world: &Arc<World>) -> bool {
        if self.has_valid_target(mob, world) {
            return false;
        }
        self.stop_targeting_current_target(mob);
        self.expire_memories(world);
        match self.get_transport_target(mob, world) {
            Some(target) => {
                let pos = target.pos;
                self.target = Some(target);
                self.on_start_travelling(mob);
                self.set_visited_block_pos(mob, world, pos);
            }
            None => self.enter_cooldown_after_no_matching_target_found(mob, world),
        }
        true
    }

    // ---- memories ----

    /// Vanilla `setVisitedBlockPos`.
    fn set_visited_block_pos(&mut self, mob: &dyn Mob, world: &World, pos: BlockPos) {
        if !self.visited.contains(&pos) {
            self.visited.push(pos);
        }
        if self.visited.len() > MAX_VISITED_POSITIONS {
            self.enter_cooldown_after_no_matching_target_found(mob, world);
        }
        self.visited_expiry = Self::now(world) + VISITED_POSITIONS_MEMORY_TIME;
    }

    /// Vanilla `markVisitedBlockPosAsUnreachable`.
    fn mark_visited_block_pos_as_unreachable(
        &mut self,
        mob: &dyn Mob,
        world: &World,
        pos: BlockPos,
    ) {
        self.visited.retain(|visited| *visited != pos);
        if !self.unreachable.contains(&pos) {
            self.unreachable.push(pos);
        }
        if self.unreachable.len() > MAX_UNREACHABLE_POSITIONS {
            self.enter_cooldown_after_no_matching_target_found(mob, world);
        }
        let expiry = Self::now(world) + VISITED_POSITIONS_MEMORY_TIME;
        self.visited_expiry = expiry;
        self.unreachable_expiry = expiry;
    }

    /// Vanilla `clearMemoriesAfterMatchingTargetFound`.
    fn clear_memories_after_matching_target_found(&mut self, mob: &dyn Mob) {
        self.stop_targeting_current_target(mob);
        self.visited.clear();
        self.unreachable.clear();
    }

    /// Vanilla `enterCooldownAfterNoMatchingTargetFound`.
    fn enter_cooldown_after_no_matching_target_found(&mut self, mob: &dyn Mob, world: &World) {
        self.stop_targeting_current_target(mob);
        self.cooldown_until = Self::now(world) + IDLE_COOLDOWN;
        self.visited.clear();
        self.unreachable.clear();
    }

    /// Vanilla `stopTargetingCurrentTarget`.
    fn stop_targeting_current_target(&mut self, mob: &dyn Mob) {
        self.ticks_since_reaching_target = 0;
        self.target = None;
        mob.get_mob_entity().steered().navigator().stop();
    }

    // ---- state machine ----

    fn look_at_position(mob: &dyn Mob, pos: Vector3<f64>) {
        mob.get_mob_entity()
            .look_control
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .look_at(mob, pos.x, pos.y, pos.z);
    }

    fn stop_in_place(mob: &dyn Mob) {
        mob.get_mob_entity().steered().navigator().stop();
    }

    /// Vanilla `onStartTravelling` (`CopperGolemAi.onTravelling` closes the chest animation and idles the golem).
    fn on_start_travelling(&mut self, _mob: &dyn Mob) {
        self.close_opened_container();
        self.golem_set_state(CopperGolemState::Idle);
        self.state = TransportItemState::Travelling;
        self.interaction_state = None;
        self.ticks_since_reaching_target = 0;
        self.walk_started = None;
    }

    fn close_opened_container(&mut self) {
        if let Some(container) = self.opened.take() {
            container.on_close();
        }
    }

    /// Vanilla `walkTowardsTarget`.
    fn walk_towards_target(&mut self, mob: &dyn Mob, world: &World) {
        let Some(target) = &self.target else {
            return;
        };
        let pos = target.pos;
        let mob_entity = mob.get_mob_entity();
        let entity = &mob_entity.living_entity.entity;
        let destination = Vector3::new(
            f64::from(pos.0.x) + 0.5,
            f64::from(pos.0.y),
            f64::from(pos.0.z) + 0.5,
        );
        mob_entity
            .steered()
            .navigator()
            .set_progress(NavigatorGoal {
                current_progress: entity.pos.load(),
                destination,
                speed: self.speed,
                // vanilla `MoveToTargetSink.tryComputePath`: `createPath(pos, 0)`
                reach: 0,
            });
        Self::look_at_position(mob, destination);
        self.walk_started = Some(Self::now(world));
        self.walk_on_ground = entity.on_ground.load(std::sync::atomic::Ordering::Relaxed);
    }

    fn start_queuing(&mut self, mob: &dyn Mob) {
        Self::stop_in_place(mob);
        self.state = TransportItemState::Queuing;
    }

    fn resume_travelling(&mut self, mob: &dyn Mob, world: &World) {
        self.state = TransportItemState::Travelling;
        self.walk_towards_target(mob, world);
    }

    /// Vanilla `onQueuingForTarget`.
    fn on_queuing_for_target(&mut self, mob: &dyn Mob, world: &World) {
        let Some(target) = &self.target else {
            return;
        };
        if !is_another_mob_interacting_with_target(world, target) {
            self.resume_travelling(mob, world);
        }
    }

    /// Vanilla `onTravelToTarget`.
    fn on_travel_to_target(&mut self, mob: &dyn Mob, world: &World) {
        let Some(target) = &self.target else {
            return;
        };
        let center = middle_position(mob);
        let since_walk = self.walk_started.map(|started| Self::now(world) - started);

        if is_within_target_distance(CLOSE_ENOUGH_TO_START_QUEUING_DISTANCE, target, mob, center)
            && is_another_mob_interacting_with_target(world, target)
        {
            self.start_queuing(mob);
            return;
        }

        // Vanilla `getInteractionRange`: wider once the path is finished.
        let finished = since_walk.is_some_and(|ticks| ticks >= PATH_SETTLE_TICKS) && {
            let steered = mob.get_mob_entity().steered();
            let navigator = steered.navigator();
            navigator.is_idle() || navigator.is_done()
        };
        let range = if finished {
            CLOSE_ENOUGH_TO_START_INTERACTING_WITH_TARGET_PATH_END_DISTANCE
        } else {
            CLOSE_ENOUGH_TO_START_INTERACTING_WITH_TARGET_DISTANCE
        };
        if is_within_target_distance(range, target, mob, center) {
            self.start_on_reached_target_interaction(mob);
            return;
        }

        // Vanilla `hasValidTravellingPath` failing: the path ended without getting close enough.
        if finished || since_walk.is_some_and(|ticks| ticks > MAX_TRAVEL_TICKS) {
            let pos = target.pos;
            self.stop_targeting_current_target(mob);
            self.mark_visited_block_pos_as_unreachable(mob, world, pos);
            return;
        }

        // Vanilla `onTravelToTarget` ends in `walkTowardsTarget` on every tick (`MoveToTargetSink` computes a path whenever
        // none is stored). A path that could not be created while standing on the ground is the vanilla
        // `hasValidTravellingPath` failure (no path and out of range); before the golem lands the walk is simply repeated.
        match since_walk {
            None => self.walk_towards_target(mob, world),
            Some(ticks) if ticks >= 1 => {
                let idle = mob.get_mob_entity().steered().navigator().is_idle();
                if idle {
                    if self.walk_on_ground {
                        let pos = target.pos;
                        self.stop_targeting_current_target(mob);
                        self.mark_visited_block_pos_as_unreachable(mob, world, pos);
                    } else {
                        self.walk_towards_target(mob, world);
                    }
                }
            }
            Some(_) => {}
        }
    }

    /// Vanilla `startOnReachedTargetInteraction` + `doReachedTargetInteraction` (state selection).
    fn start_on_reached_target_interaction(&mut self, mob: &dyn Mob) {
        let Some(target) = &self.target else {
            return;
        };
        let container = &target.container;
        let interaction = if Self::is_picking_up_items(mob) {
            if container.is_empty() {
                ContainerInteractionState::PickupNoItem
            } else {
                ContainerInteractionState::PickupItem
            }
        } else if Self::matches_leaving_items_requirement(mob, container.as_ref()) {
            ContainerInteractionState::PlaceItem
        } else {
            ContainerInteractionState::PlaceNoItem
        };
        self.interaction_state = Some(interaction);
        self.state = TransportItemState::Interacting;
    }

    /// Vanilla `onReachedTarget`.
    fn on_reached_target(&mut self, mob: &dyn Mob, world: &World) {
        let Some(target) = &self.target else {
            return;
        };
        let center = middle_position(mob);
        if !is_within_target_distance(
            CLOSE_ENOUGH_TO_CONTINUE_INTERACTING_WITH_TARGET,
            target,
            mob,
            center,
        ) {
            self.on_start_travelling(mob);
            return;
        }

        self.ticks_since_reaching_target += 1;
        self.on_target_interaction(mob);
        if self.ticks_since_reaching_target >= TARGET_INTERACTION_TIME {
            self.do_reached_target_interaction(mob, world);
            self.on_start_travelling(mob);
        }
    }

    /// Vanilla `onTargetInteraction` plus the golem reaction from `CopperGolemAi.onReachedTargetInteraction`.
    fn on_target_interaction(&mut self, mob: &dyn Mob) {
        let Some(target) = &self.target else {
            return;
        };
        let pos = target.pos.to_centered_f64();
        Self::look_at_position(mob, pos);
        Self::stop_in_place(mob);

        let Some(interaction) = self.interaction_state else {
            return;
        };
        let (golem_state, sound) = interaction.golem_reaction();
        let container = target.container.clone();
        let ticks = self.ticks_since_reaching_target;

        if ticks == TICK_TO_START_ON_REACHED_INTERACTION {
            if self.opened.is_none() {
                container.on_open();
                self.opened = Some(container);
            }
            self.golem_set_state(golem_state);
        }
        if ticks == TICK_TO_PLAY_ON_REACHED_SOUND {
            mob.get_entity().play_sound(sound);
        }
        if ticks == TARGET_INTERACTION_TIME {
            self.close_opened_container();
        }
    }

    /// Vanilla `doReachedTargetInteraction` actions.
    fn do_reached_target_interaction(&mut self, mob: &dyn Mob, world: &World) {
        let Some(target) = &self.target else {
            return;
        };
        let container = target.container.clone();
        let Some(interaction) = self.interaction_state else {
            return;
        };
        match interaction {
            ContainerInteractionState::PickupItem => {
                self.pick_up_items(mob, container.as_ref());
            }
            ContainerInteractionState::PlaceItem => {
                self.put_down_item(mob, container.as_ref());
            }
            ContainerInteractionState::PickupNoItem | ContainerInteractionState::PlaceNoItem => {
                self.stop_targeting_current_target(mob);
            }
        }
        let _ = world;
    }

    // ---- container transfers ----

    /// Vanilla `matchesLeavingItemsRequirement`.
    fn matches_leaving_items_requirement(mob: &dyn Mob, container: &dyn Inventory) -> bool {
        !container.is_empty() && Self::has_item_matching_hand_item(mob, container)
    }

    /// Vanilla `hasItemMatchingHandItem` (`ItemStack.isSameItem`).
    fn has_item_matching_hand_item(mob: &dyn Mob, container: &dyn Inventory) -> bool {
        let held = Self::held_item(mob);
        (0..container.size()).any(|slot| {
            let stack = container.get_stack(slot);
            !stack.is_empty() && stack.item.id == held.item.id
        })
    }

    /// Vanilla `pickupItemFromContainer`: the first non-empty slot, at most 16 items.
    fn pickup_item_from_container(container: &dyn Inventory) -> ItemStack {
        for slot in 0..container.size() {
            let stack = container.get_stack(slot);
            if !stack.is_empty() {
                let amount = stack.item_count.min(TRANSPORTED_ITEM_MAX_STACK_SIZE);
                return container.remove_stack_specific(slot, amount);
            }
        }
        ItemStack::EMPTY.clone()
    }

    /// Vanilla `pickUpItems`.
    fn pick_up_items(&mut self, mob: &dyn Mob, container: &dyn Inventory) {
        let stack = Self::pickup_item_from_container(container);
        mob.get_mob_entity()
            .set_item_slot_and_drop_when_killed(&EquipmentSlot::MAIN_HAND, stack);
        container.mark_dirty();
        self.clear_memories_after_matching_target_found(mob);
    }

    /// Vanilla `addItemsToContainer`: merges into the first empty or matching slot, returns what is left over.
    fn add_items_to_container(mob: &dyn Mob, container: &dyn Inventory) -> ItemStack {
        let mut held = Self::held_item(mob);
        for slot in 0..container.size() {
            let mut stack = container.get_stack(slot);
            if stack.is_empty() {
                container.set_stack(slot, held);
                return ItemStack::EMPTY.clone();
            }
            if stack.are_items_and_components_equal(&held)
                && stack.item_count < stack.get_max_stack_size()
            {
                let space = stack.get_max_stack_size() - stack.item_count;
                let moved = space.min(held.item_count);
                held.item_count -= moved;
                stack.item_count += moved;
                container.set_stack(slot, stack);
                if held.item_count == 0 {
                    return ItemStack::EMPTY.clone();
                }
            }
        }
        held
    }

    /// Vanilla `putDownItem`.
    fn put_down_item(&mut self, mob: &dyn Mob, container: &dyn Inventory) {
        let remainder = Self::add_items_to_container(mob, container);
        container.mark_dirty();
        let empty = remainder.is_empty();
        mob.get_mob_entity()
            .set_item_slot(&EquipmentSlot::MAIN_HAND, remainder);
        if empty {
            self.clear_memories_after_matching_target_found(mob);
        } else {
            self.stop_targeting_current_target(mob);
        }
    }

    fn set_can_path_to_targets_below_surface(mob: &dyn Mob, value: bool) {
        mob.get_mob_entity()
            .steered()
            .navigator()
            .set_can_path_to_targets_below_surface(value);
    }
}

impl Goal for TransportItemsBetweenContainersGoal {
    /// Vanilla `checkExtraStartConditions` + the cooldown memory being absent.
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        let world = Self::world_of(mob);
        if self.initial_cooldown_pending {
            // vanilla `CopperGolem.<init>` sets TRANSPORT_ITEMS_COOLDOWN_TICKS to nextInt(60, 100): a new golem waits before its first trip
            self.initial_cooldown_pending = false;
            let saved = self.golem.upgrade().map_or(-1, |golem| {
                golem
                    .saved_transport_cooldown
                    .load(std::sync::atomic::Ordering::Relaxed)
            });
            let wait = if saved >= 0 {
                i64::from(saved)
            } else {
                mob.get_random().random_range(60..100)
            };
            self.cooldown_until = Self::now(&world) + wait;
        }
        !self.cooldown_active(&world) && !mob.get_entity().is_leashed() && !mob.is_panicking()
    }

    /// Vanilla `canStillUse`.
    fn should_continue(&mut self, mob: &dyn Mob) -> bool {
        self.can_start(mob)
    }

    fn start(&mut self, mob: &dyn Mob) {
        Self::set_can_path_to_targets_below_surface(mob, true);
    }

    /// Vanilla `stop`.
    fn stop(&mut self, mob: &dyn Mob) {
        self.on_start_travelling(mob);
        Self::set_can_path_to_targets_below_surface(mob, false);
    }

    fn tick(&mut self, mob: &dyn Mob) {
        let world = Self::world_of(mob);
        let updated = self.update_invalid_target(mob, &world);
        if self.target.is_none() {
            self.on_start_travelling(mob);
            return;
        }
        if updated {
            return;
        }
        match self.state {
            TransportItemState::Queuing => self.on_queuing_for_target(mob, &world),
            TransportItemState::Travelling => self.on_travel_to_target(mob, &world),
            TransportItemState::Interacting => self.on_reached_target(mob, &world),
        }
    }

    fn should_run_every_tick(&self) -> bool {
        true
    }

    fn can_stop(&self) -> bool {
        true
    }

    fn controls(&self) -> Controls {
        Controls::MOVE | Controls::LOOK
    }
}
