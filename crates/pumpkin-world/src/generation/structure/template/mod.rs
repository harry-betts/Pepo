//! NBT Structure Template System
//!
//! This module provides functionality for loading and placing Minecraft structure
//! templates from `.nbt` files. This enables exact vanilla structure matching and
//! dramatically simplifies implementing structures like igloos, shipwrecks, villages, etc.
//!
//! # Architecture
//!
//! - [`StructureTemplate`]: Represents a loaded NBT template with size, palette, and blocks
//! - [`TemplatePiece`]: A structure piece that places blocks from a template
//! - [`Rotation`] and [`Mirror`]: Transform positions and block properties
//! - [`TemplateCache`]: Lazy-loading cache for embedded template files
//!
//! # Example Usage
//!
//! ```ignore
//! use pumpkin_world::generation::structure::template::{TemplateCache, TemplatePiece};
//! use pumpkin_data::Rotation;
//!
//! // Load a template from the cache
//! let template = TemplateCache::get("igloo/top").expect("Template not found");
//!
//! // Create a piece to place the template
//! let piece = TemplatePiece::new(template, rotation, mirror, position);
//! ```

mod block_state_resolver;
mod cache;
pub mod processor;
pub mod shape;
mod structure_template;
mod template_piece;

use pumpkin_data::Block;
use pumpkin_data::BlockStateId;
use pumpkin_data::Mirror;
use pumpkin_data::Rotation;
use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};
use pumpkin_util::math::vector3::Vector3;
use pumpkin_util::random::{RandomImpl, hash_block_pos, legacy_rand::LegacyRand};

use crate::ProtoChunk;

pub use block_state_resolver::BlockStateResolver;
pub use cache::{
    TemplateCache, all_embedded_datapack_names, all_pool_names, all_structure_names,
    all_template_names, get_template, global_cache,
};
pub use processor::{
    StructureProcessor, clear_dynamic_processors, load_processor_list,
    register_dynamic_processor_list,
};
pub use pumpkin_data::{BlockState, Mirror as BlockMirror, Rotation as BlockRotation};
pub use structure_template::{
    JigsawBlockInfo, Palette, PaletteEntry, SimplePalette, StructureBlockInfo, StructureEntityInfo,
    StructurePlaceSettings, StructureTemplate, TemplateBlock, TemplateEntity,
};
pub use template_piece::TemplatePiece;

/// Abstraction over block placement, implemented by both [`ProtoChunk`] (worldgen) and
/// [`WorldBlockPlacer`] (live `/place template` command).
pub trait BlockPlacer {
    fn get_block_state(&self, pos: &Vector3<i32>) -> BlockStateId;
    fn set_block_state(&mut self, pos: &Vector3<i32>, state: &BlockState);
    fn add_block_entity(&mut self, nbt: NbtCompound);

    /// First free y of the column for a `GravityProcessor` heightmap (vanilla `LevelReader.getHeight(type, x, z)`), when the
    /// placer knows heightmaps.
    fn surface_height(
        &self,
        _heightmap: processor::HeightmapType,
        _x: i32,
        _z: i32,
    ) -> Option<i32> {
        None
    }
}

