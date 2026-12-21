//! Structures whose `spawn_overrides` change what spawns inside them.
//!
//! Structures whose `spawn_overrides` change what spawns inside them (vanilla `ChunkGenerator.getMobsAt` with
//! `StructureManager.getStructureAt` / `getStructureWithPieceAt`), loaded chunks keep no structure starts, so the boxes
//! that matter for spawning are saved with the chunk's custom data when it is generated.

use pumpkin_data::structures::StructureKeys;
use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};
use pumpkin_util::math::block_box::BlockBox;

use crate::generation::{proto_chunk::ProtoChunk, structure::structures::StructureInstance};

pub const NAMESPACE: &str = "pumpkin";
pub const KEY: &str = "spawn_structures";

/// Structures with spawn overrides in 26.3 (ancient city and trial chambers override every category with nothing).
pub const SPAWN_OVERRIDE_STRUCTURES: [StructureKeys; 6] = [
    StructureKeys::Fortress,
    StructureKeys::Monument,
    StructureKeys::PillagerOutpost,
    StructureKeys::SwampHut,
    StructureKeys::AncientCity,
    StructureKeys::TrialChambers,
];

fn box_to_ints(b: &BlockBox, out: &mut Vec<i32>) {
    out.extend([b.min.x, b.min.y, b.min.z, b.max.x, b.max.y, b.max.z]);
}

/// The overriding structures that reach `proto`'s chunk: their whole box and the piece boxes touching the chunk.
#[must_use]
pub fn collect_spawn_structures(proto: &ProtoChunk) -> Option<NbtTag> {
    let chunk_min_x = proto.x << 4;
    let chunk_min_z = proto.z << 4;
    let mut entries: Vec<NbtTag> = Vec::new();
    let mut seen: Vec<*const ()> = Vec::new();
    let sources = proto
        .structure_starts
        .iter()
        .map(|(key, instance)| {
            let collector = match instance {
                StructureInstance::Start(position) => &position.collector,
                StructureInstance::Reference(collector) => collector,
            };
            (*key, collector)
        })
        .chain(
            proto
                .structure_references
                .iter()
                .map(|(key, collector)| (*key, collector)),
        );
    for (key, collector) in sources {
        if !SPAWN_OVERRIDE_STRUCTURES.contains(&key) {
            continue;
        }
        let ptr = std::sync::Arc::as_ptr(collector).cast::<()>();
        if seen.contains(&ptr) {
            continue;
        }
        seen.push(ptr);
        let mut collector = collector
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut full = Vec::with_capacity(6);
        box_to_ints(&collector.get_bounding_box(), &mut full);
        let mut pieces: Vec<i32> = Vec::new();
        for piece in &collector.pieces {
            let b = piece.bounding_box();
            if b.intersects_raw_xz(chunk_min_x, chunk_min_z, chunk_min_x + 15, chunk_min_z + 15) {
                box_to_ints(&b, &mut pieces);
            }
        }
        let mut entry = NbtCompound::new();
        entry.put_string("id", key.to_name().to_string());
        entry.put("bb", NbtTag::IntArray(full));
        entry.put("pieces", NbtTag::IntArray(pieces));
        entries.push(NbtTag::Compound(entry));
    }
    (!entries.is_empty()).then_some(NbtTag::List(entries))
}

/// Saved structures whose whole box and/or one piece box contain `(x, y, z)`: `(key, in whole box, in a piece)`.
#[must_use]
pub fn structures_at(tag: &NbtTag, x: i32, y: i32, z: i32) -> Vec<(StructureKeys, bool, bool)> {
    let mut hits = Vec::new();
    let NbtTag::List(list) = tag else {
        return hits;
    };
    let contains = |b: &[i32]| -> bool {
        b.len() >= 6 && x >= b[0] && x <= b[3] && y >= b[1] && y <= b[4] && z >= b[2] && z <= b[5]
    };
    for item in list {
        let Some(entry) = item.extract_compound() else {
            continue;
        };
        let Some(key) = entry.get_string("id").and_then(StructureKeys::from_name) else {
            continue;
        };
        let full = entry.get_int_array("bb").is_some_and(&contains);
        let piece = entry
            .get_int_array("pieces")
            .is_some_and(|p| p.as_chunks::<6>().0.iter().any(|c| contains(c)));
        if full || piece {
            hits.push((key, full, piece));
        }
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, bb: [i32; 6], pieces: Vec<i32>) -> NbtTag {
        let mut c = NbtCompound::new();
        c.put_string("id", id.to_string());
        c.put("bb", NbtTag::IntArray(bb.to_vec()));
        c.put("pieces", NbtTag::IntArray(pieces));
        NbtTag::Compound(c)
    }

    #[test]
    fn whole_box_and_piece_boxes_are_checked_separately() {
        let tag = NbtTag::List(vec![entry(
            "fortress",
            [0, 30, 0, 40, 60, 40],
            vec![0, 30, 0, 9, 40, 9, 30, 30, 30, 40, 40, 40],
        )]);
        // Inside the whole box but in no piece.
        assert_eq!(
            structures_at(&tag, 20, 35, 20),
            vec![(StructureKeys::Fortress, true, false)]
        );
        // Inside the second piece.
        assert_eq!(
            structures_at(&tag, 35, 35, 35),
            vec![(StructureKeys::Fortress, true, true)]
        );
        assert!(structures_at(&tag, 100, 35, 100).is_empty());
    }
}
