//! Vanilla `ServerLevel.tickPrecipitation` (the "iceandsnow" step of `tickChunk`): freezing of surface water, snow layers
//! accumulating while it rains in a cold biome, and cauldrons collecting rain/snow. Temperature is the height-adjusted
//! biome temperature (`Biome.getTemperature`), compared against `0.15` like `warmEnoughToRain`.

use std::sync::Arc;

use pumpkin_data::fluid::Fluid;
use pumpkin_data::{Block, block_properties::SnowLikeProperties};
use pumpkin_util::math::position::BlockPos;
use pumpkin_world::{chunk::ChunkHeightmapType::MotionBlocking, world::BlockFlags};

use super::World;
use crate::block::blocks::farmland::push_entities_up_between;
use crate::block::blocks::snow::can_place_snow_at;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Precipitation {
    None,
    Rain,
    Snow,
}

impl World {
    /// `Biome.getPrecipitationAt(pos, seaLevel)` for the biome at `biome_pos`, temperature taken at `pos`.
    fn precipitation_at(&self, biome_pos: &BlockPos, pos: &BlockPos) -> Precipitation {
        let weather = &self.get_biome(biome_pos).weather;
        if !weather.has_precipitation() {
            return Precipitation::None;
        }
        if weather.warm_enough_to_rain(pos.0.x, pos.0.y, pos.0.z, self.sea_level) {
            Precipitation::Rain
        } else {
            Precipitation::Snow
        }
    }

    fn is_water_at(&self, pos: &BlockPos) -> bool {
        self.get_fluid_and_fluid_state(pos)
            .0
            .matches_type(&Fluid::WATER)
    }

    fn block_light_below_10(&self, pos: &BlockPos) -> bool {
        self.get_block_light_level(pos).unwrap_or(0) < 10
    }

    /// `Biome.shouldFreeze(level, pos, true)` with the temperature of `pos`.
    fn should_freeze(&self, pos: &BlockPos) -> bool {
        let weather = &self.get_biome(&pos.up()).weather;
        if weather.warm_enough_to_rain(pos.0.x, pos.0.y, pos.0.z, self.sea_level) {
            return false;
        }
        if !self.is_in_build_limit(*pos) || !self.block_light_below_10(pos) {
            return false;
        }
        let block = self.get_block(pos);
        // a still-or-flowing water *block* (not waterlogged), surrounded check: not all four sides water
        // vanilla `fluidState.is(Fluids.WATER)` is the still fluid type only: flowing water never freezes
        let (fluid, fluid_state) = self.get_fluid_and_fluid_state(pos);
        if block != &Block::WATER
            || !fluid.matches_type(&Fluid::WATER)
            || !fluid_state.is_source
        {
            return false;
        }
        !(self.is_water_at(&pos.west())
            && self.is_water_at(&pos.east())
            && self.is_water_at(&pos.north())
            && self.is_water_at(&pos.south()))
    }

    /// `Biome.shouldSnow(level, pos)`.
    fn should_snow(&self, pos: &BlockPos) -> bool {
        if self.precipitation_at(pos, pos) != Precipitation::Snow {
            return false;
        }
        if !self.is_in_build_limit(*pos) || !self.block_light_below_10(pos) {
            return false;
        }
        let state = self.get_block_state(pos);
        (state.is_air() || Block::from_state_id(state.id) == &Block::SNOW)
            && can_place_snow_at(self, pos)
    }