/// Places a template at a world origin with an un-rotated XZ offset.
///
/// All rotation is handled internally:
/// - The offset is rotated to position the template correctly
/// - Block positions within the template are rotated
/// - Directional block properties (facing, axis, etc.) are rotated
/// - Block entities are created from template NBT data
///
/// `origin` is the base world position (x, y, z).
/// `offset` is the un-rotated XZ offset from origin (`x_offset`, `z_offset`) - rotation is applied automatically.
#[allow(clippy::too_many_arguments)]
pub fn place_template(
    placer: &mut impl BlockPlacer,
    template: &StructureTemplate,
    origin: Vector3<i32>,
    offset: (i32, i32),
    rotation: Rotation,
    skip_air: bool,
    apply_waterlogging: bool,
    processors: &[StructureProcessor],
    chunk_box: Option<&pumpkin_util::math::block_box::BlockBox>,
) {
    place_template_with_options(
        placer,
        template,
        origin,
        offset,
        rotation,
        skip_air,
        apply_waterlogging,
        processors,
        chunk_box,
        false,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn place_template_with_options(
    placer: &mut impl BlockPlacer,
    template: &StructureTemplate,
    origin: Vector3<i32>,
    offset: (i32, i32),
    rotation: Rotation,
    skip_air: bool,
    apply_waterlogging: bool,
    processors: &[StructureProcessor],
    chunk_box: Option<&pumpkin_util::math::block_box::BlockBox>,
    keep_jigsaws: bool,
) {
    place_template_with_seed(
        placer,
        template,
        origin,
        offset,
        rotation,
        skip_air,
        apply_waterlogging,
        processors,
        chunk_box,
        keep_jigsaws,
        None,
        None,
    );
}

/// Resolves the state (and block entity data) of one template block before the processors run: structure blocks are
/// dropped (vanilla `BlockIgnoreProcessor.STRUCTURE_BLOCK`), jigsaws become their final state, structure void is kept
/// out of the list.
fn resolve_template_block(
    template: &StructureTemplate,
    block: &TemplateBlock,
    rotation: Rotation,
    keep_jigsaws: bool,
) -> Option<(&'static BlockState, Option<NbtCompound>)> {
    resolve_template_block_mirrored(template, block, rotation, Mirror::default(), keep_jigsaws)
}

fn resolve_template_block_mirrored(
    template: &StructureTemplate,
    block: &TemplateBlock,
    rotation: Rotation,
    mirror: Mirror,
    keep_jigsaws: bool,
) -> Option<(&'static BlockState, Option<NbtCompound>)> {
    let palette_entry = &template.palette[block.state as usize];
    if palette_entry.name == "minecraft:structure_block" {
        return None;
    }
    let mut block_entity_nbt = block.nbt.clone();
    let jigsaw_entry: PaletteEntry;
    let placed_entry = if !keep_jigsaws && palette_entry.name == "minecraft:jigsaw" {
        let final_state = block_entity_nbt
            .as_ref()
            .and_then(|nbt| nbt.get_string("final_state"))
            .unwrap_or("minecraft:air");
        jigsaw_entry = PaletteEntry::from_string(final_state);
        block_entity_nbt = None;
        &jigsaw_entry
    } else {
        palette_entry
    };
    if placed_entry.name == "minecraft:structure_void" {
        return None;
    }
    let state = BlockStateResolver::resolve(placed_entry, rotation, mirror)?;
    Some((state, block_entity_nbt))
}

/// Vanilla `CappedProcessor.finalizeProcessing`, which runs over the whole piece (`evaluatesEntirePieceState`), not over
/// the chunk being generated: it shuffles every surviving block index with
/// `RandomSource.createThreadLocalInstance(worldSeed).forkPositional().at(piecePos)` and lets the delegate change the
/// first `limit` blocks that really change (`!processed.equals(result)`). Returns, for each top-level `Capped`
/// processor in list order, the template block indices its delegate is applied to.
#[allow(clippy::too_many_arguments)]
#[expect(
    clippy::too_many_lines,
    reason = "one flat sequence that follows vanilla's source"
)]
fn select_capped_blocks(
    placer: &impl BlockPlacer,
    template: &StructureTemplate,
    world_x: i32,
    world_z: i32,
    origin_y: i32,
    rotation: Rotation,
    keep_jigsaws: bool,
    processors: &[StructureProcessor],
    seed: i64,
    piece_pos: Vector3<i32>,
) -> Option<Vec<std::collections::HashSet<usize>>> {
    use pumpkin_util::random::RandomDeriverImpl;

    let capped: Vec<&StructureProcessor> = processors
        .iter()
        .filter(|p| matches!(p, StructureProcessor::Capped { .. }))
        .collect();
    if capped.is_empty()
        || capped.iter().any(|p| {
            matches!(
                p,
                StructureProcessor::Capped { delegate, .. }
                    if matches!(delegate.as_ref(), StructureProcessor::Capped { .. })
            )
        })
    {
        return None;
    }

    // The processed list: block index, world position, state, block entity data after every other processor.
    let mut context = processor::ProcessorContext {
        structure_start: Vector3::new(world_x, origin_y, world_z),
        ..Default::default()
    };
    let mut items: Vec<(
        usize,
        Vector3<i32>,
        &'static BlockState,
        Option<NbtCompound>,
    )> = Vec::new();
    'blocks: for (idx, block) in template.blocks.iter().enumerate() {
        let Some((mut state, mut nbt)) =
            resolve_template_block(template, block, rotation, keep_jigsaws)
        else {
            continue;
        };
        let local_pos = rotation.transform_pos(block.pos, template.size);
        let world_pos = Vector3::new(
            world_x + local_pos.x,
            origin_y + local_pos.y,
            world_z + local_pos.z,
        );
        let mut capped_idx = 0;
        for processor in processors {
            if matches!(processor, StructureProcessor::Capped { .. }) {
                continue;
            }
            let mut rng =
                LegacyRand::from_seed(hash_block_pos(world_pos.x, world_pos.y, world_pos.z) as u64);
            let Some(next) = processor.process_with_context(
                placer,
                world_pos,
                state,
                &mut nbt,
                &mut context,
                &mut capped_idx,
                &mut rng,
            ) else {
                continue 'blocks;
            };
            state = next;
        }
        items.push((idx, world_pos, state, nbt));
    }

    let mut selected = Vec::with_capacity(capped.len());
    for processor in capped {
        let StructureProcessor::Capped { limit, delegate } = processor else {
            continue;
        };
        let mut chosen = std::collections::HashSet::new();
        let mut rng = LegacyRand::from_seed(seed as u64)
            .next_splitter()
            .split_pos(piece_pos.x, piece_pos.y, piece_pos.z);
        let n = items.len();
        let max = limit.get(&mut rng).min(n as i32);
        if max >= 1 {
            // `Util.toShuffledList(IntStream.range(0, size), random)`
            let mut order: Vec<usize> = (0..n).collect();
            for j in (2..=n).rev() {
                let k = rng.next_bounded_i32(j as i32) as usize;
                order.swap(j - 1, k);
            }
            let mut changed = 0;
            for i in order {
                if changed >= max {
                    break;
                }
                let (block_idx, world_pos, state, nbt) = &mut items[i];
                let mut new_nbt = nbt.clone();
                let mut capped_idx = 0;
                let mut drng =
                    LegacyRand::from_seed(
                        hash_block_pos(world_pos.x, world_pos.y, world_pos.z) as u64
                    );
                let result = delegate.process_with_context(
                    placer,
                    *world_pos,
                    state,
                    &mut new_nbt,
                    &mut context,
                    &mut capped_idx,
                    &mut drng,
                );
                if let Some(new_state) = result
                    && (new_state.id != state.id || new_nbt != *nbt)
                {
                    changed += 1;
                    chosen.insert(*block_idx);
                    *state = new_state;
                    *nbt = new_nbt;
                }
            }
        }
        selected.push(chosen);
    }
    Some(selected)
}

