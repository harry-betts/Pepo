//! The saved form of structure pieces (D45): vanilla's `StructurePiece.createTag` / `addAdditionalSaveData`, written for
//! the `Children` list of a `structures.starts` entry.
//!
//! Nothing here is kept in memory: the chunk writer derives a start through the bounded start memo (`placement.rs`),
//! serialises its pieces with [`start_children`] and drops the result again. Every piece type the generators can add to
//! a start is handled in [`piece_nbt`]; a piece that reaches the fallback arm is a bug (`every_piece_type_is_serialised`
//! checks the sources).

use pumpkin_data::{Mirror, Rotation};
use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};
use pumpkin_util::{BlockDirection, math::block_box::BlockBox};

use crate::generation::structure::{
    piece::StructurePieceType,
    structures::{
        StructurePiece, StructurePieceBase, StructurePiecesCollector,
        buried_treasure::BuriedTreasurePiece,
        desert_pyramid::DesertPyramidPiece,
        end_city::EndCityTemplatePiece,
        igloo::IglooPiece,
        jigsaw::{JigsawProjection, PoolElementKind, PoolElementStructurePiece, ProcessorListRef},
        jigsaw_placement::LiquidSettings,
        jungle_temple::JungleTemplePiece,
        mansion::MansionTemplatePiece,
        mineshaft::{
            MineShaftCorridor, MineShaftCrossing, MineShaftRoom, MineShaftStairs, MineshaftType,
        },
        nether_fortress::{
            bridge::BridgePiece, bridge_crossing::BridgeCrossingPiece, bridge_end::BridgeEndPiece,
            bridge_platform::BridgePlatformPiece, bridge_small_crossing::BridgeSmallCrossingPiece,
            bridge_stairs::BridgeStairsPiece, corridor_balcony::CorridorBalconyPiece,
            corridor_crossing::CorridorCrossingPiece, corridor_exit::CorridorExitPiece,
            corridor_left_turn::CorridorLeftTurnPiece,
            corridor_nether_warts_room::CorridorNetherWartsRoomPiece,
            corridor_right_turn::CorridorRightTurnPiece, corridor_stairs::CorridorStairsPiece,
            small_corridor::SmallCorridorPiece as FortressSmallCorridorPiece,
        },
        nether_fossil::NetherFossilPiece,
        ocean_monument::MonumentBuilding,
        ocean_ruin::OceanRuinPiece,
        ruined_portal::{RuinedPortalPiece, VerticalPlacement},
        shipwreck::ShipwreckPiece,
        stronghold::{
            EntranceType, chest_corridor::ChestCorridorPiece, corridor::CorridorPiece,
            corridor::SmallCorridorPiece, five_way_crossing::FiveWayCrossingPiece,
            left_turn::LeftTurnPiece, library::LibraryPiece, portal_room::PortalRoomPiece,
            prison_hall::PrisonHallPiece, right_turn::RightTurnPiece,
            spiral_staircase::SpiralStaircasePiece, square_room::SquareRoomPiece,
            stairs::StairsPiece,
        },
        swamp_hut::SwampHutPiece,
    },
    template::TemplatePiece,
};

/// Vanilla `Direction.get2DDataValue`, `-1` for no orientation.
const fn direction_2d(direction: Option<BlockDirection>) -> i32 {
    match direction {
        Some(BlockDirection::South) => 0,
        Some(BlockDirection::West) => 1,
        Some(BlockDirection::North) => 2,
        Some(BlockDirection::East) => 3,
        _ => -1,
    }
}

/// The name vanilla's `Rotation` codec writes (`Enum.name()`).
const fn rotation_name(rotation: Rotation) -> &'static str {
    match rotation {
        Rotation::None => "NONE",
        Rotation::Clockwise90 => "CLOCKWISE_90",
        Rotation::Rotate180 => "CLOCKWISE_180",
        Rotation::CounterClockwise90 => "COUNTERCLOCKWISE_90",
    }
}

const fn mirror_name(mirror: Mirror) -> &'static str {
    match mirror {
        Mirror::None => "NONE",
        Mirror::LeftRight => "LEFT_RIGHT",
        Mirror::FrontBack => "FRONT_BACK",
    }
}

