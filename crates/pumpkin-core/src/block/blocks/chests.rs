use std::sync::Arc;

use crate::block::entities::BlockEntity;
use crate::block::entities::chest::ChestBlockEntity;
use crate::block::entities::jukebox::JukeboxBlockEntity;
use pumpkin_data::BlockStateId;
use pumpkin_data::HorizontalFacingExt;
use pumpkin_data::block_properties::{ChestLikeProperties, ChestType, HorizontalFacing};
use pumpkin_data::entity::EntityPose;
use pumpkin_data::sound::Sound;
use pumpkin_data::tag::Taggable;
use pumpkin_data::{Block, BlockDirection, translation};
use pumpkin_inventory::Inventory;
use pumpkin_inventory::double::DoubleInventory;
use pumpkin_inventory::generic_container_screen_handler::{
    create_generic_9x3, create_generic_9x6, create_jukebox,
};
use pumpkin_inventory::player::player_inventory::PlayerInventory;
use pumpkin_inventory::screen_handler::{
    InventoryPlayer, ScreenHandlerFactory, SharedScreenHandler,
};
use pumpkin_inventory::window_property::PropertyDelegate;
use pumpkin_macros::{pumpkin_block, pumpkin_block_from_tag};
use pumpkin_util::GameMode;
use pumpkin_util::math::boundingbox::BoundingBox;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::text::TextComponent;
use pumpkin_world::world::BlockFlags;
use std::sync::Mutex;

use crate::block::{
    BlockBehaviour, BrokenArgs, EmitsRedstonePowerArgs, GetComparatorOutputArgs,
    GetRedstonePowerArgs, GetScreenHandlerFactoryArgs, GetStateForNeighborUpdateArgs,
    NormalUseArgs, OnPlaceArgs, OnSyncedBlockEventArgs, PathComputationType, PlacedArgs,
    RandomTickArgs, registry::BlockActionResult,
};
use crate::entity::EntityBase;
use crate::entity::passive::cat::CatEntity;
use crate::entity::passive::tamable::TamableAnimal;
use crate::entity::player::Player;
use crate::world::World;
use pumpkin_data::BlockState;

struct ChestScreenFactory {
    inventory: Arc<dyn Inventory>,
    loot_pending: bool,
    jukebox_data: Option<Arc<dyn PropertyDelegate>>,
}

impl ScreenHandlerFactory for ChestScreenFactory {
    fn create_screen_handler(
        &self,
        sync_id: u8,
        player_inventory: &Arc<PlayerInventory>,
        player: &dyn InventoryPlayer,
    ) -> Option<SharedScreenHandler> {
        if self.loot_pending && player.is_spectator() {
            return None;
        }

        let concrete_handler = if self.inventory.size() > 27 {
            create_generic_9x6(sync_id, player_inventory, self.inventory.clone(), player)
        } else if let Some(jukebox_data) = &self.jukebox_data {
            create_jukebox(
                sync_id,
                player_inventory,
                self.inventory.clone(),
                player,
                jukebox_data.clone(),
            )
        } else {
            create_generic_9x3(sync_id, player_inventory, self.inventory.clone(), player)
        };

        let concrete_arc = Arc::new(Mutex::new(concrete_handler));

        Some(concrete_arc as SharedScreenHandler)
    }

    fn get_display_name(&self) -> TextComponent {
        if self.inventory.size() > 27 {
            pumpkin_macros::translate_cross!(
                translation::java::CONTAINER_CHESTDOUBLE,
                translation::bedrock::CONTAINER_CHESTDOUBLE
            )
        } else {
            pumpkin_macros::translate_cross!(
                translation::java::CONTAINER_CHEST,
                translation::bedrock::CONTAINER_CHEST
            )
        }
    }
}

// Shared chest behavior implementations
const LID_ANIMATION_EVENT_TYPE: u8 = 1;

