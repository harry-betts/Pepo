//! Port of vanilla `SculkSpreader`, `SculkSpreader.ChargeCursor`, the `SculkBehaviour` implementations
//! (`SculkBlock`, `SculkVeinBlock`, everything else = `DEFAULT`) and `MultifaceSpreader`.
//!
//! A sculk catalyst owns one spreader (at most [`MAX_CURSORS`] cursors); every tick the cursors are moved over
//! the connected sculk, grow sensors/shriekers, turn replaceable blocks into sculk and place sculk veins.

use std::collections::HashMap;
use std::sync::Arc;

use pumpkin_data::{
    Block, BlockDirection, BlockId, BlockStateId,
    block_properties::{GlowLichenLikeProperties, SculkShriekerLikeProperties},
    fluid::Fluid,
    sound::{Sound, SoundCategory},
    tag,
    world::WorldEvent,
};
use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};
use pumpkin_util::math::{position::BlockPos, vector3::Vector3};
use pumpkin_world::world::BlockFlags;
use rand::{RngExt, rngs::ThreadRng, seq::SliceRandom};

use crate::world::World;

pub const MAX_CURSORS: usize = 32;
const MAX_CHARGE: i32 = 1000;
/// Vanilla `isPosUnreasonable`: cursors further than this (chessboard distance) from the catalyst are dropped.
const MAX_DISTANCE: i32 = 1024;
const GROWTH_INHIBITOR_RANGE: i32 = 4;
const MAX_GROWTH_INHIBITORS: usize = 2;
const SHRIEKER_PLACEMENT_RATE: i32 = 11;

const DIRS: [BlockDirection; 6] = [
    BlockDirection::Down,
    BlockDirection::Up,
    BlockDirection::North,
    BlockDirection::South,
    BlockDirection::West,
    BlockDirection::East,
];

#[derive(Clone, Copy)]
pub struct SpreaderConfig {
    pub world_gen: bool,
    pub growth_spawn_cost: i32,
    pub no_growth_radius: i32,
    pub charge_decay_rate: i32,
    pub additional_decay_rate: i32,
}

impl SpreaderConfig {
    /// Vanilla `SculkSpreader.createLevelSpreader()`.
    pub const LEVEL: Self = Self {
        world_gen: false,
        growth_spawn_cost: 10,
        no_growth_radius: 4,
        charge_decay_rate: 10,
        additional_decay_rate: 5,
    };
    /// Vanilla `SculkSpreader.createWorldGenSpreader()`.
    pub const WORLD_GEN: Self = Self {
        world_gen: true,
        growth_spawn_cost: 50,
        no_growth_radius: 1,
        charge_decay_rate: 5,
        additional_decay_rate: 10,
    };

    fn replaceable(&self, id: BlockId) -> bool {
        if self.world_gen {
            id.has_tag(tag::Block::MINECRAFT_SCULK_REPLACEABLE_WORLD_GEN)
        } else {
            id.has_tag(tag::Block::MINECRAFT_SCULK_REPLACEABLE)
        }
    }
}

// ---------------------------------------------------------------- helpers

fn state_at(world: &World, pos: BlockPos) -> BlockStateId {
    world.get_block_state_id(&pos)
}

fn relative(pos: BlockPos, dir: BlockDirection) -> BlockPos {
    pos.offset(dir.to_offset())
}

const fn bit(dir: BlockDirection) -> u8 {
    1 << dir.to_index()
}

fn is_multiface(id: BlockId) -> bool {
    id == BlockId::SCULK_VEIN || id == BlockId::GLOW_LICHEN || id == BlockId::RESIN_CLUMP
}

fn has_face(state: BlockStateId, dir: BlockDirection) -> bool {
    available_faces(state) & bit(dir) != 0
}

