use std::sync::Arc;

use pumpkin_data::{Mirror, Rotation};
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_util::{
    HeightMap,
    math::{block_box::BlockBox, position::BlockPos, vector3::Vector3},
    random::{RandomGenerator, RandomImpl, hash_block_pos, legacy_rand::LegacyRand},
};

use crate::{
    ProtoChunk,
    generation::{
        positions::chunk_pos::{get_center_x, get_center_z, start_block_x, start_block_z},
        structure::{
            piece::StructurePieceType,
            structures::{
                StructureGenerator, StructureGeneratorContext, StructurePiece, StructurePieceBase,
                StructurePiecesCollector, StructurePosition, WorldPortalExt,
            },
            template::{BlockStateResolver, StructureTemplate, get_template},
        },
    },
};

const NUMBER_OF_BLOCKS_ALLOWED_IN_WORLD_GEN_REGION: i32 = 32;
pub const PIVOT: Vector3<i32> = Vector3::new(4, 0, 15);

const STRUCTURE_LOCATION_BEACHED: &[&str] = &[
    "shipwreck/with_mast",
    "shipwreck/sideways_full",
    "shipwreck/sideways_fronthalf",
    "shipwreck/sideways_backhalf",
    "shipwreck/rightsideup_full",
    "shipwreck/rightsideup_fronthalf",
    "shipwreck/rightsideup_backhalf",
    "shipwreck/with_mast_degraded",
    "shipwreck/rightsideup_full_degraded",
    "shipwreck/rightsideup_fronthalf_degraded",
    "shipwreck/rightsideup_backhalf_degraded",
];

const STRUCTURE_LOCATION_OCEAN: &[&str] = &[
    "shipwreck/with_mast",
    "shipwreck/upsidedown_full",
    "shipwreck/upsidedown_fronthalf",
    "shipwreck/upsidedown_backhalf",
    "shipwreck/sideways_full",
    "shipwreck/sideways_fronthalf",
    "shipwreck/sideways_backhalf",
    "shipwreck/rightsideup_full",
    "shipwreck/rightsideup_fronthalf",
    "shipwreck/rightsideup_backhalf",
    "shipwreck/with_mast_degraded",
    "shipwreck/upsidedown_full_degraded",
    "shipwreck/upsidedown_fronthalf_degraded",
    "shipwreck/upsidedown_backhalf_degraded",
    "shipwreck/sideways_full_degraded",
    "shipwreck/sideways_fronthalf_degraded",
    "shipwreck/sideways_backhalf_degraded",
    "shipwreck/rightsideup_full_degraded",
    "shipwreck/rightsideup_fronthalf_degraded",
    "shipwreck/rightsideup_backhalf_degraded",
];

const MARKERS_TO_LOOT: &[(&str, &str)] = &[
    ("map_chest", "minecraft:chests/shipwreck_map"),
    ("treasure_chest", "minecraft:chests/shipwreck_treasure"),
    ("supply_chest", "minecraft:chests/shipwreck_supply"),
];

pub struct ShipwreckGenerator {
    pub is_beached: bool,
}