fn on_place_chest_impl(args: &OnPlaceArgs<'_>) -> BlockStateId {
    let mut chest_props = ChestLikeProperties::default(args.block);
    chest_props.waterlogged = args.replacing.water_source();

    let (r#type, facing) = compute_chest_props(
        args.world,
        args.player,
        args.block,
        args.position,
        args.direction,
    );
    chest_props.facing = facing;
    chest_props.r#type = r#type;

    chest_props.to_state_id(args.block)
}

fn placed_chest_impl<E: BlockEntity + 'static>(
    args: &PlacedArgs<'_>,
    create_entity: impl FnOnce(BlockPos) -> E,
) {
    if args.world.get_block_entity(args.position).is_none() {
        let chest = create_entity(*args.position);
        args.world.add_block_entity(Arc::new(chest));
    }

    let chest_props = ChestLikeProperties::from_state_id(args.state_id);
    let connected_towards = match chest_props.r#type {
        ChestType::Single => return,
        ChestType::Left => chest_props.facing.rotate_clockwise(),
        ChestType::Right => chest_props.facing.rotate_counter_clockwise(),
    };

    if let Some(mut neighbor_props) = get_chest_properties_if_can_connect(
        args.world,
        args.block,
        args.position,
        chest_props.facing,
        connected_towards,
        ChestType::Single,
    ) {
        neighbor_props.r#type = chest_props.r#type.opposite();

        args.world.set_block_state(
            &args.position.offset(connected_towards.to_offset()),
            neighbor_props.to_state_id(args.block),
            BlockFlags::NOTIFY_LISTENERS,
        );
    }
}

/// Computes the comparator output for a chest, combining both halves for double chests.
fn get_chest_comparator_output(args: &GetComparatorOutputArgs<'_>) -> Option<u8> {
    let state = args.world.get_block_state_id(args.position);
    let first_chest = args.world.get_block_entity(args.position)?;
    first_chest.unpack_loot_for_access(args.world);
    let first_inventory = first_chest.get_inventory()?;

    let chest_props = ChestLikeProperties::from_state_id(state);
    let connected_towards = match chest_props.r#type {
        ChestType::Single => None,
        ChestType::Left => Some(chest_props.facing.rotate_clockwise()),
        ChestType::Right => Some(chest_props.facing.rotate_counter_clockwise()),
    };

    // Vanilla passes `ignoreBeingBlocked = false`, so a blocked half reads zero.
    if is_chest_blocked(args.world, args.position) {
        return Some(0);
    }

    if let Some(direction) = connected_towards
        && is_chest_blocked(args.world, &args.position.offset(direction.to_offset()))
    {
        return Some(0);
    }

    if let Some(direction) = connected_towards
        && let Some(second_chest) = args
            .world
            .get_block_entity(&args.position.offset(direction.to_offset()))
        && {
            second_chest.unpack_loot_for_access(args.world);
            true
        }
        && let Some(second_inventory) = second_chest.get_inventory()
    {
        let double_inventory = if matches!(chest_props.r#type, ChestType::Right) {
            DoubleInventory::new(first_inventory, second_inventory)
        } else {
            DoubleInventory::new(second_inventory, first_inventory)
        };
        Some(crate::block::calculate_comparator_output(
            double_inventory.as_ref(),
        ))
    } else {
        Some(crate::block::calculate_comparator_output(
            first_inventory.as_ref(),
        ))
    }
}

/// Vanilla `DoubleBlockCombiner.combineWithNeigbour`: the neighbour of the chest (`props`) at `pos` towards `direction` is its other
/// half when it is the same block, not single, of the other type, facing the same way, and has a block entity.
#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "the signature matches its siblings and the trait"
)]
pub(crate) fn is_double_chest_partner(
    world: &World,
    block: &Block,
    pos: &BlockPos,
    props: &ChestLikeProperties,
    direction: HorizontalFacing,
) -> bool {
    let neighbor_pos = pos.offset(direction.to_offset());
    let neighbor_state = world.get_block_state_id(&neighbor_pos);
    if Block::from_state_id(neighbor_state).id != block.id {
        return false;
    }
    let neighbor = ChestLikeProperties::from_state_id(neighbor_state);
    neighbor.r#type != ChestType::Single
        && neighbor.r#type != props.r#type
        && neighbor.facing == props.facing
        && world.get_block_entity(&neighbor_pos).is_some()
}