/// Vanilla `MultifaceBlock.availableFaces` packed like `MultifaceBlock.pack`.
fn available_faces(state: BlockStateId) -> u8 {
    if !is_multiface(state.to_block_id()) {
        return 0;
    }
    let props = GlowLichenLikeProperties::from_state_id(state);
    let mut mask = 0;
    for (set, dir) in [
        (props.down, BlockDirection::Down),
        (props.up, BlockDirection::Up),
        (props.north, BlockDirection::North),
        (props.south, BlockDirection::South),
        (props.west, BlockDirection::West),
        (props.east, BlockDirection::East),
    ] {
        if set {
            mask |= bit(dir);
        }
    }
    mask
}

const fn set_face(props: &mut GlowLichenLikeProperties, dir: BlockDirection, value: bool) {
    match dir {
        BlockDirection::Down => props.down = value,
        BlockDirection::Up => props.up = value,
        BlockDirection::North => props.north = value,
        BlockDirection::South => props.south = value,
        BlockDirection::West => props.west = value,
        BlockDirection::East => props.east = value,
    }
}

fn is_water_source(world: &World, pos: BlockPos) -> bool {
    let (fluid, fluid_state) = world.get_fluid_and_fluid_state(&pos);
    fluid.matches_type(&Fluid::WATER) && fluid_state.is_source
}

fn has_fluid(world: &World, pos: BlockPos) -> bool {
    !world.get_fluid(&pos).matches_type(&Fluid::EMPTY)
}

/// Vanilla `MultifaceBlock.canAttachTo`.
const fn can_attach_to(state: BlockStateId, dir: BlockDirection) -> bool {
    state.to_state().is_side_solid(dir.opposite())
}

fn play(world: &World, sound: Sound, pos: BlockPos) {
    world.play_block_sound(sound, SoundCategory::Blocks, pos);
}

// ---------------------------------------------------------------- multiface spreader

#[derive(Clone, Copy)]
enum SpreadType {
    SamePosition,
    SamePlane,
    WrapAround,
}

const DEFAULT_SPREAD_ORDER: [SpreadType; 3] = [
    SpreadType::SamePosition,
    SpreadType::SamePlane,
    SpreadType::WrapAround,
];
const SAME_SPACE_ORDER: [SpreadType; 1] = [SpreadType::SamePosition];

#[derive(Clone, Copy)]
struct SpreadPos {
    pos: BlockPos,
    face: BlockDirection,
}

impl SpreadType {
    fn spread_pos(
        self,
        pos: BlockPos,
        spread_dir: BlockDirection,
        from_face: BlockDirection,
    ) -> SpreadPos {
        match self {
            Self::SamePosition => SpreadPos {
                pos,
                face: spread_dir,
            },
            Self::SamePlane => SpreadPos {
                pos: relative(pos, spread_dir),
                face: from_face,
            },
            Self::WrapAround => SpreadPos {
                pos: relative(relative(pos, spread_dir), from_face),
                face: spread_dir.opposite(),
            },
        }
    }
}

/// Vanilla `SculkVeinSpreaderConfig.stateCanBeReplaced` (`pos` is the spreading block, `pos2` the target).
fn vein_state_can_be_replaced(
    world: &World,
    pos: BlockPos,
    pos2: BlockPos,
    dir: BlockDirection,
) -> bool {
    let neighbour = state_at(world, relative(pos2, dir)).to_block_id();
    if neighbour == BlockId::SCULK
        || neighbour == BlockId::SCULK_CATALYST
        || neighbour == BlockId::MOVING_PISTON
    {
        return false;
    }
    if pos.manhattan_distance(pos2) == 2 {
        let between = state_at(world, relative(pos, dir.opposite()));
        if between.to_state().is_side_solid(dir) {
            return false;
        }
    }
    if has_fluid(world, pos2) && !is_water_source(world, pos2) {
        return false;
    }
    let state = state_at(world, pos2);
    if state.to_block_id().has_tag(tag::Block::MINECRAFT_FIRE) {
        return false;
    }
    let block_state = state.to_state();
    // vanilla `DefaultSpreaderConfig.stateCanBeReplaced`: air, the same block, or a water source block
    block_state.replaceable()
        || block_state.is_air()
        || state.to_block_id() == BlockId::SCULK_VEIN
        || (state.to_block_id() == BlockId::WATER && is_water_source(world, pos2))
}

