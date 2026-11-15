use pumpkin_data::BlockState;
use pumpkin_data::tag::Taggable;
use pumpkin_data::{Block, fluid::Fluid, tag};

/// Check if a specific block can be replaced by fluid (based on block properties)
#[must_use]
pub fn can_be_replaced(block_state: &BlockState, block: &Block, fluid: &Fluid) -> bool {
    // Waterlogged blocks should not be replaced by water
    if block.is_waterlogged(block_state.id) {
        return false;
    }

    // Fluid Logic
    if let Some(other_fluid) = Fluid::from_state_id(block_state.id) {
        if !fluid.matches_type(other_fluid) {
            return true;
        }
        // Replace current fluid if it is a falling source
        if other_fluid.is_source(block_state.id) && other_fluid.is_falling(block_state.id) {
            return true;
        }
    }

    let id = block.id;

    // Blocks that fluid should never replace
    if block.has_tag(&tag::Block::MINECRAFT_DOORS)
        || block.has_tag(&tag::Block::MINECRAFT_BEDS)
        || block.has_tag(&tag::Block::MINECRAFT_LEAVES)
        || block.has_tag(&tag::Block::MINECRAFT_PRESSURE_PLATES)
        || block.has_tag(&tag::Block::C_CLUSTERS)
        || block.has_tag(&tag::Block::MINECRAFT_WALL_CORALS)
        || block.has_tag(&tag::Block::MINECRAFT_SHULKER_BOXES)
        || block.has_tag(&tag::Block::MINECRAFT_PORTALS)
        || id == Block::BELL.id
        || id == Block::BIG_DRIPLEAF.id
        || id == Block::BIG_DRIPLEAF_STEM.id
        || id == Block::SMALL_DRIPLEAF.id
        || id == Block::CAKE.id
        || id == Block::CONDUIT.id
        || id == Block::CAMPFIRE.id
        || id == Block::DRAGON_EGG.id
        || id == Block::KELP.id
        || id == Block::KELP_PLANT.id
        || id == Block::SEAGRASS.id
        || id == Block::TALL_SEAGRASS.id
        || id == Block::LADDER.id
        || id == Block::POINTED_DRIPSTONE.id
        || id == Block::SCAFFOLDING.id
    {
        return false;
    }

    // Vanilla 26.3 `FlowingFluid.canHoldFluid`: a block can only be entered by flowing fluid when it is in
    // `#minecraft:washed_away_by_fluids` (liquid containers such as waterloggable blocks refuse flowing water).
    block.has_tag(&tag::Block::MINECRAFT_WASHED_AWAY_BY_FLUIDS)
}

/// Block ids that are a vanilla `LiquidBlockContainer`: every waterloggable block and the plants that hold water.
fn liquid_container_table() -> &'static [bool] {
    static TABLE: std::sync::OnceLock<Vec<bool>> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        (0..pumpkin_data::BlockId::COUNT)
            .map(|raw| {
                let block = Block::from_id(pumpkin_data::BlockId::new_or_air(raw));
                block.id == Block::KELP.id
                    || block.id == Block::KELP_PLANT.id
                    || block.id == Block::SEAGRASS.id
                    || block.id == Block::TALL_SEAGRASS.id
                    || block.is_waterloggable()
            })
            .collect()
    })
}

#[must_use]
pub fn is_liquid_container(state_id: pumpkin_data::BlockStateId) -> bool {
    liquid_container_table()
        .get(usize::from(state_id.to_block().registry_id()))
        .copied()
        .unwrap_or(false)
}

/// Vanilla `LiquidBlockContainer.canPlaceLiquid` for a container state (water only, not yet waterlogged; kelp and
/// seagrass never; a double slab refuses); `true` for non-container blocks.
#[must_use]
pub fn can_place_liquid(state_id: pumpkin_data::BlockStateId, water: bool) -> bool {
    if !is_liquid_container(state_id) {
        return true;
    }
    if !water {
        return false;
    }
    let block = state_id.to_block();
    if block.id == Block::KELP.id
        || block.id == Block::KELP_PLANT.id
        || block.id == Block::SEAGRASS.id
        || block.id == Block::TALL_SEAGRASS.id
    {
        return false;
    }
    if state_id.is_waterlogged() {
        return false;
    }
    if block.has_tag(&tag::Block::MINECRAFT_SLABS) {
        let props = pumpkin_data::block_properties::WhiteWoolSlabLikeProperties::from_state_id(state_id);
        if props.r#type == pumpkin_data::block_properties::SlabType::Double {
            return false;
        }
    }
    true
}

/// Vanilla `FlowingFluid.canHoldAnyFluid`: liquid containers or `#minecraft:washed_away_by_fluids`.
#[must_use]
pub fn can_hold_any_fluid(state_id: pumpkin_data::BlockStateId) -> bool {
    is_liquid_container(state_id)
        || state_id
            .to_block()
            .has_tag(&tag::Block::MINECRAFT_WASHED_AWAY_BY_FLUIDS)
}
