use std::sync::Arc;

use crate::block::registry::BlockActionResult;
use crate::block::{
    BlockBehaviour, BlockMetadata, GetComparatorOutputArgs, GetInsideCollisionShapeArgs,
    OnEntityCollisionArgs, PathComputationType, UseWithItemArgs,
};
use pumpkin_data::block_properties::WaterCauldronLikeProperties;
use pumpkin_data::damage::DamageType;
use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::sound::{Sound, SoundCategory};
use pumpkin_data::tag::Taggable;
use pumpkin_data::{Block, BlockId, BlockState};
use pumpkin_util::math::boundingbox::BoundingBox;
use pumpkin_util::math::vector3::Vector3;
use pumpkin_world::world::BlockFlags;

pub struct CauldronBlock;

impl BlockMetadata for CauldronBlock {
    fn ids() -> Box<[BlockId]> {
        [
            BlockId::CAULDRON,
            BlockId::WATER_CAULDRON,
            BlockId::LAVA_CAULDRON,
            BlockId::POWDER_SNOW_CAULDRON,
        ]
        .into()
    }
}

fn fire_cauldron_change(
    world: &std::sync::Arc<crate::world::World>,
    pos: pumpkin_util::math::position::BlockPos,
    old_level: i32,
    new_level: i32,
    reason: crate::plugin::block::cauldron_level_change::CauldronChangeReason,
    entity: Option<std::sync::Arc<dyn crate::entity::EntityBase>>,
) -> bool {
    let mut event = crate::plugin::block::cauldron_level_change::CauldronLevelChangeEvent {
        block_pos: pos,
        world: world.clone(),
        old_level,
        new_level,
        reason,
        entity,
        cancelled: false,
    };
    if let Some(server) = world.server.upgrade() {
        server.plugin_manager.fire_blocking(&server, &mut event);
    }
    !event.cancelled
}

/// Vanilla `ItemUtils.createFilledResult`: creative keeps the held stack; otherwise one is consumed and the result
/// replaces the held stack when it ran out, else goes to the inventory (or is dropped).
fn fill_result(
    held: &mut ItemStack,
    player: &crate::entity::player::Player,
    world: &std::sync::Arc<crate::world::World>,
    result: ItemStack,
) {
    if player.gamemode.load() == pumpkin_util::GameMode::Creative {
        return;
    }
    held.decrement_unless_creative(player.gamemode.load(), 1);
    if held.is_empty() {
        *held = result;
    } else {
        give_stack_or_drop(player, world, result);
    }
}

fn give_stack_or_drop(
    player: &crate::entity::player::Player,
    world: &std::sync::Arc<crate::world::World>,
    mut stack: ItemStack,
) {
    let was_added = player.inventory.insert_stack_anywhere(&mut stack);
    if !was_added && !stack.is_empty() {
        world.drop_stack(&player.position().to_block_pos(), stack);
    }
}