/// Returns a screen handler factory for opening a chest or double chest inventory.
///
/// Vanilla order (`ChestBlock.getMenuProvider` / `ChestBlock$2$1.createMenu`): a blocked half yields no menu at all,
/// then both halves must be unlockable (else the locked notification is sent from the middle of the pair), then both
/// deferred loot tables are unpacked (non-spectators only) and the inventories are combined.
fn get_chest_screen_handler_factory(
    args: GetScreenHandlerFactoryArgs<'_>,
) -> Option<Box<dyn ScreenHandlerFactory>> {
    let state = args.world.get_block_state_id(args.position);
    let first_chest = args.world.get_block_entity(args.position);

    let player_is_spectator = args.player.gamemode.load() == GameMode::Spectator;

    let chest_props = ChestLikeProperties::from_state_id(state);
    let connected_towards = match chest_props.r#type {
        ChestType::Single => None,
        ChestType::Left => Some(chest_props.facing.rotate_clockwise()),
        ChestType::Right => Some(chest_props.facing.rotate_counter_clockwise()),
    };

    // Vanilla `DoubleBlockCombiner.combineWithNeigbour`: a half whose neighbour is no valid partner is a single chest.
    let connected_towards = connected_towards.filter(|direction| {
        is_double_chest_partner(
            args.world,
            args.block,
            args.position,
            &chest_props,
            *direction,
        )
    });

    let first_inventory = first_chest.clone().and_then(BlockEntity::get_inventory)?;

    if is_chest_blocked(args.world, args.position) {
        return None;
    }

    if let Some(direction) = connected_towards {
        let neighbor_pos = args.position.offset(direction.to_offset());
        if is_chest_blocked(args.world, &neighbor_pos) {
            return None;
        }
    }

    let second_chest = connected_towards.and_then(|direction| {
        args.world
            .get_block_entity(&args.position.offset(direction.to_offset()))
    });

    // `canOpen` of both halves, before any loot is generated.
    let halves = [first_chest.as_ref(), second_chest.as_ref()];
    if halves
        .iter()
        .flatten()
        .any(|entity| !entity.container_lock().can_unlock(args.player))
    {
        // `to_f64` is already centred on x/z (debug21: the locked sound was half a block off).
        let mut center = args.position.to_centered_f64();
        if let Some(direction) = connected_towards {
            let offset = direction.to_offset();
            center.x += f64::from(offset.x) / 2.0;
            center.z += f64::from(offset.z) / 2.0;
        }
        let name = if connected_towards.is_some() {
            pumpkin_macros::translate_cross!(
                translation::java::CONTAINER_CHESTDOUBLE,
                translation::bedrock::CONTAINER_CHESTDOUBLE
            )
        } else {
            pumpkin_macros::translate_cross!(
                translation::java::CONTAINER_CHEST,
                translation::bedrock::CONTAINER_CHEST
            )
        };
        crate::block::container_meta::LockCode::send_locked_notifications(
            args.player,
            center,
            name,
        );
        return None;
    }

    let loot_pending = halves
        .iter()
        .flatten()
        .any(|entity| entity.has_loot_table());

    // Both halves of a double chest are unpacked at once, like vanilla's CompoundContainer.
    if !player_is_spectator {
        for entity in halves.iter().flatten() {
            crate::block::container_meta::unpack_loot_table(
                Some(args.player),
                args.world,
                &entity.get_position(),
                entity,
            );
        }
    }

    let inventory =
        if let Some(second_inventory) = second_chest.and_then(BlockEntity::get_inventory) {
            // Vanilla: chestType == ChestType.RIGHT ? DoubleBlockProperties.Type.FIRST : DoubleBlockProperties.Type.SECOND;
            if matches!(chest_props.r#type, ChestType::Right) {
                DoubleInventory::new(first_inventory, second_inventory)
            } else {
                DoubleInventory::new(second_inventory, first_inventory)
            }
        } else {
            first_inventory
        };

    let jukebox_data = connected_towards
        .is_none()
        .then(|| JukeboxBlockEntity::menu_data_below(args.world, args.position))
        .flatten();

    Some(Box::new(ChestScreenFactory {
        inventory,
        loot_pending,
        jukebox_data,
    }))
}