impl StructureGenerator for ShipwreckGenerator {
    fn get_structure_position(
        &self,
        mut context: StructureGeneratorContext<'_>,
    ) -> Option<StructurePosition> {
        let center_x = get_center_x(context.chunk_x);
        let center_z = get_center_z(context.chunk_z);

        // vanilla `onTopOfChunkCenter` = `getFirstOccupiedHeight` = the heightmap height - 1 (`estimate_height` is the
        // heightmap height); the y picks the biome cell of the biome check
        let center_y = if self.is_beached {
            context
                .height_sampler
                .as_deref_mut()
                .map_or(64, |s| s.estimate_height(center_x, center_z) - 1)
        } else {
            context
                .height_sampler
                .as_deref_mut()
                .map_or(context.sea_level, |s| {
                    s.estimate_ocean_floor_height(center_x, center_z)
                })
        };

        let rotation_idx = context.random.next_bounded_i32(4) as u8;
        let rotation = Rotation::from_index(rotation_idx);

        let start_x = start_block_x(context.chunk_x);
        let start_z = start_block_z(context.chunk_z);
        let position = Vector3::new(start_x, 90, start_z);

        let pool = if self.is_beached {
            STRUCTURE_LOCATION_BEACHED
        } else {
            STRUCTURE_LOCATION_OCEAN
        };
        let template_idx = context.random.next_bounded_i32(pool.len() as i32) as usize;
        let template_name = pool[template_idx];
        let template = get_template(template_name)?;

        let mut piece = ShipwreckPiece::new(template, position, rotation, self.is_beached);

        if piece.is_too_big_to_fit_in_world_gen_region() {
            let bb = piece.piece.bounding_box;
            let (x_span, z_span) = (bb.max.x - bb.min.x + 1, bb.max.z - bb.min.z + 1);
            // vanilla `Structure.getCornerHeights(x, width, z, depth)`: `getFirstOccupiedHeight` (WORLD_SURFACE_WG
            // height - 1) at (x, z), (x, z + depth), (x + width, z), (x + width, z + depth)
            let mut corners = |x: i32, width: i32, z: i32, depth: i32| {
                context.height_sampler.as_deref_mut().map(|sampler| {
                    [
                        sampler.estimate_height(x, z) - 1,
                        sampler.estimate_height(x, z + depth) - 1,
                        sampler.estimate_height(x + width, z) - 1,
                        sampler.estimate_height(x + width, z + depth) - 1,
                    ]
                })
            };
            let height = if self.is_beached {
                // vanilla calls `getLowestY(context, minX, xSpan, minZ, zSpan)`, whose parameters are
                // (x, z, width, depth): the corners are taken at x = minX, z = xSpan, width = minZ, depth = zSpan
                let min_y = corners(bb.min.x, bb.min.z, x_span, z_span)
                    .map_or(64, |c| c[0].min(c[1]).min(c[2].min(c[3])));
                piece.calculate_beached_position(min_y, &mut context.random)
            } else {
                // `getMeanFirstOccupiedHeight(context, minX, xSpan, minZ, zSpan)`
                corners(bb.min.x, x_span, bb.min.z, z_span)
                    .map_or(context.sea_level, |c| (c[0] + c[1] + c[2] + c[3]) / 4)
            };

            piece.adjust_position_height(height);
        }

        let mut collector = StructurePiecesCollector::default();
        collector.add_piece(Box::new(piece));

        Some(StructurePosition {
            start_pos: BlockPos::new(center_x, center_y, center_z),
            collector: Arc::new(collector.into()),
        })
    }
}

pub struct ShipwreckPiece {
    pub(crate) piece: StructurePiece,
    pub(crate) template: Arc<StructureTemplate>,
    pub(crate) rotation: Rotation,
    pub(crate) template_position: Vector3<i32>,
    pub(crate) is_beached: bool,
    pub(crate) height_adjusted: bool,
}

impl ShipwreckPiece {
    #[must_use]
    pub fn new(
        template: Arc<StructureTemplate>,
        position: Vector3<i32>,
        rotation: Rotation,
        is_beached: bool,
    ) -> Self {
        let bounding_box = StructureTemplate::get_bounding_box_static(
            position,
            rotation,
            PIVOT,
            Mirror::None,
            template.size,
        );

        Self {
            piece: StructurePiece::new(StructurePieceType::Shipwreck, bounding_box, 0),
            template,
            rotation,
            template_position: position,
            is_beached,
            height_adjusted: false,
        }
    }

    #[must_use]
    pub fn is_too_big_to_fit_in_world_gen_region(&self) -> bool {
        self.template.size.x > NUMBER_OF_BLOCKS_ALLOWED_IN_WORLD_GEN_REGION
            || self.template.size.y > NUMBER_OF_BLOCKS_ALLOWED_IN_WORLD_GEN_REGION
    }

    #[must_use]
    pub fn calculate_beached_position(&self, min_y: i32, random: &mut RandomGenerator) -> i32 {
        min_y - self.template.size.y / 2 - random.next_bounded_i32(3)
    }