/// Block entities that implement vanilla `RandomizableContainer` (`RandomizableContainerBlockEntity`: chests, barrels, hoppers,
/// dispensers / droppers, crafters, shulker boxes; also `DecoratedPotBlockEntity`, javap 26.3). Each one placed from a template
/// block with NBT draws one `nextLong` from the piece's shared random (`StructureTemplate.placeInWorld`).
pub(crate) fn is_randomizable_container(name: &str) -> bool {
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    matches!(
        name,
        "chest"
            | "trapped_chest"
            | "barrel"
            | "hopper"
            | "dispenser"
            | "dropper"
            | "crafter"
            | "decorated_pot"
    ) || name.ends_with("shulker_box")
}

/// [`place_template_with_options`] plus the whole-piece `Capped` processor selection.
///
/// `capped = Some((world_seed, piece_position))` makes `Capped` processors pick their blocks over the entire piece like vanilla; `None` caps per placed chunk.
///
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub fn place_template_with_seed(
    placer: &mut impl BlockPlacer,
    template: &StructureTemplate,
    origin: Vector3<i32>,
    offset: (i32, i32),
    rotation: Rotation,
    skip_air: bool,
    apply_waterlogging: bool,
    processors: &[StructureProcessor],
    chunk_box: Option<&pumpkin_util::math::block_box::BlockBox>,
    keep_jigsaws: bool,
    capped: Option<(i64, Vector3<i32>)>,
    mut shared_random: Option<&mut pumpkin_util::random::RandomGenerator>,
) {
    let (rotated_ox, rotated_oz) = rotation.rotate_offset(offset.0, offset.1);
    let world_x = origin.x + rotated_ox;
    let world_z = origin.z + rotated_oz;

    let mut context_rng = LegacyRand::from_seed(hash_block_pos(world_x, origin.y, world_z) as u64);
    let mut context = processor::ProcessorContext::new(origin, processors, &mut context_rng);
    if let Some((seed, piece_pos)) = capped {
        context.capped_selected = select_capped_blocks(
            placer,
            template,
            world_x,
            world_z,
            origin.y,
            rotation,
            keep_jigsaws,
            processors,
            seed,
            piece_pos,
        );
    }

    let mut flowing_liquids: Vec<Vector3<i32>> = Vec::new();
    let mut placed_positions: std::collections::HashSet<(i32, i32, i32)> =
        std::collections::HashSet::new();

    for (block_idx, block) in template.blocks.iter().enumerate() {
        context.current_block = block_idx;
        // Rotate block position within template bounds
        let local_pos = rotation.transform_pos(block.pos, template.size);

        let wx = world_x + local_pos.x;
        let wy = origin.y + local_pos.y;
        let wz = world_z + local_pos.z;

        if let Some(bbox) = chunk_box
            && (wx < bbox.min.x
                || wx > bbox.max.x
                || wy < bbox.min.y
                || wy > bbox.max.y
                || wz < bbox.min.z
                || wz > bbox.max.z)
        {
            continue;
        }

        let palette_entry = &template.palette[block.state as usize];

        // Structure blocks are data markers.
        if palette_entry.name == "minecraft:structure_block" {
            continue;
        }

        let mut block_entity_nbt = block.nbt.clone();
        let jigsaw_entry: PaletteEntry;
        let placed_entry = if !keep_jigsaws && palette_entry.name == "minecraft:jigsaw" {
            // Jigsaw blocks are replaced during template processing, before block entities are
            // collected. Keeping this in the placement pipeline avoids stale jigsaw entities.
            let final_state = block_entity_nbt
                .as_ref()
                .and_then(|nbt| nbt.get_string("final_state"))
                .unwrap_or("minecraft:air");
            jigsaw_entry = PaletteEntry::from_string(final_state);
            block_entity_nbt = None;
            &jigsaw_entry
        } else {
            palette_entry
        };

        // Structure void preserves the existing block, both from the palette itself and from a
        // jigsaw final state.
        if placed_entry.name == "minecraft:structure_void" {
            continue;
        }

        // Resolve block state with rotation applied to directional properties
        let Some(mut state) =
            BlockStateResolver::resolve(placed_entry, rotation, Mirror::default())
        else {
            continue;
        };

        let world_pos = Vector3::new(wx, wy, wz);

        // vanilla processes the UNROTATED template state and applies `mirror().rotate()` to the processor result afterwards
        // (`StructureTemplate.placeInWorld`), so a state a processor makes up (random stair facing, rule output) is rotated too
        let unrotated = BlockStateResolver::resolve(placed_entry, Rotation::None, Mirror::None);
        let mut proc_state = unrotated.unwrap_or(state);

        // Vanilla `StructureTemplate.placeInWorld` (`APPLY_WATERLOGGING`): a waterloggable block placed where the level has
        // a source water fluid state (water, waterlogged blocks, kelp, seagrass, bubble columns) is waterlogged at once; one
        // placed in flowing water waits for the second pass below (an adjacent source the template did not place).
        // (vanilla `placedSources` holds the blocks whose OWN template state is a source fluid; those are not waterlogged again,
        // and one waterlogged here by `placeLiquid` still counts as an adjacent source of the second pass)
        let template_source = water_kind(state.id) == 2;
        let mut queue_flowing = false;
        if apply_waterlogging && !template_source {
            match water_kind(placer.get_block_state(&world_pos)) {
                2 => {
                    if let Some(waterlogged_state) = state.set_waterlogged(true) {
                        state = waterlogged_state;
                    }
                    if let Some(w) = proc_state.set_waterlogged(true) {
                        proc_state = w;
                    }
                }
                // flowing water or no fluid at all (vanilla queues every non-source position for the second pass)
                _ => queue_flowing = state.set_waterlogged(true).is_some(),
            }
        }

        // Apply processors
        let fed_state = proc_state;
        let mut should_place = true;
        let mut capped_idx = 0;
        for processor in processors {
            // vanilla seeds every processor call with `Mth.getSeed(pos)` (`RuleProcessor`, `settings.getRandom(pos)`)
            let mut rng =
                LegacyRand::from_seed(hash_block_pos(world_pos.x, world_pos.y, world_pos.z) as u64);
            let Some(processed_state) = processor.process_with_context(
                placer,
                world_pos,
                proc_state,
                &mut block_entity_nbt,
                &mut context,
                &mut capped_idx,
                &mut rng,
            ) else {
                should_place = false;
                break;
            };
            proc_state = processed_state;
        }
        if !should_place {
            continue;
        }
        if unrotated.is_some() {
            // an unchanged state keeps the resolver's rotated state, a processed one is rotated now
            if proc_state.id != fed_state.id {
                state = proc_state.mirror(Mirror::None).rotate(rotation);
            }
        } else {
            state = proc_state;
        }
        // Vanilla `GravityProcessor` (the `terrain_matching` projection adds `WORLD_SURFACE_WG`, offset -1 after the pool
        // processors): the block moves to `height(x, z) + offset + local y`.
        let gravity = processors.iter().find_map(|p| match p {
            processor::StructureProcessor::Gravity { heightmap, offset } => {
                Some((*heightmap, *offset))
            }
            _ => None,
        });
        let (wy, world_pos) = match gravity {
            Some((heightmap, offset)) => {
                placer
                    .surface_height(heightmap, wx, wz)
                    .map_or((wy, world_pos), |height| {
                        let new_y = height + offset + (wy - origin.y);
                        (new_y, Vector3::new(wx, new_y, wz))
                    })
            }
            None => (wy, world_pos),
        };
        let _ = world_pos;
        // Legacy pool elements ignore air after jigsaw replacement and custom processors.
        if skip_air && state.id.to_block_id() == pumpkin_data::Block::AIR.id {
            continue;
        }

        placer.set_block_state(&Vector3::new(wx, wy, wz), state);
        if queue_flowing {
            flowing_liquids.push(Vector3::new(wx, wy, wz));
        }
        // vanilla keeps a list of the placed blocks whose own fluid state is a source (`state.getFluidState().isSource()`): only
        // those are not counted as the adjacent source of the flowing-water second pass
        if apply_waterlogging && template_source && water_kind(state.id) == 2 {
            placed_positions.insert((wx, wy, wz));
        }

        // Create block entities for interactive blocks (furnaces, chests, etc.)
        let final_block = pumpkin_data::Block::from_id(state.id.to_block_id());
        let block_entity_id = get_block_entity_id(final_block.name);
        if block_entity_nbt.is_some() || block_entity_id.is_some() {
            let fallback_id = block_entity_id.unwrap_or(final_block.name);
            let mut placed_nbt = NbtCompound::new();

            placed_nbt.put_string("id", fallback_id.to_string());
            placed_nbt.put_int("x", wx);
            placed_nbt.put_int("y", wy);
            placed_nbt.put_int("z", wz);

            if let Some(template_nbt) = &block_entity_nbt {
                for (key, value) in &template_nbt.child_tags {
                    if key.as_ref() != "x" && key.as_ref() != "y" && key.as_ref() != "z" {
                        placed_nbt.child_tags.insert(key.clone(), value.clone());
                    }
                }
            }

            // vanilla `StructureTemplate.placeInWorld`: a `RandomizableContainer` block entity with template NBT gets
            // `LootTableSeed = random.nextLong()` from the piece's shared random, in placement order
            if block_entity_nbt.is_some()
                && is_randomizable_container(final_block.name)
                && let Some(random) = shared_random.as_deref_mut()
            {
                placed_nbt.put_long("LootTableSeed", random.next_i64());
            } else if placed_nbt.get_string("LootTable").is_some()
                && placed_nbt.get_long("LootTableSeed").is_none()
            {
                let mut random = LegacyRand::from_seed(hash_block_pos(wx, wy, wz) as u64);
                placed_nbt.put_long("LootTableSeed", random.next_i64());
            }

            placer.add_block_entity(placed_nbt);
        }
    }

    // Second pass: a block placed in flowing water becomes waterlogged once an adjacent (up, north, east, south, west)
    // water source that the template did not place exists. Neighbours outside the chunk box are not read.
    if let Some(bbox) = chunk_box {
        const DIRECTIONS: [(i32, i32, i32); 5] =
            [(0, 1, 0), (0, 0, -1), (1, 0, 0), (0, 0, 1), (-1, 0, 0)];
        let mut changed = true;
        while changed && !flowing_liquids.is_empty() {
            changed = false;
            flowing_liquids.retain(|pos| {
                let has_source = DIRECTIONS.iter().any(|(dx, dy, dz)| {
                    let adjacent = Vector3::new(pos.x + dx, pos.y + dy, pos.z + dz);
                    adjacent.x >= bbox.min.x
                        && adjacent.x <= bbox.max.x
                        && adjacent.y >= bbox.min.y
                        && adjacent.y <= bbox.max.y
                        && adjacent.z >= bbox.min.z
                        && adjacent.z <= bbox.max.z
                        && !placed_positions.contains(&(adjacent.x, adjacent.y, adjacent.z))
                        && water_kind(placer.get_block_state(&adjacent)) == 2
                });
                if !has_source {
                    return true;
                }
                let current = placer.get_block_state(pos).to_state();
                if let Some(waterlogged) = current.set_waterlogged(true) {
                    placer.set_block_state(pos, waterlogged);
                    changed = true;
                    return false;
                }
                true
            });
        }
    }
}