/// Vanilla `MultifaceBlock.isValidStateForPlacement` for the sculk vein.
fn vein_valid_for_placement(
    world: &World,
    state: BlockStateId,
    pos: BlockPos,
    dir: BlockDirection,
) -> bool {
    if state.to_block_id() == BlockId::SCULK_VEIN && has_face(state, dir) {
        return false;
    }
    can_attach_to(state_at(world, relative(pos, dir)), dir)
}

/// Vanilla `MultifaceBlock.getStateForPlacement(oldState, level, pos, direction)` for the sculk vein.
fn vein_state_for_placement(
    world: &World,
    old: BlockStateId,
    pos: BlockPos,
    dir: BlockDirection,
) -> Option<BlockStateId> {
    if !vein_valid_for_placement(world, old, pos, dir) {
        return None;
    }
    let mut props = if old.to_block_id() == BlockId::SCULK_VEIN {
        GlowLichenLikeProperties::from_state_id(old)
    } else {
        let mut props = GlowLichenLikeProperties::default(&Block::SCULK_VEIN);
        props.waterlogged = is_water_source(world, pos);
        props
    };
    set_face(&mut props, dir, true);
    Some(props.to_state_id(&Block::SCULK_VEIN))
}

fn can_spread_from(state: BlockStateId, dir: BlockDirection) -> bool {
    state.to_block_id() != BlockId::SCULK_VEIN || has_face(state, dir)
}

fn spread_toward_direction(
    world: &Arc<World>,
    state: BlockStateId,
    pos: BlockPos,
    from_face: BlockDirection,
    spread_dir: BlockDirection,
    types: &[SpreadType],
) -> bool {
    // same axis
    let (a, b) = (from_face.to_offset(), spread_dir.to_offset());
    if (a.x != 0 && b.x != 0) || (a.y != 0 && b.y != 0) || (a.z != 0 && b.z != 0) {
        return false;
    }
    let source_is_vein = state.to_block_id() == BlockId::SCULK_VEIN;
    if source_is_vein && (!has_face(state, from_face) || has_face(state, spread_dir)) {
        return false;
    }
    for spread_type in types {
        let sp = spread_type.spread_pos(pos, spread_dir, from_face);
        let target_state = state_at(world, sp.pos);
        if !(vein_state_can_be_replaced(world, pos, sp.pos, sp.face)
            && vein_valid_for_placement(world, target_state, sp.pos, sp.face))
        {
            continue;
        }
        // `spreadToFace` -> `placeBlock`
        if let Some(new_state) = vein_state_for_placement(world, target_state, sp.pos, sp.face) {
            world.set_block_state(&sp.pos, new_state, BlockFlags::NOTIFY_LISTENERS);
            return true;
        }
        return false;
    }
    false
}

/// Vanilla `MultifaceSpreader.spreadAll`: the number of faces placed.
fn spread_all(world: &Arc<World>, state: BlockStateId, pos: BlockPos, types: &[SpreadType]) -> i32 {
    let mut placed = 0;
    for from_face in DIRS {
        if !can_spread_from(state, from_face) {
            continue;
        }
        for spread_dir in DIRS {
            if spread_toward_direction(world, state, pos, from_face, spread_dir, types) {
                placed += 1;
            }
        }
    }
    placed
}

// ---------------------------------------------------------------- behaviours

#[derive(Clone, Copy, PartialEq, Eq)]
enum Behaviour {
    Default,
    Sculk,
    Vein,
}

const fn behaviour_of(state: BlockStateId) -> Behaviour {
    match state.to_block_id() {
        BlockId::SCULK => Behaviour::Sculk,
        BlockId::SCULK_VEIN => Behaviour::Vein,
        _ => Behaviour::Default,
    }
}

fn is_sculk_behaviour(state: BlockStateId) -> bool {
    behaviour_of(state) != Behaviour::Default
}

