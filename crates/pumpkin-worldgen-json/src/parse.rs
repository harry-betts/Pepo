//! Vanilla density function and noise router JSON to [`DensityFunctionRepr`].
use std::cell::Cell;

use serde_json::Value;

use crate::Result;
#[allow(
    clippy::wildcard_imports,
    reason = "every node type of the representation"
)]
use crate::repr::*;
use crate::router::NoiseRouterRepr;

/// What a parse needs from its surroundings: the `worldgen/density_function` entries by id.
pub struct Context<'a> {
    pub density_function: &'a dyn Fn(&str) -> Option<Value>,
    depth: Cell<u32>,
}

impl<'a> Context<'a> {
    #[must_use]
    pub fn new(density_function: &'a dyn Fn(&str) -> Option<Value>) -> Self {
        Self {
            density_function,
            depth: Cell::new(0),
        }
    }

    /// Bounds the recursion: a data pack can reference a function from itself.
    fn enter(&self) -> Result<Depth<'_>> {
        if self.depth.get() >= 512 {
            return Err("density functions nest too deep (a reference cycle?)".to_owned());
        }
        self.depth.set(self.depth.get() + 1);
        Ok(Depth(&self.depth))
    }
}

struct Depth<'a>(&'a Cell<u32>);

impl Drop for Depth<'_> {
    fn drop(&mut self) {
        self.0.set(self.0.get() - 1);
    }
}

#[must_use]
pub const fn constant(value: f64) -> DensityFunctionRepr {
    DensityFunctionRepr::Constant {
        value: HashableF32(value as f32),
    }
}

fn clean_noise_name(n: &str) -> String {
    n.strip_prefix("minecraft:").unwrap_or(n).to_string()
}

fn parse_axis(s: &str) -> Result<Axis> {
    match s {
        "x" | "X" => Ok(Axis::X),
        "y" | "Y" => Ok(Axis::Y),
        "z" | "Z" => Ok(Axis::Z),
        other => Err(format!("unknown axis {other}")),
    }
}

fn parse_tiling(s: &str) -> Result<Tiling> {
    match s {
        "clamp_to_edge" => Ok(Tiling::ClampToEdge),
        "repeat" => Ok(Tiling::Repeat),
        "mirrored_repeat" => Ok(Tiling::MirroredRepeat),
        other => Err(format!("unknown tiling {other}")),
    }
}