/// `BoundingBox.CODEC`: six ints, min then max.
#[must_use]
pub fn box_tag(bounds: &BlockBox) -> NbtTag {
    NbtTag::IntArray(vec![
        bounds.min.x,
        bounds.min.y,
        bounds.min.z,
        bounds.max.x,
        bounds.max.y,
        bounds.max.z,
    ])
}

fn namespaced(name: &str) -> String {
    if name.contains(':') {
        name.to_owned()
    } else {
        format!("minecraft:{name}")
    }
}

/// The registry id of a piece type (`StructurePieceType` registry, lower case).
const fn type_id(r#type: StructurePieceType) -> &'static str {
    use StructurePieceType as T;
    match r#type {
        T::MineshaftCorridor => "minecraft:mscorridor",
        T::MineshaftCrossing => "minecraft:mscrossing",
        T::MineshaftRoom => "minecraft:msroom",
        T::MineshaftStairs => "minecraft:msstairs",
        // vanilla's fortress start is a `BridgeCrossing` and keeps that type
        T::NetherFortressBridgeCrossing | T::NetherFortressStart => "minecraft:nebcr",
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

/// Vanilla's `StructurePiece.orientation` of a piece type whose orientation is not the generator's facing:
/// `TemplateStructurePiece` pieces are always `NORTH`, jigsaw and buried treasure pieces have none.
const fn fixed_orientation(r#type: StructurePieceType) -> Option<i32> {
    use StructurePieceType as T;
    match r#type {
        T::Igloo
        | T::NetherFossil
        | T::OceanTemple
        | T::RuinedPortal
        | T::Shipwreck
        | T::WoodlandMansion
        | T::EndCity => Some(2),
        T::Jigsaw | T::BuriedTreasure => Some(-1),
        _ => None,
    }
}

