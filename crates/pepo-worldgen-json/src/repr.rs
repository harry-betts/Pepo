//! The owned density function tree and vanilla's tree rewrites.
use std::hash::{DefaultHasher, Hash, Hasher};

/// Wraps an `f32` to provide a bitwise-exact `Hash` implementation for use as a map key.
#[derive(Clone, Copy)]
pub struct HashableF32(pub f32);

impl Hash for HashableF32 {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.to_le_bytes().hash(state);
    }
}

#[derive(Clone, Copy)]
pub struct HashableF64(pub f64);

impl Hash for HashableF64 {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.to_le_bytes().hash(state);
    }
}

/// Deserialized representation of a cubic spline used inside density functions.
#[derive(Hash, Clone)]
pub enum SplineRepr {
    Standard {
        location_function: Box<DensityFunctionRepr>,
        locations: Box<[HashableF32]>,
        values: Box<[Self]>,
        derivatives: Box<[HashableF32]>,
    },
    Fixed {
        value: HashableF32,
    },
}

/// Arithmetic operation applied to two density function arguments.
#[derive(Hash, Copy, Clone)]
pub enum BinaryOperation {
    Add,
    Mul,
    Min,
    Max,
    Sub,
    Div,
    Pow,
}

/// Arithmetic operation applied to a single density function argument and a scalar.
#[derive(Hash, Copy, Clone)]
pub enum LinearOperation {
    Add,
    Mul,
}

/// Single-argument transformation applied to a density value.
#[derive(Hash, Copy, Clone)]
pub enum UnaryOperation {
    Invert,
    Abs,
    Square,
    Cube,
    HalfNegative,
    QuarterNegative,
    Squeeze,
    Negate,
    Sqrt,
    Log,
    Sign,
}

/// Rounding operations.
#[derive(Hash, Copy, Clone)]
pub enum RoundingOperation {
    Floor,
    Round,
    Ceil,
    Truncate,
}

/// Distance metric for `distance_to_point`.
#[derive(Hash, Copy, Clone)]
pub enum DistanceMetric {
    Euclidean,
    EuclideanSquared,
    Manhattan,
    Chebyshev,
}

/// Coordinate axis.
#[derive(Hash, Copy, Clone)]
pub enum Axis {
    X,
    Y,
    Z,
}

/// Gradient tiling behavior.
#[derive(Hash, Copy, Clone)]
pub enum Tiling {
    ClampToEdge,
    Repeat,
    MirroredRepeat,
}

/// Caching or interpolation wrapper applied around an inner density function.
#[derive(Copy, Clone, PartialEq, Eq, Hash)]
pub enum WrapperType {
    Interpolated { cell_size_xz: i32, cell_size_y: i32 },
    Cache,
}

#[derive(Hash, Clone)]
pub struct NoiseData {
    pub noise_id: String,
    pub xz_scale: HashableF64,
    pub y_scale: HashableF64,
}

#[derive(Hash, Clone)]
pub struct ShiftedNoiseData {
    pub xz_scale: HashableF64,
    pub y_scale: HashableF64,
    pub noise_id: String,
}

#[derive(Hash, Clone)]
pub struct InterpolatedNoiseSamplerData {
    pub xz_scale: HashableF64,
    pub y_scale: HashableF64,
    pub xz_factor: HashableF64,
    pub y_factor: HashableF64,
    pub smear_scale_multiplier: HashableF64,
}

#[derive(Hash, Clone)]
pub struct ClampedYGradientData {
    pub from_y: i32,
    pub to_y: i32,
    pub from_value: HashableF32,
    pub to_value: HashableF32,
}

#[derive(Hash, Clone)]
pub struct GradientData {
    pub axis: Axis,
    pub tiling: Tiling,
    pub from_coordinate: i32,
    pub to_coordinate: i32,
    pub from_value: HashableF32,
    pub to_value: HashableF32,
}

#[derive(Hash, Clone)]
pub struct DistanceToPointData {
    pub point: [i32; 3],
    pub metric: DistanceMetric,
}

#[derive(Hash, Clone)]
pub struct RoundingData {
    pub operation: RoundingOperation,
}