fn normal_use_chest_impl(args: &NormalUseArgs<'_>) -> BlockActionResult {
    let stat = if args.block.id == Block::TRAPPED_CHEST.id {
        pumpkin_data::statistic::CustomStatistic::TriggerTrappedChest
    } else {
        pumpkin_data::statistic::CustomStatistic::OpenChest
    };
    if let Some(factory) = get_chest_screen_handler_factory(GetScreenHandlerFactoryArgs {
        server: args.server,
        world: args.world,
        block: args.block,
        position: args.position,
        player: args.player,
    }) {
        args.player
            .open_handled_screen(factory.as_ref(), Some(*args.position));
        // vanilla `ChestBlock.useWithoutItem`: both only when the chest can be opened
        args.player.increment_stat(
            pumpkin_data::statistic::StatisticCategory::Custom,
            stat as i32,
            1,
        );
        crate::entity::mob::piglin_ai::anger_nearby_piglins(args.player, true);
    }

    BlockActionResult::Success
}

fn broken_chest_impl(args: &BrokenArgs<'_>) {
    let chest_props = ChestLikeProperties::from_state_id(args.state.id);
    let connected_towards = match chest_props.r#type {
        ChestType::Single => return,
        ChestType::Left => chest_props.facing.rotate_clockwise(),
        ChestType::Right => chest_props.facing.rotate_counter_clockwise(),
    };

    if let Some(mut neighbor_props) = get_chest_properties_if_can_connect(
        args.world,
        args.block,
        args.position,
        chest_props.facing,
        connected_towards,
        chest_props.r#type.opposite(),
    ) {
        neighbor_props.r#type = ChestType::Single;

        args.world.set_block_state(
            &args.position.offset(connected_towards.to_offset()),
            neighbor_props.to_state_id(args.block),
            BlockFlags::NOTIFY_LISTENERS,
        );
    }
}

/// Vanilla `chestCanConnectTo`: a chest pairs with a chest of its own block; copper chests pair with any copper chest
/// (`CopperChestBlock.chestCanConnectTo`, whatever the oxidation or wax).
fn chest_can_connect(block: &Block, other: &Block) -> bool {
    if block.has_tag(&pumpkin_data::tag::Block::MINECRAFT_COPPER_CHESTS) {
        other.has_tag(&pumpkin_data::tag::Block::MINECRAFT_COPPER_CHESTS)
    } else {
        other == block
    }
}

