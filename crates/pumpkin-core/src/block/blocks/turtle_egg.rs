use std::sync::Arc;

use pumpkin_data::block_properties::TurtleEggLikeProperties;
use pumpkin_data::entity::{EntityPose, EntityType};
use pumpkin_data::game_event::GameEvent;
use pumpkin_data::sound::{Sound, SoundCategory};
use pumpkin_data::tag::Taggable;
use pumpkin_data::world::WorldEvent;
use pumpkin_data::{Block, BlockStateId, tag};
use pumpkin_macros::pumpkin_block;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector3::Vector3;
use pumpkin_world::world::{BlockAccessor, BlockFlags};
use uuid::Uuid;

use crate::block::{
    BlockBehaviour, BlockIsReplacing, BrokenArgs, CanUpdateAtArgs, OnEntityStepArgs,
    OnLandedUponArgs, OnPlaceArgs, RandomTickArgs,
};
use crate::entity::EntityBase;
use crate::entity::passive::turtle::TurtleEntity;
use crate::entity::r#type::from_type;
use crate::world::World;

type TurtleEggProperties = TurtleEggLikeProperties;

#[pumpkin_block("minecraft:turtle_egg")]
pub struct TurtleEggBlock;

impl TurtleEggBlock {
    pub const MIN_EGGS: u8 = 1;
    pub const MAX_EGGS: u8 = 4;

    #[must_use]
    pub fn is_sand(world: &dyn BlockAccessor, pos: &BlockPos) -> bool {
        world.get_block(pos).has_tag(&tag::Block::MINECRAFT_SAND)
    }

    #[must_use]
    pub fn on_sand(world: &dyn BlockAccessor, pos: &BlockPos) -> bool {
        Self::is_sand(world, &pos.down())
    }

    #[must_use]
    pub fn can_destroy_egg(world: &World, entity: &dyn EntityBase) -> bool {
        let entity_type = entity.get_entity().entity_type;
        if entity_type.id == EntityType::TURTLE.id || entity_type.id == EntityType::BAT.id {
            return false;
        }
        if entity.get_living_entity().is_none() {
            return false;
        }
        if entity_type.id == EntityType::PLAYER.id {
            return true;
        }
        world.level_info.load().game_rules.mob_griefing
    }

    pub fn decrease_eggs(
        world: &Arc<World>,
        pos: &BlockPos,
        state_id: BlockStateId,
        block: &Block,
    ) {
        world.play_sound(
            Sound::EntityTurtleEggBreak,
            SoundCategory::Blocks,
            &pos.to_centered_f64(),
        );

        let props = TurtleEggProperties::from_state_id(state_id);
        if props.eggs <= 1 {
            // Vanilla destroys the last egg without drops.
            world.break_block(pos, None, BlockFlags::NOTIFY_ALL | BlockFlags::SKIP_DROPS);
        } else {
            let mut new_props = props;
            new_props.eggs -= 1;
            // vanilla `decreaseEggs`: `setBlock(.., 2)`, then `BLOCK_DESTROY` and the destroy level event of the old state
            world.set_block_state(
                pos,
                new_props.to_state_id(block),
                BlockFlags::NOTIFY_LISTENERS,
            );
            world.emit_game_event(GameEvent::BlockDestroy.name(), pos.to_centered_f64());
            world.sync_world_event(
                WorldEvent::ParticlesAndSoundDestroyBlock,
                *pos,
                i32::from(state_id.as_u16()),
            );
        }
    }

    pub fn destroy_egg(
        world: &Arc<World>,
        pos: &BlockPos,
        state_id: BlockStateId,
        block: &Block,
        entity: &dyn EntityBase,
        randomness: u32,
    ) {
        if Self::can_destroy_egg(world, entity)
            && (randomness <= 1 || rand::random::<u32>().is_multiple_of(randomness))
        {
            Self::decrease_eggs(world, pos, state_id, block);
        }
    }
}

impl BlockBehaviour for TurtleEggBlock {
    fn on_place(&self, args: OnPlaceArgs<'_>) -> BlockStateId {
        if args.player.get_entity().pose.load() != EntityPose::Crouching
            && let BlockIsReplacing::Itself(state_id) = args.replacing
        {
            let mut properties = TurtleEggProperties::from_state_id(state_id);
            if properties.eggs < Self::MAX_EGGS {
                properties.eggs += 1;
            }
            return properties.to_state_id(args.block);
        }

        let properties = TurtleEggProperties::default(args.block);
        properties.to_state_id(args.block)
    }

    fn can_update_at(&self, args: CanUpdateAtArgs<'_>) -> bool {
        let b = BlockAccessor::get_block(args.world, args.position);
        args.player.get_entity().pose.load() != EntityPose::Crouching
            && TurtleEggProperties::from_state_id(args.state_id).eggs < Self::MAX_EGGS
            && args.block.id == b.id
    }

    fn on_entity_step(&self, args: OnEntityStepArgs<'_>) {
        if !args.entity.is_stepping_carefully() {
            Self::destroy_egg(
                args.world,
                args.position,
                args.state.id,
                args.block,
                args.entity,
                100,
            );
        }
    }