/// `StructurePiece.createTag` without the type specific part.
fn base_tag(piece: &StructurePiece) -> NbtCompound {
    let mut tag = NbtCompound::new();
    tag.put_string("id", type_id(piece.r#type).to_owned());
    tag.put("BB", box_tag(&piece.bounding_box));
    tag.put_int(
        "O",
        fixed_orientation(piece.r#type).unwrap_or_else(|| direction_2d(piece.facing)),
    );
    // a jigsaw piece is built with generation depth 0 (its chain length is only the expansion bookkeeping)
    tag.put_int(
        "GD",
        if piece.r#type == StructurePieceType::Jigsaw {
            0
        } else {
            piece.chain_length as i32
        },
    );
    tag
}

/// `ScatteredFeaturePiece.addAdditionalSaveData`.
fn scattered(tag: &mut NbtCompound, piece: &StructurePiece, h_pos: i32) {
    let bounds = &piece.bounding_box;
    // vanilla keeps the width / height / depth of the first box; the box only moves vertically
    let along_x = matches!(
        piece.facing,
        Some(BlockDirection::North | BlockDirection::South) | None
    );
    let (size_x, size_z) = (
        bounds.max.x - bounds.min.x + 1,
        bounds.max.z - bounds.min.z + 1,
    );
    tag.put_int("Width", if along_x { size_x } else { size_z });
    tag.put_int("Height", bounds.max.y - bounds.min.y + 1);
    tag.put_int("Depth", if along_x { size_z } else { size_x });
    tag.put_int("HPos", h_pos);
}

/// `TemplateStructurePiece.addAdditionalSaveData`.
fn template(tag: &mut NbtCompound, name: &str, position: (i32, i32, i32)) {
    tag.put_int("TPX", position.0);
    tag.put_int("TPY", position.1);
    tag.put_int("TPZ", position.2);
    tag.put_string("Template", name.to_owned());
}

const fn projection_name(projection: JigsawProjection) -> &'static str {
    match projection {
        JigsawProjection::Rigid => "rigid",
        JigsawProjection::TerrainMatching => "terrain_matching",
    }
}

/// The `StructurePoolElement` codec of a jigsaw piece's element.
fn pool_element(kind: &PoolElementKind, projection: JigsawProjection) -> NbtCompound {
    let mut tag = NbtCompound::new();
    match kind {
        PoolElementKind::Empty => {
            tag.put_string("element_type", "minecraft:empty_pool_element".to_owned());
        }
        PoolElementKind::Single {
            template,
            processors,
            legacy,
            ..
        } => {
            tag.put_string(
                "element_type",
                if *legacy {
                    "minecraft:legacy_single_pool_element"
                } else {
                    "minecraft:single_pool_element"
                }
                .to_owned(),
            );
            tag.put_string("location", namespaced(template));
            // a pool's inline (empty) processor list is saved inline, a named one by id
            match processors {
                ProcessorListRef::Named(name) => tag.put_string("processors", namespaced(name)),
                ProcessorListRef::Empty => {
                    let mut inline = NbtCompound::new();
                    inline.put_list("processors", Vec::new());
                    tag.put_compound("processors", inline);
                }
            }
            tag.put_string("projection", projection_name(projection).to_owned());
        }
        PoolElementKind::List(elements) => {
            tag.put_string("element_type", "minecraft:list_pool_element".to_owned());
            tag.put_list(
                "elements",
                elements
                    .iter()
                    .map(|element| NbtTag::Compound(pool_element(element, projection)))
                    .collect(),
            );
            tag.put_string("projection", projection_name(projection).to_owned());
        }
        PoolElementKind::Feature(feature) => {
            tag.put_string("element_type", "minecraft:feature_pool_element".to_owned());
            tag.put_string("feature", namespaced(feature.to_name()));
            tag.put_string("projection", projection_name(projection).to_owned());
        }
    }
    tag
}

fn jigsaw(piece: &PoolElementStructurePiece, tag: &mut NbtCompound) {
    // The placement grows the free-space box of a child by the expansion hack (`expand_to`), and the piece keeps that box;
    // vanilla's piece box is the template box (`StructurePoolElement.getBoundingBox`), which is what a chunk written by
    // vanilla holds, so the saved box ends at the template's top.
    if matches!(
        piece.element.kind,
        PoolElementKind::Single { .. } | PoolElementKind::List(_)
    ) {
        let natural = piece.element.get_bounding_box(piece.pos, piece.rotation);
        let mut saved = piece.piece.bounding_box;
        saved.max.y = saved
            .max
            .y
            .min(saved.min.y + (natural.max.y - natural.min.y));
        tag.put("BB", box_tag(&saved));
    }
    tag.put_int("PosX", piece.pos.0.x);
    tag.put_int("PosY", piece.pos.0.y);
    tag.put_int("PosZ", piece.pos.0.z);
    tag.put_int("ground_level_delta", piece.ground_level_delta);
    tag.put_compound(
        "pool_element",
        pool_element(&piece.element.kind, piece.element.projection),
    );
    tag.put_string("rotation", rotation_name(piece.rotation).to_owned());
    tag.put_list(
        "junctions",
        piece
            .junctions
            .iter()
            .map(|junction| {
                let mut tag = NbtCompound::new();
                tag.put_int("source_x", junction.source_x);
                tag.put_int("source_ground_y", junction.source_ground_y);
                tag.put_int("source_z", junction.source_z);
                tag.put_int("delta_y", junction.delta_y);
                tag.put_string("dest_proj", projection_name(junction.projection).to_owned());
                NbtTag::Compound(tag)
            })
            .collect(),
    );
    // `liquid_settings` is an optional field whose default (`apply_waterlogging`) is not written
    if piece.liquid_settings == LiquidSettings::IgnoreWaterlogDone {
        tag.put_string("liquid_settings", "ignore_waterlogging".to_owned());
    }
}

const fn door_name(door: EntranceType) -> &'static str {
    match door {
        EntranceType::Opening => "OPENING",
        EntranceType::WoodDoor => "WOOD_DOOR",
        EntranceType::Grates => "GRATES",
        EntranceType::IronDoor => "IRON_DOOR",
    }
}