/// Vanilla `CopperChestBlock.getLeastOxidizedChestOfConnectedBlocks`: of a double copper chest half and its partner, the block
/// of the least oxidized one (a waxed and an unwaxed chest compare by their unwaxed blocks), with the half's own properties.
pub(crate) fn least_oxidized_connected_chest<'a>(
    world: &World,
    block: &'a Block,
    state_id: BlockStateId,
    pos: &BlockPos,
) -> BlockStateId {
    let props = ChestLikeProperties::from_state_id(state_id);
    if props.r#type == ChestType::Single {
        return state_id;
    }
    let connected = match props.r#type {
        ChestType::Left => props.facing.rotate_clockwise(),
        _ => props.facing.rotate_counter_clockwise(),
    };
    let neighbor = world.get_block(&pos.offset(connected.to_offset()));
    if !chest_can_connect(block, neighbor) {
        return state_id;
    }
    let waxed = |b: &Block| b.name.starts_with("waxed_");
    let unwax = |b: &'a Block| -> &'a Block {
        b.name
            .strip_prefix("waxed_")
            .and_then(Block::from_name)
            .unwrap_or(b)
    };
    let rank = |b: &Block| -> u8 {
        let name = b.name.strip_prefix("waxed_").unwrap_or(b.name);
        if name.starts_with("exposed") {
            1
        } else if name.starts_with("weathered") {
            2
        } else if name.starts_with("oxidized") {
            3
        } else {
            0
        }
    };
    let (mut own, mut other) = (block, neighbor);
    if waxed(own) != waxed(other) {
        own = unwax(own);
        other = unwax(other);
    }
    let least = if rank(own) <= rank(other) { own } else { other };
    least.with_properties_of(block, state_id)
}

/// Vanilla `ChestBlock.updateShape`: a half pairs with / unpairs from an adjacent chest it can connect to.
fn chest_update_shape(args: &GetStateForNeighborUpdateArgs<'_>) -> BlockStateId {
    let mut props = ChestLikeProperties::from_state_id(args.state_id);
    if props.waterlogged {
        args.world.schedule_fluid_tick(
            &pumpkin_data::fluid::Fluid::WATER,
            *args.position,
            pumpkin_data::fluid::Fluid::WATER.flow_speed as u8,
            pumpkin_world::tick::TickPriority::Normal,
        );
    }
    let connected_of = |p: &ChestLikeProperties| match p.r#type {
        ChestType::Left => p.facing.rotate_clockwise().to_block_direction(),
        _ => p.facing.rotate_counter_clockwise().to_block_direction(),
    };
    let horizontal = !matches!(args.direction, BlockDirection::Up | BlockDirection::Down);
    if chest_can_connect(args.block, args.neighbor_state_id.to_block()) && horizontal {
        let neighbor = ChestLikeProperties::from_state_id(args.neighbor_state_id);
        if props.r#type == ChestType::Single
            && neighbor.r#type != ChestType::Single
            && props.facing == neighbor.facing
            && connected_of(&neighbor) == args.direction.opposite()
        {
            props.r#type = neighbor.r#type.opposite();
            return props.to_state_id(args.block);
        }
    } else if connected_of(&props) == args.direction {
        props.r#type = ChestType::Single;
        return props.to_state_id(args.block);
    }
    args.state_id
}

#[pumpkin_block_from_tag("c:chests/wooden")]
pub struct ChestBlock;

impl BlockBehaviour for ChestBlock {
    fn get_state_for_neighbor_update(
        &self,
        args: GetStateForNeighborUpdateArgs<'_>,
    ) -> BlockStateId {
        // vanilla `CopperChestBlock.updateShape`: a half that just paired takes the block of the chest it joined
        let result = chest_update_shape(&args);
        let props = ChestLikeProperties::from_state_id(result);
        let neighbor = args.neighbor_state_id.to_block();
        let connected = match props.r#type {
            ChestType::Left => props.facing.rotate_clockwise(),
            _ => props.facing.rotate_counter_clockwise(),
        };
        if chest_can_connect(args.block, neighbor)
            && props.r#type != ChestType::Single
            && connected.to_block_direction() == args.direction
        {
            return neighbor.with_properties_of(args.block, result);
        }
        result
    }

    fn on_place(&self, args: OnPlaceArgs<'_>) -> BlockStateId {
        // vanilla `getStateForPlacement` ends with `getLeastOxidizedChestOfConnectedBlocks`
        let state_id = on_place_chest_impl(&args);
        least_oxidized_connected_chest(args.world, args.block, state_id, args.position)
    }

    fn on_synced_block_event(&self, args: OnSyncedBlockEventArgs<'_>) -> bool {
        args.r#type == LID_ANIMATION_EVENT_TYPE
    }

    fn placed(&self, args: PlacedArgs<'_>) {
        placed_chest_impl(&args, ChestBlockEntity::new);
    }

    fn normal_use(&self, args: NormalUseArgs<'_>) -> BlockActionResult {
        normal_use_chest_impl(&args)
    }

    fn get_screen_handler_factory(
        &self,
        args: GetScreenHandlerFactoryArgs<'_>,
    ) -> Option<Box<dyn ScreenHandlerFactory>> {
        get_chest_screen_handler_factory(args)
    }

    fn broken(&self, args: BrokenArgs<'_>) {
        broken_chest_impl(&args);
    }

    fn get_comparator_output(&self, args: GetComparatorOutputArgs<'_>) -> Option<u8> {
        get_chest_comparator_output(&args)
    }

    fn is_pathfindable(&self, _state: &BlockState, _computation_type: PathComputationType) -> bool {
        false
    }
}

