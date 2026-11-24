pub mod armor_stand;
pub mod cushion;
pub mod display;
pub mod end_crystal;
pub mod item_frame;
pub mod leash_knot;
pub mod mannequin;
pub mod painting;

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
