use pumpkin_data::structures::{
    ConcentricRingsStructurePlacement, RandomSpreadStructurePlacement, StructurePlacement,
    StructurePlacementType, StructureSet,
};
use pumpkin_util::math::{floor_div, position::BlockPos};

use crate::generation::structure::placement::{
    GlobalStructureCache, StrongholdLayout, get_structure_chunk_in_region,
};

use super::WorldGenerator;

/// Block-level position of a found structure plus squared distance from the
/// search origin, used internally to track the running nearest candidate.
#[derive(Debug, Clone)]
pub struct FoundStructure {
    pub pos: BlockPos,
    pub distance_sq: f64,
}

/// Finds the block position of the nearest structure whose placement is listed
/// in `placements`, within `max_search_radius` chunk-region rings.
///
/// Mirrors the two-pass logic in vanilla's
/// `ChunkGenerator.findNearestMapStructure`:
///
/// 1. **Concentric-rings** placements (strongholds) are resolved in one pass
///    from the pre-computed [`GlobalStructureCache`].
/// 2. **Random-spread** placements are searched ring-by-ring outward, stopping
///    at the first radius that produces any result.
///
/// The best candidate from both passes is returned.
///
/// Returns [`StructureSearch::Pending`] while the stronghold positions are still
/// being computed, so the caller can retry instead of reporting a wrong result.
pub fn find_nearest_structure(
    origin: BlockPos,
    placements: &[&StructurePlacement],
    max_search_radius: i32,
    world_seed: i64,
    global_cache: &GlobalStructureCache,
) -> StructureSearch {
    if placements.is_empty() {
        return StructureSearch::NotFound;
    }

    let mut nearest: Option<FoundStructure> = None;

    // ── Pass 1: Concentric-rings (strongholds) ──────────────────────────────
    for p in placements {
        if let StructurePlacementType::ConcentricRings(rings) = &p.placement_type {
            match find_nearest_concentric(origin, rings, global_cache) {
                ConcentricSearch::Pending => return StructureSearch::Pending,
                ConcentricSearch::Done(Some(found))
                    if nearest
                        .as_ref()
                        .is_none_or(|n| found.distance_sq < n.distance_sq) =>
                {
                    nearest = Some(found);
                }
                ConcentricSearch::Done(_) => {}
            }
        }
    }

    let random_spread: Vec<(&RandomSpreadStructurePlacement, u32)> = placements
        .iter()
        .filter_map(|p| {
            if let StructurePlacementType::RandomSpread(r) = &p.placement_type {
                Some((r, p.salt))
            } else {
                None
            }
        })
        .collect();

    if !random_spread.is_empty() {
        let chunk_origin_x = origin.0.x >> 4;
        let chunk_origin_z = origin.0.z >> 4;

        'radius: for radius in 0..=max_search_radius {
            for (placement, salt) in &random_spread {
                if let Some(found) = find_nearest_random_spread_at_radius(
                    origin,
                    chunk_origin_x,
                    chunk_origin_z,
                    radius,
                    world_seed,
                    placement,
                    *salt,
                ) {
                    if nearest
                        .as_ref()
                        .is_none_or(|n| found.distance_sq < n.distance_sq)
                    {
                        nearest = Some(found);
                    }
                    break 'radius;
                }
            }
        }
    }

    nearest.map_or(StructureSearch::NotFound, |f| StructureSearch::Found(f.pos))
}

/// Result of [`find_nearest_structure`].
#[derive(Debug, Clone)]
pub enum StructureSearch {
    Found(BlockPos),
    NotFound,
    Pending,
}

/// Finds the nearest candidate that actually produces one of `target_structures`.
///
/// Returns the position along with which of the targets was found. Explorer maps
/// and `/locate structure` use this instead of pointing at a placement-only
/// candidate whose biome may reject the requested structure.
#[must_use]
pub fn find_nearest_structure_start(
    origin: BlockPos,
    structure_set: &StructureSet,
    target_structures: &[pumpkin_data::structures::StructureKeys],
    max_search_radius: i32,
    generator: &WorldGenerator,
) -> Option<(BlockPos, pumpkin_data::structures::StructureKeys)> {
    search_structure_starts(
        origin,
        &[(structure_set, target_structures)],
        max_search_radius,
        generator,
        None,
    )
}

/// Searches every placement at each radius before advancing to the next ring. Each placement yields the first
/// generating chunk of the ring in vanilla scan order; the nearest of those placement hits wins.
#[must_use]
/// Vanilla `StructurePlacement.locateOffset` (x and z are equal in every 26.3 structure set that has one).
fn locate_offset(structure_set: &StructureSet) -> i32 {
    if structure_set
        .structures
        .iter()
        .any(|entry| entry.structure == pumpkin_data::structures::StructureKeys::BuriedTreasure)
    {
        9
    } else {
        0
    }
}

