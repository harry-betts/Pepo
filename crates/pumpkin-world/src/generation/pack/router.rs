//! Lowers the parsed density function stacks to the runtime router's component tables.
use pumpkin_data::{
    chunk::DoublePerlinNoiseParameters,
    noise_router::{
        Axis, BaseMultiNoiseRouter, BaseNoiseFunctionComponent as C, BaseNoiseRouter,
        BaseNoiseRouters, BaseSurfaceEstimator, BaseVeinRouter, BinaryData, BinaryOperation,
        ClampData, ClampedYGradientData, DistanceMetric, DistanceToPointData, FindTopSurfaceData,
        GradientData, InterpolatedNoiseSamplerData, LinearData, LinearOperation, NoiseData,
        RangeChoiceData, RoundingData, RoundingOperation, ShiftedNoiseData, SplinePoint,
        SplineRepr, Tiling, UnaryData, UnaryOperation, UpscaleData, UpscaleMode, WrapperType,
    },
};
use pumpkin_worldgen_json::{
    flat::{FlatSpline, Node, Stack},
    parse::{Context, parse_df, parse_router},
    repr::{self, DensityFunctionRepr},
};
use serde_json::Value;

use super::{PackWorldgen, Result};

fn leak<T>(value: T) -> &'static T {
    Box::leak(Box::new(value))
}

/// The router of a settings document (its own vein roots stay zero: veins come from the surface rule), and the
/// stack of `chunk_surface_level` when the surface rule has to evaluate it itself.
pub fn routers(
    pack: &PackWorldgen,
    document: &Value,
) -> Result<(
    &'static BaseNoiseRouters,
    Option<&'static BaseSurfaceEstimator>,
)> {
    let lookup = |id: &str| pack.document("density_function", id);
    let context = Context::new(&lookup);
    let mut router = parse_router(&context, document, false)?;
    // vanilla's aquifer reads `aquifers.surface_level`, its surface rule `chunk_surface_level`. Vanilla's own are one
    // function and its 16 block linear upscale, which the generator's surface rule interpolates itself
    let mut chunk_level = None;
    if let Some(surface_level) = document
        .get("aquifers")
        .and_then(|a| a.get("surface_level"))
    {
        let aquifer_level = parse_df(&context, surface_level)?;
        let rule_level = std::mem::replace(&mut router.preliminary_surface_level, aquifer_level);
        if !is_chunk_upscale_of(&rule_level, &router.preliminary_surface_level) {
            chunk_level = Some(rule_level);
        }
    } else if chunk_upscaled(&router.preliminary_surface_level).is_none()
        && !matches!(
            router.preliminary_surface_level,
            DensityFunctionRepr::Constant { .. }
        )
    {
        chunk_level = Some(router.preliminary_surface_level.clone());
    }
    router.optimize();
    router.slice_uniform_axes();
    let mut flat = router.flatten();

    // vanilla disables aquifers where `aquifers.exclusion` is positive; Pumpkin's aquifer tests
    // `erosion < -0.225 && depth > 0.9` on the router's aquifer roots
    if let Some(exclusion) = document.get("aquifers").and_then(|a| a.get("exclusion")) {
        let mut tree = parse_df(&context, exclusion)?;
        tree.optimize();
        tree.slice_uniform_axes(7);
        let sign = DensityFunctionRepr::Unary {
            input: Box::new(tree),
            data: repr::UnaryData {
                operation: repr::UnaryOperation::Sign,
                min_value: repr::HashableF32(-1.0),
                max_value: repr::HashableF32(1.0),
            },
        };
        flat.noise_erosion = flat
            .noise
            .index_of(&pumpkin_worldgen_json::parse::constant(-1.0));
        flat.noise_depth = flat.noise.index_of(&sign);
    }

    let routers = BaseNoiseRouters {
        noise: BaseNoiseRouter {
            full_component_stack: stack(pack, &flat.noise)?,
            barrier_noise: flat.barrier_noise,
            fluid_level_floodedness_noise: flat.fluid_level_floodedness_noise,
            fluid_level_spread_noise: flat.fluid_level_spread_noise,
            lava_noise: flat.lava_noise,
            erosion: flat.noise_erosion,
            depth: flat.noise_depth,
            final_density: flat.final_density,
            vein_toggle: flat.vein_toggle,
            vein_ridged: flat.vein_ridged,
            vein_gap: flat.vein_gap,
        },
        surface_estimator: BaseSurfaceEstimator {
            full_component_stack: stack(pack, &flat.surface)?,
        },
        multi_noise: BaseMultiNoiseRouter {
            full_component_stack: stack(pack, &flat.multinoise)?,
            temperature: flat.temperature,
            vegetation: flat.vegetation,
            continents: flat.continents,
            erosion: flat.multi_erosion,
            depth: flat.multi_depth,
            ridges: flat.ridges,
        },
        vein: BaseVeinRouter {
            full_component_stack: stack(pack, &flat.vein)?,
            vein_toggle: flat.vein_router_toggle,
            vein_ridged: flat.vein_router_ridged,
            vein_gap: flat.vein_router_gap,
        },
    };
    let chunk_level = match chunk_level {
        Some(mut tree) => {
            tree.optimize();
            tree.slice_uniform_axes(7);
            let mut flat = Stack::default();
            flat.index_of(&tree);
            Some(leak(BaseSurfaceEstimator {
                full_component_stack: interpolating_stack(pack, &flat)?,
            }))
        }
        None => None,
    };
    Ok((leak(routers), chunk_level))
}