/// Vanilla `SculkVeinBlock.hasSubstrateAccess`.
fn has_substrate_access(world: &World, state: BlockStateId, pos: BlockPos) -> bool {
    if state.to_block_id() != BlockId::SCULK_VEIN {
        return false;
    }
    DIRS.iter().any(|&dir| {
        has_face(state, dir)
            && state_at(world, relative(pos, dir))
                .to_block_id()
                .has_tag(tag::Block::MINECRAFT_SCULK_REPLACEABLE)
    })
}

/// Vanilla `SculkVeinBlock.regrow`.
fn vein_regrow(world: &Arc<World>, pos: BlockPos, facings: u8) -> bool {
    let mut props = GlowLichenLikeProperties::default(&Block::SCULK_VEIN);
    let mut any = false;
    for dir in DIRS {
        if facings & bit(dir) != 0 && can_attach_to(state_at(world, relative(pos, dir)), dir) {
            set_face(&mut props, dir, true);
            any = true;
        }
    }
    if !any {
        return false;
    }
    if has_fluid(world, pos) {
        props.waterlogged = true;
    }
    world.set_block_state(
        &pos,
        props.to_state_id(&Block::SCULK_VEIN),
        BlockFlags::NOTIFY_ALL,
    );
    true
}

/// Vanilla `SculkVeinBlock.onDischarged`.
fn vein_on_discharged(world: &Arc<World>, state: BlockStateId, pos: BlockPos) {
    if state.to_block_id() != BlockId::SCULK_VEIN {
        return;
    }
    let mut props = GlowLichenLikeProperties::from_state_id(state);
    for dir in DIRS {
        if has_face(state, dir)
            && state_at(world, relative(pos, dir)).to_block_id() == BlockId::SCULK
        {
            set_face(&mut props, dir, false);
        }
    }
    let new_state =
        if props.up || props.down || props.north || props.south || props.west || props.east {
            props.to_state_id(&Block::SCULK_VEIN)
        } else if has_fluid(world, pos) {
            Block::WATER.default_state.id
        } else {
            Block::AIR.default_state.id
        };
    world.set_block_state(&pos, new_state, BlockFlags::NOTIFY_ALL);
}

/// Vanilla `SculkVeinBlock.attemptPlaceSculk`.
fn vein_attempt_place_sculk(
    world: &Arc<World>,
    cfg: &SpreaderConfig,
    pos: BlockPos,
    rng: &mut ThreadRng,
) -> bool {
    let state = state_at(world, pos);
    let mut dirs = DIRS;
    dirs.shuffle(rng);
    for dir in dirs {
        if !has_face(state, dir) {
            continue;
        }
        let target = relative(pos, dir);
        let target_state = state_at(world, target);
        if !cfg.replaceable(target_state.to_block_id()) {
            continue;
        }
        world.set_block_state(
            &target,
            Block::SCULK.default_state.id,
            BlockFlags::NOTIFY_ALL,
        );
        push_entities_up(world, target);
        play(world, Sound::BlockSculkSpread, target);
        spread_all(
            world,
            Block::SCULK.default_state.id,
            target,
            &DEFAULT_SPREAD_ORDER,
        );
        let opposite = dir.opposite();
        for other in DIRS {
            if other == opposite {
                continue;
            }
            let neighbour = relative(target, other);
            let neighbour_state = state_at(world, neighbour);
            if neighbour_state.to_block_id() == BlockId::SCULK_VEIN {
                vein_on_discharged(world, neighbour_state, neighbour);
            }
        }
        return true;
    }
    false
}

/// Vanilla `Block.pushEntitiesUp` for a cell that became a full block: entities inside move to its top.
fn push_entities_up(world: &Arc<World>, pos: BlockPos) {
    let min = Vector3::new(f64::from(pos.0.x), f64::from(pos.0.y), f64::from(pos.0.z));
    let max = Vector3::new(min.x + 1.0, min.y + 1.0, min.z + 1.0);
    let area = pumpkin_util::math::boundingbox::BoundingBox::new(min, max);
    for entity in world.get_entities_at_box(&area) {
        let base = entity.get_entity();
        let current = base.pos.load();
        if current.y < max.y {
            base.set_pos(Vector3::new(current.x, max.y, current.z));
        }
    }
}

