//! Vanilla `TemplateFeature`: places a weighted random structure template with a random rotation, centred on the origin.

use std::sync::{Arc, OnceLock};

use pumpkin_data::{BlockState, BlockStateId, Rotation};
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_util::{
    math::{block_box::BlockBox, position::BlockPos, vector3::Vector3},
    random::{RandomGenerator, RandomImpl},
};

use crate::generation::{
    proto_chunk::GenerationCache,
    structure::template::{
        BlockPlacer, StructureProcessor, get_template, place_template_with_seed,
        register_dynamic_processor_list,
    },
};

pub struct TemplateFeature {
    /// Template names (without namespace) and weights.
    templates: Vec<(&'static str, i32)>,
    /// The feature's inline processor list as datapack JSON.
    processor_json: Option<&'static str>,
    processors: OnceLock<Arc<[StructureProcessor]>>,
}

struct CachePlacer<'a, T>(&'a mut T);

impl<T: GenerationCache> BlockPlacer for CachePlacer<'_, T> {
    fn get_block_state(&self, pos: &Vector3<i32>) -> BlockStateId {
        GenerationCache::get_block_state(self.0, pos)
    }

    fn set_block_state(&mut self, pos: &Vector3<i32>, state: &BlockState) {
        self.0.set_block_state(pos, state);
    }

    fn add_block_entity(&mut self, nbt: NbtCompound) {
        if let (Some(x), Some(y), Some(z)) = (nbt.get_int("x"), nbt.get_int("y"), nbt.get_int("z"))
        {
            self.0.add_block_entity(&Vector3::new(x, y, z), nbt);
        }
    }
}

impl TemplateFeature {
    #[must_use]
    pub const fn new(
        templates: Vec<(&'static str, i32)>,
        processor_json: Option<&'static str>,
    ) -> Self {
        Self {
            templates,
            processor_json,
            processors: OnceLock::new(),
        }
    }

    fn processors(&self) -> &[StructureProcessor] {
        self.processors.get_or_init(|| {
            let (Some(json), Some((first, _))) = (self.processor_json, self.templates.first())
            else {
                return Arc::from([]);
            };
            register_dynamic_processor_list(&format!("pumpkin:feature_template/{first}"), json)
                .unwrap_or_else(|error| {
                    tracing::warn!("Invalid processor list of template feature {first}: {error}");
                    Arc::from([])
                })
        })
    }

    pub fn generate<T: GenerationCache>(
        &self,
        chunk: &mut T,
        random: &mut RandomGenerator,
        pos: BlockPos,
    ) -> bool {
        let total: i32 = self.templates.iter().map(|(_, weight)| weight).sum();
        if total <= 0 {
            return false;
        }
        let mut pick = random.next_bounded_i32(total);
        let Some(&(name, _)) = self.templates.iter().find(|(_, weight)| {
            pick -= weight;
            pick < 0
        }) else {
            return false;
        };
        let rotation = Rotation::from_index(random.next_bounded_i32(4) as u8);
        let Some(template) = get_template(name) else {
            return false;
        };

        // vanilla rotates around the template's origin corner, with the origin moved back by half the rotated size
        let size = template.size;
        let (offset_x, offset_z) = rotation.rotate_offset(-(size.x / 2), -(size.z / 2));
        // `place_template_with_seed` rotates inside the template bounds instead: undo that shift
        let shift = rotation.transform_pos(Vector3::new(0, 0, 0), size);
        let origin = Vector3::new(
            pos.0.x + offset_x - shift.x,
            pos.0.y,
            pos.0.z + offset_z - shift.z,
        );
        let bounds = BlockBox::new(
            pos.0.x - 32,
            pos.0.y,
            pos.0.z - 32,
            pos.0.x + 32,
            pos.0.y + size.y,
            pos.0.z + 32,
        );

        place_template_with_seed(
            &mut CachePlacer(chunk),
            &template,
            origin,
            (0, 0),
            rotation,
            false,
            true,
            self.processors(),
            Some(&bounds),
            true,
            None,
            None,
        );
        true
    }
}
