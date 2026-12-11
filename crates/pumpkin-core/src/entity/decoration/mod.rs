pub mod armor_stand;
pub mod cushion;
pub mod display;
pub mod end_crystal;
pub mod item_frame;
pub mod leash_knot;
pub mod mannequin;
pub mod painting;

/// Vanilla `HangingEntity.spawnAtLocation`: the drop of a hanging entity starts 0.15 in front of it (the entity itself sits
/// on the wall face, where the item's box would overlap the wall and be pushed out as an item inside a block).
pub(crate) fn spawn_hanging_drop(
    entity: &crate::entity::Entity,
    facing: pumpkin_data::BlockDirection,
    stack: pumpkin_data::item_stack::ItemStack,
) {
    spawn_hanging_drop_with_offset(entity, facing, stack, 0.0);
}

/// [`spawn_hanging_drop`] with the item moved by `y_offset` (vanilla `spawnAtLocation(stack, yOffset)`).
pub(crate) fn spawn_hanging_drop_with_offset(
    entity: &crate::entity::Entity,
    facing: pumpkin_data::BlockDirection,
    stack: pumpkin_data::item_stack::ItemStack,
    y_offset: f64,
) {
    if stack.is_empty() {
        return;
    }
    let world = entity.world.load();
    let step = facing.to_offset();
    let pos = entity.pos.load();
    let pos = pumpkin_util::math::vector3::Vector3::new(
        pos.x + f64::from(step.x as f32 * 0.15),
        pos.y + y_offset,
        pos.z + f64::from(step.z as f32 * 0.15),
    );
    let item = crate::entity::item::ItemEntity::new(
        crate::entity::Entity::new(world.clone(), pos, &pumpkin_data::entity::EntityType::ITEM),
        stack,
    );
    world.spawn_entity(std::sync::Arc::new(item));
}

/// Vanilla `HangingEntity.setDirection`: a horizontal direction sets yaw to `get2DDataValue() * 90` (south 0, west 90,
/// north 180, east 270) and pitch 0, a vertical one pitch `-90 * step` (down +90, up -90) and yaw 0.
/// `facing` is the `BlockDirection` index (0 down, 1 up, 2 north, 3 south, 4 west, 5 east).
pub(crate) fn set_hanging_rotation(entity: &crate::entity::Entity, facing: u8) {
    let (yaw, pitch) = match facing {
        0 => (0.0, 90.0),
        1 => (0.0, -90.0),
        2 => (180.0, 0.0),
        3 => (0.0, 0.0),
        4 => (90.0, 0.0),
        _ => (270.0, 0.0),
    };
    entity.yaw.store(yaw);
    entity.pitch.store(pitch);
}

/// Vanilla `HangingEntity.checkInterval`: `if (checkInterval++ == 100) { checkInterval = 0; check support }`, so the check runs
/// on every 101st tick counted from the spawn.
pub(crate) struct HangingCheck(std::sync::atomic::AtomicI32);

impl HangingCheck {
    pub(crate) const fn new() -> Self {
        Self(std::sync::atomic::AtomicI32::new(0))
    }

    pub(crate) fn due(&self) -> bool {
        use std::sync::atomic::Ordering::Relaxed;
        if self.0.fetch_add(1, Relaxed) != 100 {
            return false;
        }
        self.0.store(0, Relaxed);
        true
    }
}

/// Vanilla `BlockAttachedEntity.survives`: `level.getEntities(this, boundingBox, HANGING_ENTITY).isEmpty()`: another item
/// frame, glow item frame or painting overlapping this one makes the check fail.
pub(crate) fn overlaps_hanging(entity: &crate::entity::Entity) -> bool {
    use pumpkin_data::entity::EntityType;
    entity
        .world
        .load()
        .get_entities_at_box(&entity.bounding_box.load())
        .iter()
        .any(|other| {
            let t = other.get_entity();
            t.entity_id != entity.entity_id
                && (t.entity_type == &EntityType::ITEM_FRAME
                    || t.entity_type == &EntityType::GLOW_ITEM_FRAME
                    || t.entity_type == &EntityType::PAINTING)
        })
}
