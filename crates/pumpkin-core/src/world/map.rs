use crate::entity::player::Player;
use dashmap::DashMap;
use pumpkin_data::data_component::DataComponent;
use pumpkin_data::data_component_impl::{MapIdImpl, MapPostProcessing, MapPostProcessingImpl};
use pumpkin_data::dimension::Dimension;
use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_util::math::{position::BlockPos, vector2::Vector2};
use std::sync::{Arc, Mutex};

pub struct MapManager {
    pub maps: DashMap<i32, Arc<Mutex<MapData>>>,
}

impl Default for MapManager {
    fn default() -> Self {
        Self::new()
    }
}

impl MapManager {
    #[must_use]
    pub fn new() -> Self {
        Self {
            maps: DashMap::new(),
        }
    }

    #[must_use]
    pub fn get_map(&self, id: i32) -> Option<Arc<Mutex<MapData>>> {
        self.maps.get(&id).map(|m| m.clone())
    }

    #[must_use]
    pub fn create_map(
        &self,
        id: i32,
        dimension: Dimension,
        x: i32,
        z: i32,
        scale: i8,
    ) -> Arc<Mutex<MapData>> {
        let map = Arc::new(Mutex::new(MapData::new(dimension, x, z, scale)));
        self.maps.insert(id, map.clone());
        map
    }
}

/// Applies the one-shot map operation attached to a crafted map stack.
pub fn process_map_post_processing(
    item: &mut ItemStack,
    maps: &MapManager,
    mut next_map_id: impl FnMut() -> i32,
) {
    if item.item != &Item::FILLED_MAP {
        return;
    }
    let Some(post_processing) = item
        .get_data_component::<MapPostProcessingImpl>()
        .and_then(|component| component.processing)
    else {
        return;
    };
    item.remove_data_component(DataComponent::MapPostProcessing);

    let Some(map_id) = item.get_data_component::<MapIdImpl>().map(|map| map.id) else {
        return;
    };
    let Some(map_data) = maps.get_map(map_id) else {
        return;
    };
    let Ok(map_data) = map_data.lock() else {
        return;
    };

    let new_id = next_map_id();
    let dimension = map_data.dimension.clone();
    let center_x = map_data.center_x;
    let center_z = map_data.center_z;
    match post_processing {
        MapPostProcessing::Scale => {
            let scale = (map_data.scale + 1).clamp(0, 4);
            drop(map_data);
            let _ = maps.create_map(new_id, dimension, center_x, center_z, scale);
        }
        MapPostProcessing::Lock => {
            let locked_map = MapData {
                scale: map_data.scale,
                locked: true,
                dimension,
                center_x,
                center_z,
                colors: map_data.colors.clone(),
                decorations: map_data.decorations.clone(),
                dirty: true,
                fully_updated: map_data.fully_updated,
                step: 0,
                dirty_rect: Some((0, 0, 127, 127)),
                decorations_dirty: true,
                decorations_tick: 0,
                last_player_icon: None,
            };
            drop(map_data);
            maps.maps.insert(new_id, Arc::new(Mutex::new(locked_map)));
        }
    }
    item.set_data_component(MapIdImpl { id: new_id });
}

pub struct MapData {
    pub scale: i8,
    pub locked: bool,
    pub dimension: Dimension,
    pub center_x: i32,
    pub center_z: i32,
    pub colors: Box<[u8; 128 * 128]>,
    pub decorations: Vec<MapDecoration>,
    pub dirty: bool,
    pub fully_updated: bool,
    /// Vanilla `HoldingPlayer.step`: selects the columns rescanned this tick.
    pub step: u32,
    /// Bounding box (x0, z0, x1, z1, inclusive) of the colours changed since the last patch (vanilla `minDirtyX`..).
    pub dirty_rect: Option<(usize, usize, usize, usize)>,
    /// The decorations changed and wait for the next send (vanilla `HoldingPlayer.dirtyDecorations`).
    pub decorations_dirty: bool,
    /// Vanilla `HoldingPlayer.tick`: counts the updates while decorations are dirty, a send every 5th.
    pub decorations_tick: u32,
    /// The holder's last decoration `(type, x, z, direction)`.
    pub last_player_icon: Option<(i32, i8, i8, i8)>,
}

impl MapData {
    #[must_use]
    pub fn new(dimension: Dimension, x: i32, z: i32, scale: i8) -> Self {
        Self {
            scale,
            locked: false,
            dimension,
            center_x: x,
            center_z: z,
            colors: Box::new([0; 128 * 128]),
            decorations: Vec::new(),
            dirty: true,
            fully_updated: false,
            step: 0,
            // a holder's first packet carries the whole map
            dirty_rect: Some((0, 0, 127, 127)),
            decorations_dirty: true,
            decorations_tick: 0,
            last_player_icon: None,
        }
    }

