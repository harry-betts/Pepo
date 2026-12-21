use pumpkin_macros::pumpkin_block;

use crate::block::{
    BlockBehaviour, OnEntityCollisionArgs, OnLandedUponArgs, PathComputationType,
    UpdateEntityMovementAfterFallOnArgs, stop_vertical_movement_after_fall,
};

#[pumpkin_block("minecraft:honey_block")]
pub struct HoneyBlock;

impl BlockBehaviour for HoneyBlock {
    fn on_landed_upon(&self, args: OnLandedUponArgs<'_>) {
        if let Some(living) = args.entity.get_living_entity() {
            living.handle_fall_damage(args.entity, args.fall_distance, 0.2);
        }
    }

    fn update_entity_movement_after_fall_on(&self, args: UpdateEntityMovementAfterFallOnArgs<'_>) {
        stop_vertical_movement_after_fall(args.entity);
    }

    /// Vanilla `HoneyBlock.entityInside`: an entity sliding down the side of the block fires `slide_down_block`
    /// (players) and is slowed. Player movement itself stays client-authoritative.
    fn on_entity_collision(&self, args: OnEntityCollisionArgs<'_>) {
        let entity = args.entity.get_entity();
        let pos = entity.pos.load();
        let velocity = entity.velocity.load();
        let top = f64::from(args.position.0.y) + 0.9375 - 1.0E-7;
        if entity.on_ground.load(std::sync::atomic::Ordering::Relaxed)
            || pos.y > top
            || velocity.y >= -0.08
        {
            return;
        }
        let width = f64::from(entity.entity_dimension.load().width);
        let dx = (f64::from(args.position.0.x) + 0.5 - pos.x).abs();
        let dz = (f64::from(args.position.0.z) + 0.5 - pos.z).abs();
        let limit = 0.4375 + width / 2.0;
        if dx + 1.0E-7 <= limit && dz + 1.0E-7 <= limit {
            return;
        }
        // Vanilla `doSlideMovement` ends in `resetFallDistance()` for every entity sliding down the side.
        if let Some(living) = args.entity.get_living_entity() {
            living.fall_distance.store(0.0);
        }
        if let Some(player) = args.entity.get_player() {
            player.trigger_advancement(
                crate::entity::player::advancement::trigger::AdvancementTrigger::SlideDownBlock {
                    block_id: "minecraft:honey_block".to_string(),
                },
            );
        } else if args.entity.get_living_entity().is_some() {
            let mut v = velocity;
            if v.y < -0.13 {
                let factor = -0.05 / v.y;
                v.x *= factor;
                v.z *= factor;
            }
            v.y = -0.05;
            entity.velocity.store(v);
        }
    }

    fn is_pathfindable(
        &self,
        _state: &pumpkin_data::BlockState,
        _computation_type: PathComputationType,
    ) -> bool {
        false
    }
}