impl BlockBehaviour for CauldronBlock {
    #[allow(clippy::too_many_lines)]
    fn use_with_item(&self, args: UseWithItemArgs<'_>) -> BlockActionResult {
        let item_id = args.item_stack.item.id;
        let block_id = args.block.id;

        if block_id == BlockId::CAULDRON {
            if item_id == Item::WATER_BUCKET.id {
                if !fire_cauldron_change(
                    args.world,
                    *args.position,
                    0,
                    3,
                    crate::plugin::block::cauldron_level_change::CauldronChangeReason::BucketEmpty,
                    Some(Arc::clone(args.player) as Arc<dyn crate::entity::EntityBase>),
                ) {
                    return BlockActionResult::Pass;
                }
                let state_id = Block::WATER_CAULDRON
                    .from_properties(&[pumpkin_data::Property::Level(3)])
                    .to_state_id(&Block::WATER_CAULDRON);
                args.world
                    .set_block_state(args.position, state_id, BlockFlags::NOTIFY_ALL);
                args.world.play_sound(
                    Sound::ItemBucketEmpty,
                    SoundCategory::Blocks,
                    &args.position.to_centered_f64(),
                );
                fill_result(
                    args.item_stack,
                    args.player,
                    args.world,
                    ItemStack::new(1, &Item::BUCKET),
                );
                args.player.increment_stat(
                    pumpkin_data::statistic::StatisticCategory::Custom,
                    pumpkin_data::statistic::CustomStatistic::FillCauldron as i32,
                    1,
                );
                return BlockActionResult::Success;
            } else if item_id == Item::LAVA_BUCKET.id {
                args.world.set_block_state(
                    args.position,
                    Block::LAVA_CAULDRON.default_state.id,
                    BlockFlags::NOTIFY_ALL,
                );
                args.world.play_sound(
                    Sound::ItemBucketEmptyLava,
                    SoundCategory::Blocks,
                    &args.position.to_centered_f64(),
                );
                fill_result(
                    args.item_stack,
                    args.player,
                    args.world,
                    ItemStack::new(1, &Item::BUCKET),
                );
                args.player.increment_stat(
                    pumpkin_data::statistic::StatisticCategory::Custom,
                    pumpkin_data::statistic::CustomStatistic::FillCauldron as i32,
                    1,
                );
                return BlockActionResult::Success;
            } else if item_id == Item::POWDER_SNOW_BUCKET.id {
                let state_id = Block::POWDER_SNOW_CAULDRON
                    .from_properties(&[pumpkin_data::Property::Level(3)])
                    .to_state_id(&Block::POWDER_SNOW_CAULDRON);
                args.world
                    .set_block_state(args.position, state_id, BlockFlags::NOTIFY_ALL);
                args.world.play_sound(
                    Sound::ItemBucketEmptyPowderSnow,
                    SoundCategory::Blocks,
                    &args.position.to_centered_f64(),
                );
                fill_result(
                    args.item_stack,
                    args.player,
                    args.world,
                    ItemStack::new(1, &Item::BUCKET),
                );
                args.player.increment_stat(
                    pumpkin_data::statistic::StatisticCategory::Custom,
                    pumpkin_data::statistic::CustomStatistic::FillCauldron as i32,
                    1,
                );
                return BlockActionResult::Success;
            } else if item_id == Item::POTION.id && is_water_potion(args.item_stack) {
                let state_id = Block::WATER_CAULDRON
                    .from_properties(&[pumpkin_data::Property::Level(1)])
                    .to_state_id(&Block::WATER_CAULDRON);
                args.world
                    .set_block_state(args.position, state_id, BlockFlags::NOTIFY_ALL);
                args.world.play_sound(
                    Sound::ItemBottleEmpty,
                    SoundCategory::Blocks,
                    &args.position.to_centered_f64(),
                );
                fill_result(
                    args.item_stack,
                    args.player,
                    args.world,
                    ItemStack::new(1, &Item::GLASS_BOTTLE),
                );
                args.player.increment_stat(
                    pumpkin_data::statistic::StatisticCategory::Custom,
                    pumpkin_data::statistic::CustomStatistic::UseCauldron as i32,
                    1,
                );
                return BlockActionResult::Success;
            }
        }

        if item_id == Item::BUCKET.id {
            let state_id = args.world.get_block_state_id(args.position);
            let (filled_item, sound) = if block_id == BlockId::WATER_CAULDRON {
                let props = WaterCauldronLikeProperties::from_state_id(state_id);
                if props.level == 3 {
                    (Some(&Item::WATER_BUCKET), Sound::ItemBucketFill)
                } else {
                    (None, Sound::ItemBucketFill)
                }
            } else if block_id == BlockId::LAVA_CAULDRON {
                (Some(&Item::LAVA_BUCKET), Sound::ItemBucketFillLava)
            } else if block_id == BlockId::POWDER_SNOW_CAULDRON {
                let props = WaterCauldronLikeProperties::from_state_id(state_id);
                if props.level == 3 {
                    (
                        Some(&Item::POWDER_SNOW_BUCKET),
                        Sound::ItemBucketFillPowderSnow,
                    )
                } else {
                    (None, Sound::ItemBucketFillPowderSnow)
                }
            } else {
                (None, Sound::ItemBucketFill)
            };

            if let Some(result_item) = filled_item {
                args.world.set_block_state(
                    args.position,
                    Block::CAULDRON.default_state.id,
                    BlockFlags::NOTIFY_ALL,
                );
                args.world.play_sound(
                    sound,
                    SoundCategory::Blocks,
                    &args.position.to_centered_f64(),
                );
                fill_result(
                    args.item_stack,
                    args.player,
                    args.world,
                    ItemStack::new(1, result_item),
                );
                args.player.increment_stat(
                    pumpkin_data::statistic::StatisticCategory::Custom,
                    pumpkin_data::statistic::CustomStatistic::UseCauldron as i32,
                    1,
                );
                return BlockActionResult::Success;
            }
        }

        if block_id == BlockId::WATER_CAULDRON {
            let state_id = args.world.get_block_state_id(args.position);
            let props = WaterCauldronLikeProperties::from_state_id(state_id);
            if props.level > 0 {
                if item_id == Item::POTION.id && is_water_potion(args.item_stack) && props.level < 3
                {
                    let next_level = props.level + 1;
                    let new_state_id = Block::WATER_CAULDRON
                        .from_properties(&[pumpkin_data::Property::Level(next_level)])
                        .to_state_id(&Block::WATER_CAULDRON);
                    args.world
                        .set_block_state(args.position, new_state_id, BlockFlags::NOTIFY_ALL);
                    args.world.play_sound(
                        Sound::ItemBottleEmpty,
                        SoundCategory::Blocks,
                        &args.position.to_centered_f64(),
                    );
                    fill_result(
                        args.item_stack,
                        args.player,
                        args.world,
                        ItemStack::new(1, &Item::GLASS_BOTTLE),
                    );
                    args.player.increment_stat(
                        pumpkin_data::statistic::StatisticCategory::Custom,
                        pumpkin_data::statistic::CustomStatistic::UseCauldron as i32,
                        1,
                    );
                    return BlockActionResult::Success;
                }

                if item_id == Item::GLASS_BOTTLE.id {
                    let next_level = props.level - 1;
                    if next_level > 0 {
                        let new_state_id = Block::WATER_CAULDRON
                            .from_properties(&[pumpkin_data::Property::Level(next_level)])
                            .to_state_id(&Block::WATER_CAULDRON);
                        args.world.set_block_state(
                            args.position,
                            new_state_id,
                            BlockFlags::NOTIFY_ALL,
                        );
                    } else {
                        args.world.set_block_state(
                            args.position,
                            Block::CAULDRON.default_state.id,
                            BlockFlags::NOTIFY_ALL,
                        );
                    }
                    // vanilla `LayeredCauldronBlock.lowerFillLevel`: `BLOCK_CHANGE` with the new state
                    args.world.emit_cauldron_block_change(args.position);
                    args.world.play_sound(
                        Sound::ItemBottleFill,
                        SoundCategory::Blocks,
                        &args.position.to_centered_f64(),
                    );
                    fill_result(
                        args.item_stack,
                        args.player,
                        args.world,
                        crate::item::items::glass_bottle::water_bottle(),
                    );
                    args.player.increment_stat(
                        pumpkin_data::statistic::StatisticCategory::Custom,
                        pumpkin_data::statistic::CustomStatistic::UseCauldron as i32,
                        1,
                    );
                    return BlockActionResult::Success;
                }

                if args
                    .item_stack
                    .item
                    .has_tag(&pumpkin_data::tag::Item::MINECRAFT_SHULKER_BOXES)
                    && args.item_stack.item.id != Item::SHULKER_BOX.id
                {
                    let next_level = props.level - 1;
                    if next_level > 0 {
                        let new_state_id = Block::WATER_CAULDRON
                            .from_properties(&[pumpkin_data::Property::Level(next_level)])
                            .to_state_id(&Block::WATER_CAULDRON);
                        args.world.set_block_state(
                            args.position,
                            new_state_id,
                            BlockFlags::NOTIFY_ALL,
                        );
                    } else {
                        args.world.set_block_state(
                            args.position,
                            Block::CAULDRON.default_state.id,
                            BlockFlags::NOTIFY_ALL,
                        );
                    }
                    // vanilla `LayeredCauldronBlock.lowerFillLevel`: `BLOCK_CHANGE` with the new state
                    args.world.emit_cauldron_block_change(args.position);
                    args.item_stack.item = &Item::SHULKER_BOX;
                    args.player.increment_stat(
                        pumpkin_data::statistic::StatisticCategory::Custom,
                        pumpkin_data::statistic::CustomStatistic::CleanShulkerBox as i32,
                        1,
                    );
                    return BlockActionResult::Success;
                }

                if args
                    .item_stack
                    .get_data_component::<pumpkin_data::data_component_impl::BannerPatternsImpl>()
                    .is_some_and(|patterns| !patterns.layers.is_empty())
                {
                    let next_level = props.level - 1;
                    if next_level > 0 {
                        let new_state_id = Block::WATER_CAULDRON
                            .from_properties(&[pumpkin_data::Property::Level(next_level)])
                            .to_state_id(&Block::WATER_CAULDRON);
                        args.world.set_block_state(
                            args.position,
                            new_state_id,
                            BlockFlags::NOTIFY_ALL,
                        );
                    } else {
                        args.world.set_block_state(
                            args.position,
                            Block::CAULDRON.default_state.id,
                            BlockFlags::NOTIFY_ALL,
                        );
                    }
                    // vanilla `LayeredCauldronBlock.lowerFillLevel`: `BLOCK_CHANGE` with the new state
                    args.world.emit_cauldron_block_change(args.position);
                    // vanilla `CauldronInteraction.BANNER`: one copy of the banner loses its LAST layer (`removeLast`) and
                    // replaces / joins the stack (`ItemUtils.createFilledResult(.., false)`, also in creative mode)
                    let mut washed = args.item_stack.clone();
                    washed.item_count = 1;
                    if let Some(patterns) = washed
                        .get_data_component::<pumpkin_data::data_component_impl::BannerPatternsImpl>()
                        .cloned()
                    {
                        let mut layers = patterns.layers;
                        layers.pop();
                        washed.set_data_component(
                            pumpkin_data::data_component_impl::BannerPatternsImpl { layers },
                        );
                    }
                    args.item_stack.decrement(1);
                    if args.item_stack.is_empty() {
                        *args.item_stack = washed;
                    } else {
                        give_stack_or_drop(args.player, args.world, washed);
                    }
                    args.player.increment_stat(
                        pumpkin_data::statistic::StatisticCategory::Custom,
                        pumpkin_data::statistic::CustomStatistic::CleanBanner as i32,
                        1,
                    );
                    return BlockActionResult::Success;
                }

                if args
                    .item_stack
                    .get_data_component::<pumpkin_data::data_component_impl::DyedColorImpl>()
                    .is_some()
                {
                    let next_level = props.level - 1;
                    if next_level > 0 {
                        let new_state_id = Block::WATER_CAULDRON
                            .from_properties(&[pumpkin_data::Property::Level(next_level)])
                            .to_state_id(&Block::WATER_CAULDRON);
                        args.world.set_block_state(
                            args.position,
                            new_state_id,
                            BlockFlags::NOTIFY_ALL,
                        );
                    } else {
                        args.world.set_block_state(
                            args.position,
                            Block::CAULDRON.default_state.id,
                            BlockFlags::NOTIFY_ALL,
                        );
                    }
                    // vanilla `LayeredCauldronBlock.lowerFillLevel`: `BLOCK_CHANGE` with the new state
                    args.world.emit_cauldron_block_change(args.position);
                    args.item_stack.remove_data_component(
                        pumpkin_data::data_component::DataComponent::DyedColor,
                    );
                    args.player.increment_stat(
                        pumpkin_data::statistic::StatisticCategory::Custom,
                        pumpkin_data::statistic::CustomStatistic::CleanArmor as i32,
                        1,
                    );
                    return BlockActionResult::Success;
                }
            }
        }

        BlockActionResult::PassToDefaultBlockAction
    }

