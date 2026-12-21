//! The tree flattened into a component stack.
//!
//! Children come before parents and equal subtrees once, the order the runtime
//! router interpreter needs. Shared so the generated tables and the run time ones are built the same way.
use std::collections::BTreeMap;

#[allow(
    clippy::wildcard_imports,
    reason = "every node type of the representation"
)]
use crate::repr::*;

/// A spline with its coordinate functions replaced by stack indices.
pub enum FlatSpline {
    Fixed {
        value: f32,
    },
    Standard {
        location_function_index: usize,
        /// `(location, value, derivative)`
        points: Vec<(HashableF32, Self, HashableF32)>,
    },
}

/// One component of the stack; `usize` fields are indices of earlier components.
pub enum Node {
    Beardifier,
    BlendAlpha,
    BlendOffset,
    BlendDensity(usize),
    FindTopSurface {
        density: usize,
        upper_bound: usize,
        data: FindTopSurfaceData,
    },
    EndIslands,
    Noise(NoiseData),
    ShiftA(String),
    ShiftB(String),
    ShiftedNoise {
        shift: [usize; 3],
        data: ShiftedNoiseData,
    },
    InterpolatedNoiseSampler(InterpolatedNoiseSamplerData),
    IntervalSelect {
        input: usize,
        thresholds: Vec<f32>,
        functions: Vec<usize>,
    },
    Wrapper {
        input: usize,
        wrapper: WrapperType,
    },
    Constant(HashableF32),
    ClampedYGradient(ClampedYGradientData),
    Gradient(GradientData),
    DistanceToPoint(DistanceToPointData),
    Lerp {
        alpha: usize,
        first: usize,
        second: usize,
    },
    Rounding {
        input: usize,
        multiple: usize,
        operation: RoundingOperation,
    },
    Slice {
        input: usize,
        axis: Axis,
        coordinate: i32,
    },
    Binary {
        argument1: usize,
        argument2: usize,
        operation: BinaryOperation,
    },
    Linear {
        input: usize,
        operation: LinearOperation,
        argument: HashableF32,
    },
    Unary {
        input: usize,
        operation: UnaryOperation,
    },
    Clamp {
        input: usize,
        min_value: HashableF32,
        max_value: HashableF32,
    },
    RangeChoice {
        input: usize,
        when_in_range: usize,
        when_out_of_range: usize,
        min_inclusive: HashableF32,
        max_exclusive: HashableF32,
    },
    Spline(FlatSpline),
    Upscale {
        input: usize,
        data: UpscaleData,
    },
    DomainWarp {
        input: usize,
        offset: [usize; 3],
    },
}

/// A component stack under construction.
#[derive(Default)]
pub struct Stack {
    pub nodes: Vec<Node>,
    /// The tree each node came from, by index.
    pub sources: Vec<DensityFunctionRepr>,
    pub index_by_id: BTreeMap<u64, usize>,
}

impl Stack {
    /// The index of `function`, pushing it and its inputs when they are new.
    pub fn index_of(&mut self, function: &DensityFunctionRepr) -> usize {
        let id = function.unique_id();
        if let Some(index) = self.index_by_id.get(&id) {
            return *index;
        }
        let node = self.node(function);
        self.nodes.push(node);
        self.sources.push(function.clone());
        let index = self.nodes.len() - 1;
        self.index_by_id.insert(id, index);
        index
    }

    fn spline(&mut self, spline: &SplineRepr) -> FlatSpline {
        match spline {
            SplineRepr::Fixed { value } => FlatSpline::Fixed { value: value.0 },
            SplineRepr::Standard {
                location_function,
                locations,
                values,
                derivatives,
            } => {
                let location_function_index = self.index_of(location_function);
                let points = locations
                    .iter()
                    .zip(values.iter())
                    .zip(derivatives.iter())
                    .map(|((location, value), derivative)| {
                        (*location, self.spline(value), *derivative)
                    })
                    .collect();
                FlatSpline::Standard {
                    location_function_index,
                    points,
                }
            }
        }
    }

