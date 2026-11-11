//! Direct redstone-wire connection parity via production `get_connection_state` on an in-memory
//! loaded chunk. Invocation: `pumpkin-parity wire_connections <corpus> <world-root>`.
use std::path::Path;

use pumpkin_data::{
    Block, BlockStateId,
    block_properties::{
        EastRedstone, NorthRedstone, RedstoneWireLikeProperties, SouthRedstone, WestRedstone,
    },
    dimension::Dimension,
};
use pumpkin_util::math::{position::BlockPos, vector2::Vector2};
use pumpkin_world::{block::BlockStateCodec, chunk::ChunkData};
use serde_json::Value;

const CENTER: BlockPos = BlockPos::new(8, 64, 8);

pub fn run(args: &[String]) {
    let corpus_path = &args[0];
    let world_root = Path::new(&args[1]);
    let lines = std::fs::read_to_string(corpus_path).expect("wire connection corpus");
    let _ = rayon::ThreadPoolBuilder::new()
        .thread_name(|i| format!("Rayon-Wire-{i}"))
        .build_global();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("runtime");

    runtime.block_on(async {
        let server = crate::worldgen::boot(world_root).await;
        let world = server.get_world_from_dimension(&Dimension::OVERWORLD);
        let chunk_pos = Vector2::new(0, 0);
        let chunk = ChunkData::empty_sync(0, 0);
        world.level.loaded_chunks.insert(chunk_pos, chunk.clone());
        let mut touched = vec![CENTER];
        let mut output = String::new();

        for line in lines.lines().filter(|line| !line.trim().is_empty()) {
            for pos in touched.drain(..) {
                chunk.set_block_absolute_y(
                    pos.0.x as usize,
                    pos.0.y,
                    pos.0.z as usize,
                    Block::AIR.default_state.id,
                );
            }
            let row: Value = serde_json::from_str(line).expect("corpus JSON");
            // get_connection_state resets the connections to defaults before
            // querying neighbors; only the original dot/cross distinction survives.
            let mut initial = RedstoneWireLikeProperties::default(&Block::REDSTONE_WIRE);
            if row.get("initial").and_then(Value::as_str) != Some("dot") {
                initial.north = NorthRedstone::Side;
                initial.east = EastRedstone::Side;
                initial.south = SouthRedstone::Side;
                initial.west = WestRedstone::Side;
            }
            chunk.set_block_absolute_y(
                CENTER.0.x as usize,
                CENTER.0.y,
                CENTER.0.z as usize,
                initial.to_state_id(&Block::REDSTONE_WIRE),
            );
            let blocks = row["blocks"].as_array().expect("blocks array");
            for entry in blocks {
                let offset = entry["pos"].as_array().expect("block offset");
                let pos = BlockPos::new(
                    CENTER.0.x + offset[0].as_i64().expect("x") as i32,
                    CENTER.0.y + offset[1].as_i64().expect("y") as i32,
                    CENTER.0.z + offset[2].as_i64().expect("z") as i32,
                );
                let codec: BlockStateCodec =
                    serde_json::from_value(entry["state"].clone()).expect("block state");
                let state_id: BlockStateId = codec.get_state_id();
                chunk.set_block_absolute_y(pos.0.x as usize, pos.0.y, pos.0.z as usize, state_id);
                touched.push(pos);
            }
            let result = pumpkin_core::block::blocks::redstone::redstone_wire::get_connection_state(
                world.as_ref(),
                initial,
                &CENTER,
            );
            output.push_str(&format!(
                "{} {} {} {}\n",
                result.north.to_value(),
                result.east.to_value(),
                result.south.to_value(),
                result.west.to_value(),
            ));
        }

        print!("{output}");
        world.level.loaded_chunks.remove(&chunk_pos);
        server.shutdown().await;
    });
}
