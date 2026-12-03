use pumpkin_data::{
    Block, BlockDirection, BlockState, BlockStateId, Enchantment,
    block_properties::CampfireLikeProperties,
    damage::DamageType,
    data_component_impl::EquipmentSlot,
    effect::StatusEffect,
    fluid::Fluid,
    recipes::CookingRecipeKind,
};
use pumpkin_inventory::crafting::cooking::find_cooking_recipe;
use pumpkin_macros::pumpkin_block_from_tag;
use pumpkin_world::tick::TickPriority;

use crate::block::entities::campfire::CampfireBlockEntity;
use crate::{
    block::{
        BlockBehaviour, BlockIsReplacing, GetStateForNeighborUpdateArgs, OnEntityCollisionArgs,
        OnPlaceArgs, OnProjectileHitArgs, PathComputationType, PlacedArgs, UseWithItemArgs,
        registry::BlockActionResult,
    },
    entity::EntityBase,
};
use pumpkin_world::world::BlockFlags;
use std::sync::Arc;

#[pumpkin_block_from_tag("minecraft:campfires")]
pub struct CampfireBlock;

impl BlockBehaviour for CampfireBlock {
    fn placed(&self, args: PlacedArgs<'_>) {
        let entity = CampfireBlockEntity::new(*args.position);
        args.world.add_block_entity(Arc::new(entity));
    }

    fn use_with_item(&self, args: UseWithItemArgs<'_>) -> BlockActionResult {
        // vanilla `CampfireBlock.useItemOn`: no lit check (an unlit campfire takes food too)
        let Some(recipe) = find_cooking_recipe(
            args.item_stack.item,
            CookingRecipeKind::CampfireCooking,
        ) else {
            return BlockActionResult::PassToDefaultBlockAction;
        };

        let Some(block_entity) = args.world.get_block_entity(args.position) else {
            return BlockActionResult::PassToDefaultBlockAction;
        };
        let Some(campfire) = block_entity.as_any().downcast_ref::<CampfireBlockEntity>() else {
            return BlockActionResult::PassToDefaultBlockAction;
        };

        for slot in 0..CampfireBlockEntity::SLOT_COUNT {
            let mut stored = campfire.items[slot]
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if !stored.is_empty() {
                continue;
            }

            let mut cooking_time = recipe.cookingtime;
            if let Some(server) = args.world.server.upgrade() {
                let mut event =
                    crate::plugin::api::events::block::campfire_start::CampfireStartEvent::new(
                        *args.position,
                        args.world.clone(),
                        args.item_stack.copy_with_count(1),
                        slot as u8,
                        cooking_time,
                    );
                server.plugin_manager.fire_blocking(&server, &mut event);
                if event.cancelled {
                    return BlockActionResult::PassToDefaultBlockAction;
                }
                cooking_time = event.cooking_time;
            }

            *stored = args
                .item_stack
                .split_unless_creative(args.player.gamemode.load(), 1);
            *campfire.cooking_times[slot]
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = 0;
            *campfire.cooking_total_times[slot]
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = cooking_time;
            drop(stored);

            args.player.increment_stat(
                pumpkin_data::statistic::StatisticCategory::Custom,
                pumpkin_data::statistic::CustomStatistic::InteractWithCampfire as i32,
                1,
            );
            args.world.update_block_entity(&block_entity);
            // vanilla `CampfireBlockEntity.placeFood`: `BLOCK_CHANGE` with the player as the source
            args.world.emit_game_event_with_context(
                pumpkin_data::game_event::GameEvent::BlockChange.name(),
                args.position.to_centered_f64(),
                &crate::world::game_event::GameEventContext {
                    source_entity: Some(args.player.as_ref()),
                },
            );
            return BlockActionResult::Success;
        }

        // vanilla: a campfire item with a cooking recipe whose four slots are full is CONSUME (no block placement)
        BlockActionResult::Consume
    }

