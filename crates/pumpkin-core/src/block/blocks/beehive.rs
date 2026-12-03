use crate::block::entities::beehive::BeehiveBlockEntity;
use crate::block::registry::BlockActionResult;
use crate::block::{
    BlockBehaviour, BlockMetadata, BrokenArgs, ExplodeArgs, GetComparatorOutputArgs,
    OnNeighborUpdateArgs, OnPlaceArgs, UseWithItemArgs,
};
use crate::entity::EntityBase;
use crate::entity::item::ItemEntity;
use crate::plugin::api::events::entity::entity_target::TargetReason;
use crate::world::World;
use pumpkin_data::block_properties::{BeeNestLikeProperties, CampfireLikeProperties};
use pumpkin_data::data_component_impl::BlockStateImpl;
use pumpkin_data::entity::EntityType;
use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::sound::{Sound, SoundCategory};
use pumpkin_data::tag::Taggable;
use pumpkin_data::{Block, BlockId, BlockStateId, Enchantment};
use pumpkin_util::GameMode;
use pumpkin_util::math::boundingbox::BoundingBox;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector3::Vector3;
use pumpkin_world::world::BlockFlags;
use std::sync::Arc;

/// Vanilla `BeehiveBlock.angerNearbyBees`: every idle bee around the hive picks a random nearby player.
fn anger_nearby_bees(world: &Arc<World>, pos: &BlockPos) {
    let min = pos.0.to_f64();
    let area = BoundingBox::new(
        min.sub(&Vector3::new(8.0, 6.0, 8.0)),
        min.add(&Vector3::new(9.0, 7.0, 9.0)),
    );
    let bees = world.get_entities_of_type_at_box(&area, |t| t == &EntityType::BEE);
    if bees.is_empty() {
        return;
    }
    let mut players = world.get_players_at_box(&area);
    players.retain(|player| !player.is_spectator());
    if players.is_empty() {
        return;
    }
    for bee in bees {
        let Some(mob) = bee.get_mob() else { continue };
        if mob.get_mob_entity().get_target().is_some() {
            continue;
        }
        let index = world.random_int(players.len() as i32) as usize;
        let target = players[index].clone() as Arc<dyn EntityBase>;
        mob.set_mob_target(Some(target), TargetReason::Angry);
    }
}

/// The part of vanilla `BeehiveBlock.useItemOn` shared by shears and bottles, before the honey is reset: without
/// campfire smoke the bees get angry and leave.
pub(crate) fn disturb_for_harvest(
    world: &Arc<World>,
    pos: &BlockPos,
    player: &crate::entity::player::Player,
) {
    if is_smokey_pos(world, pos) {
        return;
    }
    let entity = world.get_block_entity(pos);
    let Some(hive) = entity
        .as_ref()
        .and_then(|e| e.as_any().downcast_ref::<BeehiveBlockEntity>())
    else {
        return;
    };
    if hive.occupant_count() > 0 {
        anger_nearby_bees(world, pos);
    }
    hive.release_all_emergency(world, Some(player.gameprofile.id));
}

pub struct BeehiveBlock;

impl BlockMetadata for BeehiveBlock {
    fn ids() -> Box<[BlockId]> {
        [BlockId::BEEHIVE, BlockId::BEE_NEST].into()
    }
}

/// Vanilla `CampfireBlock.isSmokeyPos`: a lit campfire up to five blocks below (through at most one solid block).
fn is_smokey_pos(world: &Arc<World>, pos: &BlockPos) -> bool {
    let lit_campfire = |p: &BlockPos| {
        let state = world.get_block_state(p);
        let block = world.get_block(p);
        block.has_tag(&pumpkin_data::tag::Block::MINECRAFT_CAMPFIRES)
            && CampfireLikeProperties::from_state_id(state.id).lit
    };
    for i in 1..=5 {
        let p = pos.offset(pumpkin_util::math::vector3::Vector3::new(0, -i, 0));
        if lit_campfire(&p) {
            return true;
        }
        if !world.get_block_state(&p).collision_shapes.is_empty() {
            return lit_campfire(&p.down());
        }
    }
    false
}