/// Vanilla `/place template` (`StructureTemplate.placeInWorld` with `StructurePlaceSettings`).
///
/// The template is mirrored, then rotated around the pivot at its own origin corner (not inside its bounds like structure pieces), and every block survives `BlockRotProcessor(integrity)` when `integrity` is below 1 (one `nextFloat` per block in template order, a block is dropped when the draw is above the integrity).
///
#[allow(clippy::too_many_arguments)]
pub fn place_template_at_pivot(
    placer: &mut impl BlockPlacer,
    template: &StructureTemplate,
    origin: Vector3<i32>,
    rotation: Rotation,
    mirror: Mirror,
    integrity: f32,
    random: &mut impl RandomImpl,
) {
    // vanilla `StructureTemplate.buildInfoList`: full blocks, then the other blocks, then blocks with NBT, each group sorted by
    // y, x, z (the order the processors, and with them the integrity random, see the blocks)
    let mut order: Vec<(u8, i32, i32, i32, usize)> = template
        .blocks
        .iter()
        .enumerate()
        .map(|(idx, block)| {
            let group = if block.nbt.is_some() {
                2
            } else {
                u8::from(
                    !BlockStateResolver::resolve(
                        &template.palette[block.state as usize],
                        Rotation::None,
                        Mirror::None,
                    )
                    .is_some_and(pumpkin_data::BlockState::is_full_cube),
                )
            };
            (group, block.pos.y, block.pos.x, block.pos.z, idx)
        })
        .collect();
    order.sort_unstable();
    // vanilla `StructurePlaceSettings.getRandomPalette` always draws `nextInt(palettes.size())` from the settings random
    // before the processors run, also for a single palette (one `next(31)` step of the legacy random)
    if integrity < 1.0 {
        random.next_bounded_i32(1);
    }
    for (_, _, _, _, idx) in order {
        let block = &template.blocks[idx];
        // the processor sees every template block (also the structure blocks and voids placement drops later)
        let dropped = integrity < 1.0 && random.next_f32() > integrity;
        let Some((state, block_entity_nbt)) =
            resolve_template_block_mirrored(template, block, rotation, mirror, false)
        else {
            continue;
        };
        if dropped {
            continue;
        }
        let local = StructureTemplate::transform_block_pos(
            block.pos,
            mirror,
            rotation,
            Vector3::new(0, 0, 0),
        );
        let pos = Vector3::new(origin.x + local.x, origin.y + local.y, origin.z + local.z);
        placer.set_block_state(&pos, state);
        let final_block = pumpkin_data::Block::from_id(state.id.to_block_id());
        let block_entity_id = get_block_entity_id(final_block.name);
        if block_entity_nbt.is_some() || block_entity_id.is_some() {
            let mut placed_nbt = NbtCompound::new();
            placed_nbt.put_string(
                "id",
                block_entity_id.unwrap_or(final_block.name).to_string(),
            );
            placed_nbt.put_int("x", pos.x);
            placed_nbt.put_int("y", pos.y);
            placed_nbt.put_int("z", pos.z);
            if let Some(template_nbt) = &block_entity_nbt {
                for (key, value) in &template_nbt.child_tags {
                    if key.as_ref() != "x" && key.as_ref() != "y" && key.as_ref() != "z" {
                        placed_nbt.child_tags.insert(key.clone(), value.clone());
                    }
                }
            }
            placer.add_block_entity(placed_nbt);
        }
    }
}