fn parse_metric(s: &str) -> Result<DistanceMetric> {
    match s {
        "euclidean" => Ok(DistanceMetric::Euclidean),
        "euclidean_squared" => Ok(DistanceMetric::EuclideanSquared),
        "manhattan" => Ok(DistanceMetric::Manhattan),
        "chebyshev" => Ok(DistanceMetric::Chebyshev),
        other => Err(format!("unknown distance metric {other}")),
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "one arm per vanilla density function type"
)]
pub fn parse_df(cx: &Context, val: &Value) -> Result<DensityFunctionRepr> {
    let _depth = cx.enter()?;
    Ok(match val {
        Value::Number(n) => constant(n.as_f64().unwrap_or(0.0)),
        Value::String(id) => match (cx.density_function)(id) {
            Some(loaded) => parse_df(cx, &loaded)?,
            None => return Err(format!("unknown density function {id}")),
        },
        Value::Object(obj) => {
            let type_str = obj
                .get("type")
                .and_then(|t| t.as_str())
                .ok_or_else(|| format!("density function without a type: {val}"))?;
            let clean_type = type_str.strip_prefix("minecraft:").unwrap_or(type_str);

            match clean_type {
                "constant" => {
                    let num = obj
                        .get("value")
                        .or_else(|| obj.get("argument"))
                        .and_then(serde_json::Value::as_f64)
                        .unwrap_or(0.0);
                    DensityFunctionRepr::Constant {
                        value: HashableF32((num) as f32),
                    }
                }
                "y_clamped_gradient" => {
                    let from_y = obj
                        .get("from_y")
                        .and_then(serde_json::Value::as_i64)
                        .unwrap_or(-64) as i32;
                    let to_y = obj
                        .get("to_y")
                        .and_then(serde_json::Value::as_i64)
                        .unwrap_or(320) as i32;
                    let from_value = obj
                        .get("from_value")
                        .and_then(serde_json::Value::as_f64)
                        .unwrap_or(0.0);
                    let to_value = obj
                        .get("to_value")
                        .and_then(serde_json::Value::as_f64)
                        .unwrap_or(0.0);
                    DensityFunctionRepr::Gradient {
                        data: GradientData {
                            axis: Axis::Y,
                            tiling: Tiling::ClampToEdge,
                            from_coordinate: from_y,
                            to_coordinate: to_y,
                            from_value: HashableF32((from_value) as f32),
                            to_value: HashableF32((to_value) as f32),
                        },
                    }
                }
                "gradient" => {
                    let axis_str = obj.get("axis").and_then(|v| v.as_str()).unwrap_or("y");
                    let axis = parse_axis(axis_str)?;
                    let tiling_str = obj
                        .get("tiling")
                        .and_then(|v| v.as_str())
                        .unwrap_or("clamp_to_edge");
                    let tiling = parse_tiling(tiling_str)?;
                    let from_coordinate =
                        obj.get("from_coordinate")
                            .or_else(|| obj.get("from_y"))
                            .and_then(serde_json::Value::as_i64)
                            .ok_or("Missing from_coordinate")? as i32;
                    let to_coordinate =
                        obj.get("to_coordinate")
                            .or_else(|| obj.get("to_y"))
                            .and_then(serde_json::Value::as_i64)
                            .ok_or("Missing to_coordinate")? as i32;
                    let from_value = obj
                        .get("from_value")
                        .and_then(serde_json::Value::as_f64)
                        .ok_or("Missing from_value")?;
                    let to_value = obj
                        .get("to_value")
                        .and_then(serde_json::Value::as_f64)
                        .ok_or("Missing to_value")?;
                    DensityFunctionRepr::Gradient {
                        data: GradientData {
                            axis,
                            tiling,
                            from_coordinate,
                            to_coordinate,
                            from_value: HashableF32((from_value) as f32),
                            to_value: HashableF32((to_value) as f32),
                        },
                    }
                }
                "distance_to_point" => {
                    let point_arr = obj
                        .get("point")
                        .and_then(|v| v.as_array())
                        .ok_or("Missing point")?;
                    let coordinate =
                        |i: usize| point_arr.get(i).and_then(Value::as_i64).unwrap_or(0) as i32;
                    let point = [coordinate(0), coordinate(1), coordinate(2)];
                    let metric_str = obj
                        .get("metric")
                        .and_then(|v| v.as_str())
                        .unwrap_or("euclidean");
                    let metric = parse_metric(metric_str)?;
                    DensityFunctionRepr::DistanceToPoint {
                        data: DistanceToPointData { point, metric },
                    }
                }
                "lerp" => {
                    let alpha = parse_df(cx, obj.get("alpha").ok_or("Missing alpha")?)?;
                    let first = parse_df(cx, obj.get("first").ok_or("Missing first")?)?;
                    let second = parse_df(cx, obj.get("second").ok_or("Missing second")?)?;
                    DensityFunctionRepr::Lerp {
                        alpha: Box::new(alpha),
                        first: Box::new(first),
                        second: Box::new(second),
                    }
                }
                "floor" | "round" | "ceil" | "truncate" => {
                    let op = match clean_type {
                        "floor" => RoundingOperation::Floor,
                        "round" => RoundingOperation::Round,
                        "ceil" => RoundingOperation::Ceil,
                        // the outer arm admits no other name
                        _ => RoundingOperation::Truncate,
                    };
                    let input_node = obj
                        .get("input")
                        .or_else(|| obj.get("argument"))
                        .ok_or("Missing input")?;
                    let input = parse_df(cx, input_node)?;
                    let multiple = if let Some(m) = obj.get("multiple") {
                        parse_df(cx, m)?
                    } else {
                        DensityFunctionRepr::Constant {
                            value: HashableF32(1.0f32),
                        }
                    };
                    DensityFunctionRepr::Rounding {
                        input: Box::new(input),
                        multiple: Box::new(multiple),
                        data: RoundingData { operation: op },
                    }
                }
                "slice" => {
                    let axis_str = obj.get("axis").and_then(|v| v.as_str()).unwrap_or("y");
                    let axis = parse_axis(axis_str)?;
                    let coordinate = obj
                        .get("coordinate")
                        .and_then(serde_json::Value::as_i64)
                        .ok_or("Missing coordinate")? as i32;
                    let input = parse_df(cx, obj.get("input").ok_or("Missing input")?)?;
                    DensityFunctionRepr::Slice {
                        axis,
                        coordinate,
                        input: Box::new(input),
                    }
                }
                "old_blended_noise" => {
                    let xz_scale = obj
                        .get("xz_scale")
                        .and_then(serde_json::Value::as_f64)
                        .unwrap_or(0.25);
                    let y_scale = obj
                        .get("y_scale")
                        .and_then(serde_json::Value::as_f64)
                        .unwrap_or(0.125);
                    let xz_factor = obj
                        .get("xz_factor")
                        .and_then(serde_json::Value::as_f64)
                        .unwrap_or(80.0);
                    let y_factor = obj
                        .get("y_factor")
                        .and_then(serde_json::Value::as_f64)
                        .unwrap_or(160.0);
                    let smear_scale_multiplier = obj
                        .get("smear_scale_multiplier")
                        .and_then(serde_json::Value::as_f64)
                        .unwrap_or(8.0);
                    DensityFunctionRepr::InterpolatedNoiseSampler {
                        data: InterpolatedNoiseSamplerData {
                            xz_scale: HashableF64(xz_scale),
                            y_scale: HashableF64(y_scale),
                            xz_factor: HashableF64(xz_factor),
                            y_factor: HashableF64(y_factor),
                            smear_scale_multiplier: HashableF64(smear_scale_multiplier),
                        },
                    }
                }
                "add" | "mul" | "min" | "max" | "sub" | "div" | "pow" => {
                    let arg1_node = obj
                        .get("left")
                        .or_else(|| obj.get("argument1"))
                        .or_else(|| obj.get("base"))
                        .ok_or("Missing left/argument1/base")?;
                    let arg2_node = obj
                        .get("right")
                        .or_else(|| obj.get("argument2"))
                        .or_else(|| obj.get("exponent"))
                        .ok_or("Missing right/argument2/exponent")?;
                    let arg1 = parse_df(cx, arg1_node)?;
                    let arg2 = parse_df(cx, arg2_node)?;
                    let min_value = obj
                        .get("min_value")
                        .and_then(serde_json::Value::as_f64)
                        .unwrap_or(f64::NEG_INFINITY);
                    let max_value = obj
                        .get("max_value")
                        .and_then(serde_json::Value::as_f64)
                        .unwrap_or(f64::INFINITY);

                    if clean_type == "add" || clean_type == "mul" {
                        let linear_op = if clean_type == "add" {
                            LinearOperation::Add
                        } else {
                            LinearOperation::Mul
                        };

                        if let DensityFunctionRepr::Constant { value: c } = arg1 {
                            return Ok(DensityFunctionRepr::Linear {
                                input: Box::new(arg2),
                                data: LinearData {
                                    operation: linear_op,
                                    argument: c,
                                    min_value: HashableF32((min_value) as f32),
                                    max_value: HashableF32((max_value) as f32),
                                },
                            });
                        } else if let DensityFunctionRepr::Constant { value: c } = arg2 {
                            return Ok(DensityFunctionRepr::Linear {
                                input: Box::new(arg1),
                                data: LinearData {
                                    operation: linear_op,
                                    argument: c,
                                    min_value: HashableF32((min_value) as f32),
                                    max_value: HashableF32((max_value) as f32),
                                },
                            });
                        }
                    }

                    let op = match clean_type {
                        "add" => BinaryOperation::Add,
                        "mul" => BinaryOperation::Mul,
                        "min" => BinaryOperation::Min,
                        "max" => BinaryOperation::Max,
                        "sub" => BinaryOperation::Sub,
                        "div" => BinaryOperation::Div,
                        // the outer arm admits no other name
                        _ => BinaryOperation::Pow,
                    };

                    DensityFunctionRepr::Binary {
                        argument1: Box::new(arg1),
                        argument2: Box::new(arg2),
                        data: BinaryData {
                            operation: op,
                            min_value: HashableF32((min_value) as f32),
                            max_value: HashableF32((max_value) as f32),
                        },
                    }
                }
                "abs" | "square" | "cube" | "half_negative" | "quarter_negative" | "squeeze"
                | "invert" | "reciprocal" | "negate" | "sqrt" | "log" | "sign" => {
                    let op = match clean_type {
                        "abs" => UnaryOperation::Abs,
                        "square" => UnaryOperation::Square,
                        "cube" => UnaryOperation::Cube,
                        "half_negative" => UnaryOperation::HalfNegative,
                        "quarter_negative" => UnaryOperation::QuarterNegative,
                        "squeeze" => UnaryOperation::Squeeze,
                        "invert" | "reciprocal" => UnaryOperation::Invert,
                        "negate" => UnaryOperation::Negate,
                        "sqrt" => UnaryOperation::Sqrt,
                        "log" => UnaryOperation::Log,
                        // the outer arm admits no other name
                        _ => UnaryOperation::Sign,
                    };
                    let input_node = obj
                        .get("argument")
                        .or_else(|| obj.get("input"))
                        .ok_or("Missing argument/input")?;
                    let input = parse_df(cx, input_node)?;
                    let min_value = obj
                        .get("min_value")
                        .and_then(serde_json::Value::as_f64)
                        .unwrap_or(f64::NEG_INFINITY);
                    let max_value = obj
                        .get("max_value")
                        .and_then(serde_json::Value::as_f64)
                        .unwrap_or(f64::INFINITY);
                    DensityFunctionRepr::Unary {
                        input: Box::new(input),
                        data: UnaryData {
                            operation: op,
                            min_value: HashableF32((min_value) as f32),
                            max_value: HashableF32((max_value) as f32),
                        },
                    }
                }
                "clamp" => {
                    let input_node = obj
                        .get("input")
                        .or_else(|| obj.get("argument"))
                        .ok_or("Missing input")?;
                    let input = parse_df(cx, input_node)?;
                    let min_val = obj
                        .get("min")
                        .or_else(|| obj.get("min_value"))
                        .and_then(serde_json::Value::as_f64)
                        .unwrap_or(f64::NEG_INFINITY);
                    let max_val = obj
                        .get("max")
                        .or_else(|| obj.get("max_value"))
                        .and_then(serde_json::Value::as_f64)
                        .unwrap_or(f64::INFINITY);
                    DensityFunctionRepr::Clamp {
                        input: Box::new(input),
                        data: ClampData {
                            min_value: HashableF32((min_val) as f32),
                            max_value: HashableF32((max_val) as f32),
                        },
                    }
                }
                "range_choice" => {
                    let input = parse_df(cx, obj.get("input").ok_or("Missing input")?)?;
                    let min_inc = obj
                        .get("min_inclusive")
                        .and_then(serde_json::Value::as_f64)
                        .unwrap_or(f64::NEG_INFINITY);
                    let max_exc = obj
                        .get("max_exclusive")
                        .and_then(serde_json::Value::as_f64)
                        .unwrap_or(f64::INFINITY);
                    let when_in =
                        parse_df(cx, obj.get("when_in_range").ok_or("Missing when_in_range")?)?;
                    let when_out = parse_df(
                        cx,
                        obj.get("when_out_of_range")
                            .ok_or("Missing when_out_of_range")?,
                    )?;
                    DensityFunctionRepr::RangeChoice {
                        input: Box::new(input),
                        when_in_range: Box::new(when_in),
                        when_out_range: Box::new(when_out),
                        data: RangeChoiceData {
                            min_inclusive: HashableF32((min_inc) as f32),
                            max_exclusive: HashableF32((max_exc) as f32),
                        },
                    }
                }
                "interval_select" => {
                    let input = parse_df(cx, obj.get("input").ok_or("Missing input")?)?;
                    let thresholds: Vec<HashableF32> = obj
                        .get("thresholds")
                        .and_then(|v| v.as_array())
                        .ok_or("Missing thresholds array")?
                        .iter()
                        .map(|v| HashableF32(v.as_f64().unwrap_or(0.0) as f32))
                        .collect();
                    let funcs: Vec<DensityFunctionRepr> = obj
                        .get("functions")
                        .and_then(|v| v.as_array())
                        .ok_or("Missing functions array")?
                        .iter()
                        .map(|v| parse_df(cx, v))
                        .collect::<Result<_>>()?;

                    DensityFunctionRepr::IntervalSelect {
                        input: Box::new(input),
                        thresholds: thresholds.into_boxed_slice(),
                        functions: funcs.into_boxed_slice(),
                    }
                }
                "spline" => {
                    let spline_node = obj.get("spline").ok_or("Missing spline")?;
                    let spline = parse_spline(cx, spline_node)?;
                    let min_value = obj
                        .get("min_value")
                        .and_then(serde_json::Value::as_f64)
                        .unwrap_or(f64::NEG_INFINITY);
                    let max_value = obj
                        .get("max_value")
                        .and_then(serde_json::Value::as_f64)
                        .unwrap_or(f64::INFINITY);
                    DensityFunctionRepr::Spline {
                        spline,
                        data: SplineData {
                            min_value: HashableF32((min_value) as f32),
                            max_value: HashableF32((max_value) as f32),
                        },
                    }
                }
                "noise" => {
                    let noise_name = obj
                        .get("noise")
                        .and_then(|v| v.as_str())
                        .ok_or("Missing noise name")?;
                    let xz_scale = obj
                        .get("xz_scale")
                        .and_then(serde_json::Value::as_f64)
                        .unwrap_or(1.0);
                    let y_scale = obj
                        .get("y_scale")
                        .and_then(serde_json::Value::as_f64)
                        .unwrap_or(1.0);
                    let zero = Value::from(0.0);

                    if obj.contains_key("shift_x")
                        || obj.contains_key("shift_y")
                        || obj.contains_key("shift_z")
                    {
                        let shift_x = parse_df(cx, obj.get("shift_x").unwrap_or(&zero))?;
                        let shift_y = parse_df(cx, obj.get("shift_y").unwrap_or(&zero))?;
                        let shift_z = parse_df(cx, obj.get("shift_z").unwrap_or(&zero))?;
                        DensityFunctionRepr::ShiftedNoise {
                            shift_x: Box::new(shift_x),
                            shift_y: Box::new(shift_y),
                            shift_z: Box::new(shift_z),
                            data: ShiftedNoiseData {
                                noise_id: clean_noise_name(noise_name),
                                xz_scale: HashableF64(xz_scale),
                                y_scale: HashableF64(y_scale),
                            },
                        }
                    } else {
                        DensityFunctionRepr::Noise {
                            data: NoiseData {
                                noise_id: clean_noise_name(noise_name),
                                xz_scale: HashableF64(xz_scale),
                                y_scale: HashableF64(y_scale),
                            },
                        }
                    }
                }
                "shifted_noise" => {
                    let shift_x = parse_df(cx, obj.get("shift_x").ok_or("Missing shift_x")?)?;
                    let shift_y = parse_df(cx, obj.get("shift_y").ok_or("Missing shift_y")?)?;
                    let shift_z = parse_df(cx, obj.get("shift_z").ok_or("Missing shift_z")?)?;
                    let noise_name = obj
                        .get("noise")
                        .and_then(|v| v.as_str())
                        .ok_or("Missing noise name")?;
                    let xz_scale = obj
                        .get("xz_scale")
                        .and_then(serde_json::Value::as_f64)
                        .unwrap_or(1.0);
                    let y_scale = obj
                        .get("y_scale")
                        .and_then(serde_json::Value::as_f64)
                        .unwrap_or(1.0);
                    DensityFunctionRepr::ShiftedNoise {
                        shift_x: Box::new(shift_x),
                        shift_y: Box::new(shift_y),
                        shift_z: Box::new(shift_z),
                        data: ShiftedNoiseData {
                            noise_id: clean_noise_name(noise_name),
                            xz_scale: HashableF64(xz_scale),
                            y_scale: HashableF64(y_scale),
                        },
                    }
                }
                "shift_a" => {
                    let offset_noise = obj
                        .get("noise")
                        .or_else(|| obj.get("argument"))
                        .and_then(|v| v.as_str())
                        .ok_or("Missing noise")?;
                    DensityFunctionRepr::ShiftA {
                        noise_id: clean_noise_name(offset_noise),
                    }
                }
                "shift_b" => {
                    let offset_noise = obj
                        .get("noise")
                        .or_else(|| obj.get("argument"))
                        .and_then(|v| v.as_str())
                        .ok_or("Missing noise")?;
                    DensityFunctionRepr::ShiftB {
                        noise_id: clean_noise_name(offset_noise),
                    }
                }
                "shift" => {
                    let offset_noise = obj
                        .get("noise")
                        .or_else(|| obj.get("argument"))
                        .and_then(|v| v.as_str())
                        .ok_or("Missing noise")?;
                    DensityFunctionRepr::Linear {
                        input: Box::new(DensityFunctionRepr::Noise {
                            data: NoiseData {
                                noise_id: clean_noise_name(offset_noise),
                                xz_scale: HashableF64(0.25),
                                y_scale: HashableF64(0.25),
                            },
                        }),
                        data: LinearData {
                            operation: LinearOperation::Mul,
                            argument: HashableF32(4.0),
                            min_value: HashableF32(f32::NEG_INFINITY),
                            max_value: HashableF32(f32::INFINITY),
                        },
                    }
                }
                "blend_alpha" => DensityFunctionRepr::BlendAlpha,
                "blend_offset" => DensityFunctionRepr::BlendOffset,
                "blend_density" => {
                    let input = parse_df(
                        cx,
                        obj.get("input")
                            .or_else(|| obj.get("argument"))
                            .ok_or("Missing input/argument")?,
                    )?;
                    DensityFunctionRepr::BlendDensity {
                        input: Box::new(input),
                    }
                }
                "end_islands" | "end_outer_islands" => DensityFunctionRepr::EndIslands,
                "beardifier" => DensityFunctionRepr::Beardifier,
                // Linear `upscale` with matching x/z cells is trilinear cell interpolation (the only form vanilla's
                // own data uses); every other combination becomes `Upscale`.
                "upscale" => {
                    let input = parse_df(cx, obj.get("input").ok_or("Missing input")?)?;
                    let axis = |name: &str| -> Result<(UpscaleMode, i32)> {
                        let axis = obj
                            .get(name)
                            .ok_or_else(|| format!("missing upscale axis {name}"))?;
                        let mode = match axis.get("mode").and_then(|v| v.as_str()) {
                            Some("nearest_neighbor") => UpscaleMode::Nearest,
                            Some("interpolate_linear") => UpscaleMode::Linear,
                            Some("interpolate_cosine") => UpscaleMode::Cosine,
                            Some("interpolate_cubic") => UpscaleMode::Cubic,
                            Some("b_spline_cubic") => UpscaleMode::BSpline,
                            other => return Err(format!("unknown upscale mode {other:?}")),
                        };
                        let cell = axis
                            .get("cell_size")
                            .and_then(serde_json::Value::as_i64)
                            .ok_or("Missing cell_size")?;
                        if !(1..=4096).contains(&cell) {
                            return Err(format!("upscale cell_size {cell} out of range"));
                        }
                        Ok((mode, cell as i32))
                    };
                    let (x, y, z) = (axis("x")?, axis("y")?, axis("z")?);
                    if x == z && x.0 == UpscaleMode::Linear && y.0 == UpscaleMode::Linear {
                        DensityFunctionRepr::Wrapper {
                            input: Box::new(input),
                            wrapper: WrapperType::Interpolated {
                                cell_size_xz: x.1,
                                cell_size_y: y.1,
                            },
                        }
                    } else {
                        DensityFunctionRepr::Upscale {
                            input: Box::new(input),
                            data: UpscaleData { x, y, z },
                        }
                    }
                }
                "domain_warp" => {
                    let input = parse_df(cx, obj.get("input").ok_or("Missing input")?)?;
                    let offset = |name: &str| -> Result<DensityFunctionRepr> {
                        obj.get(name)
                            .map_or_else(|| Ok(constant(0.0)), |v| parse_df(cx, v))
                    };
                    DensityFunctionRepr::DomainWarp {
                        input: Box::new(input),
                        offset_x: Box::new(offset("offset_x")?),
                        offset_y: Box::new(offset("offset_y")?),
                        offset_z: Box::new(offset("offset_z")?),
                    }
                }
                "cache" | "interpolated" | "flat_cache" | "cache_flat" | "cache_2d"
                | "cache_once" | "cache_all_in_cell" => {
                    let input = parse_df(
                        cx,
                        obj.get("input")
                            .or_else(|| obj.get("argument"))
                            .ok_or("Missing input/argument")?,
                    )?;
                    let wrapper = if clean_type == "interpolated" {
                        let cell_size_xz =
                            obj.get("cell_size_xz")
                                .and_then(serde_json::Value::as_i64)
                                .ok_or("Missing cell_size_xz")? as i32;
                        let cell_size_y =
                            obj.get("cell_size_y")
                                .and_then(serde_json::Value::as_i64)
                                .ok_or("Missing cell_size_y")? as i32;
                        WrapperType::Interpolated {
                            cell_size_xz,
                            cell_size_y,
                        }
                    } else {
                        WrapperType::Cache
                    };
                    DensityFunctionRepr::Wrapper {
                        input: Box::new(input),
                        wrapper,
                    }
                }
                "find_top_surface" | "weird_utility_density" => {
                    let density = parse_df(cx, obj.get("density").ok_or("Missing density")?)?;
                    let upper_bound =
                        parse_df(cx, obj.get("upper_bound").ok_or("Missing upper_bound")?)?;
                    let lower_bound = obj
                        .get("lower_bound")
                        .and_then(serde_json::Value::as_i64)
                        .unwrap_or(-64) as i32;
                    let cell_height = obj
                        .get("cell_height")
                        .and_then(serde_json::Value::as_i64)
                        .unwrap_or(8) as i32;
                    DensityFunctionRepr::FindTopSurface {
                        density: Box::new(density),
                        upper_bound: Box::new(upper_bound),
                        data: FindTopSurfaceData {
                            lower_bound,
                            cell_height,
                        },
                    }
                }
                other => return Err(format!("unknown density function type {other}")),
            }
        }
        _ => return Err(format!("unsupported JSON value in density function: {val}")),
    })
}