fn sculk_can_place_growth(world: &World, pos: BlockPos) -> bool {
    let above = pos.up();
    let above_state = state_at(world, above);
    let air = above_state.to_state().is_air();
    let water = above_state.to_block_id() == BlockId::WATER && is_water_source(world, above);
    if !(air || water) {
        return false;
    }
    let mut count = 0;
    for x in -GROWTH_INHIBITOR_RANGE..=GROWTH_INHIBITOR_RANGE {
        for y in 0..=2 {
            for z in -GROWTH_INHIBITOR_RANGE..=GROWTH_INHIBITOR_RANGE {
                let id = state_at(world, pos.offset(Vector3::new(x, y, z))).to_block_id();
                if id.has_tag(tag::Block::MINECRAFT_SCULK_GROWTH_INHIBITORS) {
                    count += 1;
                    if count > MAX_GROWTH_INHIBITORS {
                        return false;
                    }
                }
            }
        }
    }
    true
}

fn random_growth_state(
    world: &World,
    pos: BlockPos,
    rng: &mut ThreadRng,
    world_gen: bool,
) -> (BlockStateId, Sound) {
    let waterlogged = has_fluid(world, pos);
    if rng.random_range(0..SHRIEKER_PLACEMENT_RATE) == 0 {
        let mut props = SculkShriekerLikeProperties::default(&Block::SCULK_SHRIEKER);
        props.can_summon = world_gen;
        props.waterlogged = waterlogged;
        (
            props.to_state_id(&Block::SCULK_SHRIEKER),
            Sound::BlockSculkShriekerPlace,
        )
    } else {
        let mut state = Block::SCULK_SENSOR.default_state.id;
        if waterlogged && let Some(logged) = state.to_state().set_waterlogged(true) {
            state = logged.id;
        }
        (state, Sound::BlockSculkSensorPlace)
    }
}

fn square(f: f32) -> f32 {
    f * f
}

fn distance_sq(a: BlockPos, b: BlockPos) -> i64 {
    let dx = i64::from(a.0.x - b.0.x);
    let dy = i64::from(a.0.y - b.0.y);
    let dz = i64::from(a.0.z - b.0.z);
    dx * dx + dy * dy + dz * dz
}

/// Vanilla `SculkBlock.getDecayPenalty`.
fn decay_penalty(cfg: &SpreaderConfig, pos: BlockPos, origin: BlockPos, charge: i32) -> i32 {
    let n = cfg.no_growth_radius;
    let f = square((distance_sq(pos, origin) as f64).sqrt() as f32 - n as f32);
    let i = square((24 - n) as f32);
    let g = (f / i).min(1.0);
    1.max((charge as f32 * g * 0.5) as i32)
}

// ---------------------------------------------------------------- cursor

#[derive(Clone, Debug)]
pub struct ChargeCursor {
    pub pos: BlockPos,
    pub charge: i32,
    pub decay_delay: i32,
    pub update_delay: i32,
    /// Packed faces (`MultifaceBlock.pack`), `None` until the cursor stood on a sculk block.
    pub facings: Option<u8>,
}

impl ChargeCursor {
    #[must_use]
    pub const fn new(pos: BlockPos, charge: i32) -> Self {
        Self {
            pos,
            charge,
            decay_delay: 1,
            update_delay: 0,
            facings: None,
        }
    }