/// Fluid at a placed state for `APPLY_WATERLOGGING`: 0 no water, 1 flowing water, 2 source water (a water block of level 0,
/// a waterlogged block, kelp, seagrass or a bubble column).
pub(crate) fn water_kind(id: BlockStateId) -> u8 {
    use pumpkin_data::BlockId;
    if id.is_waterlogged() {
        return 2;
    }
    match id.to_block_id() {
        BlockId::KELP
        | BlockId::KELP_PLANT
        | BlockId::SEAGRASS
        | BlockId::TALL_SEAGRASS
        | BlockId::BUBBLE_COLUMN => 2,
        BlockId::WATER => {
            if pumpkin_data::block_properties::WaterLikeProperties::from_state_id(id).r#level == 0 {
                2
            } else {
                1
            }
        }
        _ => 0,
    }
}

/// Vanilla `StructureTemplate.updateShapeAtEdge` for stairs (`StructurePlaceSettings.knownShape == false`, the default for shipwrecks and ocean ruins).
///
/// Every placed stair that has a placed-set edge on a horizontal face (the neighbour in that direction was not placed) recomputes its shape from the final neighbours (`StairBlock.getStairsShape`), so a shape the template saved for a corner partner that is not there (ignored air, outside the piece) becomes `straight`.
///
/// Faces to a
/// neighbour outside `bounds` (another chunk) are not visited; that chunk's own pass handles its side.
#[expect(clippy::implicit_hasher, reason = "the maps are the default hasher's")]
#[expect(
    clippy::useless_let_if_seq,
    reason = "the branches follow vanilla's statements"
)]
pub fn update_stair_shapes_at_edge(
    chunk: &mut ProtoChunk,
    placed: &std::collections::HashSet<(i32, i32, i32)>,
    bounds: &pumpkin_util::math::block_box::BlockBox,
) {
    use pumpkin_data::block_properties::{
        HorizontalFacing, StairsShape, WhiteWoolStairsLikeProperties as Stairs,
    };
    use pumpkin_data::tag::Taggable;

    let inside = |p: &Vector3<i32>| {
        p.x >= bounds.min.x && p.x <= bounds.max.x && p.z >= bounds.min.z && p.z <= bounds.max.z
    };
    let read = |chunk: &ProtoChunk, p: Vector3<i32>| -> Option<Stairs> {
        if !inside(&p) {
            return None;
        }
        let id = chunk.get_block_state(&p);
        Block::from_state_id(id)
            .has_tag(&pumpkin_data::tag::Block::MINECRAFT_STAIRS)
            .then(|| Stairs::from_state_id(id))
    };
    let same_axis =
        |a: HorizontalFacing, b: HorizontalFacing| (a.to_offset().x != 0) == (b.to_offset().x != 0);
    let horizontals = [
        HorizontalFacing::North,
        HorizontalFacing::East,
        HorizontalFacing::South,
        HorizontalFacing::West,
    ];

    let mut updates = Vec::new();
    for &(x, y, z) in placed {
        let pos = Vector3::new(x, y, z);
        let Some(state) = read(chunk, pos) else {
            continue;
        };
        let on_edge = horizontals.iter().any(|d| {
            let n = pos + d.to_offset();
            inside(&n) && !placed.contains(&(n.x, n.y, n.z))
        });
        if !on_edge {
            continue;
        }
        let can_take_shape = |face: HorizontalFacing| {
            read(chunk, pos + face.to_offset())
                .is_none_or(|o| o.facing != state.facing || o.half != state.half)
        };
        let facing = state.facing;
        let mut shape = StairsShape::Straight;
        let mut decided = false;
        if let Some(front) = read(chunk, pos + facing.to_offset())
            && front.half == state.half
            && !same_axis(front.facing, facing)
            && can_take_shape(front.facing.opposite())
        {
            shape = if front.facing == facing.rotate_counter_clockwise() {
                StairsShape::OuterLeft
            } else {
                StairsShape::OuterRight
            };
            decided = true;
        }
        if !decided
            && let Some(back) = read(chunk, pos + facing.opposite().to_offset())
            && back.half == state.half
            && !same_axis(back.facing, facing)
            && can_take_shape(back.facing)
        {
            shape = if back.facing == facing.rotate_counter_clockwise() {
                StairsShape::InnerLeft
            } else {
                StairsShape::InnerRight
            };
        }
        if shape != state.shape {
            updates.push((pos, state, shape));
        }
    }
    for (pos, mut state, shape) in updates {
        let block = Block::from_state_id(chunk.get_block_state(&pos));
        state.shape = shape;
        let id = state.to_state_id(block);
        chunk.set_block_state(pos.x, pos.y, pos.z, BlockState::from_id(id));
    }
}