/// Copper chests have the same behavior as wooden chests but also oxidize over time.
#[pumpkin_block_from_tag("minecraft:copper_chests")]
pub struct CopperChestBlock;

impl CopperChestBlock {
    pub(crate) fn get_hinge_sound(block: &Block, open: bool) -> Sound {
        let (open_sound, close_sound) = if block == &Block::WEATHERED_COPPER_CHEST
            || block == &Block::WAXED_WEATHERED_COPPER_CHEST
        {
            (
                Sound::BlockCopperChestWeatheredOpen,
                Sound::BlockCopperChestWeatheredClose,
            )
        } else if block == &Block::OXIDIZED_COPPER_CHEST
            || block == &Block::WAXED_OXIDIZED_COPPER_CHEST
        {
            (
                Sound::BlockCopperChestOxidizedOpen,
                Sound::BlockCopperChestOxidizedClose,
            )
        } else {
            (Sound::BlockCopperChestOpen, Sound::BlockCopperChestClose)
        };

        if open { open_sound } else { close_sound }
    }
}

impl
    crate::block::blocks::weathering_copper::ChangeOverTimeBlock<
        crate::block::blocks::weathering_copper::WeatherState,
    > for CopperChestBlock
{
    fn get_age(
        &self,
        block: &Block,
    ) -> Option<crate::block::blocks::weathering_copper::WeatherState> {
        crate::block::blocks::weathering_copper::get_weather_state(block)
    }

    fn get_chance_modifier(
        &self,
        age: crate::block::blocks::weathering_copper::WeatherState,
    ) -> f32 {
        crate::block::blocks::weathering_copper::get_chance_modifier(age)
    }

    fn get_next(&self, block: &Block) -> Option<&'static Block> {
        crate::block::blocks::weathering_copper::get_next(block)
    }

    fn get_previous(&self, block: &Block) -> Option<&'static Block> {
        crate::block::blocks::weathering_copper::get_previous(block)
    }

    fn get_first(&self, block: &Block) -> Option<&'static Block> {
        crate::block::blocks::weathering_copper::get_first(block)
    }
}

impl crate::block::blocks::weathering_copper::WeatheringCopper for CopperChestBlock {}

impl BlockBehaviour for CopperChestBlock {
    fn get_state_for_neighbor_update(
        &self,
        args: GetStateForNeighborUpdateArgs<'_>,
    ) -> BlockStateId {
        chest_update_shape(&args)
    }

    fn on_place(&self, args: OnPlaceArgs<'_>) -> BlockStateId {
        on_place_chest_impl(&args)
    }

    fn on_synced_block_event(&self, args: OnSyncedBlockEventArgs<'_>) -> bool {
        args.r#type == LID_ANIMATION_EVENT_TYPE
    }

    fn placed(&self, args: PlacedArgs<'_>) {
        placed_chest_impl(&args, ChestBlockEntity::new);
    }

