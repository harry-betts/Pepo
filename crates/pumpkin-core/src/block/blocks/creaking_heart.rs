use std::sync::Arc;

use pumpkin_data::BlockStateId;
use pumpkin_data::block_properties::{
    Axis, CreakingHeartLikeProperties, CreakingHeartState, PaleOakWoodLikeProperties,
};
use pumpkin_data::environment_attribute::EnvironmentAttribute;
use pumpkin_data::tag::{self, Taggable};
use pumpkin_macros::pumpkin_block;
use pumpkin_world::tick::TickPriority;
use pumpkin_world::world::BlockFlags;

use crate::block::entities::creaking_heart::{CreakingHeartBlockEntity, ProtectorRemoval};
use crate::entity::experience_orb::ExperienceOrbEntity;
use crate::block::{
    BlockBehaviour, BrokenArgs, ExplodeArgs, GetComparatorOutputArgs,
    GetStateForNeighborUpdateArgs, OnPlaceArgs, OnScheduledTickArgs, PlacedArgs,
};

#[pumpkin_block("minecraft:creaking_heart")]
pub struct CreakingHeartBlock;

impl CreakingHeartBlock {
    pub(crate) fn active_state(
        world: &crate::world::World,
        pos: &pumpkin_util::math::position::BlockPos,
    ) -> CreakingHeartState {
        if world
            .environment_attributes()
            .get_value_bool(EnvironmentAttribute::GameplayCreakingActive, pos)
        {
            CreakingHeartState::Awake
        } else {
            CreakingHeartState::Dormant
        }
    }

    fn is_aligned_pale_oak_log(state_id: BlockStateId, axis: Axis) -> bool {
        let block = state_id.to_block();
        block.has_tag(&tag::Block::MINECRAFT_PALE_OAK_LOGS)
            && PaleOakWoodLikeProperties::from_state_id(state_id).axis == axis
    }

    pub(crate) fn check_active_logs(
        world: &dyn pumpkin_world::world::BlockAccessor,
        pos: &pumpkin_util::math::position::BlockPos,
        axis: Axis,
    ) -> bool {
        let (pos_a, pos_b) = match axis {
            Axis::X => (pos.west(), pos.east()),
            Axis::Y => (pos.down(), pos.up()),
            Axis::Z => (pos.north(), pos.south()),
        };

        let state_a = world.get_block_state_id(&pos_a);
        let state_b = world.get_block_state_id(&pos_b);

        Self::is_aligned_pale_oak_log(state_a, axis) && Self::is_aligned_pale_oak_log(state_b, axis)
    }
}

impl CreakingHeartBlock {
    /// Vanilla `tryAwardExperience`: a natural heart destroyed by a survival or adventure player
    /// (mined or blown up) drops 20 to 24 xp.
    fn try_award_experience(
        world: &Arc<crate::world::World>,
        position: &pumpkin_util::math::position::BlockPos,
        state_id: BlockStateId,
        player: &crate::entity::player::Player,
    ) {
        if CreakingHeartLikeProperties::from_state_id(state_id).natural
            && !matches!(
                player.gamemode.load(),
                pumpkin_util::GameMode::Creative | pumpkin_util::GameMode::Spectator
            )
            && world.level_info.load().game_rules.block_drops
        {
            ExperienceOrbEntity::spawn(
                world,
                position.to_centered_f64(),
                rand::random_range(20..=24),
            );
        }
    }

    /// Vanilla `CreakingHeartBlock.updateState`: an uprooted heart with both logs wakes up (`awake` where
    /// `creaking_active`, else `dormant`); every other state is kept (the block entity does the rest).
    fn update_state(
        world: &crate::world::World,
        pos: &pumpkin_util::math::position::BlockPos,
        props: &mut CreakingHeartLikeProperties,
    ) -> bool {
        if props.creaking_heart_state == CreakingHeartState::Uprooted
            && Self::check_active_logs(world, pos, props.axis)
        {
            props.creaking_heart_state = Self::active_state(world, pos);
            return true;
        }
        false
    }
}

impl BlockBehaviour for CreakingHeartBlock {
    /// Vanilla `getStateForPlacement`: the clicked axis, then `updateState`.
    fn on_place(&self, args: OnPlaceArgs<'_>) -> BlockStateId {
        let mut props = CreakingHeartLikeProperties::from_state_id(args.block.default_state.id);
        props.axis = match args.direction {
            pumpkin_data::BlockDirection::North | pumpkin_data::BlockDirection::South => Axis::Z,
            pumpkin_data::BlockDirection::East | pumpkin_data::BlockDirection::West => Axis::X,
            pumpkin_data::BlockDirection::Up | pumpkin_data::BlockDirection::Down => Axis::Y,
        };
        props.creaking_heart_state = CreakingHeartState::Uprooted;
        Self::update_state(args.world, args.position, &mut props);
        props.to_state_id(args.block)
    }

    fn placed(&self, args: PlacedArgs<'_>) {
        args.world
            .add_block_entity(Arc::new(CreakingHeartBlockEntity::new(*args.position)));
    }

    /// Vanilla `updateShape`: every neighbour change schedules a tick one tick later.
    fn get_state_for_neighbor_update(
        &self,
        args: GetStateForNeighborUpdateArgs<'_>,
    ) -> BlockStateId {
        args.world
            .schedule_block_tick(args.block, *args.position, 1, TickPriority::Normal);
        args.state_id
    }

    fn on_scheduled_tick(&self, args: OnScheduledTickArgs<'_>) {
        let state_id = args.world.get_block_state_id(args.position);
        if state_id.to_block_id() != args.block.id {
            return;
        }
        let mut props = CreakingHeartLikeProperties::from_state_id(state_id);
        if Self::update_state(args.world, args.position, &mut props) {
            args.world.set_block_state(
                args.position,
                props.to_state_id(args.block),
                BlockFlags::NOTIFY_ALL,
            );
        }
    }

    /// Vanilla `onExplosionHit`: the heart's creaking dies with a heart that is blown up, and a
    /// blast caused by a player pays the experience of mining it.
    fn before_exploded(
        &self,
        args: ExplodeArgs<'_>,
        indirect: Option<&Arc<dyn crate::entity::EntityBase>>,
    ) {
        if let Some(entity) = args.world.get_block_entity(args.position)
            && let Some(heart) = entity.as_any().downcast_ref::<CreakingHeartBlockEntity>()
        {
            heart.remove_protector(args.world, ProtectorRemoval::Killed);
            if let Some(player) = indirect.and_then(|source| source.get_player()) {
                let state_id = args.world.get_block_state_id(args.position);
                Self::try_award_experience(args.world, args.position, state_id, player);
            }
        }
    }

    /// Vanilla `tryAwardExperience`: a natural heart mined by a player in survival or adventure drops 20 to 24 xp.
    fn broken(&self, args: BrokenArgs<'_>) {
        Self::try_award_experience(args.world, args.position, args.state.id, args.player);
    }

    /// Vanilla `getAnalogOutputSignal`: the block entity's distance signal.
    fn get_comparator_output(&self, args: GetComparatorOutputArgs<'_>) -> Option<u8> {
        if CreakingHeartLikeProperties::from_state_id(args.state.id).creaking_heart_state
            == CreakingHeartState::Uprooted
        {
            return Some(0);
        }
        let be = args.world.get_block_entity(args.position)?;
        let heart = be.as_any().downcast_ref::<CreakingHeartBlockEntity>()?;
        Some(heart.output_signal())
    }
}