pub fn find_nearest_structure_start_in_sets(
    origin: BlockPos,
    searches: &[(&StructureSet, &[pumpkin_data::structures::StructureKeys])],
    max_search_radius: i32,
    generator: &WorldGenerator,
) -> Option<(BlockPos, pumpkin_data::structures::StructureKeys)> {
    search_structure_starts(origin, searches, max_search_radius, generator, None)
}

/// A start that was already handed to an explorer map: `(structure, start chunk x, start chunk z)`.
pub type KnownStart<'a> = &'a dyn Fn(pumpkin_data::structures::StructureKeys, i32, i32) -> bool;

/// [`find_nearest_structure_start_in_sets`] for `exploration_map` with `skip_existing_chunks` (vanilla
/// `findNearestMapStructure(.., skipKnownStructures = true)`): a start for which `known` is true counts as not present.
#[must_use]
pub fn find_nearest_unknown_structure_start_in_sets(
    origin: BlockPos,
    searches: &[(&StructureSet, &[pumpkin_data::structures::StructureKeys])],
    max_search_radius: i32,
    generator: &WorldGenerator,
    known: KnownStart<'_>,
) -> Option<(BlockPos, pumpkin_data::structures::StructureKeys)> {
    search_structure_starts(origin, searches, max_search_radius, generator, Some(known))
}