    pub fn adjust_position_height(&mut self, new_height: i32) {
        self.height_adjusted = true;
        self.template_position.y = new_height;
        self.piece.bounding_box = StructureTemplate::get_bounding_box_static(
            self.template_position,
            self.rotation,
            PIVOT,
            Mirror::None,
            self.template.size,
        );
    }

    fn handle_data_marker(
        marker_id: &str,
        position: Vector3<i32>,
        chunk: &mut ProtoChunk,
        chunk_box: &BlockBox,
        random: &mut RandomGenerator,
    ) {
        let Some((_, loot_table)) = MARKERS_TO_LOOT.iter().find(|(k, _)| *k == marker_id) else {
            return;
        };

        let chest_pos = Vector3::new(position.x, position.y - 1, position.z);
        if !chunk_box.contains_pos(&chest_pos) {
            return;
        }

        if let Some(existing) = chunk.pending_block_entities.iter_mut().find(|nbt| {
            nbt.get_int("x") == Some(chest_pos.x)
                && nbt.get_int("y") == Some(chest_pos.y)
                && nbt.get_int("z") == Some(chest_pos.z)
        }) {
            existing.put_string("LootTable", (*loot_table).to_string());
            // vanilla `RandomizableContainer.setBlockEntityLootTable(level, random, pos.below(), table)`: the seed is the
            // next `nextLong` of the piece's shared random (one draw per marker whose chest block entity exists)
            existing.put_long("LootTableSeed", random.next_i64());
        } else {
            let mut chest_nbt = NbtCompound::new();
            chest_nbt.put_string("id", "minecraft:chest".to_string());
            chest_nbt.put_int("x", chest_pos.x);
            chest_nbt.put_int("y", chest_pos.y);
            chest_nbt.put_int("z", chest_pos.z);
            chest_nbt.put_string("LootTable", (*loot_table).to_string());
            let mut rng =
                LegacyRand::from_seed(hash_block_pos(chest_pos.x, chest_pos.y, chest_pos.z) as u64);
            chest_nbt.put_long("LootTableSeed", rng.next_i64());
            chunk.add_block_entity(chest_nbt);
        }
    }
}

impl StructurePieceBase for ShipwreckPiece {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn get_structure_piece(&self) -> &StructurePiece {
        &self.piece
    }

    fn get_structure_piece_mut(&mut self) -> &mut StructurePiece {
        &mut self.piece
    }

    fn place(
        &mut self,
        chunk: &mut ProtoChunk,
        _block_registry: &dyn WorldPortalExt,
        random: &mut RandomGenerator,
        seed: i64,
        chunk_box: &BlockBox,
    ) {
        let canonical = chunk.pristine_heights.is_some();
        self.adjust_height_once(seed, canonical, random, |heightmap, x, z| {
            chunk.get_top_y(heightmap, x, z)
        });
        let (placed, mut flowing, sources) = self.place_blocks(chunk, random, chunk_box);
        Self::flowing_water_pass(&mut flowing, &sources, |pos, write| match write {
            Some(state) => {
                chunk.set_block_state(pos.x, pos.y, pos.z, state);
                None
            }
            None => chunk_box
                .contains_pos(pos)
                .then(|| chunk.get_block_state(pos)),
        });
        // Vanilla `StructureTemplate.updateShapeAtEdge` (shipwreck settings do not set `knownShape`).
        crate::generation::structure::template::shape::update_shapes_after_placement(
            chunk, &placed, chunk_box,
        );
        self.place_markers(chunk, random, chunk_box);
    }

