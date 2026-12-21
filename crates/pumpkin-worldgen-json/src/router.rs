//! A noise router as a whole.
use crate::flat::Stack;
#[allow(
    clippy::wildcard_imports,
    reason = "every node type of the representation"
)]
use crate::repr::*;

/// The density function roots of one noise router, plus the aquifer and ore vein roots Pumpkin keeps in it.
pub struct NoiseRouterRepr {
    pub barrier_noise: DensityFunctionRepr,
    pub fluid_level_floodedness_noise: DensityFunctionRepr,
    pub fluid_level_spread_noise: DensityFunctionRepr,
    pub lava_noise: DensityFunctionRepr,
    pub temperature: DensityFunctionRepr,
    pub vegetation: DensityFunctionRepr,
    pub continents: DensityFunctionRepr,
    pub erosion: DensityFunctionRepr,
    pub depth: DensityFunctionRepr,
    pub ridges: DensityFunctionRepr,
    pub preliminary_surface_level: DensityFunctionRepr,
    pub final_density: DensityFunctionRepr,
    pub vein_toggle: DensityFunctionRepr,
    pub vein_ridged: DensityFunctionRepr,
    pub vein_gap: DensityFunctionRepr,
}

impl NoiseRouterRepr {
    pub fn slice_uniform_axes(&mut self) {
        self.barrier_noise.slice_uniform_axes(AXES_ALL);
        self.fluid_level_floodedness_noise
            .slice_uniform_axes(AXES_ALL);
        self.fluid_level_spread_noise.slice_uniform_axes(AXES_ALL);
        self.lava_noise.slice_uniform_axes(AXES_ALL);
        self.temperature.slice_uniform_axes(AXES_ALL);
        self.vegetation.slice_uniform_axes(AXES_ALL);
        self.continents.slice_uniform_axes(AXES_ALL);
        self.erosion.slice_uniform_axes(AXES_ALL);
        self.depth.slice_uniform_axes(AXES_ALL);
        self.ridges.slice_uniform_axes(AXES_ALL);
        self.preliminary_surface_level.slice_uniform_axes(AXES_ALL);
        self.final_density.slice_uniform_axes(AXES_ALL);
        self.vein_toggle.slice_uniform_axes(AXES_ALL);
        self.vein_ridged.slice_uniform_axes(AXES_ALL);
        self.vein_gap.slice_uniform_axes(AXES_ALL);
    }

    pub fn optimize(&mut self) {
        self.barrier_noise.optimize();
        self.fluid_level_floodedness_noise.optimize();
        self.fluid_level_spread_noise.optimize();
        self.lava_noise.optimize();
        self.temperature.optimize();
        self.vegetation.optimize();
        self.continents.optimize();
        self.erosion.optimize();
        self.depth.optimize();
        self.ridges.optimize();
        self.preliminary_surface_level.optimize();
        self.final_density.optimize();
        self.vein_toggle.optimize();
        self.vein_ridged.optimize();
        self.vein_gap.optimize();
    }

    /// The four component stacks of the runtime router and the indices of their roots.
    #[must_use]
    pub fn flatten(&self) -> FlatRouter {
        let mut noise = Stack::default();
        let mut surface = Stack::default();
        let mut multinoise = Stack::default();
        let mut vein = Stack::default();

        let noise_erosion = noise.index_of(&self.erosion);
        let noise_depth = noise.index_of(&self.depth);
        let barrier_noise = noise.index_of(&self.barrier_noise);
        let fluid_level_floodedness_noise = noise.index_of(&self.fluid_level_floodedness_noise);
        let fluid_level_spread_noise = noise.index_of(&self.fluid_level_spread_noise);
        let lava_noise = noise.index_of(&self.lava_noise);
        let final_density = noise.index_of(&self.final_density);
        let vein_toggle = noise.index_of(&self.vein_toggle);
        let vein_ridged = noise.index_of(&self.vein_ridged);
        let vein_gap = noise.index_of(&self.vein_gap);

        let _ = surface.index_of(&self.preliminary_surface_level);

        let ridges = multinoise.index_of(&self.ridges);
        let temperature = multinoise.index_of(&self.temperature);
        let vegetation = multinoise.index_of(&self.vegetation);
        let continents = multinoise.index_of(&self.continents);
        let multi_erosion = multinoise.index_of(&self.erosion);
        let multi_depth = multinoise.index_of(&self.depth);

        let vein_router_toggle = vein.index_of(&self.vein_toggle);
        let vein_router_ridged = vein.index_of(&self.vein_ridged);
        let vein_router_gap = vein.index_of(&self.vein_gap);
        FlatRouter {
            noise,
            surface,
            multinoise,
            vein,
            noise_erosion,
            noise_depth,
            barrier_noise,
            fluid_level_floodedness_noise,
            fluid_level_spread_noise,
            lava_noise,
            final_density,
            vein_toggle,
            vein_ridged,
            vein_gap,
            ridges,
            temperature,
            vegetation,
            continents,
            multi_erosion,
            multi_depth,
            vein_router_toggle,
            vein_router_ridged,
            vein_router_gap,
        }
    }
}

/// [`NoiseRouterRepr::flatten`].
pub struct FlatRouter {
    pub noise: Stack,
    pub surface: Stack,
    pub multinoise: Stack,
    pub vein: Stack,
    pub noise_erosion: usize,
    pub noise_depth: usize,
    pub barrier_noise: usize,
    pub fluid_level_floodedness_noise: usize,
    pub fluid_level_spread_noise: usize,
    pub lava_noise: usize,
    pub final_density: usize,
    pub vein_toggle: usize,
    pub vein_ridged: usize,
    pub vein_gap: usize,
    pub ridges: usize,
    pub temperature: usize,
    pub vegetation: usize,
    pub continents: usize,
    pub multi_erosion: usize,
    pub multi_depth: usize,
    pub vein_router_toggle: usize,
    pub vein_router_ridged: usize,
    pub vein_router_gap: usize,
}