pub fn parse_spline(cx: &Context, val: &Value) -> Result<SplineRepr> {
    let _depth = cx.enter()?;
    if let Some(n) = val.as_f64() {
        return Ok(SplineRepr::Fixed {
            value: HashableF32(n as f32),
        });
    }
    let obj = val
        .as_object()
        .ok_or_else(|| format!("unsupported spline node: {val}"))?;
    if let Some(inner) = obj.get("value")
        && !obj.contains_key("points")
    {
        return parse_spline(cx, inner);
    }
    let location_function = parse_df(
        cx,
        obj.get("coordinate")
            .ok_or("Missing coordinate in spline")?,
    )?;
    let points = obj
        .get("points")
        .and_then(Value::as_array)
        .ok_or("Missing points array in spline")?;
    let mut locations = Vec::new();
    let mut values = Vec::new();
    let mut derivatives = Vec::new();
    for point in points {
        let number = |name: &str| {
            point
                .get(name)
                .and_then(Value::as_f64)
                .ok_or_else(|| format!("missing {name} in spline point"))
        };
        locations.push(HashableF32(number("location")? as f32));
        values.push(parse_spline(
            cx,
            point.get("value").ok_or("missing value in spline point")?,
        )?);
        derivatives.push(HashableF32(number("derivative")? as f32));
    }
    if locations.is_empty() {
        return Err("a spline needs at least one point".to_owned());
    }
    Ok(SplineRepr::Standard {
        location_function: Box::new(location_function),
        locations: locations.into_boxed_slice(),
        values: values.into_boxed_slice(),
        derivatives: derivatives.into_boxed_slice(),
    })
}