    fn normal_use(&self, args: NormalUseArgs<'_>) -> BlockActionResult {
        normal_use_chest_impl(&args)
    }

    fn get_screen_handler_factory(
        &self,
        args: GetScreenHandlerFactoryArgs<'_>,
    ) -> Option<Box<dyn ScreenHandlerFactory>> {
        get_chest_screen_handler_factory(args)
    }

    fn broken(&self, args: BrokenArgs<'_>) {
        broken_chest_impl(&args);
    }

    fn random_tick(&self, args: RandomTickArgs<'_>) {
        let current_state_id = args.world.get_block_state_id(args.position);
        let chest_props = ChestLikeProperties::from_state_id(current_state_id);

        // Only oxidize LEFT or SINGLE chests (not RIGHT) to prevent double oxidation
        if chest_props.r#type == ChestType::Right {
            return;
        }

        // Only oxidize if no players are viewing the chest
        if let Some(block_entity) = args.world.get_block_entity(args.position)
            && let Some(chest_entity) = block_entity.as_any().downcast_ref::<ChestBlockEntity>()
            && chest_entity.get_viewer_count() > 0
        {
            return;
        }

        crate::block::blocks::weathering_copper::change_over_time(
            args.world,
            args.position,
            args.block,
        );
    }

    fn get_comparator_output(&self, args: GetComparatorOutputArgs<'_>) -> Option<u8> {
        get_chest_comparator_output(&args)
    }

    fn is_pathfindable(&self, _state: &BlockState, _computation_type: PathComputationType) -> bool {
        false
    }
}

/// Trapped chests have the same behavior as wooden chests but also emit redstone power based on viewer count.
#[pumpkin_block("minecraft:trapped_chest")]
pub struct TrappedChestBlock;

impl BlockBehaviour for TrappedChestBlock {
    fn get_state_for_neighbor_update(
        &self,
        args: GetStateForNeighborUpdateArgs<'_>,
    ) -> BlockStateId {
        chest_update_shape(&args)
    }

    fn on_place(&self, args: OnPlaceArgs<'_>) -> BlockStateId {
        on_place_chest_impl(&args)
    }

    fn on_synced_block_event(&self, args: OnSyncedBlockEventArgs<'_>) -> bool {
        args.r#type == LID_ANIMATION_EVENT_TYPE
    }

    fn placed(&self, args: PlacedArgs<'_>) {
        use crate::block::entities::trapped_chest::TrappedChestBlockEntity;
        placed_chest_impl(&args, TrappedChestBlockEntity::new);
    }

    fn normal_use(&self, args: NormalUseArgs<'_>) -> BlockActionResult {
        normal_use_chest_impl(&args)
    }

    fn get_screen_handler_factory(
        &self,
        args: GetScreenHandlerFactoryArgs<'_>,
    ) -> Option<Box<dyn ScreenHandlerFactory>> {
        get_chest_screen_handler_factory(args)
    }

    fn broken(&self, args: BrokenArgs<'_>) {
        broken_chest_impl(&args);
    }

    fn emits_redstone_power(&self, _args: EmitsRedstonePowerArgs<'_>) -> bool {
        true
    }

    fn get_weak_redstone_power(&self, args: GetRedstonePowerArgs<'_>) -> u8 {
        use crate::block::entities::trapped_chest::TrappedChestBlockEntity;

        // Get viewer count from this chest
        let viewer_count = if let Some(block_entity) = args.world.get_block_entity(args.position)
            && let Some(trapped_chest) = block_entity
                .as_any()
                .downcast_ref::<TrappedChestBlockEntity>()
        {
            trapped_chest.get_viewer_count()
        } else {
            0
        };

        viewer_count.min(15) as u8
    }

    fn get_strong_redstone_power(&self, args: GetRedstonePowerArgs<'_>) -> u8 {
        // Strong power emitted to the block beneath the trapped chest
        // The block below queries with direction Up (from below looking up at the chest)
        if args.direction == BlockDirection::Up {
            self.get_weak_redstone_power(args)
        } else {
            0
        }
    }

