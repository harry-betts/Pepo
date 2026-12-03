//! The vanilla chunk `structures` compound (`SerializableChunkData.packStructureData`, `StructureStart.createTag`,
//! `StructurePiece.createTag`).
//!
//! A loaded chunk does not keep live structure starts (placement is always re-derived from the seed). The compound is
//! kept as serialized bytes in the chunk's custom data, written back to the `structures` root tag, and preserved as
//! read for chunks that came from disk (including vanilla worlds).

use std::io::Cursor;

use pumpkin_data::{Mirror, Rotation, structures::StructureKeys};
use pumpkin_nbt::{Nbt, compound::NbtCompound, deserializer::NbtReadHelperJava, tag::NbtTag};
use pumpkin_util::{BlockDirection, math::block_box::BlockBox, math::vector3::Vector3};

use crate::generation::{
    proto_chunk::ProtoChunk,
    structure::{
        piece::StructurePieceType,
        structures::{StructureInstance, StructurePiecesCollector, stronghold::EntranceType},
    },
};

pub const NAMESPACE: &str = "pumpkin";
pub const KEY: &str = "structures_nbt";

/// Vanilla `ChunkPos.pack`.
#[must_use]
pub const fn pack_chunk(x: i32, z: i32) -> i64 {
    (x as u32 as i64) | ((z as u32 as i64) << 32)
}

fn namespaced(name: &str) -> String {
    if name.contains(':') {
        name.to_string()
    } else {
        format!("minecraft:{name}")
    }
}

const fn box_ints(b: &BlockBox) -> [i32; 6] {
    [b.min.x, b.min.y, b.min.z, b.max.x, b.max.y, b.max.z]
}

pub(crate) fn box_tag(b: &BlockBox) -> NbtTag {
    NbtTag::IntArray(box_ints(b).to_vec())
}

/// Vanilla `Direction.get2DDataValue`, `-1` for no (or a vertical) orientation.
pub(crate) const fn direction_2d(direction: Option<BlockDirection>) -> i8 {
    match direction {
        Some(BlockDirection::South) => 0,
        Some(BlockDirection::West) => 1,
        Some(BlockDirection::North) => 2,
        Some(BlockDirection::East) => 3,
        _ => -1,
    }
}

pub(crate) fn put_rotation(nbt: &mut NbtCompound, name: &str, rotation: Rotation) {
    let value = match rotation {
        Rotation::None => "NONE",
        Rotation::Clockwise90 => "CLOCKWISE_90",
        Rotation::Rotate180 => "CLOCKWISE_180",
        Rotation::CounterClockwise90 => "COUNTERCLOCKWISE_90",
    };
    nbt.put_string(name, value.to_string());
}

pub(crate) fn put_mirror(nbt: &mut NbtCompound, name: &str, mirror: Mirror) {
    let value = match mirror {
        Mirror::None => "NONE",
        Mirror::LeftRight => "LEFT_RIGHT",
        Mirror::FrontBack => "FRONT_BACK",
    };
    nbt.put_string(name, value.to_string());
}

/// Common data of vanilla `TemplateStructurePiece` (its orientation is always north).
pub(crate) fn put_template(nbt: &mut NbtCompound, template: &str, position: Vector3<i32>) {
    nbt.put_string("Template", template.to_string());
    nbt.put_int("TPX", position.x);
    nbt.put_int("TPY", position.y);
    nbt.put_int("TPZ", position.z);
    nbt.put_int("O", 2);
}

/// [`put_template`] for templates vanilla saves as a full identifier.
pub(crate) fn put_template_id(nbt: &mut NbtCompound, template: &str, position: Vector3<i32>) {
    put_template(nbt, &namespaced(template), position);
}

/// Common data of vanilla `ScatteredFeaturePiece`.
pub(crate) fn put_scattered(
    nbt: &mut NbtCompound,
    width: i32,
    height: i32,
    depth: i32,
    height_position: i32,
) {
    nbt.put_int("Width", width);
    nbt.put_int("Height", height);
    nbt.put_int("Depth", depth);
    nbt.put_int("HPos", height_position);
}

pub(crate) fn put_entry_door(nbt: &mut NbtCompound, door: &EntranceType) {
    let value = match door {
        EntranceType::Opening => "OPENING",
        EntranceType::WoodDoor => "WOOD_DOOR",
        EntranceType::Grates => "GRATES",
        EntranceType::IronDoor => "IRON_DOOR",
    };
    nbt.put_string("EntryDoor", value.to_string());
}

