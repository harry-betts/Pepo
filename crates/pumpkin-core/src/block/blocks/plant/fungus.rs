use crate::block::GetStateForNeighborUpdateArgs;
use crate::block::{BlockBehaviour, BlockMetadata, BonemealArgs, CanPlaceAtArgs};
use crate::world::generation_cache::WorldGenerationCache;
use pumpkin_data::BlockStateId;
use pumpkin_data::configured_feature::ConfiguredFeature as FeatureKey;
use pumpkin_data::placed_feature::PlacedFeature;
use pumpkin_data::tag::Taggable;
use pumpkin_data::{Block, BlockId, tag};
use pumpkin_util::random::{RandomGenerator, xoroshiro128::Xoroshiro};
use pumpkin_world::generation::feature::configured_features::CONFIGURED_FEATURES;
use pumpkin_world::generation::height_limit::HeightLimitView;

pub struct FungusBlock;

impl BlockMetadata for FungusBlock {
    fn ids() -> Box<[BlockId]> {
        [BlockId::CRIMSON_FUNGUS, BlockId::WARPED_FUNGUS].into()
    }
}

impl BlockBehaviour for FungusBlock {
    /// Vanilla `NetherFungusBlock`: bone meal works only on the fungus's own nylium.
    fn is_valid_bonemeal_target(&self, args: BonemealArgs<'_>) -> bool {
        let nylium = if args.block == &Block::WARPED_FUNGUS {
            &Block::WARPED_NYLIUM
        } else {
            &Block::CRIMSON_NYLIUM
        };
        args.world.get_block(&args.position.down()) == nylium
    }

    fn is_bonemeal_success(&self, args: BonemealArgs<'_>) -> bool {
        args.world.random_float() < 0.4
    }

    fn perform_bonemeal(&self, args: BonemealArgs<'_>) {
        // The placed feature name is only read by biome filters, which a huge fungus has none of.
        let (key, placed) = if args.block == &Block::WARPED_FUNGUS {
            (FeatureKey::WarpedFungusPlanted, PlacedFeature::WarpedFungi)
        } else {
            (
                FeatureKey::CrimsonFungusPlanted,
                PlacedFeature::CrimsonFungi,
            )
        };
        let Some(feature) = CONFIGURED_FEATURES.get(&key) else {
            return;
        };
        let portal = args.world.level.world_portal.load_full();
        let Some(portal) = portal.as_ref() else {
            return;
        };
        let origin = *args.position;
        let mut cache = WorldGenerationCache::new(args.world.clone(), &origin);
        let mut random = RandomGenerator::Xoroshiro(Xoroshiro::from_seed(rand::random()));
        let (min_y, height) = (cache.bottom_y(), cache.height());
        feature.generate(
            &mut cache,
            &**portal,
            min_y,
            height,
            placed,
            &mut random,
            origin,
        );
        cache.apply();
    }

    fn can_place_at(&self, args: CanPlaceAtArgs<'_>) -> bool {
        let block_below = args.block_accessor.get_block(&args.position.down());
        if args.block == &Block::WARPED_FUNGUS {
            block_below.has_tag(&tag::Block::MINECRAFT_SUPPORTS_WARPED_FUNGUS)
        } else {
            block_below.has_tag(&tag::Block::MINECRAFT_SUPPORTS_CRIMSON_FUNGUS)
        }
    }

    fn get_state_for_neighbor_update(
        &self,
        args: GetStateForNeighborUpdateArgs<'_>,
    ) -> BlockStateId {
        let block_below = args.world.get_block(&args.position.down());
        let can_survive = if args.block == &Block::WARPED_FUNGUS {
            block_below.has_tag(&tag::Block::MINECRAFT_SUPPORTS_WARPED_FUNGUS)
        } else {
            block_below.has_tag(&tag::Block::MINECRAFT_SUPPORTS_CRIMSON_FUNGUS)
        };
        if !can_survive {
            return Block::AIR.default_state.id;
        }
        args.state_id
    }
}
