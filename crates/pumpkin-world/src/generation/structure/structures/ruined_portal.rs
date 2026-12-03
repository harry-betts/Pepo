use std::sync::Arc;

use pumpkin_data::{
    Block, BlockId, BlockState, Mirror, Rotation, block_properties::blocks_movement,
    structures::StructureKeys, tag,
};
use pumpkin_util::{
    HeightMap,
    math::{block_box::BlockBox, position::BlockPos, vector3::Vector3},
    random::{RandomGenerator, RandomImpl, hash_block_pos, legacy_rand::LegacyRand},
};

use crate::{
    ProtoChunk,
    generation::proto_chunk::GenerationCache,
    generation::structure::{
        piece::StructurePieceType,
        structures::{
            HeightSampler, StructureGenerator, StructureGeneratorContext, StructurePiece,
            StructurePieceBase, StructurePiecesCollector, StructurePosition, WorldPortalExt,
        },
        template::{
            BlockPlacer, BlockStateResolver, PaletteEntry, StructurePlaceSettings, StructureTemplate,
            get_template,
            processor::{
                IgnoredBlock, PosRuleTest, ProcessorContext, ProcessorRule, RuleTest,
                StructureProcessor,
            },
        },
    },
};

const STRUCTURE_LOCATION_PORTALS: &[&str] = &[
    "ruined_portal/portal_1",
    "ruined_portal/portal_2",
    "ruined_portal/portal_3",
    "ruined_portal/portal_4",
    "ruined_portal/portal_5",
    "ruined_portal/portal_6",
    "ruined_portal/portal_7",
    "ruined_portal/portal_8",
    "ruined_portal/portal_9",
    "ruined_portal/portal_10",
];

const STRUCTURE_LOCATION_GIANT_PORTALS: &[&str] = &[
    "ruined_portal/giant_portal_1",
    "ruined_portal/giant_portal_2",
    "ruined_portal/giant_portal_3",
];