impl BlockBehaviour for BeehiveBlock {
    /// Vanilla `BeehiveBlock.useItemOn` for a glass bottle on a full hive (shears are handled by the item).
    fn use_with_item(&self, args: UseWithItemArgs<'_>) -> BlockActionResult {
        if args.item_stack.item.id != Item::GLASS_BOTTLE.id {
            return BlockActionResult::PassToDefaultBlockAction;
        }
        let state_id = args.world.get_block_state_id(args.position);
        let mut props = BeeNestLikeProperties::from_state_id(state_id);
        if props.honey_level < 5 {
            return BlockActionResult::PassToDefaultBlockAction;
        }
        args.item_stack
            .decrement_unless_creative(args.player.gamemode.load(), 1);
        let mut honey = ItemStack::new(1, &Item::HONEY_BOTTLE);
        if !args.player.inventory.insert_stack_anywhere(&mut honey) && !honey.is_empty() {
            args.world
                .drop_stack(&args.player.position().to_block_pos(), honey);
        }
        // vanilla `playSound(player, ...)`: the acting player does not hear it
        args.world.play_sound_expect(
            args.player,
            Sound::ItemBottleFill,
            SoundCategory::Blocks,
            &args.player.position(),
        );
        disturb_for_harvest(args.world, args.position, args.player);
        props.honey_level = 0;
        args.world.set_block_state(
            args.position,
            props.to_state_id(args.block),
            BlockFlags::NOTIFY_ALL,
        );
        BlockActionResult::Success
    }

    /// Vanilla `BeehiveBlock.playerWillDestroy` (creative) and `playerDestroy` (survival).
    fn player_will_destroy(&self, args: BrokenArgs<'_>) {
        let entity = args.world.get_block_entity(args.position);
        let Some(hive) = entity
            .as_ref()
            .and_then(|e| e.as_any().downcast_ref::<BeehiveBlockEntity>())
        else {
            return;
        };
        if args.player.gamemode.load() == GameMode::Creative {
            let honey = BeeNestLikeProperties::from_state_id(args.state.id).honey_level;
            if !args.world.level_info.load().game_rules.block_drops
                || (hive.occupant_count() == 0 && honey == 0)
            {
                return;
            }
            let Some(item) = Item::from_id(args.block.item_id) else {
                return;
            };
            let mut stack = ItemStack::new(1, item);
            crate::block::entities::BlockEntity::collect_item_components(hive, &mut stack);
            stack.set_data_component(BlockStateImpl {
                properties: vec![("honey_level".into(), honey.to_string().into())].into(),
            });
            let dropped = ItemEntity::new(
                crate::entity::Entity::new(
                    args.world.clone(),
                    args.position.0.to_f64(),
                    &EntityType::ITEM,
                ),
                stack,
            );
            args.world.spawn_entity(Arc::new(dropped));
            return;
        }
        let tool = args.player.inventory.held_item();
        if tool.get_enchantment_level(&Enchantment::SILK_TOUCH) == 0 {
            hive.release_all_emergency(args.world, Some(args.player.gameprofile.id));
            anger_nearby_bees(args.world, args.position);
        }
    }

    /// Vanilla `BeehiveBlock.getDrops`: TNT, creepers and withers destroying the hive let the bees out first.
    fn before_exploded(
        &self,
        args: ExplodeArgs<'_>,
        _indirect: Option<&Arc<dyn crate::entity::EntityBase>>,
    ) {
        let releases = args.cause.is_some_and(|source| {
            let entity_type = source.get_entity().entity_type;
            [
                &EntityType::TNT,
                &EntityType::TNT_MINECART,
                &EntityType::CREEPER,
                &EntityType::WITHER,
                &EntityType::WITHER_SKULL,
            ]
            .contains(&entity_type)
        });
        if releases
            && let Some(entity) = args.world.get_block_entity(args.position)
            && let Some(hive) = entity.as_any().downcast_ref::<BeehiveBlockEntity>()
        {
            hive.release_all_emergency(args.world, None);
        }
    }

    /// Vanilla `BeehiveBlock.onExplosionHit`.
    fn explode(&self, args: ExplodeArgs<'_>) {
        anger_nearby_bees(args.world, args.position);
    }

    /// Vanilla `BeehiveBlock.updateShape`: fire appearing next to the hive drives the bees out.
    fn on_neighbor_update(&self, args: OnNeighborUpdateArgs<'_>) {
        if args.source_block != &Block::FIRE {
            return;
        }
        let burning = pumpkin_data::BlockDirection::all().iter().any(|dir| {
            args.world.get_block(&args.position.offset(dir.to_offset())) == &Block::FIRE
        });
        if !burning {
            return;
        }
        if let Some(entity) = args.world.get_block_entity(args.position)
            && let Some(hive) = entity.as_any().downcast_ref::<BeehiveBlockEntity>()
        {
            hive.release_all_emergency(args.world, None);
        }
    }

    fn on_place(&self, args: OnPlaceArgs<'_>) -> BlockStateId {
        let mut props = BeeNestLikeProperties::default(args.block);
        props.facing = args.player.get_entity().get_horizontal_facing().opposite();
        props.to_state_id(args.block)
    }

    fn get_comparator_output(&self, args: GetComparatorOutputArgs<'_>) -> Option<u8> {
        let state_id = args.world.get_block_state_id(args.position);
        let props = BeeNestLikeProperties::from_state_id(state_id);
        Some(props.honey_level)
    }
}
