use pumpkin_util::{
    math::position::BlockPos,
    random::{RandomGenerator, RandomImpl},
};

use crate::generation::proto_chunk::GenerationCache;
use crate::{generation::feature::placed_features::PlacedFeatureWrapper, world::WorldPortalExt};

pub struct RandomFeature {
    pub features: Vec<RandomFeatureEntry>,
    pub default: Box<PlacedFeatureWrapper>,
}

pub struct RandomFeatureEntry {
    pub feature: PlacedFeatureWrapper,
    pub chance: f32,
}

impl RandomFeature {
    #[expect(clippy::too_many_arguments)]
    pub fn generate<T: GenerationCache>(
        &self,
        chunk: &mut T,
        block_registry: &dyn WorldPortalExt,
        min_y: i8,
        height: u16,
        feature_name: pumpkin_data::placed_feature::PlacedFeature, // This placed feature
        random: &mut RandomGenerator,
        pos: BlockPos,
    ) -> bool {
        let trace = std::env::var_os("PUMPKIN_TREE_TRACE").is_some() && (458..=480).contains(&pos.0.x) && (378..=400).contains(&pos.0.z);
        for (idx, feature) in self.features.iter().enumerate() {
            let r = random.next_f32();
            if trace {
                eprintln!("RANDSEL pos {:?} idx {} r {} chance {}", pos.0, idx, r, feature.chance);
            }
            if r >= feature.chance {
                continue;
            }
            if let Some(f) = feature.feature.get() {
                let sub_name = match feature.feature {
                    PlacedFeatureWrapper::Named(name) => name,
                    PlacedFeatureWrapper::Direct(_) => feature_name,
                };
                return f.generate(chunk, block_registry, min_y, height, sub_name, random, pos);
            }
        }
        let default_name = match self.default.as_ref() {
            PlacedFeatureWrapper::Named(name) => *name,
            PlacedFeatureWrapper::Direct(_) => feature_name,
        };
        self.default.get().is_some_and(|default_feature| {
            default_feature.generate(
                chunk,
                block_registry,
                min_y,
                height,
                default_name,
                random,
                pos,
            )
        })
    }
}