#[derive(Hash, Clone)]
pub struct BinaryData {
    pub operation: BinaryOperation,
    pub min_value: HashableF32,
    pub max_value: HashableF32,
}

#[derive(Hash, Clone)]
pub struct LinearData {
    pub operation: LinearOperation,
    pub argument: HashableF32,
    pub min_value: HashableF32,
    pub max_value: HashableF32,
}

#[derive(Hash, Clone)]
pub struct FindTopSurfaceData {
    pub lower_bound: i32,
    pub cell_height: i32,
}

#[derive(Hash, Clone)]
pub struct UnaryData {
    pub operation: UnaryOperation,
    pub min_value: HashableF32,
    pub max_value: HashableF32,
}

#[derive(Hash, Clone)]
pub struct ClampData {
    pub min_value: HashableF32,
    pub max_value: HashableF32,
}

#[derive(Hash, Clone)]
pub struct RangeChoiceData {
    pub min_inclusive: HashableF32,
    pub max_exclusive: HashableF32,
}

#[derive(Hash, Clone)]
pub struct SplineData {
    pub min_value: HashableF32,
    pub max_value: HashableF32,
}

/// Deserialized representation of any density function node in the noise router tree.
#[derive(Hash, Clone)]
pub enum DensityFunctionRepr {
    Beardifier,
    BlendAlpha,
    BlendOffset,
    BlendDensity {
        input: Box<Self>,
    },
    FindTopSurface {
        density: Box<Self>,
        upper_bound: Box<Self>,
        data: FindTopSurfaceData,
    },
    EndIslands,
    Noise {
        data: NoiseData,
    },
    ShiftA {
        noise_id: String,
    },
    ShiftB {
        noise_id: String,
    },
    ShiftedNoise {
        shift_x: Box<Self>,
        shift_y: Box<Self>,
        shift_z: Box<Self>,
        data: ShiftedNoiseData,
    },
    InterpolatedNoiseSampler {
        data: InterpolatedNoiseSamplerData,
    },
    IntervalSelect {
        input: Box<Self>,
        thresholds: Box<[HashableF32]>,
        functions: Box<[Self]>,
    },
    Wrapper {
        input: Box<Self>,
        wrapper: WrapperType,
    },
    Constant {
        value: HashableF32,
    },
    ClampedYGradient {
        data: ClampedYGradientData,
    },
    Gradient {
        data: GradientData,
    },
    DistanceToPoint {
        data: DistanceToPointData,
    },
    Lerp {
        alpha: Box<Self>,
        first: Box<Self>,
        second: Box<Self>,
    },
    Rounding {
        input: Box<Self>,
        multiple: Box<Self>,
        data: RoundingData,
    },
    Slice {
        axis: Axis,
        coordinate: i32,
        input: Box<Self>,
    },
    Binary {
        argument1: Box<Self>,
        argument2: Box<Self>,
        data: BinaryData,
    },
    Linear {
        input: Box<Self>,
        data: LinearData,
    },
    Unary {
        input: Box<Self>,
        data: UnaryData,
    },
    Clamp {
        input: Box<Self>,
        data: ClampData,
    },
    RangeChoice {
        input: Box<Self>,
        when_in_range: Box<Self>,
        when_out_range: Box<Self>,
        data: RangeChoiceData,
    },
    Spline {
        spline: SplineRepr,
        data: SplineData,
    },
    /// `upscale` other than linear with equal x and z cells.
    Upscale {
        input: Box<Self>,
        data: UpscaleData,
    },
    DomainWarp {
        input: Box<Self>,
        offset_x: Box<Self>,
        offset_y: Box<Self>,
        offset_z: Box<Self>,
    },
}

pub const AXIS_X: u8 = 1;
pub const AXIS_Y: u8 = 2;
pub const AXIS_Z: u8 = 4;
pub const AXES_XZ: u8 = AXIS_X | AXIS_Z;
pub const AXES_ALL: u8 = AXIS_X | AXIS_Y | AXIS_Z;

impl Axis {
    #[must_use]
    pub const fn as_axes(self) -> u8 {
        match self {
            Self::X => AXIS_X,
            Self::Y => AXIS_Y,
            Self::Z => AXIS_Z,
        }
    }
}