fn shaft_type(tag: &mut NbtCompound, shaft: MineshaftType) {
    tag.put_int("MST", i32::from(shaft == MineshaftType::Mesa));
}

const fn vertical_placement_name(placement: VerticalPlacement) -> &'static str {
    match placement {
        VerticalPlacement::OnLandSurface => "on_land_surface",
        VerticalPlacement::PartlyBuried => "partly_buried",
        VerticalPlacement::OnOceanFloor => "on_ocean_floor",
        VerticalPlacement::InMountain => "in_mountain",
        VerticalPlacement::Underground => "underground",
        VerticalPlacement::InNether => "in_nether",
    }
}

/// Whether a piece belongs in the saved start: the mansion foundation fill is vanilla's `afterPlace`, not a piece.
fn is_saved(piece: &dyn StructurePieceBase) -> bool {
    !piece
        .as_any()
        .is::<crate::generation::structure::structures::mansion::MansionFoundationPiece>()
}

/// The saved NBT of one piece, or `None` for a piece type that is not serialised (a bug, reported by the caller).
#[must_use]
#[expect(clippy::too_many_lines)]
pub fn piece_nbt(piece: &dyn StructurePieceBase) -> Option<NbtCompound> {
    let any = piece.as_any();
    let mut tag = base_tag(piece.get_structure_piece());
    macro_rules! is {
        ($t:ty) => {
            any.downcast_ref::<$t>()
        };
    }
    if let Some(p) = is!(BuriedTreasurePiece) {
        let _ = p;
    } else if let Some(p) = is!(DesertPyramidPiece) {
        scattered(&mut tag, &p.piece, p.h_pos);
        for (i, placed) in p.saved_chest.iter().enumerate() {
            tag.put_bool(&format!("hasPlacedChest{i}"), *placed);
        }
    } else if let Some(p) = is!(JungleTemplePiece) {
        scattered(&mut tag, &p.piece, p.h_pos);
        tag.put_bool("placedMainChest", p.saved_main_chest);
        tag.put_bool("placedHiddenChest", p.saved_hidden_chest);
        tag.put_bool("placedTrap1", p.placed_trap_1);
        tag.put_bool("placedTrap2", p.placed_trap_2);
    } else if let Some(p) = is!(SwampHutPiece) {
        scattered(
            &mut tag,
            &p.shiftable_structure_piece.piece,
            p.shiftable_structure_piece.h_pos(),
        );
        tag.put_bool("Witch", p.spawned_witch);
        tag.put_bool("Cat", p.spawned_cat);
    } else if let Some(p) = is!(IglooPiece) {
        template(
            &mut tag,
            &namespaced(&p.template_name),
            (
                p.template_position.x,
                p.template_position.y,
                p.template_position.z,
            ),
        );
        tag.put_string(
            "Rot",
            rotation_name(p.place_settings.get_rotation()).to_owned(),
        );
    } else if let Some(p) = is!(NetherFossilPiece) {
        template(
            &mut tag,
            &namespaced(&p.template_name),
            (
                p.template_position.x,
                p.template_position.y,
                p.template_position.z,
            ),
        );
        tag.put_string(
            "Rot",
            rotation_name(p.place_settings.get_rotation()).to_owned(),
        );
    } else if let Some(p) = is!(OceanRuinPiece) {
        template(
            &mut tag,
            &namespaced(&p.template_name),
            (
                p.template_position.x,
                p.template_position.y,
                p.template_position.z,
            ),
        );
        tag.put_string("Rot", rotation_name(p.rotation).to_owned());
        tag.put_float("Integrity", p.integrity);
        tag.put_string(
            "BiomeType",
            if p.is_warm { "WARM" } else { "COLD" }.to_owned(),
        );
        tag.put_bool("IsLarge", p.is_large);
    } else if let Some(p) = is!(RuinedPortalPiece) {
        template(
            &mut tag,
            &namespaced(&p.template_name),
            (
                p.template_position.x,
                p.template_position.y,
                p.template_position.z,
            ),
        );
        tag.put_string(
            "Rotation",
            rotation_name(p.place_settings.get_rotation()).to_owned(),
        );
        tag.put_string("Mirror", mirror_name(p.place_settings.mirror).to_owned());
        tag.put_string(
            "VerticalPlacement",
            vertical_placement_name(p.vertical_placement).to_owned(),
        );
        let mut properties = NbtCompound::new();
        properties.put_bool("cold", p.properties.cold);
        properties.put_float("mossiness", p.properties.mossiness);
        properties.put_bool("air_pocket", p.properties.air_pocket);
        properties.put_bool("overgrown", p.properties.overgrown);
        properties.put_bool("vines", p.properties.vines);
        properties.put_bool(
            "replace_with_blackstone",
            p.properties.replace_with_blackstone,
        );
        tag.put_compound("Properties", properties);
    } else if let Some(p) = is!(ShipwreckPiece) {
        template(
            &mut tag,
            &namespaced(p.template.name.as_deref().unwrap_or_default()),
            (
                p.template_position.x,
                p.template_position.y,
                p.template_position.z,
            ),
        );
        tag.put_string("Rot", rotation_name(p.rotation).to_owned());
        tag.put_bool("isBeached", p.is_beached);
        tag.put_bool("height_adjusted", p.height_adjusted);
    } else if let Some(p) = is!(MansionTemplatePiece) {
        let (name, position, rotation, mirror) = p.save_parts();
        template(&mut tag, name, position);
        tag.put_string("Rot", rotation_name(rotation).to_owned());
        tag.put_string("Mi", mirror.to_owned());
    } else if let Some(p) = is!(EndCityTemplatePiece) {
        let (name, position, rotation, overwrite, generation_group) = p.save_parts();
        // the generation group of an end city piece is its generation depth
        tag.put_int("GD", generation_group);
        template(&mut tag, name, position);
        tag.put_string("Rot", rotation_name(rotation).to_owned());
        tag.put_bool("OW", overwrite);
    } else if let Some(p) = is!(TemplatePiece) {
        template(
            &mut tag,
            &namespaced(&p.template_name),
            (
                p.template_position.x,
                p.template_position.y,
                p.template_position.z,
            ),
        );
        tag.put_string(
            "Rot",
            rotation_name(p.place_settings.get_rotation()).to_owned(),
        );
    } else if let Some(p) = is!(PoolElementStructurePiece) {
        jigsaw(p, &mut tag);
    } else if let Some(p) = is!(MonumentBuilding) {
        let _ = p;
    } else if let Some(p) = is!(MineShaftRoom) {
        shaft_type(&mut tag, p.shaft_type);
        let entrances = p
            .child_entrance_boxes
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        tag.put_list("Entrances", entrances.iter().map(box_tag).collect());
    } else if let Some(p) = is!(MineShaftCorridor) {
        shaft_type(&mut tag, p.shaft_type);
        tag.put_bool("hr", p.has_rails);
        tag.put_bool("sc", p.spider_corridor);
        tag.put_bool("hps", p.has_placed_spider);
        tag.put_int("Num", p.num_sections);
    } else if let Some(p) = is!(MineShaftCrossing) {
        shaft_type(&mut tag, p.shaft_type);
        // vanilla's crossing keeps its direction in `D` and has no orientation
        tag.put_int("O", -1);
        tag.put_bool("tf", p.is_two_floored);
        tag.put_int("D", direction_2d(p.direction));
    } else if let Some(p) = is!(MineShaftStairs) {
        shaft_type(&mut tag, p.shaft_type);
    } else if let Some(p) = is!(BridgeEndPiece) {
        tag.put_int("Seed", p.seed);
    } else if let Some(p) = is!(CorridorLeftTurnPiece) {
        tag.put_bool("Chest", p.saved_needs_chest);
    } else if let Some(p) = is!(CorridorRightTurnPiece) {
        tag.put_bool("Chest", p.saved_needs_chest);
    } else if let Some(p) = is!(BridgePlatformPiece) {
        tag.put_bool("Mob", p.saved_spawner);
    } else if is!(BridgeCrossingPiece).is_some()
        || is!(BridgePiece).is_some()
        || is!(BridgeSmallCrossingPiece).is_some()
        || is!(BridgeStairsPiece).is_some()
        || is!(CorridorBalconyPiece).is_some()
        || is!(CorridorCrossingPiece).is_some()
        || is!(CorridorExitPiece).is_some()
        || is!(CorridorNetherWartsRoomPiece).is_some()
        || is!(CorridorStairsPiece).is_some()
        || is!(FortressSmallCorridorPiece).is_some()
    {
        // no data beyond the common tag
    } else if let Some(p) = is!(ChestCorridorPiece) {
        tag.put_string("EntryDoor", door_name(p.piece.entry_door).to_owned());
        tag.put_bool("Chest", p.saved_chest);
    } else if let Some(p) = is!(SmallCorridorPiece) {
        tag.put_string("EntryDoor", door_name(p.piece.entry_door).to_owned());
        tag.put_int("Steps", p.length);
    } else if let Some(p) = is!(FiveWayCrossingPiece) {
        tag.put_string("EntryDoor", door_name(p.piece.entry_door).to_owned());
        tag.put_bool("leftLow", p.lower_left_exists);
        tag.put_bool("leftHigh", p.upper_left_exists);
        tag.put_bool("rightLow", p.lower_right_exists);
        tag.put_bool("rightHigh", p.upper_right_exists);
    } else if let Some(p) = is!(LibraryPiece) {
        tag.put_string("EntryDoor", door_name(p.piece.entry_door).to_owned());
        tag.put_bool("Tall", p.tall);
    } else if let Some(p) = is!(PortalRoomPiece) {
        tag.put_string("EntryDoor", door_name(p.piece.entry_door).to_owned());
        tag.put_bool("Mob", p.saved_spawner);
    } else if let Some(p) = is!(SquareRoomPiece) {
        tag.put_string("EntryDoor", door_name(p.piece.entry_door).to_owned());
        tag.put_int("Type", p.room_type as i32);
    } else if let Some(p) = is!(SpiralStaircasePiece) {
        tag.put_string("EntryDoor", door_name(p.piece.entry_door).to_owned());
        tag.put_bool("Source", p.is_structure_start);
    } else if let Some(p) = is!(CorridorPiece) {
        tag.put_string("EntryDoor", door_name(p.piece.entry_door).to_owned());
        tag.put_bool("Left", p.left_exit);
        tag.put_bool("Right", p.right_exit);
    } else if let Some(p) = is!(LeftTurnPiece) {
        tag.put_string("EntryDoor", door_name(p.piece.entry_door).to_owned());
    } else if let Some(p) = is!(RightTurnPiece) {
        tag.put_string("EntryDoor", door_name(p.piece.entry_door).to_owned());
    } else if let Some(p) = is!(PrisonHallPiece) {
        tag.put_string("EntryDoor", door_name(p.piece.entry_door).to_owned());
    } else {
        let p = is!(StairsPiece)?;
        tag.put_string("EntryDoor", door_name(p.piece.entry_door).to_owned());
    }
    Some(tag)
}