    fn update(
        &mut self,
        world: &Arc<World>,
        origin: BlockPos,
        rng: &mut ThreadRng,
        cfg: &SpreaderConfig,
        spread_veins: bool,
    ) {
        if self.charge <= 0 {
            return;
        }
        if self.update_delay > 0 {
            self.update_delay -= 1;
            return;
        }
        let mut state = state_at(world, self.pos);
        let mut behaviour = behaviour_of(state);
        if spread_veins && self.attempt_spread_vein(world, behaviour, state) {
            if behaviour != Behaviour::Sculk {
                state = state_at(world, self.pos);
                behaviour = behaviour_of(state);
            }
            play(world, Sound::BlockSculkSpread, self.pos);
        }
        self.charge = self.attempt_use_charge(world, behaviour, origin, rng, cfg, spread_veins);
        if self.charge <= 0 {
            on_discharged(world, behaviour, state, self.pos);
            return;
        }
        if let Some(new_pos) = self.valid_movement_pos(world, rng, origin, cfg) {
            on_discharged(world, behaviour, state, self.pos);
            self.pos = new_pos;
            state = state_at(world, new_pos);
        } else if cfg.world_gen {
            on_discharged(world, behaviour, state, self.pos);
            self.charge = 0;
            return;
        }
        if is_sculk_behaviour(state) {
            self.facings = Some(available_faces(state));
        }
        self.decay_delay = match behaviour {
            Behaviour::Default => 0.max(self.decay_delay - 1),
            _ => 1,
        };
        self.update_delay = 1;
    }

    fn attempt_spread_vein(
        &self,
        world: &Arc<World>,
        behaviour: Behaviour,
        state: BlockStateId,
    ) -> bool {
        if behaviour == Behaviour::Default {
            match self.facings {
                None => {
                    return spread_all(
                        world,
                        state_at(world, self.pos),
                        self.pos,
                        &SAME_SPACE_ORDER,
                    ) > 0;
                }
                Some(facings) if facings != 0 => {
                    let water = has_fluid(world, self.pos)
                        && world.get_fluid(&self.pos).matches_type(&Fluid::WATER);
                    return if state.to_state().is_air() || water {
                        vein_regrow(world, self.pos, facings)
                    } else {
                        false
                    };
                }
                Some(_) => {}
            }
        }
        spread_all(world, state, self.pos, &DEFAULT_SPREAD_ORDER) > 0
    }

    fn attempt_use_charge(
        &self,
        world: &Arc<World>,
        behaviour: Behaviour,
        origin: BlockPos,
        rng: &mut ThreadRng,
        cfg: &SpreaderConfig,
        spread_veins: bool,
    ) -> i32 {
        match behaviour {
            Behaviour::Default => {
                if self.decay_delay > 0 {
                    self.charge
                } else {
                    0
                }
            }
            Behaviour::Vein => {
                if spread_veins && vein_attempt_place_sculk(world, cfg, self.pos, rng) {
                    self.charge - 1
                } else if rng.random_range(0..cfg.charge_decay_rate) == 0 {
                    (self.charge as f32 * 0.5).floor() as i32
                } else {
                    self.charge
                }
            }
            Behaviour::Sculk => {
                let charge = self.charge;
                if charge == 0 || rng.random_range(0..cfg.charge_decay_rate) != 0 {
                    return charge;
                }
                let closer = distance_sq(self.pos, origin)
                    < i64::from(cfg.no_growth_radius * cfg.no_growth_radius);
                if closer || !sculk_can_place_growth(world, self.pos) {
                    if rng.random_range(0..cfg.additional_decay_rate) != 0 {
                        return charge;
                    }
                    charge
                        - if closer {
                            1
                        } else {
                            decay_penalty(cfg, self.pos, origin, charge)
                        }
                } else {
                    let cost = cfg.growth_spawn_cost;
                    if rng.random_range(0..cost) < charge {
                        let above = self.pos.up();
                        let (state, sound) = random_growth_state(world, above, rng, cfg.world_gen);
                        world.set_block_state(&above, state, BlockFlags::NOTIFY_ALL);
                        play(world, sound, self.pos);
                    }
                    0.max(charge - cost)
                }
            }
        }
    }

    fn valid_movement_pos(
        &self,
        world: &World,
        rng: &mut ThreadRng,
        origin: BlockPos,
        cfg: &SpreaderConfig,
    ) -> Option<BlockPos> {
        let mut result = self.pos;
        let mut offsets = non_corner_neighbours();
        offsets.shuffle(rng);
        for offset in offsets {
            let candidate = self.pos.offset(offset);
            if cfg.world_gen {
                let dx = candidate.0.x - origin.0.x;
                let dz = candidate.0.z - origin.0.z;
                if dx * dx + dz * dz > 144 {
                    continue;
                }
            }
            let state = state_at(world, candidate);
            if is_sculk_behaviour(state) && is_movement_unobstructed(world, self.pos, candidate) {
                result = candidate;
                if has_substrate_access(world, state, candidate) {
                    break;
                }
            }
        }
        (result != self.pos).then_some(result)
    }
}