    fn on_entity_collision(&self, args: OnEntityCollisionArgs<'_>) {
        if CampfireLikeProperties::from_state_id(args.state.id).lit
            && let Some(living_entity) = args.entity.get_living_entity()
        {
            let has_frost_walker_enchantment = {
                let equipment = living_entity
                    .entity_equipment
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                equipment
                    .equipment
                    .get(&EquipmentSlot::FEET)
                    .is_some_and(|boots| {
                        boots.get_enchantment_level(&Enchantment::FROST_WALKER) != 0
                    })
            };
            let has_fire_res = living_entity
                .get_effect(&StatusEffect::FIRE_RESISTANCE)
                .is_some();
            if has_frost_walker_enchantment || has_fire_res {
                // Campfire damage is prevented by Frost Walker boots or fire resistance.
                return;
            }
            let damage_amount = if args.block == &Block::SOUL_CAMPFIRE {
                2.0
            } else {
                1.0
            };
            args.entity
                .damage(args.entity, damage_amount, DamageType::CAMPFIRE);
        }
    }

    fn on_projectile_hit(&self, args: OnProjectileHitArgs<'_>) {
        let props = CampfireLikeProperties::from_state_id(args.state.id);
        if !args.projectile.get_entity().is_on_fire() || props.lit || props.waterlogged {
            return;
        }

        let mut lit_props = props;
        lit_props.lit = true;
        args.world.set_block_state(
            args.position,
            lit_props.to_state_id(args.block),
            BlockFlags::NOTIFY_ALL,
        );
    }

    fn on_place(&self, args: OnPlaceArgs<'_>) -> BlockStateId {
        let is_replacing_water = matches!(args.replacing, BlockIsReplacing::Water(_));
        let mut props = CampfireLikeProperties::from_state_id(args.block.default_state.id);
        props.waterlogged = is_replacing_water;
        props.signal_fire = is_signal_fire_base_block(args.world.get_block(&args.position.down()));
        props.lit = !is_replacing_water;
        props.facing = args.player.get_entity().get_horizontal_facing();
        props.to_state_id(args.block)
    }

    fn get_state_for_neighbor_update(
        &self,
        args: GetStateForNeighborUpdateArgs<'_>,
    ) -> BlockStateId {
        let mut props = CampfireLikeProperties::from_state_id(args.state_id);
        if props.waterlogged {
            args.world.schedule_fluid_tick(
                &Fluid::WATER,
                *args.position,
                Fluid::WATER.flow_speed as u8,
                TickPriority::Normal,
            );
        }

        if args.direction == BlockDirection::Down {
            props.signal_fire =
                is_signal_fire_base_block(args.world.get_block(args.neighbor_position));
        }

        props.to_state_id(args.block)
    }

    fn is_pathfindable(&self, _state: &BlockState, _computation_type: PathComputationType) -> bool {
        false
    }
}

/// Vanilla `CampfireBlock.placeLiquid`: water entering a lit campfire plays the extinguish sound, emits `BLOCK_CHANGE`
/// and puts it out. Returns the state to waterlog; other blocks are returned unchanged.
pub(crate) fn douse_for_water(
    world: &crate::world::World,
    pos: &pumpkin_util::math::position::BlockPos,
    state_id: BlockStateId,
) -> BlockStateId {
    let block = Block::from_state_id(state_id);
    if block.id != Block::CAMPFIRE.id && block.id != Block::SOUL_CAMPFIRE.id {
        return state_id;
    }
    let mut props = CampfireLikeProperties::from_state_id(state_id);
    if props.waterlogged || !props.lit {
        return state_id;
    }
    world.play_block_sound(
        pumpkin_data::sound::Sound::EntityGenericExtinguishFire,
        pumpkin_data::sound::SoundCategory::Blocks,
        *pos,
    );
    world.emit_game_event_with_context(
        pumpkin_data::game_event::GameEvent::BlockChange.name(),
        pos.to_centered_f64(),
        &crate::world::game_event::GameEventContext {
            source_entity: None,
        },
    );
    props.lit = false;
    props.to_state_id(block)
}

fn is_signal_fire_base_block(block: &Block) -> bool {
    block == &Block::HAY_BLOCK
}