/// The input of a linear upscale over chunk sized horizontal cells.
fn chunk_upscaled(function: &DensityFunctionRepr) -> Option<&DensityFunctionRepr> {
    match function {
        DensityFunctionRepr::Wrapper {
            input,
            wrapper:
                repr::WrapperType::Interpolated {
                    cell_size_xz: 16, ..
                },
        } => Some(input),
        DensityFunctionRepr::Wrapper {
            input,
            wrapper: repr::WrapperType::Cache,
        } => chunk_upscaled(input),
        _ => None,
    }
}

fn is_chunk_upscale_of(function: &DensityFunctionRepr, input: &DensityFunctionRepr) -> bool {
    chunk_upscaled(function).is_some_and(|inner| inner.unique_id() == input.unique_id())
}

/// Like [`stack`], but with the interpolation kept when the stack is sampled at single points.
fn interpolating_stack(pack: &PackWorldgen, flat: &Stack) -> Result<&'static [C]> {
    let components = flat
        .nodes
        .iter()
        .map(|node| {
            Ok(match component(pack, node)? {
                C::Wrapper {
                    input_index,
                    wrapper:
                        WrapperType::Interpolated {
                            cell_size_xz,
                            cell_size_y,
                        },
                } => C::Upscale {
                    input_index,
                    data: leak(UpscaleData {
                        mode: [UpscaleMode::Linear; 3],
                        cell_size: [cell_size_xz, cell_size_y, cell_size_xz],
                    }),
                },
                other => other,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(components.leak())
}

/// The vein router of one `ore_vein` rule: toggle = `density`, ridged = `richness`, gap = `filler_gap`.
pub fn vein_router(pack: &PackWorldgen, rule: &Value) -> Result<BaseVeinRouter> {
    let lookup = |id: &str| pack.document("density_function", id);
    let context = Context::new(&lookup);
    let mut flat = Stack::default();
    let mut root = |name: &str| -> Result<usize> {
        let mut tree = parse_df(
            &context,
            rule.get(name)
                .ok_or_else(|| format!("ore_vein without {name}"))?,
        )?;
        tree.optimize();
        tree.slice_uniform_axes(7);
        Ok(flat.index_of(&tree))
    };
    let (vein_toggle, vein_ridged, vein_gap) =
        (root("density")?, root("richness")?, root("filler_gap")?);
    Ok(BaseVeinRouter {
        full_component_stack: stack(pack, &flat)?,
        vein_toggle,
        vein_ridged,
        vein_gap,
    })
}

/// One density function on its own, as the toggle of a router: what a `spawn_target` entry names.
pub fn single_router(pack: &PackWorldgen, function: &Value) -> Result<BaseVeinRouter> {
    let lookup = |id: &str| pack.document("density_function", id);
    let context = Context::new(&lookup);
    let mut tree = parse_df(&context, function)?;
    tree.optimize();
    tree.slice_uniform_axes(7);
    let mut flat = Stack::default();
    let root = flat.index_of(&tree);
    Ok(BaseVeinRouter {
        full_component_stack: stack(pack, &flat)?,
        vein_toggle: root,
        vein_ridged: root,
        vein_gap: root,
    })
}

/// A fresh copy (the parameters are neither `Copy` nor `Clone`).
const fn copy(parameters: &DoublePerlinNoiseParameters) -> DoublePerlinNoiseParameters {
    DoublePerlinNoiseParameters {
        id: parameters.id,
        first_octave: parameters.first_octave,
        amplitudes: parameters.amplitudes,
        lo: parameters.lo,
        hi: parameters.hi,
        string_hash: parameters.string_hash,
        shape: parameters.shape,
    }
}

fn stack(pack: &PackWorldgen, flat: &Stack) -> Result<&'static [C]> {
    let components = flat
        .nodes
        .iter()
        .map(|node| component(pack, node))
        .collect::<Result<Vec<_>>>()?;
    Ok(components.leak())
}

const fn axis(value: repr::Axis) -> Axis {
    match value {
        repr::Axis::X => Axis::X,
        repr::Axis::Y => Axis::Y,
        repr::Axis::Z => Axis::Z,
    }
}

const fn binary(value: repr::BinaryOperation) -> BinaryOperation {
    use repr::BinaryOperation as R;
    match value {
        R::Add => BinaryOperation::Add,
        R::Mul => BinaryOperation::Mul,
        R::Min => BinaryOperation::Min,
        R::Max => BinaryOperation::Max,
        R::Sub => BinaryOperation::Sub,
        R::Div => BinaryOperation::Div,
        R::Pow => BinaryOperation::Pow,
    }
}

const fn unary(value: repr::UnaryOperation) -> UnaryOperation {
    use repr::UnaryOperation as R;
    match value {
        R::Invert => UnaryOperation::Invert,
        R::Abs => UnaryOperation::Abs,
        R::Square => UnaryOperation::Square,
        R::Cube => UnaryOperation::Cube,
        R::HalfNegative => UnaryOperation::HalfNegative,
        R::QuarterNegative => UnaryOperation::QuarterNegative,
        R::Squeeze => UnaryOperation::Squeeze,
        R::Negate => UnaryOperation::Negate,
        R::Sqrt => UnaryOperation::Sqrt,
        R::Log => UnaryOperation::Log,
        R::Sign => UnaryOperation::Sign,
    }
}

const fn upscale_mode(value: repr::UpscaleMode) -> UpscaleMode {
    use repr::UpscaleMode as R;
    match value {
        R::Nearest => UpscaleMode::Nearest,
        R::Linear => UpscaleMode::Linear,
        R::Cosine => UpscaleMode::Cosine,
        R::Cubic => UpscaleMode::Cubic,
        R::BSpline => UpscaleMode::BSpline,
    }
}

fn spline(value: &FlatSpline) -> SplineRepr {
    match value {
        FlatSpline::Fixed { value } => SplineRepr::Fixed { value: *value },
        FlatSpline::Standard {
            location_function_index,
            points,
        } => SplineRepr::Standard {
            location_function_index: *location_function_index,
            points: points
                .iter()
                .map(|(location, value, derivative)| SplinePoint {
                    location: location.0,
                    value: leak(spline(value)),
                    derivative: derivative.0,
                })
                .collect::<Vec<_>>()
                .leak(),
        },
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "one flat sequence that follows vanilla's source"
)]
fn component(pack: &PackWorldgen, node: &Node) -> Result<C> {
    let noise = |id: &str| pack.noise(id).map(copy);
    Ok(match node {
        Node::Beardifier => C::Beardifier,
        Node::BlendAlpha => C::BlendAlpha,
        Node::BlendOffset => C::BlendOffset,
        Node::BlendDensity(input_index) => C::BlendDensity {
            input_index: *input_index,
        },
        Node::FindTopSurface {
            density,
            upper_bound,
            data,
        } => {
            if data.cell_height <= 0 {
                return Err("find_top_surface needs a positive cell_height".to_owned());
            }
            C::FindTopSurface {
                density_index: *density,
                upper_bound_index: *upper_bound,
                data: leak(FindTopSurfaceData {
                    lower_bound: data.lower_bound,
                    cell_height: data.cell_height,
                }),
            }
        }
        Node::EndIslands => C::EndIslands,
        Node::Noise(data) => C::Noise {
            data: leak(NoiseData {
                noise_id: noise(&data.noise_id)?,
                xz_scale: data.xz_scale.0,
                y_scale: data.y_scale.0,
            }),
        },
        Node::ShiftA(id) => C::ShiftA {
            noise_id: noise(id)?,
        },
        Node::ShiftB(id) => C::ShiftB {
            noise_id: noise(id)?,
        },
        Node::ShiftedNoise {
            shift: [shift_x_index, shift_y_index, shift_z_index],
            data,
        } => C::ShiftedNoise {
            shift_x_index: *shift_x_index,
            shift_y_index: *shift_y_index,
            shift_z_index: *shift_z_index,
            data: leak(ShiftedNoiseData {
                xz_scale: data.xz_scale.0,
                y_scale: data.y_scale.0,
                noise_id: noise(&data.noise_id)?,
            }),
        },
        Node::InterpolatedNoiseSampler(data) => C::InterpolatedNoiseSampler {
            data: leak(InterpolatedNoiseSamplerData {
                xz_scale: data.xz_scale.0,
                y_scale: data.y_scale.0,
                xz_factor: data.xz_factor.0,
                y_factor: data.y_factor.0,
                smear_scale_multiplier: data.smear_scale_multiplier.0,
            }),
        },
        Node::IntervalSelect {
            input,
            thresholds,
            functions,
        } => {
            if functions.len() != thresholds.len() + 1 {
                return Err("interval_select needs one more function than thresholds".to_owned());
            }
            C::IntervalSelect {
                input_index: *input,
                thresholds: thresholds.clone().leak(),
                functions_indices: functions.clone().leak(),
            }
        }
        Node::Wrapper { input, wrapper } => C::Wrapper {
            input_index: *input,
            wrapper: match *wrapper {
                repr::WrapperType::Interpolated {
                    cell_size_xz,
                    cell_size_y,
                } => {
                    if cell_size_xz <= 0 || cell_size_y <= 0 {
                        return Err("cell sizes must be positive".to_owned());
                    }
                    WrapperType::Interpolated {
                        cell_size_xz,
                        cell_size_y,
                    }
                }
                repr::WrapperType::Cache => WrapperType::Cache,
            },
        },
        Node::Constant(value) => C::Constant { value: value.0 },
        Node::ClampedYGradient(data) => C::ClampedYGradient {
            data: leak(ClampedYGradientData {
                from_y: data.from_y as f32,
                to_y: data.to_y as f32,
                from_value: data.from_value.0,
                to_value: data.to_value.0,
            }),
        },
        Node::Gradient(data) => {
            if data.from_coordinate == data.to_coordinate {
                return Err("gradient from_coordinate equals to_coordinate".to_owned());
            }
            C::Gradient {
                data: leak(GradientData {
                    axis: axis(data.axis),
                    tiling: match data.tiling {
                        repr::Tiling::ClampToEdge => Tiling::ClampToEdge,
                        repr::Tiling::Repeat => Tiling::Repeat,
                        repr::Tiling::MirroredRepeat => Tiling::MirroredRepeat,
                    },
                    from_coordinate: data.from_coordinate,
                    to_coordinate: data.to_coordinate,
                    from_value: data.from_value.0,
                    to_value: data.to_value.0,
                }),
            }
        }
        Node::DistanceToPoint(data) => C::DistanceToPoint {
            data: leak(DistanceToPointData {
                point: data.point,
                metric: match data.metric {
                    repr::DistanceMetric::Euclidean => DistanceMetric::Euclidean,
                    repr::DistanceMetric::EuclideanSquared => DistanceMetric::EuclideanSquared,
                    repr::DistanceMetric::Manhattan => DistanceMetric::Manhattan,
                    repr::DistanceMetric::Chebyshev => DistanceMetric::Chebyshev,
                },
            }),
        },
        Node::Lerp {
            alpha,
            first,
            second,
        } => C::Lerp {
            alpha_index: *alpha,
            first_index: *first,
            second_index: *second,
        },
        Node::Rounding {
            input,
            multiple,
            operation,
        } => C::Rounding {
            input_index: *input,
            multiple_index: *multiple,
            data: leak(RoundingData {
                operation: match operation {
                    repr::RoundingOperation::Floor => RoundingOperation::Floor,
                    repr::RoundingOperation::Round => RoundingOperation::Round,
                    repr::RoundingOperation::Ceil => RoundingOperation::Ceil,
                    repr::RoundingOperation::Truncate => RoundingOperation::Truncate,
                },
            }),
        },
        Node::Slice {
            input,
            axis: a,
            coordinate,
        } => C::Slice {
            input_index: *input,
            axis: axis(*a),
            coordinate: *coordinate,
        },
        Node::Binary {
            argument1,
            argument2,
            operation,
        } => C::Binary {
            argument1_index: *argument1,
            argument2_index: *argument2,
            data: leak(BinaryData {
                operation: binary(*operation),
            }),
        },
        Node::Linear {
            input,
            operation,
            argument,
        } => C::Linear {
            input_index: *input,
            data: leak(LinearData {
                operation: match operation {
                    repr::LinearOperation::Add => LinearOperation::Add,
                    repr::LinearOperation::Mul => LinearOperation::Mul,
                },
                argument: argument.0,
            }),
        },
        Node::Unary { input, operation } => C::Unary {
            input_index: *input,
            data: leak(UnaryData {
                operation: unary(*operation),
            }),
        },
        Node::Clamp {
            input,
            min_value,
            max_value,
        } => {
            if min_value.0 > max_value.0 || min_value.0.is_nan() || max_value.0.is_nan() {
                return Err("clamp needs min <= max".to_owned());
            }
            C::Clamp {
                input_index: *input,
                data: leak(ClampData {
                    min_value: min_value.0,
                    max_value: max_value.0,
                }),
            }
        }
        Node::RangeChoice {
            input,
            when_in_range,
            when_out_of_range,
            min_inclusive,
            max_exclusive,
        } => C::RangeChoice {
            input_index: *input,
            when_in_range_index: *when_in_range,
            when_out_range_index: *when_out_of_range,
            data: leak(RangeChoiceData {
                min_inclusive: min_inclusive.0,
                max_exclusive: max_exclusive.0,
            }),
        },
        Node::Spline(flat) => C::Spline {
            spline: leak(spline(flat)),
        },
        Node::Upscale { input, data } => C::Upscale {
            input_index: *input,
            data: leak(UpscaleData {
                mode: [data.x.0, data.y.0, data.z.0].map(upscale_mode),
                cell_size: [data.x.1, data.y.1, data.z.1],
            }),
        },
        Node::DomainWarp { input, offset } => C::DomainWarp {
            input_index: *input,
            offset_indices: *offset,
        },
    })
}