    fn on_landed_upon(&self, args: OnLandedUponArgs<'_>) {
        if let Some(living) = args.entity.get_living_entity() {
            living.handle_fall_damage(args.entity, args.fall_distance, 1.0);
        }

        if args.entity.get_entity().entity_type.id != EntityType::ZOMBIE.id {
            let entity_pos = args.entity.get_entity().pos.load();
            let pos = BlockPos(Vector3::new(
                entity_pos.x.floor() as i32,
                entity_pos.y.floor() as i32,
                entity_pos.z.floor() as i32,
            ));
            let (block, state) = args.world.get_block_and_state(&pos);
            if block == &Block::TURTLE_EGG {
                Self::destroy_egg(args.world, &pos, state.id, block, args.entity, 3);
            }
        }
    }

    fn random_tick(&self, args: RandomTickArgs<'_>) {
        // vanilla 26.3 `shouldUpdateHatchLevel`: `TURTLE_EGG_HATCH_CHANCE > 0 && random.nextFloat() < chance`. The attribute is
        // 0.002 by default and 1.0 between day ticks 21062 and 21905 (`timeline/day.json`, modifier maximum) in dimensions
        // that have the day timeline; the float is drawn in both cases
        let chance = {
            let in_window = args.world.dimension.has_skylight
                && !args.world.dimension.has_fixed_time
                && (21062..21905).contains(&(args.world.get_time_of_day().rem_euclid(24000)));
            if in_window { 1.0f32 } else { 0.002f32 }
        };
        let should_update = args.world.random_float() < chance;
        // vanilla evaluates `shouldUpdateHatchLevel` (which draws) before `onSand`
        if !should_update || !Self::on_sand(args.world.as_ref(), args.position) {
            return;
        }

        let state_id = args.world.get_block_state_id(args.position);
        let mut props = TurtleEggProperties::from_state_id(state_id);

        if props.hatch < 2 {
            props.hatch += 1;
            args.world.set_block_state(
                args.position,
                props.to_state_id(args.block),
                BlockFlags::NOTIFY_LISTENERS,
            );

            // vanilla: volume 0.7, pitch `0.9 + random.nextFloat() * 0.2` (the draw advances the level random)
            let pitch = 0.9 + args.world.random_float() * 0.2;
            args.world.play_sound_raw(
                Sound::EntityTurtleEggCrack as u16,
                SoundCategory::Blocks,
                &args.position.to_centered_f64(),
                0.7,
                pitch,
            );
            // vanilla: `BLOCK_CHANGE` after the cracking step
            args.world.emit_game_event(
                GameEvent::BlockChange.name(),
                args.position.to_centered_f64(),
            );
        } else {
            // vanilla order: the hatch sound (volume 0.7, pitch `0.9 + random.nextFloat() * 0.2`, the draw advances the
            // level random), then `removeBlock`, `BLOCK_DESTROY`, and one destroy level event per egg (`levelEvent(2001)`)
            let pitch = 0.9 + args.world.random_float() * 0.2;
            args.world.play_sound_raw(
                Sound::EntityTurtleEggHatch as u16,
                SoundCategory::Blocks,
                &args.position.to_centered_f64(),
                0.7,
                pitch,
            );
            let replacement = if args
                .world
                .get_fluid(args.position)
                .matches_type(&pumpkin_data::fluid::Fluid::WATER)
            {
                Block::WATER.default_state.id
            } else {
                Block::AIR.default_state.id
            };
            args.world
                .set_block_state(args.position, replacement, BlockFlags::NOTIFY_ALL);
            // vanilla: `BLOCK_DESTROY` after the removal
            args.world.emit_game_event(
                GameEvent::BlockDestroy.name(),
                args.position.to_centered_f64(),
            );
            for _ in 0..props.eggs {
                args.world.sync_world_event(
                    WorldEvent::ParticlesAndSoundDestroyBlock,
                    *args.position,
                    i32::from(state_id.as_u16()),
                );
            }

            {
                for i in 0..props.eggs {
                    let spawn_pos = Vector3::new(
                        args.position.0.x as f64 + 0.3 + f64::from(i) * 0.2,
                        args.position.0.y as f64,
                        args.position.0.z as f64 + 0.3,
                    );
                    let turtle =
                        from_type(&EntityType::TURTLE, spawn_pos, args.world, Uuid::new_v4());
                    if let Some(mob) = turtle.get_mob() {
                        mob.spawn_as_baby();
                    }
                    if let Some(turtle) = turtle.cast_any().downcast_ref::<TurtleEntity>() {
                        turtle.set_home_pos(*args.position);
                    }
                    args.world.spawn_entity(turtle);
                }
            }
        }
    }

    fn broken(&self, args: BrokenArgs<'_>) {
        args.world.play_sound(
            Sound::EntityTurtleEggBreak,
            SoundCategory::Blocks,
            &args.position.to_centered_f64(),
        );
    }
}