fn on_discharged(world: &Arc<World>, behaviour: Behaviour, state: BlockStateId, pos: BlockPos) {
    if behaviour == Behaviour::Vein {
        vein_on_discharged(world, state, pos);
    }
}

fn non_corner_neighbours() -> Vec<Vector3<i32>> {
    let mut out = Vec::with_capacity(18);
    for x in -1..=1 {
        for y in -1..=1 {
            for z in -1..=1 {
                if (x == 0 || y == 0 || z == 0) && !(x == 0 && y == 0 && z == 0) {
                    out.push(Vector3::new(x, y, z));
                }
            }
        }
    }
    out
}

fn is_unobstructed(world: &World, pos: BlockPos, dir: BlockDirection) -> bool {
    let neighbour = relative(pos, dir);
    !state_at(world, neighbour)
        .to_state()
        .is_side_solid(dir.opposite())
}

/// Vanilla `ChargeCursor.isMovementUnobstructed`.
fn is_movement_unobstructed(world: &World, from: BlockPos, to: BlockPos) -> bool {
    if from.manhattan_distance(to) == 1 {
        return true;
    }
    let (dx, dy, dz) = (to.0.x - from.0.x, to.0.y - from.0.y, to.0.z - from.0.z);
    let dir_x = if dx < 0 {
        BlockDirection::West
    } else {
        BlockDirection::East
    };
    let dir_y = if dy < 0 {
        BlockDirection::Down
    } else {
        BlockDirection::Up
    };
    let dir_z = if dz < 0 {
        BlockDirection::North
    } else {
        BlockDirection::South
    };
    if dx == 0 {
        is_unobstructed(world, from, dir_y) || is_unobstructed(world, from, dir_z)
    } else if dy == 0 {
        is_unobstructed(world, from, dir_x) || is_unobstructed(world, from, dir_z)
    } else {
        is_unobstructed(world, from, dir_x) || is_unobstructed(world, from, dir_y)
    }
}

// ---------------------------------------------------------------- spreader

#[derive(Debug, Default)]
pub struct SculkSpreader {
    pub cursors: Vec<ChargeCursor>,
}