    fn place_in_region(
        &mut self,
        cache: &mut dyn crate::generation::proto_chunk::GenerationCache,
        _block_registry: &dyn WorldPortalExt,
        random: &mut RandomGenerator,
        seed: i64,
        chunk_box: &BlockBox,
    ) -> bool {
        let canonical = cache.get_center_chunk().pristine_heights.is_some();
        self.adjust_height_once(seed, canonical, random, |heightmap, x, z| {
            crate::generation::proto_chunk::GenerationCache::get_top_y(&*cache, heightmap, x, z)
        });
        let (placed, mut flowing, sources) =
            self.place_blocks(cache.get_center_chunk_mut(), random, chunk_box);
        // vanilla reads the neighbours of the flowing-water second pass through the region, across chunk borders
        Self::flowing_water_pass(&mut flowing, &sources, |pos, write| match write {
            Some(state) => {
                cache.set_block_state(pos, state);
                None
            }
            None => {
                Some(crate::generation::proto_chunk::GenerationCache::get_block_state(&*cache, pos))
            }
        });
        // the shape pass reads and updates the neighbours across the chunk border, as vanilla's `WorldGenRegion` does
        crate::generation::structure::template::shape::update_shapes_in_region(cache, &placed);
        self.place_markers(cache.get_center_chunk_mut(), random, chunk_box);
        true
    }
}

impl ShipwreckPiece {
    /// Vanilla `ShipwreckPiece.postProcess` height pass, run by the first chunk that places the piece: the mean (ocean) or
    /// lowest (beached) `getHeight` over the UNROTATED template footprint from `templatePosition`. B108: the footprint
    /// reaches into the next chunk (templates are up to 28 long), and vanilla reads it through the `WorldGenRegion`;
    /// reading the centre chunk's heightmap with wrapped coordinates gave another y, so another palette (wood type).
    fn adjust_height_once(
        &mut self,
        seed: i64,
        canonical: bool,
        random: &mut RandomGenerator,
        height: impl Fn(&HeightMap, i32, i32) -> i32,
    ) {
        if self.height_adjusted || self.is_too_big_to_fit_in_world_gen_region() {
            return;
        }
        let heightmap_type = if self.is_beached {
            HeightMap::WorldSurfaceWg
        } else {
            HeightMap::OceanFloorWg
        };

        let template_size = self.template.size;
        let base_size = template_size.x * template_size.z;

        let (mean, min_y) = if base_size == 0 {
            let h = height(
                &heightmap_type,
                self.template_position.x,
                self.template_position.z,
            );
            (h, h)
        } else {
            let mut min_y = i32::MAX;
            let mut total = 0;
            for x in self.template_position.x..self.template_position.x + template_size.x {
                for z in self.template_position.z..self.template_position.z + template_size.z {
                    let h = height(&heightmap_type, x, z);
                    total += h;
                    min_y = min_y.min(h);
                }
            }
            (total / base_size, min_y)
        };

        let target_y = if self.is_beached {
            // the draw belongs to the first chunk that places the piece, which depends on thread timing (vanilla saves
            // heights 2 apart for the same wreck depending on the chunk generated first): the stream of the piece's
            // lowest x / z chunk stands in for it, the one a world generated in ascending order places first
            // (a single placement, `/place structure`, has no first chunk to agree on: it uses the draw it is given, as vanilla does)
            if canonical {
                let corner = self.piece.bounding_box.min;
                let first_chunk = BlockBox::new(corner.x, 0, corner.z, corner.x, 0, corner.z);
                let mut piece_random = super::canonical_random(seed, &first_chunk, 0x7368_6970);
                self.calculate_beached_position(min_y, &mut piece_random)
            } else {
                self.calculate_beached_position(min_y, random)
            }
        } else {
            mean
        };

        self.adjust_position_height(target_y);
    }