    fn get_comparator_output(&self, args: GetComparatorOutputArgs<'_>) -> Option<u8> {
        get_chest_comparator_output(&args)
    }

    fn is_pathfindable(&self, _state: &BlockState, _computation_type: PathComputationType) -> bool {
        false
    }
}

fn compute_chest_props(
    world: &World,
    player: &Player,
    block: &Block,
    block_pos: &BlockPos,
    face: BlockDirection,
) -> (ChestType, HorizontalFacing) {
    let player_facing = player.get_entity().get_horizontal_facing();
    let chest_facing = player_facing.opposite();

    if player.get_entity().pose.load() == EntityPose::Crouching {
        let Some(face) = face.to_horizontal_facing() else {
            return (ChestType::Single, chest_facing);
        };

        let (clicked_block, clicked_block_state) =
            world.get_block_and_state_id(&block_pos.offset(face.to_offset()));

        if chest_can_connect(block, clicked_block) {
            let clicked_props = ChestLikeProperties::from_state_id(clicked_block_state);

            if clicked_props.r#type != ChestType::Single {
                return (ChestType::Single, chest_facing);
            }

            if clicked_props.facing.rotate_clockwise() == face {
                return (ChestType::Left, clicked_props.facing);
            } else if clicked_props.facing.rotate_counter_clockwise() == face {
                return (ChestType::Right, clicked_props.facing);
            }
        }

        return (ChestType::Single, chest_facing);
    }

    if get_chest_properties_if_can_connect(
        world,
        block,
        block_pos,
        chest_facing,
        chest_facing.rotate_clockwise(),
        ChestType::Single,
    )
    .is_some()
    {
        (ChestType::Left, chest_facing)
    } else if get_chest_properties_if_can_connect(
        world,
        block,
        block_pos,
        chest_facing,
        chest_facing.rotate_counter_clockwise(),
        ChestType::Single,
    )
    .is_some()
    {
        (ChestType::Right, chest_facing)
    } else {
        (ChestType::Single, chest_facing)
    }
}

fn get_chest_properties_if_can_connect(
    world: &World,
    block: &Block,
    block_pos: &BlockPos,
    facing: HorizontalFacing,
    direction: HorizontalFacing,
    wanted_type: ChestType,
) -> Option<ChestLikeProperties> {
    let (neighbor_block, neighbor_block_state) =
        world.get_block_and_state_id(&block_pos.offset(direction.to_offset()));

    if !chest_can_connect(block, neighbor_block) {
        return None;
    }

    let neighbor_props = ChestLikeProperties::from_state_id(neighbor_block_state);
    if neighbor_props.facing == facing && neighbor_props.r#type == wanted_type {
        return Some(neighbor_props);
    }

    None
}

fn is_chest_blocked(world: &World, block_pos: &BlockPos) -> bool {
    has_block_on_top(world, block_pos) || is_cat_sitting_on_chest(world, block_pos)
}
fn has_block_on_top(world: &World, block_pos: &BlockPos) -> bool {
    let above_pos = block_pos.up();
    let above_state = world.get_block_state(&above_pos);
    above_state.is_solid_block()
}

fn is_cat_sitting_on_chest(world: &World, block_pos: &BlockPos) -> bool {
    let search_box = BoundingBox::from_block(&block_pos.up());
    world.get_entities_at_box(&search_box).iter().any(|entity| {
        entity
            .cast_any()
            .downcast_ref::<CatEntity>()
            .is_some_and(TamableAnimal::is_in_sitting_pose)
    })
}

trait ChestTypeExt {
    fn opposite(&self) -> ChestType;
}

impl ChestTypeExt for ChestType {
    fn opposite(&self) -> Self {
        match self {
            Self::Single => Self::Single,
            Self::Left => Self::Right,
            Self::Right => Self::Left,
        }
    }
}