    /// Vanilla `getEntityInsideCollisionShape`: the content column (12x12 pixels on a 4 pixel floor).
    fn get_inside_collision_shape(&self, args: GetInsideCollisionShapeArgs<'_>) -> BoundingBox {
        let top = match args.block.id {
            // `LayeredCauldronBlock.getPixelContentHeight`: 6 + 3 * level
            BlockId::WATER_CAULDRON | BlockId::POWDER_SNOW_CAULDRON => {
                6 + 3 * i32::from(WaterCauldronLikeProperties::from_state_id(args.state.id).level)
            }
            BlockId::LAVA_CAULDRON => 15,
            _ => return BoundingBox::full_block(),
        };
        BoundingBox::new(
            Vector3::new(0.125, 0.25, 0.125),
            Vector3::new(0.875, f64::from(top) / 16.0, 0.875),
        )
    }

    /// Vanilla `LayeredCauldronBlock.entityInside` / `LavaCauldronBlock.entityInside`.
    fn on_entity_collision(&self, args: OnEntityCollisionArgs<'_>) {
        let entity = args.entity.get_entity();
        match args.block.id {
            BlockId::WATER_CAULDRON | BlockId::POWDER_SNOW_CAULDRON => {
                if entity.fire_ticks.load(std::sync::atomic::Ordering::Relaxed) <= 0 {
                    return;
                }
                if args.entity.get_player().is_some()
                    || args.world.level_info.load().game_rules.mob_griefing
                {
                    // a powder snow cauldron melts into water of the same level, then loses one
                    let level = WaterCauldronLikeProperties::from_state_id(args.state.id).level;
                    let new_state = if level <= 1 {
                        Block::CAULDRON.default_state.id
                    } else {
                        Block::WATER_CAULDRON
                            .from_properties(&[pumpkin_data::Property::Level(level - 1)])
                            .to_state_id(&Block::WATER_CAULDRON)
                    };
                    args.world
                        .set_block_state(args.position, new_state, BlockFlags::NOTIFY_ALL);
                    args.world.emit_cauldron_block_change(args.position);
                }
                entity.extinguish();
            }
            BlockId::LAVA_CAULDRON => {
                if entity.get_frozen_ticks() > 0 {
                    entity.set_frozen_ticks(0);
                }
                if entity.is_fire_immune() {
                    return;
                }
                args.entity.set_on_fire_for(15.0);
                // `Entity.lavaHurt`
                if args.entity.damage(args.entity, 4.0, DamageType::LAVA) && !entity.is_silent() {
                    let pitch = 0.4f32.mul_add(rand::random::<f32>(), 2.0);
                    args.world.play_sound_fine(
                        Sound::EntityGenericBurn,
                        args.entity.sound_source(),
                        &entity.pos.load(),
                        0.4,
                        pitch,
                    );
                }
            }
            _ => {}
        }
    }

