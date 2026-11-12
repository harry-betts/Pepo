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
        }
    }

    pub fn set_color(&mut self, x: usize, z: usize, color: u8) {
        if x < 128 && z < 128 {
            let idx = z * 128 + x;
            if self.colors[idx] != color {
                self.colors[idx] = color;
                self.dirty = true;
            }
        }
    }

    pub fn update(&mut self, player: &Player) {
        let world = player.world();
        let scale = 1 << self.scale;
        let center_x = self.center_x;
        let center_z = self.center_z;

        let player_pos = player.position();
        let player_x = player_pos.x as i32;
        let player_z = player_pos.z as i32;

        let start_img_x = ((player_x - center_x) / scale + 64).clamp(0, 127) as usize;
        let start_img_z = ((player_z - center_z) / scale + 64).clamp(0, 127) as usize;

        let radius = 16;
        let (range_x, range_z) = if self.fully_updated {
            (
                (start_img_x.saturating_sub(radius))..(start_img_x + radius).min(128),
                (start_img_z.saturating_sub(radius))..(start_img_z + radius).min(128),
            )
        } else {
            self.fully_updated = true;
            (0..128, 0..128)
        };

        for img_x in range_x {
            let mut prev_y = -1;
            for img_z in range_z.clone() {
                let world_x = (img_x as i32 - 64) * scale + center_x;
                let world_z = (img_z as i32 - 64) * scale + center_z;

                let top_y = world.get_top_block(Vector2::new(world_x, world_z));
                let block = world.get_block(&BlockPos::new(world_x, top_y, world_z));

                let color_base = block.map_color;

                let mut brightness = 2; // Normal
                if prev_y != -1 {
                    if top_y > prev_y {
                        brightness = 3; // High
                    } else if top_y < prev_y {
                        brightness = 1; // Low
                    }
                }
                prev_y = top_y;

                let color = color_base * 4 + brightness;
                self.set_color(img_x, img_z, color);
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