#[must_use]
pub fn noise_domain_axes(xz_scale: f64, y_scale: f64) -> u8 {
    let mut axes = AXES_ALL;
    if y_scale == 0.0 {
        axes &= !AXIS_Y;
    }
    if xz_scale == 0.0 {
        axes &= !AXES_XZ;
    }
    axes
}

impl SplineRepr {
    pub fn for_each_function(&mut self, f: &mut dyn FnMut(&mut DensityFunctionRepr)) {
        if let Self::Standard {
            location_function,
            values,
            ..
        } = self
        {
            f(location_function);
            for value in values.iter_mut() {
                value.for_each_function(f);
            }
        }
    }

    #[must_use]
    pub fn domain_axes(&self) -> u8 {
        match self {
            Self::Fixed { .. } => 0,
            Self::Standard {
                location_function,
                values,
                ..
            } => values
                .iter()
                .fold(location_function.domain_axes(), |axes, value| {
                    axes | value.domain_axes()
                }),
        }
    }
}

impl DensityFunctionRepr {
    #[must_use]
    pub fn domain_axes(&self) -> u8 {
        match self {
            Self::Constant { .. } => 0,
            Self::BlendAlpha
            | Self::BlendOffset
            | Self::EndIslands
            | Self::ShiftA { .. }
            | Self::ShiftB { .. } => AXES_XZ,
            Self::Beardifier
            | Self::InterpolatedNoiseSampler { .. }
            | Self::Upscale { .. }
            | Self::DomainWarp { .. }
            | Self::DistanceToPoint { .. } => AXES_ALL,
            Self::ClampedYGradient { .. } => AXIS_Y,
            Self::Gradient { data } => data.axis.as_axes(),
            Self::Noise { data } => noise_domain_axes(data.xz_scale.0, data.y_scale.0),
            Self::ShiftedNoise {
                shift_x,
                shift_y,
                shift_z,
                data,
            } => {
                noise_domain_axes(data.xz_scale.0, data.y_scale.0)
                    | shift_x.domain_axes()
                    | shift_y.domain_axes()
                    | shift_z.domain_axes()
            }
            Self::BlendDensity { input }
            | Self::Wrapper { input, .. }
            | Self::Linear { input, .. }
            | Self::Unary { input, .. }
            | Self::Clamp { input, .. } => input.domain_axes(),
            Self::Slice { axis, input, .. } => input.domain_axes() & !axis.as_axes(),
            Self::FindTopSurface {
                density,
                upper_bound,
                ..
            } => (density.domain_axes() | upper_bound.domain_axes()) & !AXIS_Y,
            Self::IntervalSelect {
                input, functions, ..
            } => functions
                .iter()
                .fold(input.domain_axes(), |axes, f| axes | f.domain_axes()),
            Self::Lerp {
                alpha,
                first,
                second,
            } => alpha.domain_axes() | first.domain_axes() | second.domain_axes(),
            Self::Rounding {
                input, multiple, ..
            } => input.domain_axes() | multiple.domain_axes(),
            Self::Binary {
                argument1,
                argument2,
                ..
            } => argument1.domain_axes() | argument2.domain_axes(),
            Self::RangeChoice {
                input,
                when_in_range,
                when_out_range,
                ..
            } => input.domain_axes() | when_in_range.domain_axes() | when_out_range.domain_axes(),
            Self::Spline { spline, .. } => spline.domain_axes(),
        }
    }

    #[must_use]
    pub const fn is_cache(&self) -> bool {
        matches!(
            self,
            Self::Wrapper {
                wrapper: WrapperType::Cache,
                ..
            }
        )
    }

