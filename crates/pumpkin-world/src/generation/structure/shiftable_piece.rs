use pumpkin_util::{
    HeightMap,
    math::{block_box::BlockBox, vector3::Axis},
};

use crate::{
    ProtoChunk,
    generation::structure::{
        piece::StructurePieceType,
        structures::{StructurePiece, canonical_chunk_box},
    },
};

pub const DEFAULT_H_POS: i32 = -1;

pub struct ShiftableStructurePiece {
    pub piece: StructurePiece,
    h_pos: i32,
    width: i32,
    height: i32,
}

impl ShiftableStructurePiece {
    /// Vanilla `ScatteredFeaturePiece.heightPosition`: `-1` until the piece has been placed once.
    #[must_use]
    pub const fn h_pos(&self) -> i32 {
        self.h_pos
    }

    #[expect(clippy::too_many_arguments)]
    #[must_use]
    pub fn new(
        r#type: StructurePieceType,
        x: i32,
        y: i32,
        z: i32,
        width: i32,
        height: i32,
        depth: i32,
        axis: Axis,
    ) -> Self {
        Self {
            piece: StructurePiece::new(
                r#type,
                BlockBox::create_box(x, y, z, axis, width, height, depth),
                0,
            ),
            h_pos: DEFAULT_H_POS,
            width,
            height,
        }
    }

    /// Vanilla `ScatteredFeaturePiece.updateAverageGroundHeight(level, chunkBB, 0)`: the mean
    /// `MOTION_BLOCKING_NO_LEAVES` height over the box columns inside the chunk being placed (at y 64); the first chunk
    /// placed fixes the height.
    pub fn adjust_to_average_height(&mut self, chunk: &ProtoChunk, chunk_box: &BlockBox) -> bool {
        let bounding_box = self.piece.bounding_box;
        if self.h_pos >= 0 {
            return true;
        }

        // The first chunk that places the piece depends on thread timing: the chunk with the box centre stands in
        // for it, reading the heights the carvers left.
        let first = canonical_chunk_box(&bounding_box, chunk_box);
        let mut sum_y = 0;
        let mut count = 0;

        for z in bounding_box.min.z..=bounding_box.max.z {
            for x in bounding_box.min.x..=bounding_box.max.x {
                if !first.contains(x, 64, z) {
                    continue;
                }
                let y = chunk.pristine_top_y(&HeightMap::MotionBlockingNoLeaves, x, z);
                sum_y += y;
                count += 1;
            }
        }

        if count == 0 {
            return false;
        }

        self.h_pos = sum_y / count;

        let current_min_y = bounding_box.min.y;
        let offset = self.h_pos - current_min_y;

        self.piece.bounding_box.min.y += offset;
        self.piece.bounding_box.max.y += offset;

        true
    }

    pub fn adjust_to_min_height(&mut self, chunk: &ProtoChunk, y_offset: i32) -> bool {
        let bounding_box = self.piece.bounding_box;

        if self.h_pos >= 0 {
            return true;
        }

        let mut min_y = i32::MAX;
        let mut found_any = false;

        // Iterate over the X/Z footprint of the bounding box
        for z in bounding_box.min.z..=bounding_box.max.z {
            for x in bounding_box.min.x..=bounding_box.max.x {
                // Vanilla uses MOTION_BLOCKING_NO_LEAVES.
                // In Pumpkin/Standard generation, OceanFloorWg is usually the closest equivalent for terrain height.
                let y = chunk.get_top_y(&HeightMap::OceanFloorWg, x, z);

                if y < min_y {
                    min_y = y;
                }
                found_any = true;
            }
        }

        // Should only return false if the bounding box has no area (width or depth is 0)
        if !found_any {
            return false;
        }

        self.h_pos = min_y;

        // Calculate shift: (Target Height - Current Height) + Offset
        let current_y = bounding_box.min.y;
        let shift_y = (self.h_pos - current_y) + y_offset;

        self.piece.bounding_box.min.y += shift_y;
        self.piece.bounding_box.max.y += shift_y;
        true
    }
}
