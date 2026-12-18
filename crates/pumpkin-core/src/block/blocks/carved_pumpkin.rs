use std::sync::Arc;

use pumpkin_data::tag::Taggable;
use pumpkin_data::block_properties::HorizontalFacing;
use pumpkin_data::{
    Block, BlockDirection, BlockId, BlockStateId,
    block_properties::{ChestLikeProperties, ChestType, WallTorchLikeProperties},
    entity::EntityType,
    sound::Sound,
    world::WorldEvent,
};
use pumpkin_util::math::{position::BlockPos, vector3::Vector3};
use pumpkin_world::world::BlockFlags;

use crate::{
    block::{BlockBehaviour, BlockMetadata, OnPlaceArgs, PlacedArgs, PlayerPlacedArgs},
    entity::{
        Entity, EntityBase,
        passive::{
            copper_golem::{CopperGolemEntity, WeatherState},
            iron_golem::IronGolemEntity,
            snow_golem::SnowGolemEntity,
        },
    },
    world::World,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Cell {
    Any,
    Pumpkin,
    Air,
    Snow,
    Iron,
    Copper,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Golem {
    Snow,
    Iron,
    Copper,
}

/// Vanilla `BlockPattern` of one golem: `cells` are rows of `width` cells, the first row is the head.
struct PatternDef {
    golem: Golem,
    width: i32,
    height: i32,
    cells: &'static [Cell],
    /// The pattern cell `(column, row)` the golem spawns on.
    spawn: (i32, i32),
}

const SNOW_FULL: PatternDef = PatternDef {
    golem: Golem::Snow,
    width: 1,
    height: 3,
    cells: &[Cell::Pumpkin, Cell::Snow, Cell::Snow],
    spawn: (0, 2),
};
const SNOW_BASE: PatternDef = PatternDef {
    cells: &[Cell::Any, Cell::Snow, Cell::Snow],
    ..SNOW_FULL
};
const IRON_FULL: PatternDef = PatternDef {
    golem: Golem::Iron,
    width: 3,
    height: 3,
    cells: &[
        Cell::Air,
        Cell::Pumpkin,
        Cell::Air,
        Cell::Iron,
        Cell::Iron,
        Cell::Iron,
        Cell::Air,
        Cell::Iron,
        Cell::Air,
    ],
    spawn: (1, 2),
};
const IRON_BASE: PatternDef = PatternDef {
    cells: &[
        Cell::Air,
        Cell::Any,
        Cell::Air,
        Cell::Iron,
        Cell::Iron,
        Cell::Iron,
        Cell::Air,
        Cell::Iron,
        Cell::Air,
    ],
    ..IRON_FULL
};
const COPPER_FULL: PatternDef = PatternDef {
    golem: Golem::Copper,
    width: 1,
    height: 2,
    cells: &[Cell::Pumpkin, Cell::Copper],
    spawn: (0, 0),
};
const COPPER_BASE: PatternDef = PatternDef {
    cells: &[Cell::Any, Cell::Copper],
    ..COPPER_FULL
};

/// A matched pattern: every cell position in vanilla's clearing order (column by column, top to bottom).
pub struct GolemPattern {
    golem: Golem,
    height: i32,
    cells: Vec<BlockPos>,
    spawn: (i32, i32),
}

impl GolemPattern {
    fn entity_name(&self) -> &'static str {
        match self.golem {
            Golem::Snow => "snow_golem",
            Golem::Iron => "iron_golem",
            Golem::Copper => "copper_golem",
        }
    }

    fn spawn_pos(&self) -> BlockPos {
        self.cells[(self.spawn.0 * self.height + self.spawn.1) as usize]
    }
}

fn cell_matches(world: &Arc<World>, cell: Cell, pos: &BlockPos) -> bool {
    match cell {
        Cell::Any => true,
        Cell::Air => world.get_block_state(pos).is_air(),
        Cell::Pumpkin => {
            let block = world.get_block(pos);
            block == &Block::CARVED_PUMPKIN || block == &Block::JACK_O_LANTERN
        }
        Cell::Snow => world.get_block(pos) == &Block::SNOW_BLOCK,
        Cell::Iron => world.get_block(pos) == &Block::IRON_BLOCK,
        Cell::Copper => world
            .get_block(pos)
            .has_tag(&pumpkin_data::tag::Block::MINECRAFT_COPPER),
    }
}

fn cross(a: Vector3<i32>, b: Vector3<i32>) -> Vector3<i32> {
    Vector3::new(
        a.y * b.z - a.z * b.y,
        a.z * b.x - a.x * b.z,
        a.x * b.y - a.y * b.x,
    )
}

/// Vanilla `BlockPattern.find` for a pattern of depth 1: the pattern's top-left cell is searched in the box
/// `pos .. pos + max(width, height) - 1` (x fastest), in every `forwards` / `up` direction combination of
/// `Direction.values()`, so a golem can be built in any orientation (upside down or lying).
fn find_pattern(world: &Arc<World>, pos: &BlockPos, def: &PatternDef) -> Option<GolemPattern> {
    let max = def.width.max(def.height);
    for dz in 0..max {
        for dy in 0..max {
            for dx in 0..max {
                let origin = pos.offset(Vector3::new(dx, dy, dz));
                for forwards in BlockDirection::all() {
                    for up in BlockDirection::all() {
                        if forwards == up || forwards == up.opposite() {
                            continue;
                        }
                        let f = forwards.to_offset();
                        let u = up.to_offset();
                        let across = cross(f, u);
                        let mut cells = Vec::with_capacity((def.width * def.height) as usize);
                        let mut ok = true;
                        'scan: for i in 0..def.width {
                            for j in 0..def.height {
                                let cell_pos = origin.offset(Vector3::new(
                                    across.x * i - u.x * j,
                                    across.y * i - u.y * j,
                                    across.z * i - u.z * j,
                                ));
                                if !cell_matches(
                                    world,
                                    def.cells[(j * def.width + i) as usize],
                                    &cell_pos,
                                ) {
                                    ok = false;
                                    break 'scan;
                                }
                                cells.push(cell_pos);
                            }
                        }
                        if ok {
                            return Some(GolemPattern {
                                golem: def.golem,
                                height: def.height,
                                cells,
                                spawn: def.spawn,
                            });
                        }
                    }
                }
            }
        }
    }
    None
}