    pub fn for_each_child(&mut self, f: &mut dyn FnMut(&mut Self)) {
        match self {
            Self::Beardifier
            | Self::BlendAlpha
            | Self::BlendOffset
            | Self::EndIslands
            | Self::Noise { .. }
            | Self::ShiftA { .. }
            | Self::ShiftB { .. }
            | Self::InterpolatedNoiseSampler { .. }
            | Self::Constant { .. }
            | Self::ClampedYGradient { .. }
            | Self::Gradient { .. }
            | Self::DistanceToPoint { .. } => {}
            Self::BlendDensity { input }
            | Self::Wrapper { input, .. }
            | Self::Linear { input, .. }
            | Self::Unary { input, .. }
            | Self::Clamp { input, .. }
            | Self::Upscale { input, .. }
            | Self::Slice { input, .. } => f(input),
            Self::DomainWarp {
                input,
                offset_x,
                offset_y,
                offset_z,
            } => {
                f(input);
                f(offset_x);
                f(offset_y);
                f(offset_z);
            }
            Self::FindTopSurface {
                density,
                upper_bound,
                ..
            } => {
                f(density);
                f(upper_bound);
            }
            Self::ShiftedNoise {
                shift_x,
                shift_y,
                shift_z,
                ..
            } => {
                f(shift_x);
                f(shift_y);
                f(shift_z);
            }
            Self::IntervalSelect {
                input, functions, ..
            } => {
                f(input);
                for function in functions.iter_mut() {
                    f(function);
                }
            }
            Self::Lerp {
                alpha,
                first,
                second,
            } => {
                f(alpha);
                f(first);
                f(second);
            }
            Self::Rounding {
                input, multiple, ..
            } => {
                f(input);
                f(multiple);
            }
            Self::Binary {
                argument1,
                argument2,
                ..
            } => {
                f(argument1);
                f(argument2);
            }
            Self::RangeChoice {
                input,
                when_in_range,
                when_out_range,
                ..
            } => {
                f(input);
                f(when_in_range);
                f(when_out_range);
            }
            Self::Spline { spline, .. } => spline.for_each_function(f),
        }
    }

    #[must_use]
    pub fn existing_removed_axes(&self) -> u8 {
        let mut axes = 0;
        let mut function = self;
        while let Self::Slice { axis, input, .. } = function {
            axes |= axis.as_axes();
            function = input;
        }
        axes
    }

    pub fn remove_axes(&mut self, axes: u8) {
        let filtered = axes & !self.existing_removed_axes();
        for (bit, axis) in [(AXIS_X, Axis::X), (AXIS_Z, Axis::Z), (AXIS_Y, Axis::Y)] {
            if filtered & bit != 0 {
                let input = std::mem::replace(
                    self,
                    Self::Constant {
                        value: HashableF32(0.0),
                    },
                );
                *self = Self::Slice {
                    axis,
                    coordinate: 0,
                    input: Box::new(input),
                };
            }
        }
    }

    pub fn slice_uniform_axes(&mut self, parent_axes: u8) {
        if matches!(
            self,
            Self::Constant { .. } | Self::Gradient { .. } | Self::ClampedYGradient { .. }
        ) {
            return;
        }
        let axes = self.domain_axes();
        if let Self::FindTopSurface {
            density,
            upper_bound,
            ..
        } = self
        {
            density.slice_uniform_axes(axes | AXIS_Y);
            upper_bound.slice_uniform_axes(axes);
        } else {
            self.for_each_child(&mut |child| child.slice_uniform_axes(axes));
        }
        if parent_axes != axes {
            self.remove_axes(parent_axes & !axes);
        }
    }