/// The `Children` of a start: every piece in the order the generator added it. Pieces that fall through
/// [`piece_nbt`] are logged and left out (vanilla could not read an unknown piece id either).
#[must_use]
pub fn start_children(collector: &StructurePiecesCollector) -> Vec<NbtTag> {
    collector
        .pieces
        .iter()
        .filter(|piece| is_saved(piece.as_ref()))
        .filter_map(|piece| {
            piece_nbt(piece.as_ref()).map_or_else(
                || {
                    tracing::warn!(
                        "structure piece {:?} has no saved form",
                        piece.get_structure_piece().r#type as u32
                    );
                    None
                },
                |tag| Some(NbtTag::Compound(tag)),
            )
        })
        .collect()
}

// ------------------------------------------------------------------------------------------------ saved with the start chunk

/// Chunk custom data of the structure starts this chunk owns.
///
/// Chunk custom data (namespace, key): the structure starts this chunk owns, as vanilla saves them (`ChunkX`, `ChunkZ`,
/// `references`, `Children`) per structure name, zlib-compressed NBT bytes, taken when the chunk leaves generation (a
/// piece's saved state - the box a height adjusted piece was moved to, which chests are placed - is state of the
/// placement and is not a function of the seed, and the start memo drops placed starts) or when the chunk is read from
/// disk; written back into `structures.starts` by the chunk writer, never as Pumpkin custom data. Only chunks that own a
/// start carry it.
pub const NAMESPACE: &str = "pumpkin";
pub const KEY: &str = "start_children";