    /// Vanilla `MapItemSavedData.createFresh`: the centre snaps to the map grid (cells of `128 << scale` blocks).
    #[must_use]
    pub fn snapped_center(x: f64, z: f64, scale: i8) -> (i32, i32) {
        let cell = 128 * (1 << scale.clamp(0, 4));
        let snap = |v: f64| (((v + 64.0) / f64::from(cell)).floor() as i32) * cell + cell / 2 - 64;
        (snap(x), snap(z))
    }

    pub fn set_color(&mut self, x: usize, z: usize, color: u8) {
        if x < 128 && z < 128 {
            let idx = z * 128 + x;
            if self.colors[idx] != color {
                self.colors[idx] = color;
                self.dirty = true;
                self.dirty_rect = Some(self.dirty_rect.map_or((x, z, x, z), |(x0, z0, x1, z1)| {
                    (x0.min(x), z0.min(z), x1.max(x), z1.max(z))
                }));
            }
        }
    }

    /// Vanilla `MapItemSavedData.updateColor`.
    fn update_color(&mut self, x: usize, z: usize, color: u8) -> bool {
        if x < 128 && z < 128 && self.colors[z * 128 + x] != color {
            self.set_color(x, z, color);
            true
        } else {
            false
        }
    }

    /// Vanilla `MapItem.update`: each call rescans the columns `x` with `x & 15 == step & 15` around the holder (plus the
    /// column after one that changed), colouring by the dominant map colour and shading by the height slope
    /// (land) or the fluid depth (water).
    pub fn update(&mut self, player: &Player) {
        const WATER: u8 = 12;
        let world = player.world();
        let scale = 1i32 << self.scale.clamp(0, 4);
        let (center_x, center_z) = (self.center_x, self.center_z);
        let player_pos = player.position();
        let px = (player_pos.x - f64::from(center_x)).floor() as i32 / scale + 64;
        let pz = (player_pos.z - f64::from(center_z)).floor() as i32 / scale + 64;
        let radius = 128 / scale;
        self.step = self.step.wrapping_add(1);
        let step = self.step as i32;
        let min_y = world.dimension.min_y;
        let mut changed_previous = false;

        for x in (px - radius + 1)..(px + radius) {
            if (x & 15) != (step & 15) && !changed_previous {
                continue;
            }
            changed_previous = false;
            let mut previous_height = 0.0f64;
            for z in (pz - radius - 1)..(pz + radius) {
                if !(0..128).contains(&x) || !(-1..128).contains(&z) {
                    continue;
                }
                let dist_x = (x - px) * (x - px);
                let dist_z = (z - pz) * (z - pz);
                let on_edge = dist_x + dist_z > (radius - 2) * (radius - 2);
                let world_x = (center_x / scale + x - 64) * scale;
                let world_z = (center_z / scale + z - 64) * scale;
                if !world
                    .level
                    .is_chunk_loaded(&Vector2::new(world_x >> 4, world_z >> 4))
                {
                    continue;
                }
                let mut fluid_depth = 0i32;
                let mut height_sum = 0.0f64;
                let mut colors: Vec<(u8, i32)> = Vec::with_capacity(2);
                for sx in 0..scale {
                    for sz in 0..scale {
                        let (bx, bz) = (world_x + sx, world_z + sz);
                        let mut h = world.get_heightmap_height(
                            pumpkin_world::chunk::ChunkHeightmapType::WorldSurface,
                            bx,
                            bz,
                        ) + 1;
                        let color;
                        if h <= min_y {
                            color = 11; // bedrock (stone)
                        } else {
                            let mut state;
                            loop {
                                h -= 1;
                                state = world.get_block_state(&BlockPos::new(bx, h, bz));
                                if state.id.to_block().map_color != 0 || h <= min_y {
                                    break;
                                }
                            }
                            let mut block_color = state.id.to_block().map_color;
                            if h > min_y && (state.is_liquid() || state.is_waterlogged()) {
                                let mut y = h - 1;
                                loop {
                                    let below = world.get_block_state(&BlockPos::new(bx, y, bz));
                                    y -= 1;
                                    fluid_depth += 1;
                                    if y <= min_y || !(below.is_liquid() || below.is_waterlogged())
                                    {
                                        break;
                                    }
                                }
                                // vanilla `getCorrectStateForFluidBlock`: a waterlogged block whose top face is not sturdy is
                                // coloured as water; a fluid block keeps its own map colour (lava is `FIRE`, not water)
                                if !state.is_liquid()
                                    && !state.is_side_solid(pumpkin_data::BlockDirection::Up)
                                {
                                    block_color = WATER;
                                }
                            }
                            color = block_color;
                        }
                        height_sum += f64::from(h) / f64::from(scale * scale);
                        if let Some(entry) = colors.iter_mut().find(|(c, _)| *c == color) {
                            entry.1 += 1;
                        } else {
                            colors.push((color, 1));
                        }
                    }
                }
                fluid_depth /= scale * scale;
                // highest count first, ties keep insertion order (LinkedHashMultiset)
                let mut dominant = (0u8, 0i32);
                for &(color, count) in &colors {
                    if count > dominant.1 {
                        dominant = (color, count);
                    }
                }
                let map_color = dominant.0;
                let parity = f64::from((x + z) & 1);
                // MapColor.Brightness ids: LOW 0, NORMAL 1, HIGH 2
                let brightness: u8 = if map_color == WATER {
                    let d = f64::from(fluid_depth) * 0.1 + parity * 0.2;
                    if d < 0.5 {
                        2
                    } else if d > 0.9 {
                        0
                    } else {
                        1
                    }
                } else {
                    let d = (height_sum - previous_height) * 4.0 / f64::from(scale + 4)
                        + (parity - 0.5) * 0.4;
                    if d > 0.6 {
                        2
                    } else if d < -0.6 {
                        0
                    } else {
                        1
                    }
                };
                previous_height = height_sum;
                if self.step <= 24 && z == 0 && crate::parity_trace() {
                    eprintln!(
                        "[PARITY_TRACE map] step={} x={x} z0 color={map_color} bright={brightness} h={height_sum} fluid={fluid_depth} block={} center=({center_x},{center_z}) p=({px},{pz}) y={min_y}",
                        self.step,
                        world.get_block(&BlockPos::new(world_x, height_sum as i32, world_z)).name
                    );
                }
                if z >= 0
                    && dist_x + dist_z < radius * radius
                    && (!on_edge || ((x + z) & 1) != 0)
                    && self.update_color(
                        x as usize,
                        z as usize,
                        map_color.wrapping_mul(4).wrapping_add(brightness),
                    )
                {
                    changed_previous = true;
                }
            }
        }
    }
}