/// The registered (lower case) vanilla `StructurePieceType` id.
const fn piece_id(piece: StructurePieceType) -> &'static str {
    use StructurePieceType as T;
    match piece {
        T::MineshaftCorridor => "minecraft:mscorridor",
        T::MineshaftCrossing => "minecraft:mscrossing",
        T::MineshaftRoom => "minecraft:msroom",
        T::MineshaftStairs => "minecraft:msstairs",
        T::NetherFortressBridgeCrossing => "minecraft:nebcr",
        T::NetherFortressBridgeEnd => "minecraft:nebef",
        T::NetherFortressBridge => "minecraft:nebs",
        T::NetherFortressCorridorStairs => "minecraft:neccs",
        T::NetherFortressCorridorBalcony => "minecraft:nectb",
        T::NetherFortressCorridorExit => "minecraft:nece",
        T::NetherFortressCorridorCrossing => "minecraft:nescsc",
        T::NetherFortressCorridorLeftTurn => "minecraft:nesclt",
        T::NetherFortressSmallCorridor => "minecraft:nesc",
        T::NetherFortressCorridorRightTurn => "minecraft:nescrt",
        T::NetherFortressCorridorNetherWartsRoom => "minecraft:necsr",
        T::NetherFortressBridgePlatform => "minecraft:nemt",
        T::NetherFortressBridgeSmallCrossing => "minecraft:nerc",
        T::NetherFortressBridgeStairs => "minecraft:nesr",
        T::NetherFortressStart => "minecraft:nestart",
        T::StrongholdChestCorridor => "minecraft:shcc",
        T::StrongholdSmallCorridor => "minecraft:shfc",
        T::StrongholdFiveWayCrossing => "minecraft:sh5c",
        T::StrongholdLeftTurn => "minecraft:shlt",
        T::StrongholdLibrary => "minecraft:shli",
        T::StrongholdPortalRoom => "minecraft:shpr",
        T::StrongholdPrisonHall => "minecraft:shph",
        T::StrongholdRightTurn => "minecraft:shrt",
        T::StrongholdSquareRoom => "minecraft:shrc",
        T::StrongholdSpiralStaircase => "minecraft:shsd",
        T::StrongholdStart => "minecraft:shstart",
        T::StrongholdCorridor => "minecraft:shs",
        T::StrongholdStairs => "minecraft:shssd",
        T::JungleTemple => "minecraft:tejp",
        T::OceanTemple => "minecraft:orp",
        T::Igloo => "minecraft:iglu",
        T::RuinedPortal => "minecraft:rupo",
        T::SwampHut => "minecraft:tesh",
        T::DesertTemple => "minecraft:tedp",
        T::OceanMonumentBase => "minecraft:omb",
        T::OceanMonumentCoreRoom => "minecraft:omcr",
        T::OceanMonumentDoubleXRoom => "minecraft:omdxr",
        T::OceanMonumentDoubleXYRoom => "minecraft:omdxyr",
        T::OceanMonumentDoubleYRoom => "minecraft:omdyr",
        T::OceanMonumentDoubleYZRoom => "minecraft:omdyzr",
        T::OceanMonumentDoubleZRoom => "minecraft:omdzr",
        T::OceanMonumentEntryRoom => "minecraft:omentry",
        T::OceanMonumentPenthouse => "minecraft:ompenthouse",
        T::OceanMonumentSimpleRoom => "minecraft:omsimple",
        T::OceanMonumentSimpleTopRoom => "minecraft:omsimplet",
        T::OceanMonumentWingRoom => "minecraft:omwr",
        T::EndCity => "minecraft:ecp",
        T::WoodlandMansion => "minecraft:wmp",
        T::BuriedTreasure => "minecraft:btp",
        T::Shipwreck => "minecraft:shipwreck",
        T::NetherFossil => "minecraft:nefos",
        T::Jigsaw => "minecraft:jigsaw",
    }
}

