use std::{collections::BTreeMap, fs};

use heck::ToShoutySnakeCase;

use proc_macro2::{Span, TokenStream};
use pumpkin_worldgen_json::flat::{FlatSpline, Node};
use pumpkin_worldgen_json::parse::{Context, parse_router};
use pumpkin_worldgen_json::repr::{
    Axis, BinaryOperation, DensityFunctionRepr, DistanceMetric, LinearOperation, RoundingOperation,
    SplineRepr, Tiling, UnaryOperation, WrapperType,
};
use pumpkin_worldgen_json::router::{FlatRouter, NoiseRouterRepr};
use quote::{format_ident, quote};
use syn::Ident;

/// The stack index of an input of a compiled function.
fn index_in(function: &DensityFunctionRepr, index_by_id: &BTreeMap<u64, usize>) -> usize {
    *index_by_id.get(&function.unique_id()).unwrap_or(&0)
}

fn binary_operation_tokens(value: BinaryOperation) -> TokenStream {
    match value {
        BinaryOperation::Add => quote! { BinaryOperation::Add },
        BinaryOperation::Mul => quote! { BinaryOperation::Mul },
        BinaryOperation::Min => quote! { BinaryOperation::Min },
        BinaryOperation::Max => quote! { BinaryOperation::Max },
        BinaryOperation::Sub => quote! { BinaryOperation::Sub },
        BinaryOperation::Div => quote! { BinaryOperation::Div },
        BinaryOperation::Pow => quote! { BinaryOperation::Pow },
    }
}

fn linear_operation_tokens(value: LinearOperation) -> TokenStream {
    match value {
        LinearOperation::Add => quote! { LinearOperation::Add },
        LinearOperation::Mul => quote! { LinearOperation::Mul },
    }
}

fn unary_operation_tokens(value: UnaryOperation) -> TokenStream {
    match value {
        UnaryOperation::Invert => quote! { UnaryOperation::Invert },
        UnaryOperation::Abs => quote! { UnaryOperation::Abs },
        UnaryOperation::Square => quote! { UnaryOperation::Square },
        UnaryOperation::Cube => quote! { UnaryOperation::Cube },
        UnaryOperation::HalfNegative => quote! { UnaryOperation::HalfNegative },
        UnaryOperation::QuarterNegative => quote! { UnaryOperation::QuarterNegative },
        UnaryOperation::Squeeze => quote! { UnaryOperation::Squeeze },
        UnaryOperation::Negate => quote! { UnaryOperation::Negate },
        UnaryOperation::Sqrt => quote! { UnaryOperation::Sqrt },
        UnaryOperation::Log => quote! { UnaryOperation::Log },
        UnaryOperation::Sign => quote! { UnaryOperation::Sign },
    }
}

fn rounding_operation_tokens(value: RoundingOperation) -> TokenStream {
    match value {
        RoundingOperation::Floor => quote! { RoundingOperation::Floor },
        RoundingOperation::Round => quote! { RoundingOperation::Round },
        RoundingOperation::Ceil => quote! { RoundingOperation::Ceil },
        RoundingOperation::Truncate => quote! { RoundingOperation::Truncate },
    }
}

fn distance_metric_tokens(value: DistanceMetric) -> TokenStream {
    match value {
        DistanceMetric::Euclidean => quote! { DistanceMetric::Euclidean },
        DistanceMetric::EuclideanSquared => quote! { DistanceMetric::EuclideanSquared },
        DistanceMetric::Manhattan => quote! { DistanceMetric::Manhattan },
        DistanceMetric::Chebyshev => quote! { DistanceMetric::Chebyshev },
    }
}

fn axis_tokens(value: Axis) -> TokenStream {
    match value {
        Axis::X => quote! { Axis::X },
        Axis::Y => quote! { Axis::Y },
        Axis::Z => quote! { Axis::Z },
    }
}

fn tiling_tokens(value: Tiling) -> TokenStream {
    match value {
        Tiling::ClampToEdge => quote! { Tiling::ClampToEdge },
        Tiling::Repeat => quote! { Tiling::Repeat },
        Tiling::MirroredRepeat => quote! { Tiling::MirroredRepeat },
    }
}

fn wrapper_tokens(value: WrapperType) -> TokenStream {
    match value {
        WrapperType::Interpolated {
            cell_size_xz,
            cell_size_y,
        } => quote! {
            WrapperType::Interpolated {
                cell_size_xz: #cell_size_xz,
                cell_size_y: #cell_size_y,
            }
        },
        WrapperType::Cache => quote! { WrapperType::Cache },
    }
}