const NETHERRACK_PROBABILITY_BY_DISTANCE: &[f32] = &[
    1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.9, 0.9, 0.8, 0.7, 0.6, 0.4, 0.2,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VerticalPlacement {
    OnLandSurface,
    PartlyBuried,
    OnOceanFloor,
    InMountain,
    Underground,
    InNether,
}

impl VerticalPlacement {
    #[must_use]
    pub const fn get_heightmap_type(self) -> HeightMap {
        match self {
            Self::OnOceanFloor => HeightMap::OceanFloorWg,
            _ => HeightMap::WorldSurfaceWg,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RuinedPortalSetup {
    pub placement: VerticalPlacement,
    pub air_pocket_probability: f32,
    pub mossiness: f32,
    pub overgrown: bool,
    pub vines: bool,
    pub can_be_cold: bool,
    pub replace_with_blackstone: bool,
    pub weight: f32,
}

impl RuinedPortalSetup {
    #[must_use]
    pub const fn setups_for_variant(variant: StructureKeys) -> &'static [Self] {
        match variant {
            StructureKeys::RuinedPortalNether => &[Self {
                placement: VerticalPlacement::InNether,
                air_pocket_probability: 0.0,
                mossiness: 0.0,
                overgrown: false,
                vines: false,
                can_be_cold: false,
                replace_with_blackstone: true,
                weight: 1.0,
            }],
            StructureKeys::RuinedPortalDesert => &[Self {
                placement: VerticalPlacement::PartlyBuried,
                air_pocket_probability: 0.0,
                mossiness: 0.0,
                overgrown: false,
                vines: false,
                can_be_cold: false,
                replace_with_blackstone: false,
                weight: 1.0,
            }],
            StructureKeys::RuinedPortalJungle => &[Self {
                placement: VerticalPlacement::OnLandSurface,
                air_pocket_probability: 0.0,
                mossiness: 0.8,
                overgrown: true,
                vines: true,
                can_be_cold: false,
                replace_with_blackstone: false,
                weight: 1.0,
            }],
            StructureKeys::RuinedPortalSwamp => &[Self {
                placement: VerticalPlacement::OnOceanFloor,
                air_pocket_probability: 0.0,
                mossiness: 0.5,
                overgrown: false,
                vines: true,
                can_be_cold: false,
                replace_with_blackstone: false,
                weight: 1.0,
            }],
            StructureKeys::RuinedPortalOcean => &[Self {
                placement: VerticalPlacement::OnOceanFloor,
                air_pocket_probability: 0.0,
                mossiness: 0.8,
                overgrown: false,
                vines: false,
                can_be_cold: true,
                replace_with_blackstone: false,
                weight: 1.0,
            }],
            StructureKeys::RuinedPortalMountain => &[
                Self {
                    placement: VerticalPlacement::InMountain,
                    air_pocket_probability: 1.0,
                    mossiness: 0.2,
                    overgrown: false,
                    vines: false,
                    can_be_cold: true,
                    replace_with_blackstone: false,
                    weight: 0.5,
                },
                Self {
                    placement: VerticalPlacement::OnLandSurface,
                    air_pocket_probability: 0.0,
                    mossiness: 0.2,
                    overgrown: false,
                    vines: false,
                    can_be_cold: true,
                    replace_with_blackstone: false,
                    weight: 0.5,
                },
            ],
            _ => &[
                Self {
                    placement: VerticalPlacement::Underground,
                    air_pocket_probability: 1.0,
                    mossiness: 0.2,
                    overgrown: false,
                    vines: false,
                    can_be_cold: true,
                    replace_with_blackstone: false,
                    weight: 0.5,
                },
                Self {
                    placement: VerticalPlacement::OnLandSurface,
                    air_pocket_probability: 0.0,
                    mossiness: 0.2,
                    overgrown: false,
                    vines: false,
                    can_be_cold: true,
                    replace_with_blackstone: false,
                    weight: 0.5,
                },
            ],
        }
    }
}

fn sample(random: &mut RandomGenerator, limit: f32) -> bool {
    if limit == 0.0 {
        false
    } else if (limit - 1.0).abs() < f32::EPSILON {
        true
    } else {
        random.next_f32() < limit
    }
}

fn get_random_within_interval(random: &mut RandomGenerator, min_preferred: i32, max: i32) -> i32 {
    if min_preferred < max {
        random.next_inbetween_i32(min_preferred, max)
    } else {
        max
    }
}

fn is_opaque(state: &BlockState, placement: VerticalPlacement) -> bool {
    if placement == VerticalPlacement::OnOceanFloor {
        blocks_movement(state, BlockId::from_state_id(state.id))
    } else {
        !state.is_air()
    }
}

#[allow(clippy::too_many_arguments)]
fn find_suitable_y(
    random: &mut RandomGenerator,
    height_sampler: Option<&mut (dyn HeightSampler + '_)>,
    vertical_placement: VerticalPlacement,
    air_pocket: bool,
    surface_y_at_center: i32,
    y_span: i32,
    bounding_box: &BlockBox,
    min_chunk_y: i32,
) -> i32 {
    let min_y = min_chunk_y + 15;
    let new_y = match vertical_placement {
        VerticalPlacement::InNether => {
            if air_pocket {
                random.next_inbetween_i32(32, 100)
            } else if random.next_f32() < 0.5 {
                random.next_inbetween_i32(27, 29)
            } else {
                random.next_inbetween_i32(29, 100)
            }
        }
        VerticalPlacement::InMountain => {
            let max_y = surface_y_at_center - y_span;
            get_random_within_interval(random, 70, max_y)
        }
        VerticalPlacement::Underground => {
            let max_y = surface_y_at_center - y_span;
            get_random_within_interval(random, min_y, max_y)
        }
        VerticalPlacement::PartlyBuried => {
            surface_y_at_center - y_span + random.next_inbetween_i32(2, 8)
        }
        _ => surface_y_at_center,
    };

    let bottom_corners = [
        (bounding_box.min.x, bounding_box.min.z),
        (bounding_box.max.x, bounding_box.min.z),
        (bounding_box.min.x, bounding_box.max.z),
        (bounding_box.max.x, bounding_box.max.z),
    ];

    let mut projected_y = new_y;
    if let Some(sampler) = height_sampler {
        while projected_y > min_y {
            let mut corners_on_solid_ground = 0;
            for &(x, z) in &bottom_corners {
                if let Some(state) = sampler.sample_column_block(x, z, projected_y)
                    && is_opaque(state, vertical_placement)
                {
                    corners_on_solid_ground += 1;
                    if corners_on_solid_ground == 3 {
                        return projected_y;
                    }
                }
            }
            projected_y -= 1;
        }
    }

    projected_y
}

#[derive(Clone, Debug)]
pub struct RuinedPortalProperties {
    pub cold: bool,
    pub mossiness: f32,
    pub air_pocket: bool,
    pub overgrown: bool,
    pub vines: bool,
    pub replace_with_blackstone: bool,
}

pub struct RuinedPortalGenerator {
    pub variant: StructureKeys,
}

impl StructureGenerator for RuinedPortalGenerator {
    fn get_structure_position(
        &self,
        context: StructureGeneratorContext<'_>,
    ) -> Option<StructurePosition> {
        // without a biome source every cold-capable setup counts as cold (the previous behaviour)
        self.get_structure_position_with_biome(context, &mut |_| true)
    }
}

impl RuinedPortalGenerator {
    /// Vanilla `RuinedPortalStructure.findGenerationPoint`: `Properties.cold = setup.canBeCold() && Biome.coldEnoughToSnow(origin,
    /// seaLevel)` where the biome is the noise biome at the piece origin (`chunk min x`, final y, `chunk min z`). `is_cold(origin)`
    /// answers that second half; it decides the netherrack / magma draws and the lava processor rule, so a wrong answer
    /// desynchronises the whole decoration random.
    pub fn get_structure_position_with_biome(
        &self,
        mut context: StructureGeneratorContext<'_>,
        is_cold: &mut dyn FnMut(Vector3<i32>) -> bool,
    ) -> Option<StructurePosition> {
        let setups = RuinedPortalSetup::setups_for_variant(self.variant);
        let chosen_setup = if setups.len() > 1 {
            let mut total = 0.0;
            for s in setups {
                total += s.weight;
            }
            let mut pick = context.random.next_f32();
            let mut chosen = setups[0];
            for s in setups {
                pick -= s.weight / total;
                if pick < 0.0 {
                    chosen = *s;
                    break;
                }
            }
            chosen
        } else {
            setups[0]
        };

        let air_pocket = sample(&mut context.random, chosen_setup.air_pocket_probability);
        let template_name = if context.random.next_f32() < 0.05 {
            let idx = context
                .random
                .next_bounded_i32(STRUCTURE_LOCATION_GIANT_PORTALS.len() as i32)
                as usize;
            STRUCTURE_LOCATION_GIANT_PORTALS[idx]
        } else {
            let idx = context
                .random
                .next_bounded_i32(STRUCTURE_LOCATION_PORTALS.len() as i32)
                as usize;
            STRUCTURE_LOCATION_PORTALS[idx]
        };

        let template = get_template(template_name)?;
        let rotation = Rotation::from_index(context.random.next_bounded_i32(4) as u8);
        let mirror = if context.random.next_f32() < 0.5 {
            Mirror::None
        } else {
            Mirror::FrontBack
        };

        let pivot = Vector3::new(template.size.x / 2, 0, template.size.z / 2);
        let base_position = Vector3::new(context.chunk_x * 16, 0, context.chunk_z * 16);
        let bounding_box =
            template.get_bounding_box_with_pivot(base_position, rotation, pivot, mirror);
        let center = bounding_box.get_center();

        let surface_y = match chosen_setup.placement {
            VerticalPlacement::OnOceanFloor => context
                .height_sampler
                .as_deref_mut()
                .map_or(context.sea_level, |s| {
                    s.estimate_ocean_floor_height(center.x, center.z)
                }),
            _ => context
                .height_sampler
                .as_deref_mut()
                .map_or(64, |s| s.estimate_height(center.x, center.z) - 1),
        };

        let y_span = bounding_box.get_block_count_y();
        let projected_y = find_suitable_y(
            &mut context.random,
            context.height_sampler.as_deref_mut(),
            chosen_setup.placement,
            air_pocket,
            surface_y,
            y_span,
            &bounding_box,
            context.min_y,
        );

        let origin = Vector3::new(base_position.x, projected_y, base_position.z);
        let properties = RuinedPortalProperties {
            cold: chosen_setup.can_be_cold && is_cold(origin),
            mossiness: chosen_setup.mossiness,
            air_pocket,
            overgrown: chosen_setup.overgrown,
            vines: chosen_setup.vines,
            replace_with_blackstone: chosen_setup.replace_with_blackstone,
        };

        let piece = RuinedPortalPiece::new(
            template,
            template_name.to_string(),
            origin,
            chosen_setup.placement,
            properties,
            rotation,
            mirror,
            pivot,
        );

        let mut collector = StructurePiecesCollector::default();
        collector.add_piece(Box::new(piece));

        Some(StructurePosition {
            start_pos: BlockPos::new(origin.x, origin.y, origin.z),
            collector: Arc::new(collector.into()),
        })
    }
}

pub struct RuinedPortalPiece {
    pub piece: StructurePiece,
    pub template: Arc<StructureTemplate>,
    pub template_name: String,
    pub place_settings: StructurePlaceSettings,
    pub template_position: Vector3<i32>,
    pub vertical_placement: VerticalPlacement,
    pub properties: RuinedPortalProperties,
}

impl RuinedPortalPiece {
    #[must_use]
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        template: Arc<StructureTemplate>,
        template_name: String,
        template_position: Vector3<i32>,
        vertical_placement: VerticalPlacement,
        properties: RuinedPortalProperties,
        rotation: Rotation,
        mirror: Mirror,
        pivot: Vector3<i32>,
    ) -> Self {
        let place_settings =
            make_settings(mirror, rotation, vertical_placement, pivot, &properties);
        let bounding_box = template.get_bounding_box(&place_settings, template_position);

        Self {
            piece: StructurePiece::new(StructurePieceType::RuinedPortal, bounding_box, 0),
            template,
            template_name,
            place_settings,
            template_position,
            vertical_placement,
            properties,
        }
    }

    fn place_blocks(
        &self,
        cache: &mut dyn GenerationCache,
        chunk_box: &BlockBox,
        random: &mut RandomGenerator,
    ) -> std::collections::HashSet<(i32, i32, i32)> {
        // positions the template placed, for the vanilla shape pass (`knownShape == false`: stairs, walls, iron bars)
        let mut placed: std::collections::HashSet<(i32, i32, i32)> =
            std::collections::HashSet::new();
        let mut chunk = RegionPlacer(cache);
        let chunk = &mut chunk;
        let rotation = self.place_settings.get_rotation();
        let mirror = self.place_settings.get_mirror();
        let pivot = self.place_settings.get_rotation_pivot();

        let mut context_rng = LegacyRand::from_seed(hash_block_pos(
            self.template_position.x,
            self.template_position.y,
            self.template_position.z,
        ) as u64);
        let mut context = ProcessorContext::new(
            self.template_position,
            self.place_settings.get_processors(),
            &mut context_rng,
        );

        for block in &self.template.blocks {
            let palette_entry = &self.template.palette[block.state as usize];

            let mut block_entity_nbt = block.nbt.clone();
            // the portal templates carry jigsaw blocks (`final_state: minecraft:netherrack`); vanilla replaces them by the
            // final state before the processors run and before the block entities are collected. Leaving the jigsaw block
            // made `addNetherrackDripColumnsBelowPortal` skip the column (it looks for netherrack) and desynchronised the
            // whole decoration random
            let placed_entry = if palette_entry.name == "minecraft:jigsaw" {
                let final_state = block_entity_nbt
                    .as_ref()
                    .and_then(|nbt| nbt.get_string("final_state"))
                    .unwrap_or("minecraft:air")
                    .to_string();
                block_entity_nbt = None;
                PaletteEntry::from_string(&final_state)
            } else {
                palette_entry.clone()
            };

            let Some(mut state) = BlockStateResolver::resolve(&placed_entry, rotation, mirror)
            else {
                continue;
            };

            let local_pos =
                StructureTemplate::transform_block_pos(block.pos, mirror, rotation, pivot);
            let world_pos = self.template_position + local_pos;

            if !chunk_box.contains_pos(&world_pos) {
                continue;
            }

            // vanilla feeds the processors the UNROTATED template state and applies `mirror().rotate()` to the result
            let unrotated = BlockStateResolver::resolve(&placed_entry, Rotation::None, Mirror::None);
            let mut processed_state = Some(unrotated.unwrap_or(state));
            let mut capped_idx = 0;
            for processor in self.place_settings.get_processors() {
                let Some(current_state) = processed_state else {
                    break;
                };
                // vanilla seeds every processor call with `Mth.getSeed(pos)` (`RuleProcessor`, `settings.getRandom(pos)`)
                let mut block_rng = LegacyRand::from_seed(
                    hash_block_pos(world_pos.x, world_pos.y, world_pos.z) as u64,
                );
                processed_state = processor.process_with_context(
                    &*chunk,
                    world_pos,
                    current_state,
                    &mut block_entity_nbt,
                    &mut context,
                    &mut capped_idx,
                    &mut block_rng,
                );
            }

            let Some(mut final_state) = processed_state else {
                continue;
            };
            if let Some(u) = unrotated
                && final_state.id != u.id
            {
                final_state = final_state.mirror(mirror).rotate(rotation);
            } else if unrotated.is_some() {
                final_state = state;
            }

            // vanilla default `LiquidSettings.APPLY_WATERLOGGING`: a waterloggable block placed in source water is waterlogged
            state = final_state;
            if crate::generation::structure::template::water_kind(BlockPlacer::get_block_state(&*chunk, &world_pos)) == 2
                && let Some(waterlogged_state) = state.set_waterlogged(true)
            {
                state = waterlogged_state;
            }

            BlockPlacer::set_block_state(chunk, &world_pos, state);
            placed.insert((world_pos.x, world_pos.y, world_pos.z));

            let final_block = Block::from_id(state.id.to_block_id());
            let block_entity_id =
                crate::generation::structure::template::get_block_entity_id(final_block.name);
            if block_entity_nbt.is_some() || block_entity_id.is_some() {
                let fallback_id = block_entity_id.unwrap_or(final_block.name);
                let mut placed_nbt = pumpkin_nbt::compound::NbtCompound::new();

                placed_nbt.put_string("id", fallback_id.to_string());
                placed_nbt.put_int("x", world_pos.x);
                placed_nbt.put_int("y", world_pos.y);
                placed_nbt.put_int("z", world_pos.z);

                if let Some(template_nbt) = &block_entity_nbt {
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

                // vanilla `StructureTemplate.placeInWorld`: every placed block with template NBT whose block entity is a
                // `RandomizableContainer` gets `LootTableSeed = random.nextLong()` from the piece's shared random (the draw
                // happens in placement order, before `spreadNetherrack`, so skipping it desynchronises the netherrack rolls)
                if block_entity_nbt.is_some() && crate::generation::structure::template::is_randomizable_container(final_block.name) {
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

                BlockPlacer::add_block_entity(chunk, placed_nbt);
            }
        }
        placed
    }

    fn spread_netherrack(&self, random: &mut RandomGenerator, cache: &mut dyn GenerationCache) {
        let follow_ground_surface = self.vertical_placement == VerticalPlacement::OnLandSurface
            || self.vertical_placement == VerticalPlacement::OnOceanFloor;
        let bb = self.piece.bounding_box;
        let (center_x, _, center_z) = bounding_box_center(&bb);

        let max_distance = NETHERRACK_PROBABILITY_BY_DISTANCE.len() as i32;
        let x_span = bb.max.x - bb.min.x + 1;
        let z_span = bb.max.z - bb.min.z + 1;
        let average_width = (x_span + z_span) / 2;
        let max_adj = (8 - average_width / 2).max(1);
        let distance_adjustment = random.next_bounded_i32(max_adj);

        let heightmap = self.vertical_placement.get_heightmap_type();

        for x in (center_x - max_distance)..=(center_x + max_distance) {
            for z in (center_z - max_distance)..=(center_z + max_distance) {
                let distance = (x - center_x).abs() + (z - center_z).abs();
                let adjusted_distance = (distance + distance_adjustment).max(0);
                if adjusted_distance < max_distance {
                    let prob = NETHERRACK_PROBABILITY_BY_DISTANCE[adjusted_distance as usize];
                    if random.next_f64() < f64::from(prob) {
                        let surface_y = cache.get_top_y(&heightmap, x, z) - 1;
                        let y = if follow_ground_surface {
                            surface_y
                        } else {
                            bb.min.y.min(surface_y)
                        };
                        let pos = Vector3::new(x, y, z);
                        if (y - bb.min.y).abs() <= 3
                            && self.can_block_be_replaced_by_netherrack_or_magma(cache, pos)
                        {
                            self.place_netherrack_or_magma(random, cache, pos);
                            if self.properties.overgrown {
                                Self::maybe_add_leaves_above(random, cache, pos);
                            }
                            self.add_netherrack_drip_column(
                                random,
                                cache,
                                pos + Vector3::new(0, -1, 0),
                            );
                        }
                    }
                }
            }
        }
    }

    fn can_block_be_replaced_by_netherrack_or_magma(
        &self,
        cache: &dyn GenerationCache,
        pos: Vector3<i32>,
    ) -> bool {
        let state = GenerationCache::get_block_state(cache, &pos);
        let block_id = state.to_block_id();
        block_id != Block::AIR.id
            && block_id != Block::OBSIDIAN.id
            && !block_id.has_tag(tag::Block::MINECRAFT_FEATURES_CANNOT_REPLACE)
            && (self.vertical_placement == VerticalPlacement::InNether
                || block_id != Block::LAVA.id)
    }

    /// Vanilla only draws the magma roll when the target block may be replaced.
    fn place_netherrack_or_magma(
        &self,
        random: &mut RandomGenerator,
        cache: &mut dyn GenerationCache,
        pos: Vector3<i32>,
    ) {
        if self.can_block_be_replaced_by_netherrack_or_magma(cache, pos) {
            if !self.properties.cold && random.next_f32() < 0.07 {
                cache.set_block_state(&pos, Block::MAGMA_BLOCK.default_state);
            } else {
                cache.set_block_state(&pos, Block::NETHERRACK.default_state);
            }
        }
    }

    fn add_netherrack_drip_columns_below_portal(
        &self,
        random: &mut RandomGenerator,
        cache: &mut dyn GenerationCache,
    ) {
        let bb = self.piece.bounding_box;
        for x in (bb.min.x + 1)..bb.max.x {
            for z in (bb.min.z + 1)..bb.max.z {
                let pos = Vector3::new(x, bb.min.y, z);
                if GenerationCache::get_block_state(cache, &pos).to_block_id() == Block::NETHERRACK.id
                {
                    self.add_netherrack_drip_column(
                        random,
                        cache,
                        Vector3::new(x, bb.min.y - 1, z),
                    );
                }
            }
        }
    }

    fn add_netherrack_drip_column(
        &self,
        random: &mut RandomGenerator,
        cache: &mut dyn GenerationCache,
        start_pos: Vector3<i32>,
    ) {
        let mut cur = start_pos;
        self.place_netherrack_or_magma(random, cache, cur);
        let mut remaining = 8;
        while remaining > 0 && random.next_f32() < 0.5 {
            cur.y -= 1;
            remaining -= 1;
            self.place_netherrack_or_magma(random, cache, cur);
        }
    }

    fn maybe_add_vines(random: &mut RandomGenerator, cache: &mut dyn GenerationCache, pos: Vector3<i32>) {
        use pumpkin_data::{BlockDirection, Property};
        let state = GenerationCache::get_block_state(cache, &pos);
        let block_id = state.to_block_id();
        if block_id == Block::AIR.id || block_id == Block::VINE.id {
            return;
        }
        // Direction.Plane.HORIZONTAL order: NORTH, EAST, SOUTH, WEST.
        let (dir, dir_offset, vine_face) = match random.next_bounded_i32(4) {
            0 => (BlockDirection::North, Vector3::new(0, 0, -1), Property::South(true)),
            1 => (BlockDirection::East, Vector3::new(1, 0, 0), Property::West(true)),
            2 => (BlockDirection::South, Vector3::new(0, 0, 1), Property::North(true)),
            _ => (BlockDirection::West, Vector3::new(-1, 0, 0), Property::East(true)),
        };
        let neighbor_pos = pos + dir_offset;
        if GenerationCache::get_block_state(cache, &neighbor_pos).to_block_id() != Block::AIR.id {
            return;
        }
        // Block.isFaceFull(collision shape, direction)
        if !state.to_state().is_side_solid(dir) {
            return;
        }
        let entry = PaletteEntry::with_properties("minecraft:vine".to_string(), vec![vine_face]);
        if let Some(vine_state) = BlockStateResolver::resolve(&entry, Rotation::None, Mirror::None)
        {
            cache.set_block_state(&neighbor_pos, vine_state);
        }
    }

    fn maybe_add_leaves_above(
        random: &mut RandomGenerator,
        cache: &mut dyn GenerationCache,
        pos: Vector3<i32>,
    ) {
        if random.next_f32() < 0.5
            && GenerationCache::get_block_state(cache, &pos).to_block_id() == Block::NETHERRACK.id
        {
            let above = pos + Vector3::new(0, 1, 0);
            if GenerationCache::get_block_state(cache, &above).to_block_id() == Block::AIR.id {
                let entry = PaletteEntry::with_properties(
                    "minecraft:jungle_leaves".to_string(),
                    vec![pumpkin_data::Property::Persistent(true)],
                );
                if let Some(leaves_state) =
                    BlockStateResolver::resolve(&entry, Rotation::None, Mirror::None)
                {
                    cache.set_block_state(&above, leaves_state);
                }
            }
        }
    }
}

/// Vanilla `BoundingBox.getCenter()`: `min + (max - min + 1) / 2` per axis (not the floored midpoint).
fn bounding_box_center(bb: &BlockBox) -> (i32, i32, i32) {
    (
        bb.min.x + (bb.max.x - bb.min.x + 1) / 2,
        bb.min.y + (bb.max.y - bb.min.y + 1) / 2,
        bb.min.z + (bb.max.z - bb.min.z + 1) / 2,
    )
}

/// Adapts a generation region to the template [`BlockPlacer`] interface.
struct RegionPlacer<'a>(&'a mut dyn GenerationCache);

impl BlockPlacer for RegionPlacer<'_> {
    fn get_block_state(&self, pos: &Vector3<i32>) -> pumpkin_data::BlockStateId {
        GenerationCache::get_block_state(&*self.0, pos)
    }

    fn set_block_state(&mut self, pos: &Vector3<i32>, state: &BlockState) {
        self.0.set_block_state(pos, state);
    }

    fn add_block_entity(&mut self, nbt: pumpkin_nbt::compound::NbtCompound) {
        let (Some(x), Some(y), Some(z)) = (nbt.get_int("x"), nbt.get_int("y"), nbt.get_int("z"))
        else {
            return;
        };
        self.0.add_block_entity(&Vector3::new(x, y, z), nbt);
    }
}

impl StructurePieceBase for RuinedPortalPiece {
    fn save_data(&self, nbt: &mut pumpkin_nbt::compound::NbtCompound) {
        use crate::generation::structure::persistence as saved;
        saved::put_template_id(nbt, &self.template_name, self.template_position);
        saved::put_rotation(nbt, "Rotation", self.place_settings.get_rotation());
        saved::put_mirror(nbt, "Mirror", self.place_settings.get_mirror());
        let placement = match self.vertical_placement {
            VerticalPlacement::OnLandSurface => "on_land_surface",
            VerticalPlacement::PartlyBuried => "partly_buried",
            VerticalPlacement::OnOceanFloor => "on_ocean_floor",
            VerticalPlacement::InMountain => "in_mountain",
            VerticalPlacement::Underground => "underground",
            VerticalPlacement::InNether => "in_nether",
        };
        nbt.put_string("VerticalPlacement", placement.to_string());
        let mut properties = pumpkin_nbt::compound::NbtCompound::new();
        properties.put_bool("cold", self.properties.cold);
        properties.put_float("mossiness", self.properties.mossiness);
        properties.put_bool("air_pocket", self.properties.air_pocket);
        properties.put_bool("overgrown", self.properties.overgrown);
        properties.put_bool("vines", self.properties.vines);
        properties.put_bool(
            "replace_with_blackstone",
            self.properties.replace_with_blackstone,
        );
        nbt.put_compound("Properties", properties);
    }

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
        block_registry: &dyn WorldPortalExt,
        random: &mut RandomGenerator,
        seed: i64,
        chunk_box: &BlockBox,
    ) {
        self.place_in_region(chunk, block_registry, random, seed, chunk_box);
    }

    fn place_in_region(
        &mut self,
        cache: &mut dyn GenerationCache,
        _block_registry: &dyn WorldPortalExt,
        random: &mut RandomGenerator,
        _seed: i64,
        chunk_box: &BlockBox,
    ) -> bool {
        let bounding_box = self
            .template
            .get_bounding_box(&self.place_settings, self.template_position);
        let (center_x, center_y, center_z) = bounding_box_center(&bounding_box);
        let center = Vector3::new(center_x, center_y, center_z);

        if chunk_box.contains_pos(&center) {
            let mut enlarged_box = *chunk_box;
            enlarged_box.encompass(&bounding_box);

            let placed = self.place_blocks(cache, &enlarged_box, random);
            // vanilla `StructureTemplate.placeInWorld` ends with the shape pass (the portal does not set `knownShape`),
            // before `spreadNetherrack` of `postProcess`
            crate::generation::structure::template::shape::update_shapes_in_region(cache, &placed);
            self.spread_netherrack(random, cache);
            self.add_netherrack_drip_columns_below_portal(random, cache);

            if self.properties.vines || self.properties.overgrown {
                // BlockPos.betweenClosed order: x fastest, then y, then z.
                let bb = self.piece.bounding_box;
                for z in bb.min.z..=bb.max.z {
                    for y in bb.min.y..=bb.max.y {
                        for x in bb.min.x..=bb.max.x {
                            let pos = Vector3::new(x, y, z);
                            if self.properties.vines {
                                Self::maybe_add_vines(random, cache, pos);
                            }
                            if self.properties.overgrown {
                                Self::maybe_add_leaves_above(random, cache, pos);
                            }
                        }
                    }
                }
            }
        }
        true
    }
}

fn make_settings(
    mirror: Mirror,
    rotation: Rotation,
    vertical_placement: VerticalPlacement,
    pivot: Vector3<i32>,
    properties: &RuinedPortalProperties,
) -> StructurePlaceSettings {
    let ignore_processor = if properties.air_pocket {
        StructureProcessor::BlockIgnore(vec![IgnoredBlock {
            block_id: Block::STRUCTURE_BLOCK.id,
            properties: None,
        }])
    } else {
        StructureProcessor::BlockIgnore(vec![
            IgnoredBlock {
                block_id: Block::STRUCTURE_BLOCK.id,
                properties: None,
            },
            IgnoredBlock {
                block_id: Block::AIR.id,
                properties: None,
            },
        ])
    };

    let mut rules = Vec::new();
    rules.push(ProcessorRule {
        position_predicate: PosRuleTest::AlwaysTrue,
        input_predicate: RuleTest::RandomBlockMatch {
            block: Block::GOLD_BLOCK.id,
            probability: 0.3,
        },
        location_predicate: RuleTest::AlwaysTrue,
        output_state: Block::AIR.default_state,
        block_entity_modifier: None,
    });

    let lava_rule = match vertical_placement {
        VerticalPlacement::OnOceanFloor => ProcessorRule {
            position_predicate: PosRuleTest::AlwaysTrue,
            input_predicate: RuleTest::BlockMatch(Block::LAVA.id),
            location_predicate: RuleTest::AlwaysTrue,
            output_state: Block::MAGMA_BLOCK.default_state,
            block_entity_modifier: None,
        },
        _ => {
            if properties.cold {
                ProcessorRule {
                    position_predicate: PosRuleTest::AlwaysTrue,
                    input_predicate: RuleTest::BlockMatch(Block::LAVA.id),
                    location_predicate: RuleTest::AlwaysTrue,
                    output_state: Block::NETHERRACK.default_state,
                    block_entity_modifier: None,
                }
            } else {
                ProcessorRule {
                    position_predicate: PosRuleTest::AlwaysTrue,
                    input_predicate: RuleTest::RandomBlockMatch {
                        block: Block::LAVA.id,
                        probability: 0.2,
                    },
                    location_predicate: RuleTest::AlwaysTrue,
                    output_state: Block::MAGMA_BLOCK.default_state,
                    block_entity_modifier: None,
                }
            }
        }
    };
    rules.push(lava_rule);

    if !properties.cold {
        rules.push(ProcessorRule {
            position_predicate: PosRuleTest::AlwaysTrue,
            input_predicate: RuleTest::RandomBlockMatch {
                block: Block::NETHERRACK.id,
                probability: 0.07,
            },
            location_predicate: RuleTest::AlwaysTrue,
            output_state: Block::MAGMA_BLOCK.default_state,
            block_entity_modifier: None,
        });
    }

    let mut settings = StructurePlaceSettings::new()
        .set_rotation(rotation)
        .set_mirror(mirror)
        .set_rotation_pivot(pivot)
        .add_processor(ignore_processor)
        .add_processor(StructureProcessor::Rule(rules))
        .add_processor(StructureProcessor::BlockAge {
            mossiness: properties.mossiness,
        })
        .add_processor(StructureProcessor::ProtectedBlocks(
            crate::generation::structure::template::processor::BlockTagFilter::Static(
                pumpkin_data::tag::Block::MINECRAFT_FEATURES_CANNOT_REPLACE.1,
            ),
        ))
        .add_processor(StructureProcessor::LavaSubmergedBlock);

    if properties.replace_with_blackstone {
        settings = settings.add_processor(StructureProcessor::BlackstoneReplace);
    }

    settings
}