#[expect(clippy::too_many_lines)]
fn search_structure_starts(
    origin: BlockPos,
    searches: &[(&StructureSet, &[pumpkin_data::structures::StructureKeys])],
    max_search_radius: i32,
    generator: &WorldGenerator,
    known: Option<KnownStart<'_>>,
) -> Option<(BlockPos, pumpkin_data::structures::StructureKeys)> {
    use crate::{
        biome::BiomeSupplier,
        generation::{
            noise::router::multi_noise_sampler::MultiNoiseSampler,
            structure::{
                height_sampler::NoiseHeightSampler,
                lazily_generate_structure,
                placement::should_generate_structure,
                structures::{StructureGeneratorContext, create_chunk_random},
            },
        },
    };
    use pumpkin_data::structures::Structure;

    let WorldGenerator::Noise(noise_generator) = generator else {
        return None;
    };
    let chunk_origin_x = origin.0.x >> 4;
    let chunk_origin_z = origin.0.z >> 4;
    let world_seed = noise_generator.random_config.seed as i64;
    let global_cache = &noise_generator.global_structure_cache;

    // Concentric-ring placements (vanilla strongholds) are not bounded by a
    // random-spread region radius. Vanilla searches their generated positions
    // separately, then compares the nearest result against random-spread hits.
    let mut nearest_concentric: Option<(
        FoundStructure,
        pumpkin_data::structures::StructureKeys,
        f64,
    )> = None;
    for &(structure_set, target_structures) in searches {
        if !matches!(
            structure_set.placement.placement_type,
            StructurePlacementType::ConcentricRings(_)
        ) {
            continue;
        }
        for &(chunk_x, chunk_z) in global_cache.get_stronghold_chunks() {
            for &key in target_structures {
                let start = global_cache.get_or_compute_structure_start(
                    key,
                    chunk_x,
                    chunk_z,
                    || {
                        let settings = noise_generator.settings;
                        let mut height_sampler = NoiseHeightSampler::new(noise_generator);
                        let mut biome_sampler =
                            MultiNoiseSampler::generate(&noise_generator.base_router.multi_noise);
                        // B108: the dimension's own supplier (was always the overworld one); the start is memoized
                        // and shared with chunk generation.
                        let biome_supplier: &dyn BiomeSupplier = &noise_generator.biome_supplier;
                        let context = StructureGeneratorContext {
                            seed: world_seed,
                            chunk_x,
                            chunk_z,
                            random: create_chunk_random(world_seed, chunk_x, chunk_z),
                            sea_level: settings.sea_level,
                            min_y: (settings.shape.min_y as i32)
                                .max(noise_generator.dimension.min_y),
                            height: settings
                                .shape
                                .height
                                .min(noise_generator.dimension.height as u16),
                            height_sampler: Some(&mut height_sampler),
                            structure_key: Some(key),
                        };
                        lazily_generate_structure(
                            &key,
                            Structure::get(&key),
                            context,
                            biome_supplier,
                            &mut biome_sampler,
                        )
                    },
                );
                if start.is_none() || known.is_some_and(|known| known(key, chunk_x, chunk_z)) {
                    continue;
                }
                let position = BlockPos::new(chunk_x << 4, 0, chunk_z << 4);
                let dx = f64::from(position.0.x - origin.0.x);
                let dz = f64::from(position.0.z - origin.0.z);
                // Vanilla chooses among concentric candidates using the chunk
                // center, but returns the placement's locate position (chunk
                // minimum) for the cross-placement comparison and final result.
                let center_dx = dx + 8.0;
                let center_dz = dz + 8.0;
                let center_distance_sq = center_dx * center_dx + center_dz * center_dz;
                let found = FoundStructure {
                    pos: position,
                    distance_sq: dx * dx + dz * dz,
                };
                if nearest_concentric
                    .as_ref()
                    .is_none_or(|(_, _, current_distance)| {
                        center_distance_sq < *current_distance
                    })
                {
                    nearest_concentric = Some((found, key, center_distance_sq));
                }
            }
        }
    }

    for radius in 0..=max_search_radius {
        let mut nearest_random: Option<(FoundStructure, pumpkin_data::structures::StructureKeys)> =
            None;
        'placement: for &(structure_set, target_structures) in searches {
            let StructurePlacementType::RandomSpread(placement) =
                &structure_set.placement.placement_type
            else {
                continue;
            };
            let region_origin_x = floor_div(chunk_origin_x, placement.spacing);
            let region_origin_z = floor_div(chunk_origin_z, placement.spacing);
            for region_x_offset in -radius..=radius {
                for region_z_offset in -radius..=radius {
                    if region_x_offset.abs() != radius && region_z_offset.abs() != radius {
                        continue;
                    }
                    let (chunk_x, chunk_z) = get_structure_chunk_in_region(
                        placement,
                        world_seed,
                        region_origin_x + region_x_offset,
                        region_origin_z + region_z_offset,
                        structure_set.placement.salt,
                    );
                    if !should_generate_structure(
                        &structure_set.placement,
                        &noise_generator.structure_calculator,
                        chunk_x,
                        chunk_z,
                        global_cache,
                    ) {
                        continue;
                    }

                    // Vanilla `ChunkGenerator.createStructures`: a set with several structures draws them in a
                    // weighted order seeded by the chunk and keeps the first that generates, so a candidate
                    // chunk holds exactly one of them (`nether_complexes`: a bastion site is not a fortress).
                    let order: Vec<pumpkin_data::structures::StructureKeys> =
                        if structure_set.structures.len() == 1 {
                            vec![structure_set.structures[0].structure]
                        } else {
                            crate::generation::proto_chunk::ProtoChunk::weighted_structure_order(
                                structure_set.structures,
                                noise_generator.random_config.seed,
                                chunk_x,
                                chunk_z,
                            )
                            .into_iter()
                            .map(|entry| entry.structure)
                            .collect()
                        };
                    for key in order {
                        let start = global_cache.get_or_compute_structure_start(
                            key,
                            chunk_x,
                            chunk_z,
                            || {
                                let settings = noise_generator.settings;
                                let mut height_sampler = NoiseHeightSampler::new(noise_generator);
                                let mut biome_sampler = MultiNoiseSampler::generate(
                                    &noise_generator.base_router.multi_noise,
                                );
                                // B108: the dimension's own supplier (was always the overworld one); the start is memoized
                                // and shared with chunk generation.
                                let biome_supplier: &dyn BiomeSupplier =
                                    &noise_generator.biome_supplier;
                                let context = StructureGeneratorContext {
                                    seed: world_seed,
                                    chunk_x,
                                    chunk_z,
                                    random: create_chunk_random(world_seed, chunk_x, chunk_z),
                                    sea_level: settings.sea_level,
                                    min_y: (settings.shape.min_y as i32)
                                        .max(noise_generator.dimension.min_y),
                                    height: settings
                                        .shape
                                        .height
                                        .min(noise_generator.dimension.height as u16),
                                    height_sampler: Some(&mut height_sampler),
                                    structure_key: Some(key),
                                };
                                lazily_generate_structure(
                                    &key,
                                    Structure::get(&key),
                                    context,
                                    biome_supplier,
                                    &mut biome_sampler,
                                )
                            },
                        );
                        let Some(_start) = start else {
                            continue;
                        };
                        if !target_structures.contains(&key) {
                            // another structure of the set owns this chunk
                            break;
                        }
                        if known.is_some_and(|known| known(key, chunk_x, chunk_z)) {
                            // vanilla `checkStart(.., skipKnownStructures)`: a start with references is not present
                            break;
                        }
                        // Vanilla getLocatePos: chunkPos.getMinBlockX(), 0, chunkPos.getMinBlockZ(), plus the
                        // placement's `locate_offset` (only buried treasures have one: [9, 0, 9])
                        let offset = locate_offset(structure_set);
                        let locate_x = (chunk_x << 4) + offset;
                        let locate_z = (chunk_z << 4) + offset;
                        let position = BlockPos::new(locate_x, 0, locate_z);
                        let dx = f64::from(position.0.x - origin.0.x);
                        let dz = f64::from(position.0.z - origin.0.z);
                        let found = FoundStructure {
                            pos: position,
                            distance_sq: dx * dx + dz * dz,
                        };
                        if std::env::var_os("PARITY_TRACE").is_some() {
                            eprintln!(
                                "[PARITY_TRACE locate] {} radius={radius} chunk=({chunk_x},{chunk_z}) dist={:.0}",
                                key.to_name(),
                                found.distance_sq.sqrt()
                            );
                        }
                        if nearest_random
                            .as_ref()
                            .is_none_or(|(current, _)| found.distance_sq < current.distance_sq)
                        {
                            nearest_random = Some((found, key));
                        }
                        // Vanilla `ChunkGenerator.getNearestGeneratedStructure` (random spread) returns the FIRST
                        // generating chunk of the ring in scan order (x offset outer, z offset inner), not the
                        // nearest one: only the placements are compared by distance afterwards.
                        continue 'placement;
                    }
                }
            }
        }
        if let Some((random, random_key)) = nearest_random {
            let nearest = nearest_concentric
                .as_ref()
                .filter(|(concentric, _, _)| concentric.distance_sq <= random.distance_sq)
                .map_or((random, random_key), |(concentric, key, _)| {
                    (concentric.clone(), *key)
                });
            return Some((nearest.0.pos, nearest.1));
        }
    }
    nearest_concentric.map(|(found, key, _)| (found.pos, key))
}

