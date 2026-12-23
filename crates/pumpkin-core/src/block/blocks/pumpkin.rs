use crate::block::UseWithItemArgs;
use crate::block::registry::BlockActionResult;
use pumpkin_data::Block;
use pumpkin_data::HorizontalFacingExt;
use pumpkin_data::block_properties::WallTorchLikeProperties;
use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_macros::pumpkin_block;
use pumpkin_world::world::BlockFlags;

#[pumpkin_block("minecraft:pumpkin")]
pub struct PumpkinBlock;

impl crate::block::BlockBehaviour for PumpkinBlock {
    fn use_with_item(&self, args: UseWithItemArgs<'_>) -> BlockActionResult {
        if args.item_stack.item != &Item::SHEARS {
            return BlockActionResult::PassToDefaultBlockAction;
        }
        let mut props = WallTorchLikeProperties::default(&Block::CARVED_PUMPKIN);
        props.facing = args.hit.face.to_horizontal_facing().unwrap_or_else(|| {
            args.player
                .living_entity
                .entity
                .get_horizontal_facing()
                .opposite()
        });
        args.world.play_sound(
            pumpkin_data::sound::Sound::BlockPumpkinCarve,
            pumpkin_data::sound::SoundCategory::Blocks,
            &args.position.to_centered_f64(),
        );
        args.world.set_block_state(
            args.position,
            props.to_state_id(&Block::CARVED_PUMPKIN),
            BlockFlags::NOTIFY_ALL,
        );
        let drop_pos = args.position.to_centered_f64();
        let drops = args
            .world
            .get_loot_table("minecraft:carve/pumpkin")
            .map_or_else(
                || vec![ItemStack::new(4, &Item::PUMPKIN_SEEDS)],
                |handle| {
                    let params = crate::world::loot::LootContextParameters {
                        world: Some(args.world),
                        position: Some(drop_pos),
                        this_entity: Some(args.player.as_ref() as &dyn crate::entity::EntityBase),
                        tool: Some(args.item_stack.clone()),
                        ..Default::default()
                    };
                    crate::world::loot::generate_loot_from_handle(&handle, 0, &params)
                },
            );
        // Vanilla `Block.popResourceFromFace`: the seeds pop out of the carved face (the horizontal facing chosen above)
        let pop_face = props.facing.to_block_direction();
        for drop_stack in drops {
            args.world
                .drop_carved_pumpkin_stack(args.position, pop_face, drop_stack);
        }
        args.player.damage_item_in_slot(args.equipment_slot, 1);
        args.world.emit_game_event(
            pumpkin_data::game_event::GameEvent::Shear.name(),
            args.position.to_centered_f64(),
        );
        args.player.increment_stat(
            pumpkin_data::statistic::StatisticCategory::Used,
            i32::from(Item::SHEARS.id),
            1,
        );
        BlockActionResult::Success
    }
}