/// Vanilla `CarvedPumpkinBlock.trySpawnGolem`: the snow, iron and copper golem patterns in this order.
#[must_use]
pub fn find_golem_pattern(world: &Arc<World>, pos: &BlockPos) -> Option<GolemPattern> {
    [SNOW_FULL, IRON_FULL, COPPER_FULL]
        .iter()
        .find_map(|def| find_pattern(world, pos, def))
}

/// Vanilla `CarvedPumpkinBlock.canSpawnGolem` (dispenser): any golem body, the head cell is not checked.
#[must_use]
pub fn can_spawn_golem(world: &Arc<World>, pos: &BlockPos) -> bool {
    [SNOW_BASE, IRON_BASE, COPPER_BASE]
        .iter()
        .any(|def| find_pattern(world, pos, def).is_some())
}

/// Vanilla `COPPER_TO_COPPER_CHEST_MAPPING`: the (waxed) copper block and its copper chest.
fn copper_chest_for(block: &Block) -> Option<&'static Block> {
    let name = block.name;
    let (waxed, name) = name
        .strip_prefix("waxed_")
        .map_or((false, name), |rest| (true, rest));
    let chest = if name == "copper_block" {
        "copper_chest".to_string()
    } else {
        format!("{name}_chest")
    };
    Block::from_name(&if waxed {
        format!("waxed_{chest}")
    } else {
        chest
    })
}

/// Vanilla `getWeatherStateFromPattern`: the weathering age of the (waxed) copper block under the pumpkin.
fn copper_weather_state(block: &Block) -> WeatherState {
    let name = block.name;
    let name = name.strip_prefix("waxed_").unwrap_or(name);
    if name.starts_with("exposed") {
        WeatherState::Exposed
    } else if name.starts_with("weathered") {
        WeatherState::Weathered
    } else if name.starts_with("oxidized") {
        WeatherState::Oxidized
    } else {
        WeatherState::Unaffected
    }
}