fn find_nearest_concentric(
    origin: BlockPos,
    // Kept for potential future bounds / distance validation.
    _rings: &ConcentricRingsStructurePlacement,
    global_cache: &GlobalStructureCache,
) -> ConcentricSearch {
    // No block, callers run in server tasks and the tick, which shutdown waits on
    let strongholds = match global_cache.try_get_stronghold_chunks() {
        StrongholdLayout::Ready(strongholds) => strongholds,
        StrongholdLayout::Pending => return ConcentricSearch::Pending,
        StrongholdLayout::Failed => return ConcentricSearch::Done(None),
    };

    let ox = origin.0.x as f64;
    let oz = origin.0.z as f64;

    strongholds
        .iter()
        .map(|(cx, cz)| {
            // Vanilla getLocatePos: chunkPos.getMinBlockX(), 0, chunkPos.getMinBlockZ()
            let bx = cx << 4;
            let bz = cz << 4;
            let dx = bx as f64 - ox;
            let dz = bz as f64 - oz;
            FoundStructure {
                pos: BlockPos::new(bx, 0, bz),
                distance_sq: dx * dx + dz * dz,
            }
        })
        .min_by(|a, b| a.distance_sq.total_cmp(&b.distance_sq))
        .map_or(ConcentricSearch::Done(None), |found| {
            ConcentricSearch::Done(Some(found))
        })
}

/// Outcome of a stronghold lookup: the ring positions may still be computing.
enum ConcentricSearch {
    Pending,
    Done(Option<FoundStructure>),
}

fn find_nearest_random_spread_at_radius(
    origin: BlockPos,
    chunk_origin_x: i32,
    chunk_origin_z: i32,
    radius: i32,
    world_seed: i64,
    placement: &RandomSpreadStructurePlacement,
    salt: u32,
) -> Option<FoundStructure> {
    let spacing = placement.spacing;
    let ox = origin.0.x as f64;
    let oz = origin.0.z as f64;

    let mut best: Option<FoundStructure> = None;

    for rx_off in -radius..=radius {
        for rz_off in -radius..=radius {
            if rx_off.abs() != radius && rz_off.abs() != radius {
                continue;
            }

            let rx = floor_div(chunk_origin_x, spacing) + rx_off;
            let rz = floor_div(chunk_origin_z, spacing) + rz_off;

            let (struct_cx, struct_cz) =
                get_structure_chunk_in_region(placement, world_seed, rx, rz, salt);

            // Vanilla getLocatePos: chunkPos.getMinBlockX(), 0, chunkPos.getMinBlockZ()
            let bx = struct_cx << 4;
            let bz = struct_cz << 4;
            let dx = bx as f64 - ox;
            let dz = bz as f64 - oz;
            let dist_sq = dx * dx + dz * dz;

            if best.as_ref().is_none_or(|b| dist_sq < b.distance_sq) {
                best = Some(FoundStructure {
                    pos: BlockPos::new(bx, 0, bz),
                    distance_sq: dist_sq,
                });
            }
        }
    }

    best
}