impl SculkSpreader {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            cursors: Vec::new(),
        }
    }

    /// Vanilla `addCursors`: split `charge` into cursors of at most 1000.
    pub fn add_cursors(&mut self, pos: BlockPos, mut charge: i32) {
        while charge > 0 {
            let amount = charge.min(MAX_CHARGE);
            self.add_cursor(ChargeCursor::new(pos, amount));
            charge -= amount;
        }
    }

    pub fn add_cursor(&mut self, cursor: ChargeCursor) {
        if self.cursors.len() >= MAX_CURSORS {
            return;
        }
        self.cursors.push(cursor);
    }

    /// Vanilla `updateCursors`.
    pub fn update_cursors(
        &mut self,
        world: &Arc<World>,
        origin: BlockPos,
        cfg: &SpreaderConfig,
        spread_veins: bool,
    ) {
        if self.cursors.is_empty() {
            return;
        }
        let mut rng = rand::rng();
        let mut new_list: Vec<ChargeCursor> = Vec::with_capacity(self.cursors.len());
        let mut pos_map: HashMap<BlockPos, usize> = HashMap::new();
        let mut charge_map: HashMap<BlockPos, i32> = HashMap::new();
        for mut cursor in std::mem::take(&mut self.cursors) {
            let far = (cursor.pos.0.x - origin.0.x)
                .abs()
                .max((cursor.pos.0.y - origin.0.y).abs())
                .max((cursor.pos.0.z - origin.0.z).abs())
                > MAX_DISTANCE;
            if far {
                continue;
            }
            cursor.update(world, origin, &mut rng, cfg, spread_veins);
            if cursor.charge <= 0 {
                world.sync_world_event(WorldEvent::ParticlesSculkCharge, cursor.pos, 0);
                continue;
            }
            let pos = cursor.pos;
            *charge_map.entry(pos).or_insert(0) += cursor.charge;
            let Some(&existing_index) = pos_map.get(&pos) else {
                pos_map.insert(pos, new_list.len());
                new_list.push(cursor);
                continue;
            };
            if !cfg.world_gen && cursor.charge + new_list[existing_index].charge <= MAX_CHARGE {
                let existing = &mut new_list[existing_index];
                existing.charge += cursor.charge;
                existing.update_delay = existing.update_delay.min(cursor.update_delay);
                continue;
            }
            let lower = cursor.charge < new_list[existing_index].charge;
            let index = new_list.len();
            new_list.push(cursor);
            if lower {
                pos_map.insert(pos, index);
            }
        }
        for (pos, total) in charge_map {
            let Some(&index) = pos_map.get(&pos) else {
                continue;
            };
            let Some(facings) = new_list[index].facings else {
                continue;
            };
            if total > 0 {
                let n = (f64::from(total).ln_1p() / 2.3) as i32 + 1;
                let data = (n << 6) + i32::from(facings);
                world.sync_world_event(WorldEvent::ParticlesSculkCharge, pos, data);
            }
        }
        self.cursors = new_list;
    }

    pub fn write_nbt(&self, nbt: &mut NbtCompound) {
        let list = self
            .cursors
            .iter()
            .map(|cursor| {
                let mut tag = NbtCompound::new();
                tag.put(
                    "pos",
                    NbtTag::IntArray(vec![cursor.pos.0.x, cursor.pos.0.y, cursor.pos.0.z]),
                );
                tag.put_int("charge", cursor.charge);
                tag.put_int("decay_delay", cursor.decay_delay);
                tag.put_int("update_delay", cursor.update_delay);
                if let Some(facings) = cursor.facings {
                    let names = DIRS
                        .iter()
                        .filter(|&&dir| facings & bit(dir) != 0)
                        .map(|&dir| NbtTag::String(direction_name(dir).into()))
                        .collect();
                    tag.put_list("facings", names);
                }
                NbtTag::Compound(tag)
            })
            .collect();
        nbt.put_list("cursors", list);
    }

    pub fn read_nbt(&mut self, nbt: &NbtCompound) {
        self.cursors.clear();
        let Some(list) = nbt.get_list("cursors") else {
            return;
        };
        for entry in list.iter().take(MAX_CURSORS) {
            let Some(tag) = entry.extract_compound() else {
                continue;
            };
            let Some(pos) = tag.get_int_array("pos") else {
                continue;
            };
            if pos.len() != 3 {
                continue;
            }
            let mut cursor = ChargeCursor::new(
                BlockPos::new(pos[0], pos[1], pos[2]),
                tag.get_int("charge").unwrap_or(0).clamp(0, MAX_CHARGE),
            );
            cursor.decay_delay = tag.get_int("decay_delay").unwrap_or(1).clamp(0, 1);
            cursor.update_delay = tag.get_int("update_delay").unwrap_or(0).max(0);
            if let Some(names) = tag.get_list("facings") {
                let mut mask = 0;
                for name in names {
                    if let NbtTag::String(name) = name
                        && let Some(dir) = DIRS.iter().find(|&&dir| direction_name(dir) == &**name)
                    {
                        mask |= bit(*dir);
                    }
                }
                cursor.facings = Some(mask);
            }
            self.cursors.push(cursor);
        }
    }
}

const fn direction_name(dir: BlockDirection) -> &'static str {
    match dir {
        BlockDirection::Down => "down",
        BlockDirection::Up => "up",
        BlockDirection::North => "north",
        BlockDirection::South => "south",
        BlockDirection::West => "west",
        BlockDirection::East => "east",
    }
}