    /// vanilla `ServerLevel.tickPrecipitation(getBlockRandomPos(chunkX, 0, chunkZ, 15))`; only x and z of the sampled
    /// position matter (the height is replaced by the `MOTION_BLOCKING` heightmap).
    pub(crate) fn tick_precipitation(self: &Arc<Self>, x: i32, z: i32) {
        // heightmap value + 1 is the first free y above the surface (vanilla `getHeightmapPos`)
        let top = self.get_heightmap_height(MotionBlocking, x, z) + 1;
        let above = BlockPos::new(x, top, z);
        let below = above.down();
        if super::world_random::parity_trace() {
            eprintln!(
                "[parity-prec] {x} {z} top={top} raining={} snow={} light={:?} below={} at_top={} opaque_at_top={} opaque_below={}",
                self.is_raining(),
                self.should_snow(&above),
                self.get_block_light_level(&above),
                self.get_block(&below).name,
                self.get_block(&above).name,
                MotionBlocking.is_opaque(self.get_block_state(&above)),
                MotionBlocking.is_opaque(self.get_block_state(&below))
            );
        }
        if self.should_freeze(&below) {
            self.set_block_state(&below, Block::ICE.default_state.id, BlockFlags::NOTIFY_ALL);
        }
        if !self.is_raining() {
            return;
        }
        let max_height = self
            .level_info
            .load()
            .game_rules
            .max_snow_accumulation_height;
        if max_height > 0 && self.should_snow(&above) {
            let state = self.get_block_state(&above);
            if Block::from_state_id(state.id) == &Block::SNOW {
                let mut props = SnowLikeProperties::from_state_id(state.id);
                if i64::from(props.layers) < max_height.min(8) {
                    // `Block.pushEntitiesUp`: the collision shape of n layers is (n - 1) / 8 high
                    let old_top = f64::from(i32::from(props.layers) - 1) / 8.0;
                    push_entities_up_between(self, &above, old_top, old_top + 0.125);
                    props.layers += 1;
                    self.set_block_state(
                        &above,
                        props.to_state_id(&Block::SNOW),
                        BlockFlags::NOTIFY_ALL,
                    );
                }
            } else {
                self.set_block_state(&above, Block::SNOW.default_state.id, BlockFlags::NOTIFY_ALL);
            }
        }
        let precipitation = self.precipitation_at(&above, &below);
        if precipitation != Precipitation::None {
            self.handle_precipitation(&below, precipitation);
        }
    }

    /// `Block.handlePrecipitation`: only the cauldrons override it.
    fn handle_precipitation(self: &Arc<Self>, pos: &BlockPos, precipitation: Precipitation) {
        let (block, state) = self.get_block_and_state_id(pos);
        if block == &Block::CAULDRON {
            if self.should_handle_cauldron_precipitation(precipitation) {
                let new = match precipitation {
                    Precipitation::Rain => Block::WATER_CAULDRON.default_state.id,
                    Precipitation::Snow => Block::POWDER_SNOW_CAULDRON.default_state.id,
                    Precipitation::None => return,
                };
                self.set_block_state(pos, new, BlockFlags::NOTIFY_ALL);
                self.emit_cauldron_block_change(pos);
            }
        } else if block == &Block::WATER_CAULDRON || block == &Block::POWDER_SNOW_CAULDRON {
            let own = if block == &Block::WATER_CAULDRON {
                Precipitation::Rain
            } else {
                Precipitation::Snow
            };
            let level =
                pumpkin_data::block_properties::WaterCauldronLikeProperties::from_state_id(state)
                    .level;
            if self.should_handle_cauldron_precipitation(precipitation)
                && level != 3
                && own == precipitation
            {
                let new_state = block
                    .from_properties(&[pumpkin_data::Property::Level(level + 1)])
                    .to_state_id(block);
                self.set_block_state(pos, new_state, BlockFlags::NOTIFY_ALL);
                self.emit_cauldron_block_change(pos);
            }
        }
    }

    /// Vanilla `(Layered)CauldronBlock.handlePrecipitation` / `receiveStalactiteDrip`: after the new state,
    /// `gameEvent(BLOCK_CHANGE, pos, Context.of(newState))` (no source entity).
    pub(crate) fn emit_cauldron_block_change(&self, pos: &BlockPos) {
        self.emit_game_event(
            pumpkin_data::game_event::GameEvent::BlockChange.name(),
            pos.to_centered_f64(),
        );
    }

    /// `CauldronBlock.shouldHandlePrecipitation`: rain fills with 5%, snow with 10% (one world-stream float).
    fn should_handle_cauldron_precipitation(&self, precipitation: Precipitation) -> bool {
        match precipitation {
            Precipitation::Rain => self.random_float() < 0.05,
            Precipitation::Snow => self.random_float() < 0.1,
            Precipitation::None => false,
        }
    }
}