pub(crate) fn place_template_entities(
    chunk: &mut ProtoChunk,
    template: &StructureTemplate,
    origin: Vector3<i32>,
    rotation: Rotation,
    chunk_box: &pumpkin_util::math::block_box::BlockBox,
) {
    for entity in &template.entities {
        let block_pos = rotation.transform_pos(entity.block_pos, template.size);
        let world_block_pos = Vector3::new(
            origin.x + block_pos.x,
            origin.y + block_pos.y,
            origin.z + block_pos.z,
        );
        if !chunk_box.contains_pos(&world_block_pos) {
            continue;
        }
        chunk.add_structure_entity(template_entity_nbt(template, entity, origin, rotation));
    }
}

/// The NBT of every entity of `template` placed at `origin` with `rotation` (`Pos` set, `UUID` removed, yaw
/// rotated): vanilla `StructureTemplate.placeEntities` for a live placement (jigsaw block `Generate`).
#[must_use]
pub fn template_entity_nbts(
    template: &StructureTemplate,
    origin: Vector3<i32>,
    rotation: Rotation,
) -> Vec<NbtCompound> {
    template
        .entities
        .iter()
        .map(|entity| template_entity_nbt(template, entity, origin, rotation))
        .collect()
}

fn template_entity_nbt(
    template: &StructureTemplate,
    entity: &TemplateEntity,
    origin: Vector3<i32>,
    rotation: Rotation,
) -> NbtCompound {
    let pos = match rotation {
        Rotation::None => entity.pos,
        Rotation::Clockwise90 => Vector3::new(
            f64::from(template.size.z) - entity.pos.z,
            entity.pos.y,
            entity.pos.x,
        ),
        Rotation::Rotate180 => Vector3::new(
            f64::from(template.size.x) - entity.pos.x,
            entity.pos.y,
            f64::from(template.size.z) - entity.pos.z,
        ),
        Rotation::CounterClockwise90 => Vector3::new(
            entity.pos.z,
            entity.pos.y,
            f64::from(template.size.x) - entity.pos.x,
        ),
    };
    let mut nbt = entity.nbt.clone();
    nbt.put(
        "Pos",
        NbtTag::List(vec![
            (f64::from(origin.x) + pos.x).into(),
            (f64::from(origin.y) + pos.y).into(),
            (f64::from(origin.z) + pos.z).into(),
        ]),
    );
    nbt.child_tags.remove("UUID");

    if let Some(rotation_nbt) = nbt.get_list("Rotation")
        && rotation_nbt.len() == 2
    {
        let yaw = rotation_nbt[0].extract_float().unwrap_or_default()
            + match rotation {
                Rotation::None => 0.0,
                Rotation::Clockwise90 => 90.0,
                Rotation::Rotate180 => 180.0,
                Rotation::CounterClockwise90 => 270.0,
            };
        let pitch = rotation_nbt[1].extract_float().unwrap_or_default();
        nbt.put("Rotation", NbtTag::List(vec![yaw.into(), pitch.into()]));
    }

    nbt
}

