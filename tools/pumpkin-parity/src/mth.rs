use pumpkin_util::math as m;
use std::io::Write;

fn f(s: &str) -> f32 {
    f32::from_bits(u32::from_str_radix(&s[2..], 16).unwrap())
}
fn d(s: &str) -> f64 {
    f64::from_bits(u64::from_str_radix(&s[2..], 16).unwrap())
}
fn i(s: &str) -> i32 {
    s.parse().unwrap()
}
fn of(v: f32) -> String {
    let v = if v.is_nan() { f32::NAN } else { v };
    format!(
        "0x{:08x}",
        if v.is_nan() { 0x7fc0_0000 } else { v.to_bits() }
    )
}
fn od(v: f64) -> String {
    format!(
        "0x{:016x}",
        if v.is_nan() {
            0x7ff8_0000_0000_0000
        } else {
            v.to_bits()
        }
    )
}

pub fn run(corpus: &str, out: &mut impl Write) {
    for line in corpus.lines().filter(|l| !l.trim().is_empty()) {
        let t: Vec<&str> = line.split(' ').collect();
        let r = match t[0] {
            "sin" => of(m::sin(f(t[1]))),
            "cos" => of(m::cos(f(t[1]))),
            "atan2" => od(m::atan2(d(t[1]), d(t[2]))),
            "wrapDegF" => of(m::wrap_degrees(f(t[1]))),
            "wrapDegD" => od(m::wrap_degrees_f64(d(t[1]))),
            "wrapDegI" => m::wrap_degrees_i32(i(t[1])).to_string(),
            "packDegrees" => m::pack_degrees(f(t[1])).to_string(),
            "wrapDeg90" => of(m::wrap_degrees_90(f(t[1]))),
            "degDiff" => of(m::degrees_difference(f(t[1]), f(t[2]))),
            "degDiffAbs" => of(m::degrees_difference_abs(f(t[1]), f(t[2]))),
            "rotateIfNecessary" => of(m::rotate_if_necessary(f(t[1]), f(t[2]), f(t[3]))),
            "approach" => of(m::approach(f(t[1]), f(t[2]), f(t[3]))),
            "approachDegrees" => of(m::approach_degrees(f(t[1]), f(t[2]), f(t[3]))),
            "fastInvSqrt" => od(m::fast_inv_sqrt(d(t[1]))),
            "fastInvCubeRoot" => of(m::fast_inv_cube_root(f(t[1]))),
            "ceillog2" => m::ceil_log2(i(t[1]) as u32).to_string(),
            "log2" => m::floor_log2(i(t[1]) as u32).to_string(),
            "smallestPow2" => m::smallest_encompassing_power_of_two(i(t[1]) as u32).to_string(),
            "floorDiv" => m::floor_div(i(t[1]), i(t[2])).to_string(),
            "positiveModulo" => m::floor_mod(i(t[1]), i(t[2])).to_string(),
            "lerpD" => od(m::lerp(d(t[1]), d(t[2]), d(t[3]))),
            "lerpF" => of(m::lerp(f(t[1]), f(t[2]), f(t[3]))),
            "inverseLerpD" => od(m::inverse_lerp(d(t[1]), d(t[2]), d(t[3]))),
            "inverseLerpF" => of(m::inverse_lerp(f(t[1]), f(t[2]), f(t[3]))),
            "clampedLerpD" => od(m::clamped_lerp(d(t[1]), d(t[2]), d(t[3]))),
            "clampedLerpF" => of(m::clamped_lerp(f(t[1]), f(t[2]), f(t[3]))),
            "mapD" => od(m::map(d(t[1]), d(t[2]), d(t[3]), d(t[4]), d(t[5]))),
            "mapF" => of(m::map(f(t[1]), f(t[2]), f(t[3]), f(t[4]), f(t[5]))),
            "clampedMapD" => od(m::clamped_map(d(t[1]), d(t[2]), d(t[3]), d(t[4]), d(t[5]))),
            "clampedMapF" => of(m::clamped_map(f(t[1]), f(t[2]), f(t[3]), f(t[4]), f(t[5]))),
            "lerp2D" => od(m::lerp2(
                d(t[1]),
                d(t[2]),
                d(t[3]),
                d(t[4]),
                d(t[5]),
                d(t[6]),
            )),
            "lerp3D" => od(m::lerp3(
                d(t[1]),
                d(t[2]),
                d(t[3]),
                d(t[4]),
                d(t[5]),
                d(t[6]),
                d(t[7]),
                d(t[8]),
                d(t[9]),
                d(t[10]),
                d(t[11]),
            )),
            "catmullrom" => of(m::catmullrom(f(t[1]), f(t[2]), f(t[3]), f(t[4]), f(t[5]))),
            "smoothstep" => of(m::smoothstep(f(t[1]))),
            "smoothstepDeriv" => of(m::smoothstep_derivative(f(t[1]))),
            "rotLerpF" => of(m::rot_lerp(f(t[1]), f(t[2]), f(t[3]))),
            "rotLerpD" => od(m::rot_lerp_f64(d(t[1]), d(t[2]), d(t[3]))),
            "rotLerpRad" => of(m::rot_lerp_rad(f(t[1]), f(t[2]), f(t[3]))),
            "triangleWave" => of(m::triangle_wave(f(t[1]), f(t[2]))),
            "positiveCeilDiv" => m::positive_ceil_div(i(t[1]), i(t[2])).to_string(),
            "roundToward" => m::round_toward(i(t[1]), i(t[2])).to_string(),
            "quantize" => m::quantize(d(t[1]), i(t[2])).to_string(),
            "getSeed" => m::get_seed(i(t[1]), i(t[2]), i(t[3])).to_string(),
            "lengthSqD" => od(m::length_squared_2d(d(t[1]), d(t[2]))),
            "lengthD" => od(m::length_2d(d(t[1]), d(t[2]))),
            "lengthSq3D" => od(m::length_squared_3d(d(t[1]), d(t[2]), d(t[3]))),
            "length3D" => od(m::length_3d(d(t[1]), d(t[2]), d(t[3]))),
            "lengthSqF" => of(m::length_squared_2d_f32(f(t[1]), f(t[2]))),
            "lengthF" => of(m::length_2d_f32(f(t[1]), f(t[2]))),
            "lengthSq3F" => of(m::length_squared_3d_f32(f(t[1]), f(t[2]), f(t[3]))),
            "length3F" => of(m::length_3d_f32(f(t[1]), f(t[2]), f(t[3]))),
            o => panic!("op {o}"),
        };
        writeln!(out, "{r}").unwrap();
    }
}