    #[expect(clippy::too_many_lines)]
    #[expect(clippy::type_complexity, reason = "a one-off tuple of this algorithm")]
    #[expect(
        clippy::needless_pass_by_ref_mut,
        reason = "the signature matches its siblings"
    )]
    fn place_blocks(
        &mut self,
        chunk: &mut ProtoChunk,
        random: &mut RandomGenerator,
        chunk_box: &BlockBox,
    ) -> (
        std::collections::HashSet<(i32, i32, i32)>,
        Vec<Vector3<i32>>,
        std::collections::HashSet<(i32, i32, i32)>,
    ) {
        // Place non-marker blocks
        let box_limit = self.piece.bounding_box;
        let mut placed = std::collections::HashSet::new();
        let mut flowing_liquids: Vec<Vector3<i32>> = Vec::new();
        let mut source_positions: std::collections::HashSet<(i32, i32, i32)> =
            std::collections::HashSet::new();
        // vanilla `StructurePlaceSettings.getRandomPalette`: every shipwreck template has eight palettes (one per wood
        // type), picked by `nextInt(n)` of a random seeded with `Mth.getSeed(templatePosition)`
        let palettes = self.template.palettes();
        let palette_index = if palettes.len() > 1 {
            LegacyRand::from_seed(hash_block_pos(
                self.template_position.x,
                self.template_position.y,
                self.template_position.z,
            ) as u64)
            .next_bounded_i32(palettes.len() as i32) as usize
        } else {
            0
        };
        let chosen: Vec<(
            Vector3<i32>,
            &crate::generation::structure::template::PaletteEntry,
            Option<&NbtCompound>,
        )> = if palettes.len() > 1 {
            palettes[palette_index]
                .blocks()
                .iter()
                .map(|b| (b.pos, &b.state, b.nbt.as_ref()))
                .collect()
        } else {
            self.template
                .blocks
                .iter()
                .map(|b| {
                    (
                        b.pos,
                        &self.template.palette[b.state as usize],
                        b.nbt.as_ref(),
                    )
                })
                .collect()
        };
        for &(block_pos, palette_entry, block_nbt) in &chosen {
            if palette_entry.name == "minecraft:structure_block"
                || palette_entry.name == "minecraft:air"
                || palette_entry.name == "minecraft:structure_void"
                || palette_entry.name == "structure_void"
            {
                continue;
            }

            let rel_pos = StructureTemplate::transform_block_pos(
                block_pos,
                Mirror::None,
                self.rotation,
                PIVOT,
            );
            let world_pos = self.template_position + rel_pos;

            if !box_limit.contains_pos(&world_pos) || !chunk_box.contains_pos(&world_pos) {
                continue;
            }

            let Some(mut state) =
                BlockStateResolver::resolve(palette_entry, self.rotation, Mirror::None)
            else {
                continue;
            };

            // vanilla default `LiquidSettings.APPLY_WATERLOGGING`: a waterloggable block placed in source water is waterlogged
            // (a flowing source waits for the second pass below: an adjacent source the template did not place)
            // vanilla `placedSources`: only a block whose OWN template state is a source fluid (already waterlogged, kelp ...) is
            // excluded as the adjacent source of the second pass; one waterlogged here by `placeLiquid` still counts
            let template_source = crate::generation::structure::template::water_kind(state.id) == 2;
            match if template_source {
                0
            } else {
                crate::generation::structure::template::water_kind(
                    chunk.get_block_state(&world_pos),
                )
            } {
                2 => {
                    if let Some(waterlogged_state) = state.set_waterlogged(true) {
                        state = waterlogged_state;
                    }
                }
                // flowing water AND no fluid at all (vanilla: `!fluidState.isSource()` queues the position for the second pass)
                _ => {
                    if state.set_waterlogged(true).is_some() {
                        flowing_liquids.push(world_pos);
                    }
                }
            }

            chunk.set_block_state(world_pos.x, world_pos.y, world_pos.z, state);
            placed.insert((world_pos.x, world_pos.y, world_pos.z));
            if template_source {
                source_positions.insert((world_pos.x, world_pos.y, world_pos.z));
            }

            let final_block = pumpkin_data::Block::from_id(state.id.to_block_id());
            let block_entity_id =
                crate::generation::structure::template::get_block_entity_id(final_block.name);
            if block_nbt.is_some() || block_entity_id.is_some() {
                let fallback_id = block_entity_id.unwrap_or(final_block.name);
                let mut placed_nbt = NbtCompound::new();

                placed_nbt.put_string("id", fallback_id.to_string());
                placed_nbt.put_int("x", world_pos.x);
                placed_nbt.put_int("y", world_pos.y);
                placed_nbt.put_int("z", world_pos.z);

                if let Some(template_nbt) = block_nbt {
                    for (key, value) in &template_nbt.child_tags {
                        if key.as_ref() != "x"
                            && key.as_ref() != "y"
                            && key.as_ref() != "z"
                            && key.as_ref() != "id"
                        {
                            placed_nbt.child_tags.insert(key.clone(), value.clone());
                        }
                    }
                }

                // vanilla `StructureTemplate.placeInWorld`: a `RandomizableContainer` block entity placed from a template block
                // with NBT gets `LootTableSeed = random.nextLong()` from the piece's shared random, in placement order
                // (before the data markers draw theirs)
                if block_nbt.is_some()
                    && crate::generation::structure::template::is_randomizable_container(
                        final_block.name,
                    )
                {
                    placed_nbt.put_long("LootTableSeed", random.next_i64());
                } else if placed_nbt.get_string("LootTable").is_some()
                    && placed_nbt.get_long("LootTableSeed").is_none()
                {
                    let mut rng =
                        LegacyRand::from_seed(
                            hash_block_pos(world_pos.x, world_pos.y, world_pos.z) as u64,
                        );
                    placed_nbt.put_long("LootTableSeed", rng.next_i64());
                }

                chunk.add_block_entity(placed_nbt);
            }
        }

        (placed, flowing_liquids, source_positions)
    }

    /// Vanilla flowing-water second pass of `APPLY_WATERLOGGING` (`StructureTemplate.placeInWorld`): a block placed in
    /// flowing water is waterlogged once an adjacent (up, north, east, south, west) water source exists that the template
    /// did not place. `io(pos, None)` reads the block at a position (`None` when it may not be read), `io(pos, Some(state))` sets one.
    fn flowing_water_pass(
        flowing_liquids: &mut Vec<Vector3<i32>>,
        sources: &std::collections::HashSet<(i32, i32, i32)>,
        mut io: impl FnMut(
            &Vector3<i32>,
            Option<&'static pumpkin_data::BlockState>,
        ) -> Option<pumpkin_data::BlockStateId>,
    ) {
        use crate::generation::structure::template::water_kind;
        const DIRECTIONS: [(i32, i32, i32); 5] =
            [(0, 1, 0), (0, 0, -1), (1, 0, 0), (0, 0, 1), (-1, 0, 0)];
        let mut changed = true;
        while changed && !flowing_liquids.is_empty() {
            changed = false;
            flowing_liquids.retain(|pos| {
                let has_source = DIRECTIONS.iter().any(|(dx, dy, dz)| {
                    let adjacent = Vector3::new(pos.x + dx, pos.y + dy, pos.z + dz);
                    !sources.contains(&(adjacent.x, adjacent.y, adjacent.z))
                        && io(&adjacent, None).is_some_and(|s| water_kind(s) == 2)
                });
                if !has_source {
                    return true;
                }
                let Some(current) = io(pos, None) else {
                    return true;
                };
                if let Some(waterlogged) = current.to_state().set_waterlogged(true) {
                    io(pos, Some(waterlogged));
                    changed = true;
                    return false;
                }
                true
            });
        }
    }

    fn place_markers(
        &self,
        chunk: &mut ProtoChunk,
        random: &mut RandomGenerator,
        chunk_box: &BlockBox,
    ) {
        // Process data markers
        for block in &self.template.blocks {
            let palette_entry = &self.template.palette[block.state as usize];
            if palette_entry.name == "minecraft:structure_block"
                && let Some(nbt) = &block.nbt
            {
                let mode = nbt.get_string("mode").unwrap_or("");
                if mode == "DATA" {
                    let metadata = nbt.get_string("metadata").unwrap_or("");
                    let rel_pos = StructureTemplate::transform_block_pos(
                        block.pos,
                        Mirror::None,
                        self.rotation,
                        PIVOT,
                    );
                    let world_pos = self.template_position + rel_pos;
                    Self::handle_data_marker(metadata, world_pos, chunk, chunk_box, random);
                }
            }
        }
    }
}