/// Compressed NBT of one start compound.
fn encode_start(start: &NbtCompound) -> Option<NbtTag> {
    use std::io::Write;
    let bytes = pumpkin_nbt::Nbt::from(start.clone()).write();
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::new(6));
    encoder.write_all(&bytes).ok()?;
    let packed = encoder.finish().ok()?;
    Some(NbtTag::ByteArray(
        packed.into_iter().map(|b| b as i8).collect(),
    ))
}

/// The start compound a snapshot holds.
#[must_use]
pub fn decode_start(tag: &NbtTag) -> Option<NbtCompound> {
    use std::io::Read;
    let NbtTag::ByteArray(packed) = tag else {
        return None;
    };
    let packed: Vec<u8> = packed.iter().map(|b| *b as u8).collect();
    let mut bytes = Vec::new();
    flate2::read::ZlibDecoder::new(packed.as_slice())
        .read_to_end(&mut bytes)
        .ok()?;
    let mut cursor = std::io::Cursor::new(bytes);
    let mut reader = pumpkin_nbt::deserializer::NbtReadHelperJava::new(&mut cursor);
    pumpkin_nbt::Nbt::read(&mut reader)
        .ok()
        .map(|nbt| nbt.root_tag)
}

/// The starts `proto` owns, ready for the chunk's custom data (`None` when it owns none).
#[must_use]
pub fn collect_start_snapshots(proto: &crate::ProtoChunk) -> Option<NbtTag> {
    use crate::generation::structure::structures::StructureInstance;
    let mut snapshots = NbtCompound::new();
    for (key, instance) in &proto.structure_starts {
        let StructureInstance::Start(position) = instance else {
            continue;
        };
        let children = start_children(
            &position
                .collector
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        let mut start = NbtCompound::new();
        start.put_int("ChunkX", proto.x);
        start.put_int("ChunkZ", proto.z);
        start.put_int("references", 0);
        start.put_list("Children", children);
        if let Some(tag) = encode_start(&start) {
            snapshots
                .child_tags
                .insert(format!("minecraft:{}", key.to_name()).into(), tag);
        }
    }
    (!snapshots.is_empty()).then_some(NbtTag::Compound(snapshots))
}

/// The starts of a chunk read from disk that carry pieces (`structures.starts` of the saved chunk), as a snapshot.
#[must_use]
pub fn snapshots_from_saved(structures: &NbtCompound) -> Option<NbtTag> {
    let starts = structures.get_compound("starts")?;
    let mut snapshots = NbtCompound::new();
    for (name, start) in &starts.child_tags {
        let NbtTag::Compound(start) = start else {
            continue;
        };
        if start
            .get_list("Children")
            .is_none_or(<[pumpkin_nbt::tag::NbtTag]>::is_empty)
        {
            continue;
        }
        if let Some(tag) = encode_start(start) {
            snapshots.child_tags.insert(name.clone(), tag);
        }
    }
    (!snapshots.is_empty()).then_some(NbtTag::Compound(snapshots))
}

/// Writes the snapshot starts into the derived `structures` of a chunk.
///
/// The pieces and the start chunk of a snapshot replace the derived ones, a start only the snapshot has is added; `references` keep the larger value.
///
pub fn apply_snapshots(structures: &mut NbtCompound, snapshots: &NbtTag) {
    let NbtTag::Compound(snapshots) = snapshots else {
        return;
    };
    let mut starts = match structures.child_tags.remove("starts") {
        Some(NbtTag::Compound(starts)) => starts,
        _ => NbtCompound::new(),
    };
    for (name, tag) in &snapshots.child_tags {
        let Some(mut start) = decode_start(tag) else {
            continue;
        };
        if let Some(NbtTag::Compound(derived)) = starts.child_tags.get(name) {
            let references = derived
                .get_int("references")
                .unwrap_or(0)
                .max(start.get_int("references").unwrap_or(0));
            start.put_int("references", references);
        }
        starts
            .child_tags
            .insert(name.clone(), NbtTag::Compound(start));
    }
    structures.put_compound("starts", starts);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every `impl StructurePieceBase for X` in the generators must have a saved form here (the downcast chain would
    /// otherwise drop that piece from `Children` and vanilla would find a start with missing pieces).
    #[test]
    fn every_piece_type_is_serialised() {
        fn visit(dir: &std::path::Path, found: &mut Vec<String>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    visit(&path, found);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    let text = std::fs::read_to_string(&path).unwrap();
                    for line in text.lines() {
                        if let Some(name) = line.strip_prefix("impl StructurePieceBase for ") {
                            found.push(name.trim_end_matches(" {").to_owned());
                        }
                    }
                }
            }
        }
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/generation/structure");
        let mut found = Vec::new();
        visit(&root, &mut found);
        assert!(found.len() > 40, "found only {found:?}");
        let source = std::fs::read_to_string(root.join("piece_nbt.rs")).unwrap();
        let handled = source.split("#[cfg(test)]").next().unwrap();
        for name in found {
            // the base `StructurePiece` impl is a plain piece used by tests only; the mansion foundation is `afterPlace`
            if name == "StructurePiece" || name == "MansionFoundationPiece" {
                continue;
            }
            assert!(
                handled.contains(&format!("is!({name})"))
                    || handled.contains(&format!("{name}).is_some()")),
                "{name} has no saved form in piece_nbt.rs"
            );
        }
    }

    #[test]
    fn piece_type_ids_are_vanilla_registry_ids() {
        assert_eq!(
            type_id(StructurePieceType::MineshaftCorridor),
            "minecraft:mscorridor"
        );
        assert_eq!(
            type_id(StructurePieceType::NetherFortressStart),
            "minecraft:nebcr"
        );
        assert_eq!(rotation_name(Rotation::Rotate180), "CLOCKWISE_180");
        assert_eq!(direction_2d(Some(BlockDirection::North)), 2);
        assert_eq!(direction_2d(None), -1);
    }

    #[test]
    fn a_start_snapshot_survives_the_chunk_and_replaces_the_derived_pieces() {
        let mut start = NbtCompound::new();
        start.put_int("ChunkX", 3);
        start.put_int("ChunkZ", -4);
        start.put_int("references", 0);
        let mut piece = NbtCompound::new();
        piece.put_string("id", "minecraft:mscorridor".to_owned());
        piece.put_int("GD", 2);
        start.put_list("Children", vec![NbtTag::Compound(piece)]);
        let mut starts = NbtCompound::new();
        starts.put_compound("minecraft:mineshaft", start);
        let mut saved = NbtCompound::new();
        saved.put_compound("starts", starts);

        let snapshots = snapshots_from_saved(&saved).expect("a start with pieces");

        // the derived start is pristine and has no pieces yet: the snapshot's pieces win, `references` keeps the larger value
        let mut derived_start = NbtCompound::new();
        derived_start.put_int("ChunkX", 3);
        derived_start.put_int("ChunkZ", -4);
        derived_start.put_int("references", 1);
        derived_start.put_list("Children", Vec::new());
        let mut derived_starts = NbtCompound::new();
        derived_starts.put_compound("minecraft:mineshaft", derived_start);
        let mut structures = NbtCompound::new();
        structures.put_compound("starts", derived_starts);
        apply_snapshots(&mut structures, &snapshots);

        let start = structures
            .get_compound("starts")
            .and_then(|starts| starts.get_compound("minecraft:mineshaft"))
            .expect("start");
        assert_eq!(start.get_list("Children").map(<[NbtTag]>::len), Some(1));
        assert_eq!(start.get_int("references"), Some(1));
        assert_eq!(start.get_int("ChunkZ"), Some(-4));
    }
}