/// Vanilla `StructureStart.createTag`; `None` when no piece is saved (vanilla would load that as an invalid start).
#[must_use]
pub fn start_to_nbt(key: StructureKeys, collector: &StructurePiecesCollector) -> Option<NbtCompound> {
    let mut children = Vec::with_capacity(collector.pieces.len());
    for piece in &collector.pieces {
        if !piece.is_saved() {
            continue;
        }
        let base = piece.get_structure_piece();
        let mut id = piece_id(base.r#type);
        // The first fortress piece is vanilla's `StartPiece`, a bridge crossing with its own id.
        if children.is_empty()
            && key == StructureKeys::Fortress
            && base.r#type == StructurePieceType::NetherFortressBridgeCrossing
        {
            id = piece_id(StructurePieceType::NetherFortressStart);
        }
        let mut nbt = NbtCompound::new();
        nbt.put_string("id", id.to_string());
        nbt.put("BB", box_tag(&base.bounding_box));
        nbt.put_int("O", i32::from(direction_2d(base.facing)));
        nbt.put_int("GD", base.chain_length as i32);
        piece.save_data(&mut nbt);
        children.push(NbtTag::Compound(nbt));
    }
    if children.is_empty() {
        return None;
    }
    let (chunk_x, chunk_z) = collector.start_chunk;
    let mut start = NbtCompound::new();
    start.put_string("id", namespaced(key.to_name()));
    start.put_int("ChunkX", chunk_x);
    start.put_int("ChunkZ", chunk_z);
    start.put_int("references", 0);
    start.put_list("Children", children);
    Some(start)
}

/// The `structures` compound of a generated chunk, `None` when it has neither starts nor references.
#[must_use]
pub fn collect_structures(proto: &ProtoChunk) -> Option<NbtCompound> {
    let mut starts = NbtCompound::new();
    for (key, instance) in &proto.structure_starts {
        let StructureInstance::Start(position) = instance else {
            continue;
        };
        let collector = position
            .collector
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(start) = start_to_nbt(*key, &collector) {
            starts.put_compound(&namespaced(key.to_name()), start);
        }
    }

    let mut references: Vec<(StructureKeys, Vec<i64>)> = Vec::new();
    for (key, collector) in &proto.structure_references {
        let packed = {
            let collector = collector
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if collector.pieces.is_empty() {
                continue;
            }
            pack_chunk(collector.start_chunk.0, collector.start_chunk.1)
        };
        if let Some((_, chunks)) = references.iter_mut().find(|(k, _)| k == key) {
            if !chunks.contains(&packed) {
                chunks.push(packed);
            }
        } else {
            references.push((*key, vec![packed]));
        }
    }

    if starts.is_empty() && references.is_empty() {
        return None;
    }
    let mut reference_tag = NbtCompound::new();
    for (key, chunks) in references {
        reference_tag.put(&namespaced(key.to_name()), NbtTag::LongArray(chunks));
    }
    let mut structures = NbtCompound::new();
    structures.put_compound("starts", starts);
    structures.put_compound("References", reference_tag);
    Some(structures)
}

/// Vanilla always writes both sub compounds, also when empty.
#[must_use]
pub fn empty_structures() -> NbtCompound {
    let mut structures = NbtCompound::new();
    structures.put_compound("starts", NbtCompound::new());
    structures.put_compound("References", NbtCompound::new());
    structures
}

/// Whether the compound holds a start or a reference worth keeping.
#[must_use]
pub fn has_content(structures: &NbtCompound) -> bool {
    ["starts", "References"]
        .iter()
        .any(|name| structures.get_compound(name).is_some_and(|c| !c.is_empty()))
}

/// Puts `structures`, serialized, into chunk custom data.
pub fn store(custom_data: &mut NbtCompound, structures: NbtCompound) {
    let bytes = Nbt::new(String::new(), structures).write_unnamed();
    let array: Box<[i8]> = bytes.iter().map(|&b| b as i8).collect();
    let mut namespace = match custom_data.child_tags.remove(NAMESPACE) {
        Some(NbtTag::Compound(compound)) => compound,
        _ => NbtCompound::new(),
    };
    namespace.put(KEY, NbtTag::ByteArray(array));
    custom_data.put_compound(NAMESPACE, namespace);
}

/// Removes the serialized compound from chunk custom data and decodes it.
pub fn take(custom_data: &mut NbtCompound) -> Option<NbtCompound> {
    let Some(NbtTag::Compound(namespace)) = custom_data.child_tags.get_mut(NAMESPACE) else {
        return None;
    };
    let tag = namespace.child_tags.remove(KEY)?;
    if namespace.is_empty() {
        custom_data.child_tags.remove(NAMESPACE);
    }
    let NbtTag::ByteArray(array) = tag else {
        return None;
    };
    let bytes: Vec<u8> = array.iter().map(|&b| b as u8).collect();
    let mut cursor = Cursor::new(&bytes[..]);
    let mut reader = NbtReadHelperJava::new(&mut cursor);
    Nbt::read_unnamed(&mut reader).ok().map(|nbt| nbt.root_tag)
}

/// Whether chunk custom data already carries a `structures` compound.
#[must_use]
pub fn is_stored(custom_data: &NbtCompound) -> bool {
    custom_data
        .get_compound(NAMESPACE)
        .is_some_and(|namespace| namespace.get_byte_array(KEY).is_some())
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use pumpkin_data::dimension::Dimension;
    use pumpkin_util::world_seed::Seed;

    use super::*;
    use crate::generation::{
        get_world_gen,
        structure::structures::{StructurePiece, StructurePosition},
    };

    fn collector() -> StructurePiecesCollector {
        let mut collector = StructurePiecesCollector::new();
        let mut piece = StructurePiece::new(
            StructurePieceType::NetherFortressBridgeCrossing,
            BlockBox::new(-20, 40, 30, -2, 49, 48),
            0,
        );
        piece.set_facing(Some(BlockDirection::East));
        collector.add_piece(Box::new(piece));
        collector.start_chunk = (-2, 3);
        collector
    }

    #[test]
    fn chunk_pos_packs_like_vanilla() {
        assert_eq!(pack_chunk(0, 0), 0);
        assert_eq!(pack_chunk(1, 2), 0x0000_0002_0000_0001);
        assert_eq!(pack_chunk(-1, 0), 0x0000_0000_FFFF_FFFF);
        assert_eq!(pack_chunk(0, -1), 0xFFFF_FFFF_0000_0000_u64 as i64);
    }

    #[test]
    fn start_tag_has_vanilla_fields() {
        let start = start_to_nbt(StructureKeys::Fortress, &collector()).expect("start");
        assert_eq!(start.get_string("id"), Some("minecraft:fortress"));
        assert_eq!(start.get_int("ChunkX"), Some(-2));
        assert_eq!(start.get_int("ChunkZ"), Some(3));
        assert_eq!(start.get_int("references"), Some(0));
        let children = start.get_list("Children").expect("children");
        let piece = children[0].extract_compound().expect("compound");
        assert_eq!(piece.get_string("id"), Some("minecraft:nestart"));
        assert_eq!(piece.get_int("O"), Some(3));
        assert_eq!(piece.get_int("GD"), Some(0));
        assert_eq!(
            piece.get_int_array("BB"),
            Some(&[-20, 40, 30, -2, 49, 48][..])
        );
    }

    #[test]
    fn empty_collector_is_not_saved() {
        assert!(start_to_nbt(StructureKeys::Fortress, &StructurePiecesCollector::new()).is_none());
    }

    #[test]
    fn custom_data_round_trip() {
        let mut structures = empty_structures();
        let mut references = NbtCompound::new();
        references.put(
            "minecraft:fortress",
            NbtTag::LongArray(vec![pack_chunk(-2, 3)]),
        );
        structures.put_compound("References", references);
        let mut custom = NbtCompound::new();
        store(&mut custom, structures);
        assert!(is_stored(&custom));
        let decoded = take(&mut custom).expect("decodes");
        assert!(custom.is_empty());
        assert!(has_content(&decoded));
        assert_eq!(
            decoded
                .get_compound("References")
                .and_then(|r| r.get_long_array("minecraft:fortress")),
            Some(&[pack_chunk(-2, 3)][..])
        );
    }

    #[test]
    fn generated_chunk_collects_starts_and_references() {
        let world_gen = get_world_gen(
            Seed(0),
            Dimension::OVERWORLD,
            false,
            Vec::new(),
            String::new(),
        );
        let mut proto = ProtoChunk::new(-2, 3, &world_gen);
        assert!(collect_structures(&proto).is_none());
        let collector = Arc::new(Mutex::new(collector()));
        proto.structure_starts.insert(
            StructureKeys::Fortress,
            StructureInstance::Start(StructurePosition {
                start_pos: pumpkin_util::math::position::BlockPos::new(-20, 40, 30),
                collector: collector.clone(),
            }),
        );
        proto
            .structure_references
            .push((StructureKeys::Fortress, collector));
        let structures = collect_structures(&proto).expect("structures");
        assert!(
            structures
                .get_compound("starts")
                .and_then(|s| s.get_compound("minecraft:fortress"))
                .is_some()
        );
        assert_eq!(
            structures
                .get_compound("References")
                .and_then(|r| r.get_long_array("minecraft:fortress")),
            Some(&[pack_chunk(-2, 3)][..])
        );
    }
}