#[derive(Clone)]
pub struct MapDecoration {
    pub icon_type: i32,
    pub x: i8,
    pub z: i8,
    pub direction: i8,
    pub display_name: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::{MapDecoration, MapManager, process_map_post_processing};
    use pumpkin_data::data_component_impl::{MapIdImpl, MapPostProcessingImpl};
    use pumpkin_data::dimension::Dimension;
    use pumpkin_data::item::Item;
    use pumpkin_data::item_stack::ItemStack;

    #[test]
    fn scaling_a_crafted_map_creates_new_map_data_and_id() {
        let maps = MapManager::new();
        let _ = maps.create_map(12, Dimension::OVERWORLD, 128, -64, 3);
        let mut item = ItemStack::new(1, &Item::FILLED_MAP);
        item.set_data_component(MapIdImpl { id: 12 });
        item.set_data_component(MapPostProcessingImpl::SCALE);

        process_map_post_processing(&mut item, &maps, || 13);

        assert_eq!(item.get_data_component::<MapIdImpl>().unwrap().id, 13);
        assert!(item.get_data_component::<MapPostProcessingImpl>().is_none());
        assert_eq!(maps.get_map(12).unwrap().lock().unwrap().scale, 3);
        assert_eq!(maps.get_map(13).unwrap().lock().unwrap().scale, 4);
    }

    #[test]
    fn locking_a_crafted_map_copies_its_data_without_mutating_source() {
        let maps = MapManager::new();
        let source = maps.create_map(20, Dimension::OVERWORLD, 4, 8, 2);
        {
            let mut source = source.lock().unwrap();
            source.colors[9] = 41;
            source.decorations.push(MapDecoration {
                icon_type: 1,
                x: 2,
                z: -3,
                direction: 4,
                display_name: Some("marker".to_string()),
            });
        }
        let mut item = ItemStack::new(1, &Item::FILLED_MAP);
        item.set_data_component(MapIdImpl { id: 20 });
        item.set_data_component(MapPostProcessingImpl::LOCK);

        process_map_post_processing(&mut item, &maps, || 21);

        assert_eq!(item.get_data_component::<MapIdImpl>().unwrap().id, 21);
        let source = maps.get_map(20).unwrap();
        let source = source.lock().unwrap();
        assert!(!source.locked);
        let locked = maps.get_map(21).unwrap();
        let locked = locked.lock().unwrap();
        assert!(locked.locked);
        assert_eq!(locked.scale, source.scale);
        assert_eq!(locked.colors[9], 41);
        assert_eq!(locked.decorations.len(), 1);
    }
}