    #[expect(clippy::too_many_lines, reason = "one arm per node type")]
    pub fn optimize(&mut self) {
        match self {
            Self::BlendDensity { input }
            | Self::Upscale { input, .. }
            | Self::Slice { input, .. } => {
                input.optimize();
            }
            Self::DomainWarp {
                input,
                offset_x,
                offset_y,
                offset_z,
            } => {
                input.optimize();
                offset_x.optimize();
                offset_y.optimize();
                offset_z.optimize();
            }
            Self::FindTopSurface {
                density,
                upper_bound,
                ..
            } => {
                density.optimize();
                upper_bound.optimize();
            }
            Self::ShiftedNoise {
                shift_x,
                shift_y,
                shift_z,
                ..
            } => {
                shift_x.optimize();
                shift_y.optimize();
                shift_z.optimize();
            }
            Self::IntervalSelect {
                input, functions, ..
            } => {
                input.optimize();
                for f in functions.iter_mut() {
                    f.optimize();
                }
            }
            Self::Wrapper { input, .. } => input.optimize(),
            Self::Lerp {
                alpha,
                first,
                second,
            } => {
                alpha.optimize();
                first.optimize();
                second.optimize();
            }
            Self::Rounding {
                input, multiple, ..
            } => {
                input.optimize();
                multiple.optimize();
            }
            Self::RangeChoice {
                input,
                when_in_range,
                when_out_range,
                ..
            } => {
                input.optimize();
                when_in_range.optimize();
                when_out_range.optimize();
            }
            Self::Linear { input, data } => {
                input.optimize();
                if let Self::Constant { value } = &**input {
                    let val = match data.operation {
                        LinearOperation::Add => value.0 + data.argument.0,
                        LinearOperation::Mul => value.0 * data.argument.0,
                    };
                    *self = Self::Constant {
                        value: HashableF32(val),
                    };
                }
            }
            Self::Binary {
                argument1,
                argument2,
                data,
            } => {
                argument1.optimize();
                argument2.optimize();
                if let (Self::Constant { value: v1 }, Self::Constant { value: v2 }) =
                    (&**argument1, &**argument2)
                {
                    let res = match data.operation {
                        BinaryOperation::Add => v1.0 + v2.0,
                        BinaryOperation::Mul => v1.0 * v2.0,
                        BinaryOperation::Min => v1.0.min(v2.0),
                        BinaryOperation::Max => v1.0.max(v2.0),
                        BinaryOperation::Sub => v1.0 - v2.0,
                        BinaryOperation::Div => {
                            if v2.0 == 0.0 {
                                0.0
                            } else {
                                v1.0 / v2.0
                            }
                        }
                        BinaryOperation::Pow => v1.0.powf(v2.0),
                    };
                    *self = Self::Constant {
                        value: HashableF32(res),
                    };
                }
            }
            Self::Unary { input, data } => {
                input.optimize();
                if let Self::Constant { value } = &**input {
                    let val = match data.operation {
                        UnaryOperation::Abs => value.0.abs(),
                        UnaryOperation::Square => value.0 * value.0,
                        UnaryOperation::Cube => value.0 * value.0 * value.0,
                        UnaryOperation::HalfNegative => {
                            if value.0 > 0.0 {
                                value.0
                            } else {
                                value.0 * 0.5
                            }
                        }
                        UnaryOperation::QuarterNegative => {
                            if value.0 > 0.0 {
                                value.0
                            } else {
                                value.0 * 0.25
                            }
                        }
                        UnaryOperation::Squeeze => {
                            let c = value.0.clamp(-1.0, 1.0);
                            c / 2.0 - c * c * c / 24.0
                        }
                        UnaryOperation::Invert => {
                            if value.0 == 0.0 {
                                f32::INFINITY
                            } else {
                                1.0 / value.0
                            }
                        }
                        UnaryOperation::Negate => -value.0,
                        UnaryOperation::Sqrt => value.0.sqrt(),
                        UnaryOperation::Log => value.0.ln(),
                        UnaryOperation::Sign => {
                            if value.0 > 0.0 {
                                1.0
                            } else if value.0 < 0.0 {
                                -1.0
                            } else {
                                0.0
                            }
                        }
                    };
                    *self = Self::Constant {
                        value: HashableF32(val),
                    };
                }
            }
            Self::Clamp { input, data } => {
                input.optimize();
                if let Self::Constant { value } = &**input {
                    *self = Self::Constant {
                        value: HashableF32(value.0.clamp(data.min_value.0, data.max_value.0)),
                    };
                }
            }
            _ => {}
        }
    }

    /// Equal subtrees have equal ids.
    #[must_use]
    pub fn unique_id(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.hash(&mut hasher);
        hasher.finish()
    }
}

/// Vanilla `UpscaleFunction.Mode`.
#[derive(Hash, Copy, Clone, PartialEq, Eq, Debug)]
pub enum UpscaleMode {
    Nearest,
    Linear,
    Cosine,
    Cubic,
    BSpline,
}

/// Mode and cell size per axis.
#[derive(Hash, Clone, Copy)]
pub struct UpscaleData {
    pub x: (UpscaleMode, i32),
    pub y: (UpscaleMode, i32),
    pub z: (UpscaleMode, i32),
}
