use pumpkin_data::BlockStateId;
use pumpkin_data::fluid::Fluid;
use pumpkin_macros::pumpkin_block;
use pumpkin_world::tick::TickPriority;

use crate::block::BlockBehaviour;
use crate::block::CanPlaceAtArgs;
use crate::block::GetStateForNeighborUpdateArgs;
use crate::block::OnNeighborUpdateArgs;
use crate::block::OnPlaceArgs;
use crate::block::OnStateReplacedArgs;
use crate::block::PlacedArgs;

use super::RailProperties;
use super::common::can_place_rail_at;

#[pumpkin_block("minecraft:rail")]
pub struct RailBlock;

impl BlockBehaviour for RailBlock {
    fn on_place(&self, args: OnPlaceArgs<'_>) -> BlockStateId {
        let mut rail_props = RailProperties::default(args.block);
        let player_facing = args.player.living_entity.entity.get_horizontal_facing();

        rail_props.set_waterlogged(args.replacing.water_source());
        rail_props.set_shape(super::common::placement_shape(player_facing));

        rail_props.to_state_id(args.block)
    }

    fn placed(&self, args: PlacedArgs<'_>) {
        super::common::on_place_update(
            args.world,
            args.block,
            args.position,
            args.state_id,
            args.old_state_id,
        );
    }

    fn get_state_for_neighbor_update(
        &self,
        args: GetStateForNeighborUpdateArgs<'_>,
    ) -> BlockStateId {
        if RailProperties::new(args.state_id, args.block).is_waterlogged() {
            args.world.schedule_fluid_tick(
                &Fluid::WATER,
                *args.position,
                Fluid::WATER.flow_speed as u8,
                TickPriority::Normal,
            );
        }
        args.state_id
    }

    fn on_neighbor_update(&self, args: OnNeighborUpdateArgs<'_>) {
        if super::common::remove_if_needed(args.world, args.block, args.position) {
            return;
        }
        // Vanilla `RailBlock.updateState`: only redstone sources can re-shape a rail with 3 potential connections.
        if !super::common::is_signal_source(args.world, args.source_block) {
            return;
        }
        let state_id = args.world.get_block_state_id(args.position);
        let rail = super::common::RailState::new(args.world, *args.position, args.block, state_id);
        if rail.count_potential_connections() == 3 {
            super::common::update_dir(args.world, args.block, args.position, state_id, false);
        }
    }

    fn on_state_replaced(&self, args: OnStateReplacedArgs<'_>) {
        if !args.moved {
            let rail_props = RailProperties::new(args.old_state_id, args.block);
            if rail_props.shape().is_ascending() {
                args.world
                    .update_neighbors_at(&args.position.up(), args.block, None);
            }
        }
    }

    fn can_place_at(&self, args: CanPlaceAtArgs<'_>) -> bool {
        can_place_rail_at(args.block_accessor, args.position)
    }
}
