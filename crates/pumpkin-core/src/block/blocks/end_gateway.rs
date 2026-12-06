use std::sync::Arc;
use std::sync::atomic::Ordering;

use pumpkin_macros::pumpkin_block;

use crate::block::entities::end_gateway::EndGatewayBlockEntity;
use crate::entity::EntityBase;
use pumpkin_util::math::position::BlockPos;
use crate::block::{BlockBehaviour, OnEntityCollisionArgs, OnSyncedBlockEventArgs, PlacedArgs};

#[pumpkin_block("minecraft:end_gateway")]
pub struct EndGatewayBlock;

impl EndGatewayBlock {
    /// The part of vanilla `Entity.handlePortal` for a gateway: the entity teleports to the gateway's exit.
    pub fn transition_entity(entity: &dyn EntityBase, gateway_pos: BlockPos) {
        let base = entity.get_entity();
        if base.portal_cooldown.load(Ordering::Relaxed) > 0 {
            base.portal_cooldown
                .store(base.default_portal_cooldown(), Ordering::Relaxed);
            return;
        }
        if base.has_vehicle() || base.is_removed() {
            return;
        }
        let world = base.world.load_full();
        let Some(block_entity) = world.get_block_entity(&gateway_pos) else {
            return;
        };
        let Some(end_gateway) = block_entity
            .as_any()
            .downcast_ref::<EndGatewayBlockEntity>()
        else {
            return;
        };
        if let Some(destination) = end_gateway.get_portal_position(&world, gateway_pos) {
            base.portal_cooldown
                .store(base.default_portal_cooldown(), Ordering::Relaxed);
            let yaw = base.yaw.load();
            let pitch = base.pitch.load();
            entity.teleport(destination, Some(yaw), Some(pitch), world);
        }
    }
}

impl BlockBehaviour for EndGatewayBlock {
    /// Vanilla `EndGatewayBlock.entityInside`: `setAsInsidePortal` (the transition runs in the entity's next
    /// `handlePortal`, see `Entity::tick_portal`) and `triggerCooldown`, which also happens for an entity that is on its
    /// own portal cooldown (that only refreshes the cooldown).
    fn on_entity_collision(&self, args: OnEntityCollisionArgs<'_>) {
        let entity = args.entity.get_entity();
        // vanilla `canUsePortal(false)`: riders and removed entities stay
        if entity.has_vehicle() || entity.is_removed() {
            return;
        }

        let Some(block_entity) = args.world.get_block_entity(args.position) else {
            return;
        };
        let Some(end_gateway) = block_entity
            .as_any()
            .downcast_ref::<EndGatewayBlockEntity>()
        else {
            return;
        };

        if end_gateway.is_cooling_down() {
            return;
        }

        // vanilla `Entity.setAsInsidePortal`
        if entity
            .portal_cooldown
            .load(std::sync::atomic::Ordering::Relaxed)
            > 0
        {
            entity.portal_cooldown.store(
                entity.default_portal_cooldown(),
                std::sync::atomic::Ordering::Relaxed,
            );
        } else {
            *entity
                .pending_end_gateway
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(*args.position);
        }

        end_gateway.trigger_cooldown(args.world, *args.position);
    }

    fn on_synced_block_event(&self, args: OnSyncedBlockEventArgs<'_>) -> bool {
        if let Some(block_entity) = args.world.get_block_entity(args.position)
            && let Some(end_gateway) = block_entity
                .as_any()
                .downcast_ref::<EndGatewayBlockEntity>()
        {
            end_gateway.trigger_event(args.r#type, args.data)
        } else {
            args.r#type == EndGatewayBlockEntity::EVENT_COOLDOWN
        }
    }

    fn placed(&self, args: PlacedArgs<'_>) {
        let block_entity = EndGatewayBlockEntity::new(*args.position);
        args.world.add_block_entity(Arc::new(block_entity));
    }
}