/// `f32` tokens, naming the non finite values.
fn f32_tokens(value: f32) -> TokenStream {
    if value.is_finite() {
        quote! { #value }
    } else if value.is_nan() {
        quote! { f32::NAN }
    } else if value > 0.0 {
        quote! { f32::INFINITY }
    } else {
        quote! { f32::NEG_INFINITY }
    }
}

fn noise_tokens(noise_id: &str) -> Ident {
    format_ident!("{}", noise_id.to_shouty_snake_case())
}

fn spline_tokens(spline: &FlatSpline) -> TokenStream {
    match spline {
        FlatSpline::Fixed { value } => {
            let value = f32_tokens(*value);
            quote! { SplineRepr::Fixed { value: #value } }
        }
        FlatSpline::Standard {
            location_function_index,
            points,
        } => {
            let points = points.iter().map(|(location, value, derivative)| {
                let location = f32_tokens(location.0);
                let value = spline_tokens(value);
                let derivative = f32_tokens(derivative.0);
                quote! {
                    SplinePoint {
                        location: #location,
                        value: &#value,
                        derivative: #derivative,
                    }
                }
            });
            quote! {
                SplineRepr::Standard {
                    location_function_index: #location_function_index,
                    points: &[#(#points),*],
                }
            }
        }
    }
}

/// The `BaseNoiseFunctionComponent` expression of one component.
fn node_tokens(node: &Node) -> TokenStream {
    match node {
        Node::Spline(spline) => {
            let spline_repr = spline_tokens(spline);
            quote! {
                BaseNoiseFunctionComponent::Spline {
                    spline: &#spline_repr,
                }
            }
        }
        Node::FindTopSurface {
            density: density_index,
            upper_bound: upper_bound_index,
            data,
        } => {
            let lower_bound = data.lower_bound;
            let cell_height = data.cell_height;
            quote! {
                BaseNoiseFunctionComponent::FindTopSurface {
                    density_index: #density_index,
                    upper_bound_index: #upper_bound_index,
                    data: &FindTopSurfaceData {
                        lower_bound: #lower_bound,
                        cell_height: #cell_height,
                    },
                }
            }
        }
        Node::EndIslands => {
            quote! {
                BaseNoiseFunctionComponent::EndIslands
            }
        }
        Node::Noise(data) => {
            let noise_id = noise_tokens(&data.noise_id);
            let xz_scale = data.xz_scale.0;
            let y_scale = data.y_scale.0;
            quote! {
                BaseNoiseFunctionComponent::Noise {
                    data: &NoiseData {
                        noise_id: DoublePerlinNoiseParameters::#noise_id,
                        xz_scale: #xz_scale,
                        y_scale: #y_scale,
                    }
                }
            }
        }
        Node::ShiftA(noise_id) => {
            let noise_id = noise_tokens(noise_id);
            quote! {
                BaseNoiseFunctionComponent::ShiftA {
                    noise_id: DoublePerlinNoiseParameters::#noise_id,
                }
            }
        }
        Node::ShiftB(noise_id) => {
            let noise_id = noise_tokens(noise_id);
            quote! {
                BaseNoiseFunctionComponent::ShiftB {
                    noise_id: DoublePerlinNoiseParameters::#noise_id,
                }
            }
        }
        Node::BlendDensity(input_index) => {
            quote! {
                BaseNoiseFunctionComponent::BlendDensity {
                    input_index: #input_index,
                }
            }
        }
        Node::BlendAlpha => {
            quote! {
                BaseNoiseFunctionComponent::BlendAlpha
            }
        }
        Node::BlendOffset => {
            quote! {
                BaseNoiseFunctionComponent::BlendOffset
            }
        }
        Node::Beardifier => {
            quote! {
                BaseNoiseFunctionComponent::Beardifier
            }
        }
        Node::ShiftedNoise {
            shift: [shift_x_index, shift_y_index, shift_z_index],
            data,
        } => {
            let noise_id = noise_tokens(&data.noise_id);
            let xz_scale = data.xz_scale.0;
            let y_scale = data.y_scale.0;
            quote! {
                BaseNoiseFunctionComponent::ShiftedNoise {
                    shift_x_index: #shift_x_index,
                    shift_y_index: #shift_y_index,
                    shift_z_index: #shift_z_index,
                    data: &ShiftedNoiseData {
                        xz_scale: #xz_scale,
                        y_scale: #y_scale,
                        noise_id: DoublePerlinNoiseParameters::#noise_id,
                    },
                }
            }
        }
        Node::RangeChoice {
            input: input_index,
            when_in_range: when_in_index,
            when_out_of_range: when_out_index,
            min_inclusive,
            max_exclusive,
        } => {
            let min_inclusive = f32_tokens(min_inclusive.0);
            let max_exclusive = f32_tokens(max_exclusive.0);
            quote! {
                BaseNoiseFunctionComponent::RangeChoice {
                    input_index: #input_index,
                    when_in_range_index: #when_in_index,
                    when_out_range_index: #when_out_index,
                    data: &RangeChoiceData {
                        min_inclusive: #min_inclusive,
                        max_exclusive: #max_exclusive,
                    },
                }
            }
        }
        Node::Binary {
            argument1: argument1_index,
            argument2: argument2_index,
            operation,
        } => {
            let action = binary_operation_tokens(*operation);
            quote! {
                BaseNoiseFunctionComponent::Binary {
                    argument1_index: #argument1_index,
                    argument2_index: #argument2_index,
                    data: &BinaryData {
                        operation: #action,
                    },
                }
            }
        }
        Node::ClampedYGradient(data) => {
            let from_y = data.from_y as f32;
            let to_y = data.to_y as f32;
            let from_value = f32_tokens(data.from_value.0);
            let to_value = f32_tokens(data.to_value.0);
            quote! {
                BaseNoiseFunctionComponent::ClampedYGradient {
                    data: &ClampedYGradientData {
                        from_y: #from_y,
                        to_y: #to_y,
                        from_value: #from_value,
                        to_value: #to_value,
                    }
                }
            }
        }
        Node::Gradient(data) => {
            let axis = axis_tokens(data.axis);
            let tiling = tiling_tokens(data.tiling);
            let from_coordinate = data.from_coordinate;
            let to_coordinate = data.to_coordinate;
            let from_value = f32_tokens(data.from_value.0);
            let to_value = f32_tokens(data.to_value.0);
            quote! {
                BaseNoiseFunctionComponent::Gradient {
                    data: &GradientData {
                        axis: #axis,
                        tiling: #tiling,
                        from_coordinate: #from_coordinate,
                        to_coordinate: #to_coordinate,
                        from_value: #from_value,
                        to_value: #to_value,
                    }
                }
            }
        }
        Node::DistanceToPoint(data) => {
            let [px, py, pz] = data.point;
            let metric = distance_metric_tokens(data.metric);
            quote! {
                BaseNoiseFunctionComponent::DistanceToPoint {
                    data: &DistanceToPointData {
                        point: [#px, #py, #pz],
                        metric: #metric,
                    },
                }
            }
        }
        Node::Lerp {
            alpha: alpha_index,
            first: first_index,
            second: second_index,
        } => {
            quote! {
                BaseNoiseFunctionComponent::Lerp {
                    alpha_index: #alpha_index,
                    first_index: #first_index,
                    second_index: #second_index,
                }
            }
        }
        Node::Rounding {
            input: input_index,
            multiple: multiple_index,
            operation,
        } => {
            let action = rounding_operation_tokens(*operation);
            quote! {
                BaseNoiseFunctionComponent::Rounding {
                    input_index: #input_index,
                    multiple_index: #multiple_index,
                    data: &RoundingData {
                        operation: #action,
                    },
                }
            }
        }
        Node::Slice {
            input: input_index,
            axis,
            coordinate,
        } => {
            let axis_ts = axis_tokens(*axis);
            quote! {
                BaseNoiseFunctionComponent::Slice {
                    input_index: #input_index,
                    axis: #axis_ts,
                    coordinate: #coordinate,
                }
            }
        }
        Node::Constant(value) => {
            let value = f32_tokens(value.0);
            quote! {
                BaseNoiseFunctionComponent::Constant {
                    value: #value
                }
            }
        }
        Node::Wrapper {
            input: input_index,
            wrapper,
        } => {
            let wrapper_repr = wrapper_tokens(*wrapper);
            quote! {
                BaseNoiseFunctionComponent::Wrapper {
                    input_index: #input_index,
                    wrapper: #wrapper_repr,
                }
            }
        }
        Node::Linear {
            input: input_index,
            operation,
            argument,
        } => {
            let action = linear_operation_tokens(*operation);
            let argument = f32_tokens(argument.0);
            quote! {
                BaseNoiseFunctionComponent::Linear {
                    input_index: #input_index,
                    data: &LinearData {
                        operation: #action,
                        argument: #argument,
                    },
                }
            }
        }
        Node::Clamp {
            input: input_index,
            min_value,
            max_value,
        } => {
            let min_value = f32_tokens(min_value.0);
            let max_value = f32_tokens(max_value.0);
            quote! {
                BaseNoiseFunctionComponent::Clamp {
                    input_index: #input_index,
                    data: &ClampData {
                        min_value: #min_value,
                        max_value: #max_value,
                    },
                }
            }
        }
        Node::Unary {
            input: input_index,
            operation,
        } => {
            let action = unary_operation_tokens(*operation);
            quote! {
                BaseNoiseFunctionComponent::Unary {
                    input_index: #input_index,
                    data: &UnaryData {
                        operation: #action,
                    },
                }
            }
        }
        Node::IntervalSelect {
            input: input_index,
            thresholds,
            functions: functions_indices,
        } => {
            quote! {
                BaseNoiseFunctionComponent::IntervalSelect {
                    input_index: #input_index,
                    thresholds: &[#(#thresholds),*],
                    functions_indices: &[#(#functions_indices),*],
                }
            }
        }
        Node::InterpolatedNoiseSampler(data) => {
            let xz_scale = data.xz_scale.0;
            let y_scale = data.y_scale.0;
            let xz_factor = data.xz_factor.0;
            let y_factor = data.y_factor.0;
            let smear_scale_multiplier = data.smear_scale_multiplier.0;
            quote! {
                BaseNoiseFunctionComponent::InterpolatedNoiseSampler {
                    data: &InterpolatedNoiseSamplerData {
                        xz_scale: #xz_scale,
                        y_scale: #y_scale,
                        xz_factor: #xz_factor,
                        y_factor: #y_factor,
                        smear_scale_multiplier: #smear_scale_multiplier,
                    }
                }
            }
        }
        Node::Upscale { .. } | Node::DomainWarp { .. } => {
            panic!("vanilla's data has no such function; only run time (data pack) routers do")
        }
    }
}

fn emit_compiled_eval_fn(
    node: &DensityFunctionRepr,
    index: usize,
    fn_prefix: &str,
    hash_to_index_map: &BTreeMap<u64, usize>,
) -> TokenStream {
    let fn_name = syn::Ident::new(&format!("{}_{}", fn_prefix, index), Span::call_site());
    match node {
        DensityFunctionRepr::Constant { value } => {
            let val = value.0;
            quote! {
                #[inline(always)]
                pub fn #fn_name<C: NoiseEvaluationContext>(pos: &pumpkin_util::math::vector3::Vector3<i32>, ctx: &mut C) -> f32 {
                    let _ = (pos, ctx);
                    #val
                }
            }
        }
        DensityFunctionRepr::ClampedYGradient { data } => {
            let from_y = data.from_y as f32;
            let to_y = data.to_y as f32;
            let from_val = data.from_value.0;
            let to_val = data.to_value.0;
            quote! {
                #[inline(always)]
                pub fn #fn_name<C: NoiseEvaluationContext>(pos: &pumpkin_util::math::vector3::Vector3<i32>, ctx: &mut C) -> f32 {
                    let _ = ctx;
                    let y = pos.y as f32;
                    let clamped = y.clamp(#from_y, #to_y);
                    let delta = (clamped - #from_y) / (#to_y - #from_y);
                    #from_val + delta * (#to_val - #from_val)
                }
            }
        }
        DensityFunctionRepr::Gradient { data } => {
            let from_coord = data.from_coordinate;
            let to_coord = data.to_coordinate;
            let from_val = data.from_value.0;
            let to_val = data.to_value.0;
            let coord = match data.axis {
                Axis::X => quote! { pos.x },
                Axis::Y => quote! { pos.y },
                Axis::Z => quote! { pos.z },
            };
            let range = to_coord - from_coord;
            let factor = (to_val - from_val) / (range as f32);
            let body = match data.tiling {
                Tiling::ClampToEdge => {
                    let min_c = from_coord.min(to_coord);
                    let max_c = from_coord.max(to_coord);
                    quote! {
                        let rel = coord.clamp(#min_c, #max_c) - #from_coord;
                        #from_val + rel as f32 * #factor
                    }
                }
                Tiling::Repeat => quote! {
                    let rel = coord - #from_coord;
                    #from_val + rel.rem_euclid(#range) as f32 * #factor
                },
                Tiling::MirroredRepeat => quote! {
                    let rel = coord - #from_coord;
                    let tile = rel.div_euclid(#range);
                    let local = rel - tile * #range;
                    if (tile & 1) == 0 {
                        #from_val + local as f32 * #factor
                    } else {
                        #from_val + (#range - local) as f32 * #factor
                    }
                },
            };
            quote! {
                #[inline(always)]
                pub fn #fn_name<C: NoiseEvaluationContext>(pos: &pumpkin_util::math::vector3::Vector3<i32>, ctx: &mut C) -> f32 {
                    let _ = ctx;
                    let coord = #coord;
                    #body
                }
            }
        }
        DensityFunctionRepr::DistanceToPoint { data } => {
            let px = data.point[0];
            let py = data.point[1];
            let pz = data.point[2];
            let body = match data.metric {
                DistanceMetric::Euclidean => quote! { (dx * dx + dy * dy + dz * dz).sqrt() },
                DistanceMetric::EuclideanSquared => quote! { dx * dx + dy * dy + dz * dz },
                DistanceMetric::Manhattan => quote! { dx.abs() + dy.abs() + dz.abs() },
                DistanceMetric::Chebyshev => quote! { dx.abs().max(dy.abs()).max(dz.abs()) },
            };
            quote! {
                #[inline(always)]
                pub fn #fn_name<C: NoiseEvaluationContext>(pos: &pumpkin_util::math::vector3::Vector3<i32>, ctx: &mut C) -> f32 {
                    let _ = ctx;
                    let dx = (pos.x - #px) as f32;
                    let dy = (pos.y - #py) as f32;
                    let dz = (pos.z - #pz) as f32;
                    #body
                }
            }
        }
        DensityFunctionRepr::Lerp {
            alpha,
            first,
            second,
        } => {
            let a_idx = index_in(alpha, hash_to_index_map);
            let f_idx = index_in(first, hash_to_index_map);
            let s_idx = index_in(second, hash_to_index_map);
            let a_fn = syn::Ident::new(&format!("{}_{}", fn_prefix, a_idx), Span::call_site());
            let f_fn = syn::Ident::new(&format!("{}_{}", fn_prefix, f_idx), Span::call_site());
            let s_fn = syn::Ident::new(&format!("{}_{}", fn_prefix, s_idx), Span::call_site());
            quote! {
                #[inline(always)]
                pub fn #fn_name<C: NoiseEvaluationContext>(pos: &pumpkin_util::math::vector3::Vector3<i32>, ctx: &mut C) -> f32 {
                    let a = #a_fn(pos, ctx);
                    let f = #f_fn(pos, ctx);
                    let s = #s_fn(pos, ctx);
                    f + a * (s - f)
                }
            }
        }
        DensityFunctionRepr::Rounding {
            input,
            multiple,
            data,
        } => {
            let in_idx = index_in(input, hash_to_index_map);
            let mul_idx = index_in(multiple, hash_to_index_map);
            let in_fn = syn::Ident::new(&format!("{}_{}", fn_prefix, in_idx), Span::call_site());
            let mul_fn = syn::Ident::new(&format!("{}_{}", fn_prefix, mul_idx), Span::call_site());
            let body = match data.operation {
                RoundingOperation::Floor => {
                    quote! { if m == 0.0 { v } else { (v / m).floor() * m } }
                }
                RoundingOperation::Round => {
                    quote! { if m == 0.0 { v } else { (v / m + 0.5).floor() * m } }
                }
                RoundingOperation::Ceil => {
                    quote! { if m == 0.0 { v } else { (v / m).ceil() * m } }
                }
                RoundingOperation::Truncate => {
                    quote! { if m == 0.0 { v } else { let d = v / m; if d > 0.0 { d.floor() * m } else { d.ceil() * m } } }
                }
            };
            quote! {
                #[inline(always)]
                pub fn #fn_name<C: NoiseEvaluationContext>(pos: &pumpkin_util::math::vector3::Vector3<i32>, ctx: &mut C) -> f32 {
                    let v = #in_fn(pos, ctx);
                    let m = #mul_fn(pos, ctx);
                    #body
                }
            }
        }
        DensityFunctionRepr::Slice {
            axis,
            coordinate,
            input,
        } => {
            let child_idx = index_in(input, hash_to_index_map);
            let child_fn =
                syn::Ident::new(&format!("{}_{}", fn_prefix, child_idx), Span::call_site());
            let slice_pos = match axis {
                Axis::X => {
                    quote! { pumpkin_util::math::vector3::Vector3::new(#coordinate, pos.y, pos.z) }
                }
                Axis::Y => {
                    quote! { pumpkin_util::math::vector3::Vector3::new(pos.x, #coordinate, pos.z) }
                }
                Axis::Z => {
                    quote! { pumpkin_util::math::vector3::Vector3::new(pos.x, pos.y, #coordinate) }
                }
            };
            quote! {
                #[inline(always)]
                pub fn #fn_name<C: NoiseEvaluationContext>(pos: &pumpkin_util::math::vector3::Vector3<i32>, ctx: &mut C) -> f32 {
                    let slice_pos = #slice_pos;
                    #child_fn(&slice_pos, ctx)
                }
            }
        }
        DensityFunctionRepr::Linear { input, data } => {
            let child_idx = index_in(input, hash_to_index_map);
            let child_fn =
                syn::Ident::new(&format!("{}_{}", fn_prefix, child_idx), Span::call_site());
            let arg = data.argument.0;
            let body = match data.operation {
                LinearOperation::Add => quote! { #child_fn(pos, ctx) + #arg },
                LinearOperation::Mul => quote! { #child_fn(pos, ctx) * #arg },
            };
            quote! {
                #[inline(always)]
                pub fn #fn_name<C: NoiseEvaluationContext>(pos: &pumpkin_util::math::vector3::Vector3<i32>, ctx: &mut C) -> f32 {
                    #body
                }
            }
        }
        DensityFunctionRepr::Unary { input, data } => {
            let child_idx = index_in(input, hash_to_index_map);
            let child_fn =
                syn::Ident::new(&format!("{}_{}", fn_prefix, child_idx), Span::call_site());
            let body = match data.operation {
                UnaryOperation::Abs => quote! { #child_fn(pos, ctx).abs() },
                UnaryOperation::Square => quote! { let v = #child_fn(pos, ctx); v * v },
                UnaryOperation::Cube => quote! { let v = #child_fn(pos, ctx); v * v * v },
                UnaryOperation::HalfNegative => {
                    quote! { let v = #child_fn(pos, ctx); if v > 0.0 { v } else { v * 0.5 } }
                }
                UnaryOperation::QuarterNegative => {
                    quote! { let v = #child_fn(pos, ctx); if v > 0.0 { v } else { v * 0.25 } }
                }
                UnaryOperation::Squeeze => {
                    quote! { let c = #child_fn(pos, ctx).clamp(-1.0, 1.0); c / 2.0 - c * c * c / 24.0 }
                }
                UnaryOperation::Invert => {
                    quote! { let v = #child_fn(pos, ctx); if v == 0.0 { f32::INFINITY } else { 1.0 / v } }
                }
                UnaryOperation::Negate => quote! { -#child_fn(pos, ctx) },
                UnaryOperation::Sqrt => quote! { #child_fn(pos, ctx).sqrt() },
                UnaryOperation::Log => quote! { #child_fn(pos, ctx).ln() },
                UnaryOperation::Sign => {
                    quote! { let v = #child_fn(pos, ctx); if v > 0.0 { 1.0 } else if v < 0.0 { -1.0 } else { 0.0 } }
                }
            };
            quote! {
                #[inline(always)]
                pub fn #fn_name<C: NoiseEvaluationContext>(pos: &pumpkin_util::math::vector3::Vector3<i32>, ctx: &mut C) -> f32 {
                    #body
                }
            }
        }
        DensityFunctionRepr::Clamp { input, data } => {
            let child_idx = index_in(input, hash_to_index_map);
            let child_fn =
                syn::Ident::new(&format!("{}_{}", fn_prefix, child_idx), Span::call_site());
            let min_v = data.min_value.0;
            let max_v = data.max_value.0;
            quote! {
                #[inline(always)]
                pub fn #fn_name<C: NoiseEvaluationContext>(pos: &pumpkin_util::math::vector3::Vector3<i32>, ctx: &mut C) -> f32 {
                    #child_fn(pos, ctx).clamp(#min_v, #max_v)
                }
            }
        }
        DensityFunctionRepr::Binary {
            argument1,
            argument2,
            data,
        } => {
            let child1_idx = index_in(argument1, hash_to_index_map);
            let child2_idx = index_in(argument2, hash_to_index_map);
            let child1_fn =
                syn::Ident::new(&format!("{}_{}", fn_prefix, child1_idx), Span::call_site());
            let child2_fn =
                syn::Ident::new(&format!("{}_{}", fn_prefix, child2_idx), Span::call_site());
            let body = match data.operation {
                BinaryOperation::Add => quote! { #child1_fn(pos, ctx) + #child2_fn(pos, ctx) },
                BinaryOperation::Mul => quote! { #child1_fn(pos, ctx) * #child2_fn(pos, ctx) },
                BinaryOperation::Min => {
                    quote! { #child1_fn(pos, ctx).min(#child2_fn(pos, ctx)) }
                }
                BinaryOperation::Max => {
                    quote! { #child1_fn(pos, ctx).max(#child2_fn(pos, ctx)) }
                }
                BinaryOperation::Sub => quote! { #child1_fn(pos, ctx) - #child2_fn(pos, ctx) },
                BinaryOperation::Div => {
                    quote! { let b = #child2_fn(pos, ctx); if b == 0.0 { 0.0 } else { #child1_fn(pos, ctx) / b } }
                }
                BinaryOperation::Pow => {
                    quote! { #child1_fn(pos, ctx).powf(#child2_fn(pos, ctx)) }
                }
            };
            quote! {
                #[inline(always)]
                pub fn #fn_name<C: NoiseEvaluationContext>(pos: &pumpkin_util::math::vector3::Vector3<i32>, ctx: &mut C) -> f32 {
                    #body
                }
            }
        }
        DensityFunctionRepr::RangeChoice {
            input,
            when_in_range,
            when_out_range,
            data,
        } => {
            let input_idx = index_in(input, hash_to_index_map);
            let when_in_idx = index_in(when_in_range, hash_to_index_map);
            let when_out_idx = index_in(when_out_range, hash_to_index_map);
            let input_fn =
                syn::Ident::new(&format!("{}_{}", fn_prefix, input_idx), Span::call_site());
            let when_in_fn =
                syn::Ident::new(&format!("{}_{}", fn_prefix, when_in_idx), Span::call_site());
            let when_out_fn = syn::Ident::new(
                &format!("{}_{}", fn_prefix, when_out_idx),
                Span::call_site(),
            );
            let min_inc = data.min_inclusive.0;
            let max_exc = data.max_exclusive.0;
            quote! {
                #[inline(always)]
                pub fn #fn_name<C: NoiseEvaluationContext>(pos: &pumpkin_util::math::vector3::Vector3<i32>, ctx: &mut C) -> f32 {
                    let val = #input_fn(pos, ctx);
                    if val >= #min_inc && val < #max_exc {
                        #when_in_fn(pos, ctx)
                    } else {
                        #when_out_fn(pos, ctx)
                    }
                }
            }
        }
        DensityFunctionRepr::Noise { data } => {
            let noise_id = quote::format_ident!("{}", data.noise_id.to_shouty_snake_case());
            let xz_scale = data.xz_scale.0;
            let y_scale = data.y_scale.0;
            quote! {
                #[inline(always)]
                pub fn #fn_name<C: NoiseEvaluationContext>(pos: &pumpkin_util::math::vector3::Vector3<i32>, ctx: &mut C) -> f32 {
                    ctx.sample_noise(DoublePerlinNoiseParameters::#noise_id, f64::from(pos.x) * #xz_scale, f64::from(pos.y) * #y_scale, f64::from(pos.z) * #xz_scale)
                }
            }
        }
        DensityFunctionRepr::ShiftA { noise_id } => {
            let noise_id = quote::format_ident!("{}", noise_id.to_shouty_snake_case());
            quote! {
                #[inline(always)]
                pub fn #fn_name<C: NoiseEvaluationContext>(pos: &pumpkin_util::math::vector3::Vector3<i32>, ctx: &mut C) -> f32 {
                    ctx.sample_shift_a(DoublePerlinNoiseParameters::#noise_id, pos)
                }
            }
        }
        DensityFunctionRepr::ShiftB { noise_id } => {
            let noise_id = quote::format_ident!("{}", noise_id.to_shouty_snake_case());
            quote! {
                #[inline(always)]
                pub fn #fn_name<C: NoiseEvaluationContext>(pos: &pumpkin_util::math::vector3::Vector3<i32>, ctx: &mut C) -> f32 {
                    ctx.sample_shift_b(DoublePerlinNoiseParameters::#noise_id, pos)
                }
            }
        }
        DensityFunctionRepr::ShiftedNoise {
            shift_x,
            shift_y,
            shift_z,
            data,
        } => {
            let sx_idx = index_in(shift_x, hash_to_index_map);
            let sy_idx = index_in(shift_y, hash_to_index_map);
            let sz_idx = index_in(shift_z, hash_to_index_map);
            let sx_fn = syn::Ident::new(&format!("{}_{}", fn_prefix, sx_idx), Span::call_site());
            let sy_fn = syn::Ident::new(&format!("{}_{}", fn_prefix, sy_idx), Span::call_site());
            let sz_fn = syn::Ident::new(&format!("{}_{}", fn_prefix, sz_idx), Span::call_site());
            let noise_id = quote::format_ident!("{}", data.noise_id.to_shouty_snake_case());
            let xz_scale = data.xz_scale.0;
            let y_scale = data.y_scale.0;
            quote! {
                #[inline(always)]
                pub fn #fn_name<C: NoiseEvaluationContext>(pos: &pumpkin_util::math::vector3::Vector3<i32>, ctx: &mut C) -> f32 {
                    let sx = #sx_fn(pos, ctx);
                    let sy = #sy_fn(pos, ctx);
                    let sz = #sz_fn(pos, ctx);
                    ctx.sample_shifted_noise(DoublePerlinNoiseParameters::#noise_id, sx, sy, sz, #xz_scale, #y_scale)
                }
            }
        }
        DensityFunctionRepr::BlendAlpha => {
            quote! {
                #[inline(always)]
                pub fn #fn_name<C: NoiseEvaluationContext>(pos: &pumpkin_util::math::vector3::Vector3<i32>, ctx: &mut C) -> f32 {
                    ctx.sample_blend_alpha(pos)
                }
            }
        }
        DensityFunctionRepr::BlendOffset => {
            quote! {
                #[inline(always)]
                pub fn #fn_name<C: NoiseEvaluationContext>(pos: &pumpkin_util::math::vector3::Vector3<i32>, ctx: &mut C) -> f32 {
                    ctx.sample_blend_offset(pos)
                }
            }
        }
        DensityFunctionRepr::BlendDensity { input } => {
            let child_idx = index_in(input, hash_to_index_map);
            let child_fn =
                syn::Ident::new(&format!("{}_{}", fn_prefix, child_idx), Span::call_site());
            quote! {
                #[inline(always)]
                pub fn #fn_name<C: NoiseEvaluationContext>(pos: &pumpkin_util::math::vector3::Vector3<i32>, ctx: &mut C) -> f32 {
                    let val = #child_fn(pos, ctx);
                    ctx.sample_blend_density(val, pos)
                }
            }
        }
        DensityFunctionRepr::Beardifier => {
            quote! {
                #[inline(always)]
                pub fn #fn_name<C: NoiseEvaluationContext>(pos: &pumpkin_util::math::vector3::Vector3<i32>, ctx: &mut C) -> f32 {
                    ctx.sample_beardifier(pos)
                }
            }
        }
        DensityFunctionRepr::EndIslands => {
            quote! {
                #[inline(always)]
                pub fn #fn_name<C: NoiseEvaluationContext>(pos: &pumpkin_util::math::vector3::Vector3<i32>, ctx: &mut C) -> f32 {
                    ctx.sample_end_islands(pos)
                }
            }
        }
        DensityFunctionRepr::Wrapper { input, wrapper } => {
            let child_idx = index_in(input, hash_to_index_map);
            let child_fn =
                syn::Ident::new(&format!("{}_{}", fn_prefix, child_idx), Span::call_site());
            let wrapper_repr = wrapper_tokens(*wrapper);
            let comp_idx = index;
            quote! {
                #[inline(always)]
                pub fn #fn_name<C: NoiseEvaluationContext>(pos: &pumpkin_util::math::vector3::Vector3<i32>, ctx: &mut C) -> f32 {
                    ctx.sample_wrapper(#comp_idx, #wrapper_repr, pos, &#child_fn)
                }
            }
        }
        DensityFunctionRepr::IntervalSelect {
            input,
            thresholds,
            functions,
        } => {
            let input_idx = index_in(input, hash_to_index_map);
            let input_fn =
                syn::Ident::new(&format!("{}_{}", fn_prefix, input_idx), Span::call_site());
            let func_fns = functions
                .iter()
                .map(|f| {
                    let idx = index_in(f, hash_to_index_map);
                    syn::Ident::new(&format!("{}_{}", fn_prefix, idx), Span::call_site())
                })
                .collect::<Vec<_>>();
            let threshold_values = thresholds.iter().map(|t| t.0).collect::<Vec<_>>();
            let th_indices = (0..threshold_values.len()).collect::<Vec<_>>();
            let last_func_fn = func_fns.last().unwrap();
            let initial_func_fns = if func_fns.len() > 1 {
                &func_fns[..func_fns.len() - 1]
            } else {
                &[]
            };
            quote! {
                #[inline(always)]
                pub fn #fn_name<C: NoiseEvaluationContext>(pos: &pumpkin_util::math::vector3::Vector3<i32>, ctx: &mut C) -> f32 {
                    let input_val = #input_fn(pos, ctx);
                    let thresholds = &[#(#threshold_values),*];
                    let mut selected = thresholds.len();
                    for (i, &t) in thresholds.iter().enumerate() {
                        if input_val < t {
                            selected = i;
                            break;
                        }
                    }
                    match selected {
                        #( #th_indices => #initial_func_fns(pos, ctx), )*
                        _ => #last_func_fn(pos, ctx),
                    }
                }
            }
        }
        DensityFunctionRepr::InterpolatedNoiseSampler { .. } => {
            quote! {
                #[inline(always)]
                pub fn #fn_name<C: NoiseEvaluationContext>(pos: &pumpkin_util::math::vector3::Vector3<i32>, ctx: &mut C) -> f32 {
                    ctx.sample_interpolated_noise(pos)
                }
            }
        }
        DensityFunctionRepr::Spline { spline, .. } => {
            let loc_idx = match spline {
                SplineRepr::Fixed { .. } => None,
                SplineRepr::Standard {
                    location_function, ..
                } => Some(index_in(location_function, hash_to_index_map)),
            };
            if let Some(loc_idx) = loc_idx {
                let loc_fn =
                    syn::Ident::new(&format!("{}_{}", fn_prefix, loc_idx), Span::call_site());
                quote! {
                    #[inline(always)]
                    pub fn #fn_name<C: NoiseEvaluationContext>(pos: &pumpkin_util::math::vector3::Vector3<i32>, ctx: &mut C) -> f32 {
                        let location_val = #loc_fn(pos, ctx);
                        ctx.sample_spline(#index, location_val, pos)
                    }
                }
            } else {
                let val = match spline {
                    SplineRepr::Fixed { value } => value.0 as f32,
                    _ => 0.0,
                };
                quote! {
                    #[inline(always)]
                    pub fn #fn_name<C: NoiseEvaluationContext>(pos: &pumpkin_util::math::vector3::Vector3<i32>, ctx: &mut C) -> f32 {
                        let _ = (pos, ctx);
                        #val
                    }
                }
            }
        }
        DensityFunctionRepr::FindTopSurface {
            density,
            upper_bound,
            data,
        } => {
            let d_idx = index_in(density, hash_to_index_map);
            let u_idx = index_in(upper_bound, hash_to_index_map);
            let d_fn = syn::Ident::new(&format!("{}_{}", fn_prefix, d_idx), Span::call_site());
            let u_fn = syn::Ident::new(&format!("{}_{}", fn_prefix, u_idx), Span::call_site());
            let lower = data.lower_bound;
            let cell_h = data.cell_height;
            quote! {
                #[inline(always)]
                pub fn #fn_name<C: NoiseEvaluationContext>(pos: &pumpkin_util::math::vector3::Vector3<i32>, ctx: &mut C) -> f32 {
                    ctx.sample_find_top_surface(&#d_fn, &#u_fn, #lower, #cell_h, pos)
                }
            }
        }
        DensityFunctionRepr::Upscale { .. } | DensityFunctionRepr::DomainWarp { .. } => {
            panic!("vanilla's data has no such function; only run time (data pack) routers do")
        }
    }
}

/// The `BaseNoiseRouters` expression of one dimension and its compiled evaluation functions.
fn router_tokens(mut router: NoiseRouterRepr, dim_name: &str) -> (TokenStream, TokenStream) {
    router.optimize();
    router.slice_uniform_axes();
    let FlatRouter {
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
    } = router.flatten();
    let noise_component_stack: Vec<_> = noise.nodes.iter().map(node_tokens).collect();
    let surface_component_stack: Vec<_> = surface.nodes.iter().map(node_tokens).collect();
    let multinoise_component_stack: Vec<_> = multinoise.nodes.iter().map(node_tokens).collect();
    let vein_component_stack: Vec<_> = vein.nodes.iter().map(node_tokens).collect();

    let mut compiled_fns = Vec::new();
    let fn_prefix = format!("eval_{}", dim_name);
    for (i, node) in noise.sources.iter().enumerate() {
        compiled_fns.push(emit_compiled_eval_fn(
            node,
            i,
            &fn_prefix,
            &noise.index_by_id,
        ));
    }

    let compiled_mod_ident = syn::Ident::new(&format!("{}_compiled", dim_name), Span::call_site());
    let compiled_mod_ts = quote! {
        pub mod #compiled_mod_ident {
            use super::*;
            #(#compiled_fns)*
        }
    };

    let base_routers_ts = quote! {
        BaseNoiseRouters {
            noise: BaseNoiseRouter {
                full_component_stack: &[#(#noise_component_stack),*],
                barrier_noise: #barrier_noise,
                fluid_level_floodedness_noise: #fluid_level_floodedness_noise,
                fluid_level_spread_noise: #fluid_level_spread_noise,
                lava_noise: #lava_noise,
                erosion: #noise_erosion,
                depth: #noise_depth,
                final_density: #final_density,
                vein_toggle: #vein_toggle,
                vein_ridged: #vein_ridged,
                vein_gap: #vein_gap,
            },
            surface_estimator: BaseSurfaceEstimator {
                full_component_stack: &[#(#surface_component_stack),*],
            },
            multi_noise: BaseMultiNoiseRouter {
                full_component_stack: &[#(#multinoise_component_stack),*],
                temperature: #temperature,
                vegetation: #vegetation,
                continents: #continents,
                erosion: #multi_erosion,
                depth: #multi_depth,
                ridges: #ridges,
            },
            vein: BaseVeinRouter {
                full_component_stack: &[#(#vein_component_stack),*],
                vein_toggle: #vein_router_toggle,
                vein_ridged: #vein_router_ridged,
                vein_gap: #vein_router_gap,
            },
        }
    };

    (base_routers_ts, compiled_mod_ts)
}

/// Every dimension's router, deserialized from the data pack files.
struct NoiseRouterReprs {
    overworld: NoiseRouterRepr,
    overworld_large_biomes: NoiseRouterRepr,
    overworld_amplified: NoiseRouterRepr,
    nether: NoiseRouterRepr,
    end: NoiseRouterRepr,
    end_islands: NoiseRouterRepr,
    caves: NoiseRouterRepr,
}

fn read_json(path: &std::path::Path) -> serde_json::Value {
    let content = fs::read_to_string(path)
        .unwrap_or_else(|err| panic!("Failed to read {}: {err}", path.display()));
    serde_json::from_str(&content)
        .unwrap_or_else(|err| panic!("Failed to parse {}: {err}", path.display()))
}

fn load_vanilla_noise_router(dim_name: &str) -> NoiseRouterRepr {
    let base = std::path::Path::new("../../assets/datapack/data/minecraft/worldgen");
    let settings = read_json(&base.join(format!("noise_settings/{dim_name}.json")));
    let density_function = |id: &str| {
        let clean = id.strip_prefix("minecraft:").unwrap_or(id);
        Some(read_json(
            &base.join(format!("density_function/{clean}.json")),
        ))
    };
    // the settings whose material rule has the two overworld `ore_vein` entries
    let overworld_veins = dim_name != "nether" && dim_name != "end";
    parse_router(&Context::new(&density_function), &settings, overworld_veins)
        .unwrap_or_else(|err| panic!("{dim_name}: {err}"))
}

fn load_vanilla_noise_routers() -> NoiseRouterReprs {
    NoiseRouterReprs {
        overworld: load_vanilla_noise_router("overworld"),
        overworld_large_biomes: load_vanilla_noise_router("large_biomes"),
        overworld_amplified: load_vanilla_noise_router("amplified"),
        nether: load_vanilla_noise_router("nether"),
        end: load_vanilla_noise_router("end"),
        end_islands: load_vanilla_noise_router("floating_islands"),
        caves: load_vanilla_noise_router("caves"),
    }
}

/// Reads vanilla datapack noise_settings and density_function files and emits the complete noise-router constants `TokenStream`.
pub fn build() -> TokenStream {
    let reprs: NoiseRouterReprs = load_vanilla_noise_routers();

    let (overworld_router, overworld_compiled) = router_tokens(reprs.overworld, "overworld");
    let (amplified_router, amplified_compiled) =
        router_tokens(reprs.overworld_amplified, "amplified");
    let (large_biomes_router, large_biomes_compiled) =
        router_tokens(reprs.overworld_large_biomes, "large_biomes");
    let (nether_router, nether_compiled) = router_tokens(reprs.nether, "nether");
    let (end_router, end_compiled) = router_tokens(reprs.end, "end");
    // The `caves` and `floating_islands` noise settings (usable by data pack dimensions) only need the data tree.
    let (caves_router, _) = router_tokens(reprs.caves, "caves");
    let (floating_islands_router, _) = router_tokens(reprs.end_islands, "floating_islands");

    quote! {
        use crate::chunk::DoublePerlinNoiseParameters;

        pub trait NoiseEvaluationContext {
            fn sample_noise(&mut self, noise_id: DoublePerlinNoiseParameters, x: f64, y: f64, z: f64) -> f32;
            fn sample_shift_a(&mut self, noise_id: DoublePerlinNoiseParameters, pos: &pumpkin_util::math::vector3::Vector3<i32>) -> f32;
            fn sample_shift_b(&mut self, noise_id: DoublePerlinNoiseParameters, pos: &pumpkin_util::math::vector3::Vector3<i32>) -> f32;
            fn sample_shifted_noise(&mut self, noise_id: DoublePerlinNoiseParameters, shift_x: f32, shift_y: f32, shift_z: f32, xz_scale: f64, y_scale: f64) -> f32;
            fn sample_interpolated_noise(&mut self, pos: &pumpkin_util::math::vector3::Vector3<i32>) -> f32;
            fn sample_beardifier(&mut self, pos: &pumpkin_util::math::vector3::Vector3<i32>) -> f32;
            fn sample_blend_alpha(&mut self, pos: &pumpkin_util::math::vector3::Vector3<i32>) -> f32;
            fn sample_blend_offset(&mut self, pos: &pumpkin_util::math::vector3::Vector3<i32>) -> f32;
            fn sample_blend_density(&mut self, input_val: f32, pos: &pumpkin_util::math::vector3::Vector3<i32>) -> f32;
            fn sample_end_islands(&mut self, pos: &pumpkin_util::math::vector3::Vector3<i32>) -> f32;
            fn sample_wrapper(&mut self, wrapper_index: usize, wrapper_type: WrapperType, pos: &pumpkin_util::math::vector3::Vector3<i32>, eval_input: &dyn Fn(&pumpkin_util::math::vector3::Vector3<i32>, &mut Self) -> f32) -> f32;
            fn sample_spline(&mut self, spline_index: usize, location_value: f32, pos: &pumpkin_util::math::vector3::Vector3<i32>) -> f32;
            fn sample_find_top_surface(&mut self, density_fn: &dyn Fn(&pumpkin_util::math::vector3::Vector3<i32>, &mut Self) -> f32, upper_bound_fn: &dyn Fn(&pumpkin_util::math::vector3::Vector3<i32>, &mut Self) -> f32, lower_bound: i32, cell_height: i32, pos: &pumpkin_util::math::vector3::Vector3<i32>) -> f32;
        }

        #overworld_compiled
        #amplified_compiled
        #large_biomes_compiled
        #nether_compiled
        #end_compiled

        pub struct NoiseData {
            pub noise_id: DoublePerlinNoiseParameters,
            pub xz_scale: f64,
            pub y_scale: f64,
        }

        pub struct FindTopSurfaceData {
            pub lower_bound: i32,
            pub cell_height: i32,
        }

        pub struct ShiftedNoiseData {
            pub xz_scale: f64,
            pub y_scale: f64,
            pub noise_id: DoublePerlinNoiseParameters,
        }

        pub struct InterpolatedNoiseSamplerData {
            pub xz_scale: f64,
            pub y_scale: f64,
            pub xz_factor: f64,
            pub y_factor: f64,
            pub smear_scale_multiplier: f64,
        }

        pub struct ClampedYGradientData {
            pub from_y: f32,
            pub to_y: f32,
            pub from_value: f32,
            pub to_value: f32,
        }

        #[derive(Copy, Clone)]
        pub enum Axis {
            X,
            Y,
            Z,
        }

        #[derive(Copy, Clone)]
        pub enum Tiling {
            ClampToEdge,
            Repeat,
            MirroredRepeat,
        }

        pub struct GradientData {
            pub axis: Axis,
            pub tiling: Tiling,
            pub from_coordinate: i32,
            pub to_coordinate: i32,
            pub from_value: f32,
            pub to_value: f32,
        }

        #[derive(Copy, Clone)]
        pub enum DistanceMetric {
            Euclidean,
            EuclideanSquared,
            Manhattan,
            Chebyshev,
        }

        pub struct DistanceToPointData {
            pub point: [i32; 3],
            pub metric: DistanceMetric,
        }

        #[derive(Copy, Clone)]
        pub enum RoundingOperation {
            Floor,
            Round,
            Ceil,
            Truncate,
        }

        pub struct RoundingData {
            pub operation: RoundingOperation,
        }

        #[derive(Copy, Clone)]
        pub enum BinaryOperation {
            Add,
            Mul,
            Min,
            Max,
            Sub,
            Div,
            Pow,
        }

        pub struct BinaryData {
            pub operation: BinaryOperation,
        }

        impl BinaryData {
            #[inline]
            #[must_use]
            pub const fn apply_density(&self, a: f32, b: f32) -> f32 {
                match self.operation {
                    BinaryOperation::Add => a + b,
                    BinaryOperation::Mul => a * b,
                    BinaryOperation::Min => a.min(b),
                    BinaryOperation::Max => a.max(b),
                    BinaryOperation::Sub => a - b,
                    BinaryOperation::Div => if b == 0.0 { 0.0 } else { a / b },
                    BinaryOperation::Pow => a, // const evaluation fallback
                }
            }
        }

        #[derive(Copy, Clone)]
        pub enum LinearOperation {
            Add,
            Mul,
        }

        pub struct LinearData {
            pub operation: LinearOperation,
            pub argument: f32,
        }

        impl LinearData {
            #[inline]
            #[must_use]
            pub const fn apply_density(&self, density: f32) -> f32 {
                match self.operation {
                    LinearOperation::Add => density + self.argument,
                    LinearOperation::Mul => density * self.argument,
                }
            }
        }

        #[derive(Copy, Clone)]
        pub enum UnaryOperation {
            Abs,
            Square,
            Cube,
            HalfNegative,
            QuarterNegative,
            Squeeze,
            Invert,
            Negate,
            Sqrt,
            Log,
            Sign,
        }

        pub struct UnaryData {
            pub operation: UnaryOperation,
        }

        impl UnaryData {
            #[inline]
            #[must_use]
            pub fn apply_density(&self, density: f32) -> f32 {
                match self.operation {
                    UnaryOperation::Abs => density.abs(),
                    UnaryOperation::Square => density * density,
                    UnaryOperation::Cube => density * density * density,
                    UnaryOperation::HalfNegative => {
                        if density > 0.0 {
                            density
                        } else {
                            density * 0.5
                        }
                    }
                    UnaryOperation::QuarterNegative => {
                        if density > 0.0 {
                            density
                        } else {
                            density * 0.25
                        }
                    }
                    UnaryOperation::Squeeze => {
                        let clamped = density.clamp(-1.0, 1.0);
                        clamped / 2.0 - clamped * clamped * clamped / 24.0
                    }
                    UnaryOperation::Invert => {
                        if density == 0.0 { f32::INFINITY } else { 1.0 / density }
                    }
                    UnaryOperation::Negate => -density,
                    UnaryOperation::Sqrt => density.sqrt(),
                    UnaryOperation::Log => density.ln(),
                    UnaryOperation::Sign => {
                        if density > 0.0 { 1.0 } else if density < 0.0 { -1.0 } else { 0.0 }
                    }
                }
            }
        }

        pub struct ClampData {
            pub min_value: f32,
            pub max_value: f32,
        }

        impl ClampData {
            #[inline]
            #[must_use]
            pub const fn apply_density(&self, density: f32) -> f32 {
                density.clamp(self.min_value, self.max_value)
            }
        }

        pub struct RangeChoiceData {
            pub min_inclusive: f32,
            pub max_exclusive: f32,
        }

        pub struct SplinePoint {
            pub location: f32,
            pub value: &'static SplineRepr,
            pub derivative: f32,
        }

        pub enum SplineRepr {
            Standard {
                location_function_index: usize,
                points: &'static [SplinePoint],
            },
            Fixed { value: f32 },
        }

        #[derive(Copy, Clone, PartialEq, Eq)]
        pub enum WrapperType {
            Interpolated { cell_size_xz: i32, cell_size_y: i32 },
            Cache,
        }

        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        pub enum UpscaleMode {
            Nearest,
            Linear,
            Cosine,
            Cubic,
            BSpline,
        }

        /// Mode and cell size of the x, y and z axis (only data pack routers have these).
        pub struct UpscaleData {
            pub mode: [UpscaleMode; 3],
            pub cell_size: [i32; 3],
        }

        pub enum BaseNoiseFunctionComponent {
            Beardifier,
            BlendAlpha,
            BlendOffset,
            BlendDensity {
                input_index: usize,
            },
            FindTopSurface {
                density_index: usize,
                upper_bound_index: usize,
                data: &'static FindTopSurfaceData,
            },
            EndIslands,
            Noise {
                data: &'static NoiseData,
            },
            ShiftA {
                noise_id: DoublePerlinNoiseParameters,
            },
            ShiftB {
                noise_id: DoublePerlinNoiseParameters,
            },
            ShiftedNoise {
                shift_x_index: usize,
                shift_y_index: usize,
                shift_z_index: usize,
                data: &'static ShiftedNoiseData,
            },
            InterpolatedNoiseSampler {
                data: &'static InterpolatedNoiseSamplerData,
            },
            IntervalSelect {
                input_index: usize,
                thresholds: &'static [f32],
                functions_indices: &'static [usize],
            },
            Wrapper {
                input_index: usize,
                wrapper: WrapperType,
            },
            Constant {
                value: f32,
            },
            ClampedYGradient {
                data: &'static ClampedYGradientData,
            },
            Gradient {
                data: &'static GradientData,
            },
            DistanceToPoint {
                data: &'static DistanceToPointData,
            },
            Lerp {
                alpha_index: usize,
                first_index: usize,
                second_index: usize,
            },
            Rounding {
                input_index: usize,
                multiple_index: usize,
                data: &'static RoundingData,
            },
            /// An `upscale` other than the linear one with equal x and z cells (data packs only).
            Upscale {
                input_index: usize,
                data: &'static UpscaleData,
            },
            /// `domain_warp` (data packs only): the input sampled at the position moved by the offsets.
            DomainWarp {
                input_index: usize,
                offset_indices: [usize; 3],
            },
            Slice {
                input_index: usize,
                axis: Axis,
                coordinate: i32,
            },
            Binary {
                argument1_index: usize,
                argument2_index: usize,
                data: &'static BinaryData,
            },
            Linear {
                input_index: usize,
                data: &'static LinearData,
            },
            Unary {
                input_index: usize,
                data: &'static UnaryData,
            },
            Clamp {
                input_index: usize,
                data: &'static ClampData,
            },
            RangeChoice {
                input_index: usize,
                when_in_range_index: usize,
                when_out_range_index: usize,
                data: &'static RangeChoiceData,
            },
            Spline {
                spline: &'static SplineRepr,
            },
        }

        pub struct BaseNoiseRouter {
            pub full_component_stack: &'static [BaseNoiseFunctionComponent],
            pub barrier_noise: usize,
            pub fluid_level_floodedness_noise: usize,
            pub fluid_level_spread_noise: usize,
            pub lava_noise: usize,
            pub erosion: usize,
            pub depth: usize,
            pub final_density: usize,
            pub vein_toggle: usize,
            pub vein_ridged: usize,
            pub vein_gap: usize,
        }

        pub struct BaseSurfaceEstimator {
            pub full_component_stack: &'static [BaseNoiseFunctionComponent],
        }

        pub struct BaseMultiNoiseRouter {
            pub full_component_stack: &'static [BaseNoiseFunctionComponent],
            pub temperature: usize,
            pub vegetation: usize,
            pub continents: usize,
            pub erosion: usize,
            pub depth: usize,
            pub ridges: usize,
        }

        pub struct BaseVeinRouter {
            pub full_component_stack: &'static [BaseNoiseFunctionComponent],
            pub vein_toggle: usize,
            pub vein_ridged: usize,
            pub vein_gap: usize,
        }

        pub struct BaseNoiseRouters {
            pub noise: BaseNoiseRouter,
            pub surface_estimator: BaseSurfaceEstimator,
            pub multi_noise: BaseMultiNoiseRouter,
            pub vein: BaseVeinRouter,
        }

        pub const OVERWORLD_BASE_NOISE_ROUTER: BaseNoiseRouters = #overworld_router;
        pub const AMPLIFIED_BASE_NOISE_ROUTER: BaseNoiseRouters = #amplified_router;
        pub const LARGE_BIOMES_BASE_NOISE_ROUTER: BaseNoiseRouters = #large_biomes_router;
        pub const NETHER_BASE_NOISE_ROUTER: BaseNoiseRouters = #nether_router;
        pub const END_BASE_NOISE_ROUTER: BaseNoiseRouters = #end_router;
        pub const CAVES_BASE_NOISE_ROUTER: BaseNoiseRouters = #caves_router;
        pub const FLOATING_ISLANDS_BASE_NOISE_ROUTER: BaseNoiseRouters = #floating_islands_router;

        impl BaseNoiseRouters {
            #[must_use]
            pub fn from_name(name: &str) -> Option<&'static Self> {
                let name = name.strip_prefix("minecraft:").unwrap_or(name);
                match name {
                    "overworld" => Some(&OVERWORLD_BASE_NOISE_ROUTER),
                    "amplified" => Some(&AMPLIFIED_BASE_NOISE_ROUTER),
                    "large_biomes" => Some(&LARGE_BIOMES_BASE_NOISE_ROUTER),
                    "nether" => Some(&NETHER_BASE_NOISE_ROUTER),
                    "end" => Some(&END_BASE_NOISE_ROUTER),
                    "caves" => Some(&CAVES_BASE_NOISE_ROUTER),
                    "floating_islands" => Some(&FLOATING_ISLANDS_BASE_NOISE_ROUTER),
                    _ => None,
                }
            }

            #[must_use]
            pub fn from_dimension(dimension: &crate::dimension::Dimension) -> &'static Self {
                if dimension.same_type_as(&crate::dimension::Dimension::OVERWORLD) {
                    &OVERWORLD_BASE_NOISE_ROUTER
                } else if dimension.same_type_as(&crate::dimension::Dimension::THE_NETHER) {
                    &NETHER_BASE_NOISE_ROUTER
                } else {
                    &END_BASE_NOISE_ROUTER
                }
            }
        }
    }
}
