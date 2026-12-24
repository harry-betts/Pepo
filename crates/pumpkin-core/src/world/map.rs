use crate::entity::player::Player;
use dashmap::{DashMap, DashSet};
use pumpkin_data::Block;
use pumpkin_data::data_component::DataComponent;
use pumpkin_data::data_component_impl::{MapIdImpl, MapPostProcessing, MapPostProcessingImpl};
use pumpkin_data::dimension::Dimension;
use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_util::math::{position::BlockPos, vector2::Vector2};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use uuid::Uuid;

/// Reads one saved map, `None` when the file is not a map this server can hold.
pub(crate) type MapReader = fn(&Path) -> Option<MapData>;

/// Ids without a file that are remembered, so that they are not looked for again.
const MAX_MISSING_IDS: usize = 4096;

/// The maps in use. Like vanilla, a saved map is read when it is first asked for.
pub struct MapManager {
    pub maps: DashMap<i32, Arc<Mutex<MapData>>>,
    /// The folder of the saved maps and how to read them.
    source: OnceLock<(PathBuf, MapReader)>,
    missing: DashSet<i32>,
    /// Maps asked for since the last save.
    used: DashSet<i32>,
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
            source: OnceLock::new(),
            missing: DashSet::new(),
            used: DashSet::new(),
        }
    }

    pub(crate) fn set_source(&self, folder: PathBuf, reader: MapReader) {
        let _ = self.source.set((folder, reader));
    }

    /// Looks again for maps that had no file, after more of them became readable.
    pub(crate) fn forget_missing(&self) {
        self.missing.clear();
    }

    #[must_use]
    pub fn get_map(&self, id: i32) -> Option<Arc<Mutex<MapData>>> {
        self.used.insert(id);
        if let Some(map) = self.maps.get(&id) {
            return Some(map.clone());
        }
        let (folder, reader) = self.source.get()?;
        if self.missing.contains(&id) {
            return None;
        }
        let path = folder.join(format!("{id}.dat"));
        if !path.is_file() {
            if self.missing.len() >= MAX_MISSING_IDS {
                self.missing.clear();
            }
            self.missing.insert(id);
            return None;
        }
        let map = reader(&path)?;
        Some(
            self.maps
                .entry(id)
                .or_insert_with(|| Arc::new(Mutex::new(map)))
                .clone(),
        )
    }

    /// Drops the maps that are saved as they are and were not asked for since the last call.
    /// They are read again when needed.
    pub(crate) fn unload_unused(&self, is_saved: impl Fn(&MapData) -> bool) {
        if self.source.get().is_none() {
            return;
        }
        self.maps.retain(|id, map| {
            self.used.remove(id).is_some()
                || Arc::strong_count(map) > 1
                || map.try_lock().map_or(true, |map| !is_saved(&map))
        });
        self.used.clear();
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
        self.used.insert(id);
        self.missing.remove(&id);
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
            let mut locked_map = MapData::new(dimension, center_x, center_z, map_data.scale);
            locked_map.locked = true;
            locked_map.fully_updated = map_data.fully_updated;
            locked_map.colors.clone_from(&map_data.colors);
            locked_map.decorations.clone_from(&map_data.decorations);
            // vanilla `MapItemSavedData.locked` copies the banner markers (not the frame markers)
            locked_map
                .banner_markers
                .clone_from(&map_data.banner_markers);
            drop(map_data);
            maps.used.insert(new_id);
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
    pub fully_updated: bool,
    /// Vanilla `carriedByPlayers`: the per-player update state (dirty colours, dirty decorations, update counters).
    pub holders: HashMap<Uuid, HoldingPlayer>,
    /// Vanilla `frameMarkers`: frame id (`frame-x,y,z` of the cell) -> the frame there.
    pub frame_markers: HashMap<String, MapFrameMarker>,
    /// Vanilla `bannerMarkers`: the banners a map was used on, in insertion order.
    pub banner_markers: Vec<MapBannerMarker>,
    /// The hash of what the map's file holds, `None` when it has none.
    pub(crate) saved: Option<u64>,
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
            fully_updated: false,
            holders: HashMap::new(),
            frame_markers: HashMap::new(),
            banner_markers: Vec::new(),
            saved: None,
        }
    }

    /// Vanilla `MapItemSavedData.createFresh`: the centre snaps to the map grid (cells of `128 << scale` blocks).
    #[must_use]
    pub fn snapped_center(x: f64, z: f64, scale: i8) -> (i32, i32) {
        let cell = 128 * (1 << scale.clamp(0, 4));
        let snap = |v: f64| (((v + 64.0) / f64::from(cell)).floor() as i32) * cell + cell / 2 - 64;
        (snap(x), snap(z))
    }

    /// Vanilla `MapItemSavedData.setColor` + `setColorsDirty`: every holder's patch rectangle grows.
    pub fn set_color(&mut self, x: usize, z: usize, color: u8) {
        if x < 128 && z < 128 {
            let idx = z * 128 + x;
            if self.colors[idx] != color {
                self.colors[idx] = color;
                for holder in self.holders.values_mut() {
                    holder.mark_colors_dirty(x, z);
                }
            }
        }
    }

    /// Vanilla `MapItemSavedData.setDecorationsDirty`: every holder resends the decorations.
    fn set_decorations_dirty(&mut self) {
        for holder in self.holders.values_mut() {
            holder.decorations_dirty = true;
        }
    }

    /// Vanilla `MapItemSavedData.getHoldingPlayer`: the holder state of `player`, created (all dirty) on first use.
    pub fn holder_mut(&mut self, player: Uuid, name: &str) -> &mut HoldingPlayer {
        self.holders
            .entry(player)
            .or_insert_with(|| HoldingPlayer::new(name))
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

    /// Vanilla `MapItemSavedData.addDecoration` for a non-player marker at world `(x, z)` with a rotation in degrees.
    /// A marker outside the map is not shown (vanilla `calculateDecorationLocationAndType` returns null for it).
    #[expect(
        clippy::too_many_arguments,
        reason = "the arguments are the ones the vanilla method takes"
    )]
    fn add_decoration(
        &mut self,
        icon_type: i32,
        key: String,
        display_name: Option<String>,
        x: f64,
        z: f64,
        rotation: f64,
        world_age: i64,
    ) -> bool {
        let scale = (1i32 << self.scale) as f32;
        let dx = (x - f64::from(self.center_x)) as f32 / scale;
        let dz = (z - f64::from(self.center_z)) as f32 / scale;
        if !(-63.0..=63.0).contains(&dx) || !(-63.0..=63.0).contains(&dz) {
            // vanilla `removeDecoration(key)`, which marks the decorations dirty even when nothing was removed
            self.remove_decoration(&key);
            return false;
        }
        let clamp = |f: f32| -> i8 { (f64::from(f * 2.0) + 0.5) as i32 as i8 };
        let rot = self.calculate_rotation(rotation, world_age);
        let decoration = MapDecoration {
            icon_type,
            x: clamp(dx),
            z: clamp(dz),
            direction: rot,
            display_name,
            key: Some(key),
        };
        self.put_decoration(decoration);
        true
    }

    /// Vanilla `decorations.put(key, decoration)`: an existing key keeps its position, the holders are told to resend
    /// only when the decoration differs from the previous one.
    fn put_decoration(&mut self, decoration: MapDecoration) {
        let index = self
            .decorations
            .iter()
            .position(|d| d.key == decoration.key);
        if let Some(i) = index {
            let existing = &mut self.decorations[i];
            let same = existing.icon_type == decoration.icon_type
                && existing.x == decoration.x
                && existing.z == decoration.z
                && existing.direction == decoration.direction
                && existing.display_name == decoration.display_name;
            *existing = decoration;
            if same {
                return;
            }
        } else {
            self.decorations.push(decoration);
        }
        self.set_decorations_dirty();
    }

    /// Vanilla `calculateRotation` for the nether spin (`rotation` is ignored there).
    fn calculate_rotation(&self, rotation: f64, world_age: i64) -> i8 {
        // a negative world age stands for vanilla's null level (markers restored from disk): no nether spin
        if self.dimension == Dimension::THE_NETHER && world_age >= 0 {
            let i = (world_age / 10) as i32;
            ((i.wrapping_mul(i)
                .wrapping_mul(34_187_121)
                .wrapping_add(i.wrapping_mul(121))
                >> 15)
                & 15) as i8
        } else {
            let d = if rotation < 0.0 {
                rotation - 8.0
            } else {
                rotation + 8.0
            };
            ((d * 16.0 / 360.0) as i32 & 15) as i8
        }
    }

    /// Vanilla `tickCarriedBy` for the player's own marker (key = player name, type `player` or `player_off_map`, none
    /// when the player is more than 320 map pixels away).
    pub fn put_player_decoration(&mut self, name: &str, x: f64, z: f64, yaw: f64, world_age: i64) {
        let scale = (1i32 << self.scale) as f32;
        let dx = (x - f64::from(self.center_x)) as f32 / scale;
        let dz = (z - f64::from(self.center_z)) as f32 / scale;
        let clamp = |f: f32| -> i8 {
            if f <= -63.0 {
                -128
            } else if f >= 63.0 {
                127
            } else {
                (f64::from(f * 2.0) + 0.5) as i32 as i8
            }
        };
        let inside = (-63.0..=63.0).contains(&dx) && (-63.0..=63.0).contains(&dz);
        let icon_type = if inside {
            pumpkin_data::map_decoration::MapDecorationType::PLAYER.id as i32
        } else if dx.abs() < 320.0 && dz.abs() < 320.0 {
            pumpkin_data::map_decoration::MapDecorationType::PLAYER_OFF_MAP.id as i32
        } else {
            self.remove_decoration(name);
            return;
        };
        let direction = self.calculate_rotation(yaw, world_age);
        self.put_decoration(MapDecoration {
            icon_type,
            x: clamp(dx),
            z: clamp(dz),
            direction,
            display_name: None,
            key: Some(name.to_string()),
        });
    }

    /// Vanilla `tickCarriedBy` item-frame branch: the frame marker (`frame-<entity id>`) at the frame's cell, rotated by the
    /// frame's horizontal direction (`get2DDataValue() * 90`, -90 for up/down).
    pub fn tick_frame_marker(
        &mut self,
        pos: &BlockPos,
        entity_id: i32,
        rotation_degrees: i32,
        world_age: i64,
    ) {
        let frame_id = MapFrameMarker::frame_id(pos);
        if let Some(existing) = self.frame_markers.get(&frame_id).copied()
            && existing.entity_id != entity_id
        {
            self.remove_decoration(&format!("frame-{}", existing.entity_id));
        }
        self.add_decoration(
            pumpkin_data::map_decoration::MapDecorationType::FRAME.id as i32,
            format!("frame-{entity_id}"),
            None,
            f64::from(pos.0.x),
            f64::from(pos.0.z),
            f64::from(rotation_degrees),
            world_age,
        );
        self.frame_markers.insert(
            frame_id,
            MapFrameMarker {
                pos: *pos,
                rotation: rotation_degrees,
                entity_id,
            },
        );
    }

    /// Vanilla `MapItemSavedData.removedFromFrame`.
    pub fn removed_from_frame(&mut self, pos: &BlockPos, entity_id: i32) {
        self.remove_decoration(&format!("frame-{entity_id}"));
        self.frame_markers.remove(&MapFrameMarker::frame_id(pos));
    }

    /// Vanilla load constructor: a saved banner marker and its decoration.
    pub fn restore_banner_marker(&mut self, marker: MapBannerMarker) {
        let (x, z) = (f64::from(marker.pos.0.x), f64::from(marker.pos.0.z));
        self.add_banner_decoration(&marker, x, z, -1);
        self.banner_markers.retain(|m| m.key() != marker.key());
        self.banner_markers.push(marker);
    }

    /// Vanilla load constructor: a saved frame marker and its decoration.
    pub fn restore_frame_marker(&mut self, marker: MapFrameMarker) {
        self.add_decoration(
            pumpkin_data::map_decoration::MapDecorationType::FRAME.id as i32,
            format!("frame-{}", marker.entity_id),
            None,
            f64::from(marker.pos.0.x),
            f64::from(marker.pos.0.z),
            f64::from(marker.rotation),
            -1,
        );
        self.frame_markers
            .insert(MapFrameMarker::frame_id(&marker.pos), marker);
    }

    /// Vanilla `tickCarriedBy` holder bookkeeping: `gone(id)` is true for a holder that no longer carries the map (or
    /// left); that holder and its marker (named like the player) are removed. Not applied for the item-frame case.
    pub fn retain_holders(&mut self, mut gone: impl FnMut(Uuid) -> bool) {
        let ids: Vec<Uuid> = self.holders.keys().copied().collect();
        for id in ids {
            if gone(id)
                && let Some(holder) = self.holders.remove(&id)
            {
                self.remove_decoration(&holder.name);
            }
        }
    }

    fn add_banner_decoration(&mut self, marker: &MapBannerMarker, x: f64, z: f64, world_age: i64) {
        self.add_decoration(
            marker.decoration_type_id(),
            marker.key(),
            marker.name.clone(),
            x,
            z,
            180.0,
            world_age,
        );
    }

    /// Vanilla `MapItemSavedData.tickCarriedBy`: the markers of the held item's `map_decorations` component that the map
    /// does not show yet are added.
    pub fn add_component_decorations(
        &mut self,
        component: &pumpkin_data::data_component_impl::MapDecorationsImpl,
        world_age: i64,
    ) {
        for (key, entry) in &component.decorations {
            if self
                .decorations
                .iter()
                .any(|d| d.key.as_deref() == Some(key.as_str()))
            {
                continue;
            }
            self.add_decoration(
                entry.decoration_type as i32,
                key.clone(),
                None,
                entry.x,
                entry.z,
                f64::from(entry.rotation),
                world_age,
            );
        }
    }

    fn remove_decoration(&mut self, key: &str) {
        self.decorations.retain(|d| d.key.as_deref() != Some(key));
        // vanilla `MapItemSavedData.removeDecoration` always calls `setDecorationsDirty`
        self.set_decorations_dirty();
    }

    /// Vanilla `MapItemSavedData.toggleBanner`: a banner inside the map gets a marker, a banner that already has the
    /// same marker loses it.
    pub fn toggle_banner(&mut self, world: &Arc<crate::world::World>, pos: &BlockPos) -> bool {
        let x = f64::from(pos.0.x) + 0.5;
        let z = f64::from(pos.0.z) + 0.5;
        let scale = f64::from(1i32 << self.scale);
        let dx = (x - f64::from(self.center_x)) / scale;
        let dz = (z - f64::from(self.center_z)) / scale;
        if !(-63.0..=63.0).contains(&dx) || !(-63.0..=63.0).contains(&dz) {
            return false;
        }
        let Some(marker) = MapBannerMarker::from_world(world, pos) else {
            return false;
        };
        if let Some(i) = self.banner_markers.iter().position(|m| *m == marker) {
            self.banner_markers.remove(i);
            self.remove_decoration(&marker.key());
            return true;
        }
        // vanilla `isTrackedCountOverLimit(256)` counts only the decorations whose type tracks its count
        if self.decorations.len() >= 256 {
            return false;
        }
        self.banner_markers.retain(|m| m.key() != marker.key());
        self.banner_markers.push(marker.clone());
        self.add_banner_decoration(&marker, x, z, world.get_world_age());
        true
    }

    /// Vanilla `MapItemSavedData.checkBanners`: a marker whose banner changed or vanished is removed.
    fn check_banners(&mut self, world: &Arc<crate::world::World>, x: i32, z: i32) {
        let mut gone = Vec::new();
        for marker in &self.banner_markers {
            if marker.pos.0.x == x
                && marker.pos.0.z == z
                && MapBannerMarker::from_world(world, &marker.pos).as_ref() != Some(marker)
            {
                gone.push(marker.key());
            }
        }
        for key in gone {
            self.banner_markers.retain(|m| m.key() != key);
            self.remove_decoration(&key);
        }
    }

    /// Vanilla `MapItem.update`: each call rescans the columns `x` with `x & 15 == step & 15` around the holder (plus the
    /// column after one that changed), colouring by the dominant map colour and shading by the height slope
    /// (land) or the fluid depth (water).
    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    pub fn update(&mut self, player: &Player) {
        let holder_step = {
            let holder = self.holder_mut(player.gameprofile.id, &player.gameprofile.name);
            holder.step = holder.step.wrapping_add(1);
            holder.step
        };
        #[expect(
            clippy::items_after_statements,
            reason = "the helper sits next to its only use"
        )]
        const WATER: u8 = 12;
        let world = player.world();
        let scale = 1i32 << self.scale.clamp(0, 4);
        let (center_x, center_z) = (self.center_x, self.center_z);
        let player_pos = player.position();
        let px = (player_pos.x - f64::from(center_x)).floor() as i32 / scale + 64;
        let pz = (player_pos.z - f64::from(center_z)).floor() as i32 / scale + 64;
        let radius = 128 / scale;
        let step = holder_step as i32;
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
                let check_markers = !self.banner_markers.is_empty();
                let mut colors: Vec<(u8, i32)> = Vec::with_capacity(2);
                for sx in 0..scale {
                    for sz in 0..scale {
                        let (bx, bz) = (world_x + sx, world_z + sz);
                        if check_markers {
                            self.check_banners(&world, bx, bz);
                        }
                        let mut h = world.get_heightmap_height(
                            pumpkin_world::chunk::ChunkHeightmapType::WorldSurface,
                            bx,
                            bz,
                        ) + 1;

                        let color = if h <= min_y {
                            11 // bedrock (stone)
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
                                // vanilla `getCorrectStateForFluidBlock`: a block with a fluid whose top face is not sturdy is
                                // coloured as that fluid (water for waterlogged and aquatic blocks; lava keeps `FIRE`)
                                if state.id.to_block() != &Block::LAVA
                                    && !state.is_side_solid(pumpkin_data::BlockDirection::Up)
                                {
                                    block_color = WATER;
                                }
                            }
                            block_color
                        };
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
                    if d < 0.5 { 2 } else { u8::from(d <= 0.9) }
                } else {
                    let d = (height_sum - previous_height) * 4.0 / f64::from(scale + 4)
                        + (parity - 0.5) * 0.4;
                    if d > 0.6 { 2 } else { u8::from(d >= -0.6) }
                };
                previous_height = height_sum;
                if holder_step <= 24 && z == 0 && crate::parity_trace() {
                    crate::trace_line(format_args!(
                        "[PARITY_TRACE map] step={} x={x} z0 color={map_color} bright={brightness} h={height_sum} fluid={fluid_depth} block={} center=({center_x},{center_z}) p=({px},{pz}) y={min_y}",
                        holder_step,
                        world
                            .get_block(&BlockPos::new(world_x, height_sum as i32, world_z))
                            .name
                    ));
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

/// Vanilla `MapItemSavedData.HoldingPlayer`: what one player still has to be sent about one map.
pub struct HoldingPlayer {
    /// The player's name (the key of the player's own marker).
    pub name: String,
    /// Vanilla `step`: selects the columns rescanned by the next `MapItem.update`.
    pub step: u32,
    dirty_data: bool,
    /// (min x, min z, max x, max z), inclusive, valid while `dirty_data`.
    dirty_rect: (usize, usize, usize, usize),
    pub decorations_dirty: bool,
    /// Vanilla `tick`: incremented on every update call while the decorations are dirty, they go out when its value before
    /// the increment is a multiple of 5.
    tick: u32,
}

impl HoldingPlayer {
    /// A new holder gets the whole map and the decorations.
    #[must_use]
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            step: 0,
            dirty_data: true,
            dirty_rect: (0, 0, 127, 127),
            decorations_dirty: true,
            tick: 0,
        }
    }

    fn mark_colors_dirty(&mut self, x: usize, z: usize) {
        if self.dirty_data {
            let (x0, z0, x1, z1) = self.dirty_rect;
            self.dirty_rect = (x0.min(x), z0.min(z), x1.max(x), z1.max(z));
        } else {
            self.dirty_data = true;
            self.dirty_rect = (x, z, x, z);
        }
    }

    /// Vanilla `nextUpdatePacket`, colour part: the rectangle to send, once.
    pub const fn take_patch(&mut self) -> Option<(usize, usize, usize, usize)> {
        if self.dirty_data {
            self.dirty_data = false;
            Some(self.dirty_rect)
        } else {
            None
        }
    }

    /// Vanilla `nextUpdatePacket`, decoration part (`dirtyDecorations && tick++ % 5 == 0`, post-increment: a new holder gets
    /// the decorations in its first packet): whether the decorations go out now.
    pub const fn take_decorations(&mut self) -> bool {
        if !self.decorations_dirty {
            return false;
        }
        let old = self.tick;
        self.tick = self.tick.wrapping_add(1);
        if old.is_multiple_of(5) {
            self.decorations_dirty = false;
            true
        } else {
            false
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
    /// Vanilla decoration id (`MapItemSavedData.decorations` key), set for banner markers (`banner-x,y,z`).
    pub key: Option<String>,
}

/// Vanilla `MapFrame`: an item frame that showed the map.
#[derive(Clone, Copy)]
pub struct MapFrameMarker {
    pub pos: BlockPos,
    /// Degrees.
    pub rotation: i32,
    pub entity_id: i32,
}

impl MapFrameMarker {
    #[must_use]
    pub fn frame_id(pos: &BlockPos) -> String {
        format!("frame-{},{},{}", pos.0.x, pos.0.y, pos.0.z)
    }
}

/// Vanilla `MapBanner`: a banner a map was used on (position, base colour as dye id, custom name).
#[derive(Clone, PartialEq, Eq)]
pub struct MapBannerMarker {
    pub pos: BlockPos,
    pub color: u8,
    pub name: Option<String>,
}

impl MapBannerMarker {
    /// Vanilla `MapBanner.fromWorld`: only a banner block entity gives a marker.
    pub fn from_world(world: &Arc<crate::world::World>, pos: &BlockPos) -> Option<Self> {
        let block = world.get_block(pos);
        let color = crate::block::entities::banner::banner_base_color_from_block_name(block.name)?;
        let entity = world.get_block_entity(pos)?;
        let banner = entity
            .as_any()
            .downcast_ref::<crate::block::entities::banner::BannerBlockEntity>()?;
        let name = banner
            .custom_name
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        Some(Self {
            pos: *pos,
            color: color.id(),
            name,
        })
    }

    #[must_use]
    pub fn key(&self) -> String {
        format!("banner-{},{},{}", self.pos.0.x, self.pos.0.y, self.pos.0.z)
    }

    /// Vanilla `MapBanner.getDecoration`: `MapDecorationTypes.<COLOR>_BANNER` (ids 10..25 follow the dye order).
    #[must_use]
    pub fn decoration_type_id(&self) -> i32 {
        pumpkin_data::map_decoration::MapDecorationType::BANNER_WHITE.id as i32
            + i32::from(self.color)
    }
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
                key: None,
            });
        };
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