/// Whether a copper chest block is waxed.
fn is_waxed_chest(block: &Block) -> bool {
    block.name.starts_with("waxed_")
}

/// Vanilla `WeatheringCopper.WeatherState` ordinal of a (waxed) copper chest.
fn chest_weather_rank(block: &Block) -> u8 {
    let name = block.name.strip_prefix("waxed_").unwrap_or(block.name);
    if name.starts_with("exposed") {
        1
    } else if name.starts_with("weathered") {
        2
    } else if name.starts_with("oxidized") {
        3
    } else {
        0
    }
}

/// Vanilla `CopperChestBlock.getFromCopperBlock`: the chest for the copper block with its chest type from a copper chest
/// of the same facing beside it (`getChestType`), then `getLeastOxidizedChestOfConnectedBlocks` for a double chest.
fn copper_chest_state(
    world: &Arc<World>,
    copper_block: &Block,
    facing: HorizontalFacing,
    pos: &BlockPos,
) -> Option<BlockStateId> {
    let chest = copper_chest_for(copper_block).or_else(|| Block::from_name("copper_chest"))?;
    // `candidatePartnerFacing`: the facing of a single copper chest in that direction
    let partner = |direction: HorizontalFacing| -> Option<HorizontalFacing> {
        let (neighbor, state_id) = world.get_block_and_state_id(&pos.offset(direction.to_offset()));
        if !neighbor.has_tag(&pumpkin_data::tag::Block::MINECRAFT_COPPER_CHESTS) {
            return None;
        }
        let props = ChestLikeProperties::from_state_id(state_id);
        (props.r#type == ChestType::Single).then_some(props.facing)
    };
    let chest_type = if partner(facing.rotate_clockwise()) == Some(facing) {
        ChestType::Left
    } else if partner(facing.rotate_counter_clockwise()) == Some(facing) {
        ChestType::Right
    } else {
        ChestType::Single
    };

    let mut props = ChestLikeProperties::default(chest);
    props.facing = facing;
    props.r#type = chest_type;
    let state_id = props.to_state_id(chest);
    if chest_type == ChestType::Single {
        return Some(state_id);
    }
    let connected = if chest_type == ChestType::Left {
        facing.rotate_clockwise()
    } else {
        facing.rotate_counter_clockwise()
    };
    let neighbor = world.get_block(&pos.offset(connected.to_offset()));
    if !neighbor.has_tag(&pumpkin_data::tag::Block::MINECRAFT_COPPER_CHESTS) {
        return Some(state_id);
    }
    // a waxed and an unwaxed chest compare by their unwaxed blocks
    let unwax = |block: &'static Block| -> &'static Block {
        block
            .name
            .strip_prefix("waxed_")
            .and_then(Block::from_name)
            .unwrap_or(block)
    };
    let (mut own, mut other) = (chest, neighbor);
    if is_waxed_chest(own) != is_waxed_chest(other) {
        own = unwax(own);
        other = unwax(other);
    }
    let least_oxidized = if chest_weather_rank(own) <= chest_weather_rank(other) {
        own
    } else {
        other
    };
    Some(least_oxidized.with_properties_of(chest, state_id))
}

fn spawn_golem(world: &Arc<World>, pattern: &GolemPattern) {
    // the copper block and the pumpkin's facing are read before the pattern is cleared
    let copper = (pattern.golem == Golem::Copper).then(|| {
        let facing =
            WallTorchLikeProperties::from_state_id(world.get_block_state_id(&pattern.cells[0]))
                .facing;
        (pattern.cells[1], world.get_block(&pattern.cells[1]), facing)
    });
    // `clearPatternBlocks`: flags 2 and a destroy-block level event, cell by cell
    for &pos in &pattern.cells {
        let state_id = world.get_block_state_id(&pos);
        world.set_block_state(
            &pos,
            Block::AIR.default_state.id,
            BlockFlags::NOTIFY_LISTENERS,
        );
        world.sync_world_event(
            WorldEvent::ParticlesAndSoundDestroyBlock,
            pos,
            i32::from(state_id.as_u16()),
        );
    }

    let base = pattern.spawn_pos();
    let mut spawn_pos = base.to_centered_f64();
    spawn_pos.y = f64::from(base.0.y) + 0.05;
    let entity_type = match pattern.golem {
        Golem::Snow => &EntityType::SNOW_GOLEM,
        Golem::Iron => &EntityType::IRON_GOLEM,
        Golem::Copper => &EntityType::COPPER_GOLEM,
    };
    let entity = Entity::new(world.clone(), spawn_pos, entity_type);
    let mut copper_golem = None;
    let golem: Arc<dyn EntityBase> = match pattern.golem {
        Golem::Snow => SnowGolemEntity::new(entity),
        Golem::Iron => {
            let golem = IronGolemEntity::new(entity);
            golem.set_player_created(true);
            golem
        }
        Golem::Copper => {
            let golem = CopperGolemEntity::new(entity);
            copper_golem = Some(golem.clone());
            golem
        }
    };
    world.spawn_entity(golem);

    // `updatePatternBlocks`
    for &pos in &pattern.cells {
        world.update_neighbors(&pos, None);
    }

    // `replaceCopperBlockWithChest` (`CopperChestBlock.getFromCopperBlock`: joins a copper chest beside it into a double
    // chest, keeping the least oxidized of the two), then `CopperGolem.spawn(weatherState)`
    if let (Some((body, block, facing)), Some(golem)) = (copper, copper_golem) {
        if let Some(state_id) = copper_chest_state(world, block, facing, &body) {
            // flags 3 like vanilla: the neighbouring chest of the double chest is updated to its other half
            world.set_block_state(
                &body,
                state_id,
                BlockFlags::NOTIFY_NEIGHBORS | BlockFlags::NOTIFY_LISTENERS,
            );
        }
        golem.set_weather_state(copper_weather_state(block));
        golem.get_entity().play_sound(Sound::EntityCopperGolemSpawn);
    }
}

pub struct CarvedPumpkinBlock;

impl BlockMetadata for CarvedPumpkinBlock {
    fn ids() -> Box<[BlockId]> {
        [BlockId::JACK_O_LANTERN, BlockId::CARVED_PUMPKIN].into()
    }
}

impl BlockBehaviour for CarvedPumpkinBlock {
    fn on_place(&self, args: OnPlaceArgs<'_>) -> BlockStateId {
        let mut props = WallTorchLikeProperties::default(args.block);
        props.facing = args
            .player
            .living_entity
            .entity
            .get_horizontal_facing()
            .opposite();
        props.to_state_id(args.block)
    }

    fn placed(&self, args: PlacedArgs<'_>) {
        if Block::from_state_id(args.old_state_id) == args.block {
            return;
        }
        if let Some(pattern) = find_golem_pattern(args.world, args.position) {
            spawn_golem(args.world, &pattern);
            // `player_placed` runs after this (the pattern is gone by then): remember the golem for its `summoned_entity` trigger
            if let Ok(mut last) = LAST_GOLEM.lock() {
                *last = Some((*args.position, pattern.entity_name()));
            }
        }
    }

    fn player_placed(&self, args: PlayerPlacedArgs<'_>) {
        // vanilla `CarvedPumpkinBlock.trySpawnGolem`: `summoned_entity` for the snow golem and the iron golem
        let spawned = LAST_GOLEM
            .lock()
            .ok()
            .and_then(|mut last| last.take())
            .filter(|(pos, _)| pos == args.position);
        if let Some((_, name)) = spawned {
            args.player.trigger_advancement(
                crate::entity::player::advancement::trigger::AdvancementTrigger::SummonedEntity {
                    entity_type: format!("minecraft:{name}"),
                },
            );
        }
    }
}

/// The last golem a carved pumpkin placement spawned: its position and entity type name.
static LAST_GOLEM: std::sync::Mutex<Option<(BlockPos, &'static str)>> = std::sync::Mutex::new(None);