    #[expect(clippy::too_many_lines, reason = "one arm per node type")]
    fn node(&mut self, function: &DensityFunctionRepr) -> Node {
        use DensityFunctionRepr as F;
        match function {
            F::Beardifier => Node::Beardifier,
            F::BlendAlpha => Node::BlendAlpha,
            F::BlendOffset => Node::BlendOffset,
            F::BlendDensity { input } => Node::BlendDensity(self.index_of(input)),
            F::FindTopSurface {
                density,
                upper_bound,
                data,
            } => Node::FindTopSurface {
                density: self.index_of(density),
                upper_bound: self.index_of(upper_bound),
                data: data.clone(),
            },
            F::EndIslands => Node::EndIslands,
            F::Noise { data } => Node::Noise(data.clone()),
            F::ShiftA { noise_id } => Node::ShiftA(noise_id.clone()),
            F::ShiftB { noise_id } => Node::ShiftB(noise_id.clone()),
            F::ShiftedNoise {
                shift_x,
                shift_y,
                shift_z,
                data,
            } => Node::ShiftedNoise {
                shift: [
                    self.index_of(shift_x),
                    self.index_of(shift_y),
                    self.index_of(shift_z),
                ],
                data: data.clone(),
            },
            F::InterpolatedNoiseSampler { data } => Node::InterpolatedNoiseSampler(data.clone()),
            F::IntervalSelect {
                input,
                thresholds,
                functions,
            } => Node::IntervalSelect {
                input: self.index_of(input),
                functions: functions.iter().map(|f| self.index_of(f)).collect(),
                thresholds: thresholds.iter().map(|t| t.0).collect(),
            },
            F::Wrapper { input, wrapper } => Node::Wrapper {
                input: self.index_of(input),
                wrapper: *wrapper,
            },
            F::Constant { value } => Node::Constant(*value),
            F::ClampedYGradient { data } => Node::ClampedYGradient(data.clone()),
            F::Gradient { data } => Node::Gradient(data.clone()),
            F::DistanceToPoint { data } => Node::DistanceToPoint(data.clone()),
            F::Lerp {
                alpha,
                first,
                second,
            } => Node::Lerp {
                alpha: self.index_of(alpha),
                first: self.index_of(first),
                second: self.index_of(second),
            },
            F::Rounding {
                input,
                multiple,
                data,
            } => Node::Rounding {
                input: self.index_of(input),
                multiple: self.index_of(multiple),
                operation: data.operation,
            },
            F::Slice {
                axis,
                coordinate,
                input,
            } => Node::Slice {
                input: self.index_of(input),
                axis: *axis,
                coordinate: *coordinate,
            },
            F::Binary {
                argument1,
                argument2,
                data,
            } => Node::Binary {
                argument1: self.index_of(argument1),
                argument2: self.index_of(argument2),
                operation: data.operation,
            },
            F::Linear { input, data } => Node::Linear {
                input: self.index_of(input),
                operation: data.operation,
                argument: data.argument,
            },
            F::Unary { input, data } => Node::Unary {
                input: self.index_of(input),
                operation: data.operation,
            },
            F::Clamp { input, data } => Node::Clamp {
                input: self.index_of(input),
                min_value: data.min_value,
                max_value: data.max_value,
            },
            F::RangeChoice {
                input,
                when_in_range,
                when_out_range,
                data,
            } => Node::RangeChoice {
                input: self.index_of(input),
                when_in_range: self.index_of(when_in_range),
                when_out_of_range: self.index_of(when_out_range),
                min_inclusive: data.min_inclusive,
                max_exclusive: data.max_exclusive,
            },
            F::Spline { spline, .. } => Node::Spline(self.spline(spline)),
            F::Upscale { input, data } => Node::Upscale {
                input: self.index_of(input),
                data: *data,
            },
            F::DomainWarp {
                input,
                offset_x,
                offset_y,
                offset_z,
            } => Node::DomainWarp {
                input: self.index_of(input),
                offset: [
                    self.index_of(offset_x),
                    self.index_of(offset_y),
                    self.index_of(offset_z),
                ],
            },
        }
    }
}