/// The router of a `noise_settings` document. `overworld_veins`: the settings without their own vein functions use the
/// overworld's (the built-in vein generator only).
pub fn parse_router(cx: &Context, val: &Value, overworld_veins: bool) -> Result<NoiseRouterRepr> {
    let nr = val
        .get("noise_router")
        .ok_or("Missing noise_router in noise_settings")?;
    let aquifers = val.get("aquifers");

    let zero = Value::from(0.0);

    let barrier = nr
        .get("barrier")
        .or_else(|| aquifers.and_then(|a| a.get("barrier")))
        .unwrap_or(&zero);
    let fluid_level_floodedness = nr
        .get("fluid_level_floodedness")
        .or_else(|| aquifers.and_then(|a| a.get("fluid_level_floodedness")))
        .unwrap_or(&zero);
    let fluid_level_spread = nr
        .get("fluid_level_spread")
        .or_else(|| aquifers.and_then(|a| a.get("fluid_level_spread")))
        .unwrap_or(&zero);
    let lava = nr
        .get("lava")
        .or_else(|| aquifers.and_then(|a| a.get("lava")))
        .unwrap_or(&zero);
    let preliminary_surface_level = nr
        .get("preliminary_surface_level")
        .or_else(|| nr.get("chunk_surface_level"))
        .or_else(|| aquifers.and_then(|a| a.get("surface_level")))
        .unwrap_or(&zero);

    let vein_toggle = nr.get("vein_toggle").cloned().unwrap_or_else(|| {
        if overworld_veins {
            Value::String("minecraft:overworld/ore_vein/toggle".to_string())
        } else {
            zero.clone()
        }
    });
    let vein_ridged = nr.get("vein_ridged").cloned().unwrap_or_else(|| {
        if overworld_veins {
            Value::String("minecraft:overworld/ore_vein/mask".to_string())
        } else {
            zero.clone()
        }
    });
    let vein_gap = nr.get("vein_gap").cloned().unwrap_or_else(|| {
        if overworld_veins {
            Value::String("minecraft:overworld/ore_vein/gap".to_string())
        } else {
            zero.clone()
        }
    });

    Ok(NoiseRouterRepr {
        barrier_noise: parse_df(cx, barrier)?,
        fluid_level_floodedness_noise: parse_df(cx, fluid_level_floodedness)?,
        fluid_level_spread_noise: parse_df(cx, fluid_level_spread)?,
        lava_noise: parse_df(cx, lava)?,
        temperature: parse_df(cx, nr.get("temperature").unwrap_or(&zero))?,
        vegetation: parse_df(cx, nr.get("vegetation").unwrap_or(&zero))?,
        continents: parse_df(cx, nr.get("continents").unwrap_or(&zero))?,
        erosion: parse_df(cx, nr.get("erosion").unwrap_or(&zero))?,
        depth: parse_df(cx, nr.get("depth").unwrap_or(&zero))?,
        ridges: parse_df(cx, nr.get("ridges").unwrap_or(&zero))?,
        preliminary_surface_level: parse_df(cx, preliminary_surface_level)?,
        final_density: parse_df(cx, nr.get("final_density").unwrap_or(&zero))?,
        vein_toggle: parse_df(cx, &vein_toggle)?,
        vein_ridged: parse_df(cx, &vein_ridged)?,
        vein_gap: parse_df(cx, &vein_gap)?,
    })
}