/// Returns the block entity ID for blocks that require one, or None if not needed.
pub(crate) fn get_block_entity_id(block_name: &str) -> Option<&'static str> {
    let name = block_name.strip_prefix("minecraft:").unwrap_or(block_name);
    match name {
        "furnace" => Some("minecraft:furnace"),
        "chest" => Some("minecraft:chest"),
        "trapped_chest" => Some("minecraft:trapped_chest"),
        "barrel" => Some("minecraft:barrel"),
        "hopper" => Some("minecraft:hopper"),
        "dropper" => Some("minecraft:dropper"),
        "dispenser" => Some("minecraft:dispenser"),
        "brewing_stand" => Some("minecraft:brewing_stand"),
        "blast_furnace" => Some("minecraft:blast_furnace"),
        "smoker" => Some("minecraft:smoker"),
        "shulker_box" => Some("minecraft:shulker_box"),
        "bed" => Some("minecraft:bed"),
        "suspicious_sand" | "suspicious_gravel" => Some("minecraft:brushable_block"),
        "decorated_pot" => Some("minecraft:decorated_pot"),
        "spawner" => Some("minecraft:mob_spawner"),
        "trial_spawner" => Some("minecraft:trial_spawner"),
        "vault" => Some("minecraft:vault"),
        "crafter" => Some("minecraft:crafter"),
        "creaking_heart" => Some("minecraft:creaking_heart"),
        "chiseled_bookshelf" => Some("minecraft:chiseled_bookshelf"),
        "beehive" | "bee_nest" => Some("minecraft:beehive"),
        "campfire" | "soul_campfire" => Some("minecraft:campfire"),
        "sculk_sensor" | "calibrated_sculk_sensor" => Some("minecraft:sculk_sensor"),
        "sculk_catalyst" => Some("minecraft:sculk_catalyst"),
        "sculk_shrieker" => Some("minecraft:sculk_shrieker"),
        "dragon_head"
        | "dragon_wall_head"
        | "skeleton_skull"
        | "skeleton_wall_skull"
        | "wither_skeleton_skull"
        | "wither_skeleton_wall_skull"
        | "zombie_head"
        | "zombie_wall_head"
        | "player_head"
        | "player_wall_head"
        | "creeper_head"
        | "creeper_wall_head"
        | "piglin_head"
        | "piglin_wall_head" => Some("minecraft:skull"),
        "sign" | "oak_sign" | "spruce_sign" | "birch_sign" | "jungle_sign" | "acacia_sign"
        | "dark_oak_sign" | "mangrove_sign" | "cherry_sign" | "bamboo_sign" | "crimson_sign"
        | "warped_sign" | "pale_oak_sign" => Some("minecraft:sign"),
        "hanging_sign"
        | "oak_hanging_sign"
        | "spruce_hanging_sign"
        | "birch_hanging_sign"
        | "jungle_hanging_sign"
        | "acacia_hanging_sign"
        | "dark_oak_hanging_sign"
        | "mangrove_hanging_sign"
        | "cherry_hanging_sign"
        | "bamboo_hanging_sign"
        | "crimson_hanging_sign"
        | "warped_hanging_sign"
        | "pale_oak_hanging_sign" => Some("minecraft:hanging_sign"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pumpkin_data::Block;

    struct CollectingPlacer(Vec<BlockStateId>);

    impl BlockPlacer for CollectingPlacer {
        fn get_block_state(&self, _pos: &Vector3<i32>) -> BlockStateId {
            Block::AIR.default_state.id
        }

        fn set_block_state(&mut self, _pos: &Vector3<i32>, state: &BlockState) {
            self.0.push(state.id);
        }

        fn add_block_entity(&mut self, _nbt: NbtCompound) {}
    }

    #[test]
    fn structure_void_is_never_placed() {
        let mut placed_templates = 0;

        for name in all_template_names() {
            let Some(template) = get_template(name) else {
                continue;
            };

            let mut placer = CollectingPlacer(Vec::new());
            place_template(
                &mut placer,
                &template,
                Vector3::new(0, 0, 0),
                (0, 0),
                Rotation::None,
                false,
                false,
                &[],
                None,
            );

            for state_id in &placer.0 {
                assert_ne!(
                    state_id.to_block_id(),
                    Block::STRUCTURE_VOID.id,
                    "{name} placed a structure void"
                );
            }

            placed_templates += 1;
        }

        assert!(placed_templates > 0);
    }
}
