use std::sync::Arc;

use pumpkin_data::block_properties::SnifferEggLikeProperties;
use pumpkin_data::game_event::GameEvent;
use pumpkin_data::world::WorldEvent;
use pumpkin_data::Block;
use pumpkin_util::math::position::BlockPos;
use crate::world::World;
use crate::entity::EntityBase;
use pumpkin_data::entity::EntityType;
use pumpkin_data::sound::{Sound, SoundCategory};
use pumpkin_data::tag::{self, Taggable};
use pumpkin_data::{BlockState, BlockStateId};
use pumpkin_macros::pumpkin_block;
use pumpkin_world::tick::TickPriority;
use pumpkin_world::world::BlockFlags;
use uuid::Uuid;

use crate::block::{
    BlockBehaviour, OnPlaceArgs, OnScheduledTickArgs, PathComputationType, PlacedArgs,
};
use crate::entity::r#type::from_type;

#[pumpkin_block("minecraft:sniffer_egg")]
pub struct SnifferEggBlock;

impl SnifferEggBlock {
    fn hatch_boost(
        world: &dyn pumpkin_world::world::BlockAccessor,
        pos: &pumpkin_util::math::position::BlockPos,
    ) -> bool {
        world
            .get_block(&pos.down())
            .has_tag(&tag::Block::MINECRAFT_SNIFFER_EGG_HATCH_BOOST)
    }

    /// Vanilla `SnifferEggBlock.onPlace`, which also runs after every `hatch` state change (the block state differs, so the
    /// level calls `onPlace` again): the egg crack animation when boosted, the block place game event and the next tick,
    /// `(boosted ? 12000 : 24000) / 3 + random.nextInt(300)` ticks away.
    fn on_place(world: &Arc<World>, block: &Block, pos: &BlockPos) {
        let boosted = Self::hatch_boost(world.as_ref(), pos);
        if boosted {
            world.sync_world_event(WorldEvent::ParticlesEggCrack, *pos, 0);
        }
        // vanilla: `(boosted ? 12000 : 24000) / 3 + random.nextInt(300)` ticks (4000 to 8300). Scheduled tick delays are a `u8`
        // here (chunk format), so the hatch time stays 100 / 200 ticks (D173).
        let delay: u8 = if boosted { 100 } else { 200 };
        world.emit_game_event(GameEvent::BlockPlace.name(), pos.to_centered_f64());
        world.schedule_block_tick(block, *pos, delay, TickPriority::Normal);
    }
}

impl BlockBehaviour for SnifferEggBlock {
    fn on_place(&self, args: OnPlaceArgs<'_>) -> BlockStateId {
        let props = SnifferEggLikeProperties::default(args.block);
        props.to_state_id(args.block)
    }

    fn placed(&self, args: PlacedArgs<'_>) {
        Self::on_place(args.world, args.block, args.position);
    }

    fn on_scheduled_tick(&self, args: OnScheduledTickArgs<'_>) {
        let state_id = args.world.get_block_state_id(args.position);
        let mut props = SnifferEggLikeProperties::from_state_id(state_id);
        let center = args.position.to_centered_f64();
        let pitch = rand::random::<f32>().mul_add(0.2, 0.9);

        if props.hatch < 2 {
            args.world
                .play_sound_fine(Sound::BlockSnifferEggCrack, SoundCategory::Blocks, &center, 0.7, pitch);
            props.hatch += 1;
            args.world.set_block_state(
                args.position,
                props.to_state_id(args.block),
                BlockFlags::NOTIFY_LISTENERS,
            );
            Self::on_place(args.world, args.block, args.position);
        } else {
            args.world
                .play_sound_fine(Sound::BlockSnifferEggHatch, SoundCategory::Blocks, &center, 0.7, pitch);
            args.world
                .break_block(args.position, None, BlockFlags::SKIP_DROPS);

            let sniffer = from_type(&EntityType::SNIFFER, center, args.world, Uuid::new_v4());
            if let Some(mob) = sniffer.get_mob() {
                mob.spawn_as_baby();
            }
            // `snapTo(x, y, z, wrapDegrees(random.nextFloat() * 360), 0)`
            sniffer
                .get_entity()
                .set_rotation(pumpkin_util::math::wrap_degrees(rand::random::<f32>() * 360.0), 0.0);
            args.world.spawn_entity(sniffer);
        }
    }

    fn is_pathfindable(&self, _state: &BlockState, _computation_type: PathComputationType) -> bool {
        false
    }
}