    fn on_scheduled_tick(&self, args: crate::block::OnScheduledTickArgs<'_>) {
        super::dripstone::receive_stalactite_drip(args.world, args.position);
    }

    fn get_comparator_output(&self, args: GetComparatorOutputArgs<'_>) -> Option<u8> {
        match args.block.id {
            BlockId::WATER_CAULDRON | BlockId::POWDER_SNOW_CAULDRON => {
                let state_id = args.world.get_block_state_id(args.position);
                let props = WaterCauldronLikeProperties::from_state_id(state_id);
                Some(props.level)
            }
            BlockId::LAVA_CAULDRON => Some(3),
            _ => Some(0),
        }
    }

    fn is_pathfindable(&self, _state: &BlockState, _computation_type: PathComputationType) -> bool {
        false
    }
}

/// Vanilla `CauldronInteraction`: only a plain water bottle (`potion_contents` potion `water`, no custom effects) fills a cauldron.
fn is_water_potion(stack: &ItemStack) -> bool {
    stack
        .get_data_component::<pumpkin_data::data_component_impl::PotionContentsImpl>()
        .is_some_and(|pc| {
            pc.potion_id == Some(i32::from(pumpkin_data::potion::Potion::WATER.id))
                && pc.custom_effects.is_empty()
        })
}
