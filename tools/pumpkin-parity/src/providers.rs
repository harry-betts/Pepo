//! Value providers: IntProvider / FloatProvider / HeightProvider / VerticalAnchor (YOffset) vs vanilla.
use pumpkin_util::math::float_provider::FloatProvider;
use pumpkin_util::math::int_provider::IntProvider;
use pumpkin_util::random::{RandomGenerator, legacy_rand::LegacyRand, xoroshiro128::Xoroshiro};
use pumpkin_util::y_offset::YOffset;
use pumpkin_world::generation::height_provider::{
    HeightProvider, TrapezoidHeightProvider, UniformHeightProvider, VeryBiasedToBottomHeightProvider,
};
use serde_json::Value;
use std::io::Write;
use std::num::NonZero;
use std::panic::{AssertUnwindSafe, catch_unwind};

fn rng(kind: &str, seed: i64) -> RandomGenerator {
    if kind == "xoro" {
        RandomGenerator::Xoroshiro(Xoroshiro::from_seed(seed as u64))
    } else {
        RandomGenerator::Legacy(LegacyRand::from_seed(seed as u64))
    }
}

fn anchor(v: &Value) -> YOffset {
    serde_json::from_value(v.clone()).expect("anchor")
}

fn height_provider(v: &Value) -> HeightProvider {
    // a bare anchor is a constant provider: uniform(a, a)
    let Some(obj) = v.as_object().filter(|o| o.contains_key("type")) else {
        let a = anchor(v);
        return HeightProvider::Uniform(UniformHeightProvider { min_inclusive: a, max_inclusive: a });
    };
    let min = anchor(&obj["min_inclusive"]);
    let max = anchor(&obj["max_inclusive"]);
    match obj["type"].as_str().unwrap() {
        "minecraft:uniform" => HeightProvider::Uniform(UniformHeightProvider { min_inclusive: min, max_inclusive: max }),
        "minecraft:trapezoid" => HeightProvider::Trapezoid(TrapezoidHeightProvider {
            min_inclusive: min,
            max_inclusive: max,
            plateau: obj.get("plateau").map(|p| p.as_i64().unwrap() as i32),
        }),
        "minecraft:very_biased_to_bottom" => HeightProvider::VeryBiasedToBottom(VeryBiasedToBottomHeightProvider {
            min_inclusive: min,
            max_inclusive: max,
            inner: obj.get("inner").and_then(|p| NonZero::new(p.as_u64().unwrap() as u32)),
        }),
        t => panic!("unsupported height provider {t}"),
    }
}

fn f(v: f32) -> String {
    format!("0x{:08x}", v.to_bits())
}

fn case(t: &[&str]) -> String {
    let mut s = String::new();
    match t[0] {
        "int" => {
            let p: IntProvider = serde_json::from_str(t[4]).unwrap();
            let mut r = rng(t[1], t[2].parse().unwrap());
            s.push_str(&format!("{} {}", p.get_min(), p.get_max()));
            for _ in 0..t[3].parse::<usize>().unwrap() {
                s.push_str(&format!(" {}", p.get(&mut r)));
            }
        }
        "float" => {
            let p: FloatProvider = serde_json::from_str(t[4]).unwrap();
            let mut r = rng(t[1], t[2].parse().unwrap());
            s.push_str(&format!("{} {}", f(p.get_min()), f(p.get_max())));
            for _ in 0..t[3].parse::<usize>().unwrap() {
                s.push_str(&format!(" {}", f(p.get(&mut r))));
            }
        }
        "anchor" => {
            let a = anchor(&serde_json::from_str(t[4]).unwrap());
            s.push_str(&a.resolve_y(t[1].parse().unwrap(), t[2].parse().unwrap(), t[3].parse().unwrap()).to_string());
        }
        "height" => {
            let p = height_provider(&serde_json::from_str(t[7]).unwrap());
            let mut r = rng(t[1], t[2].parse().unwrap());
            let (min_y, h): (i8, u16) = (t[4].parse().unwrap(), t[5].parse().unwrap());
            for i in 0..t[3].parse::<usize>().unwrap() {
                if i > 0 {
                    s.push(' ');
                }
                s.push_str(&p.get(&mut r, min_y, h).to_string());
            }
        }
        k => panic!("op {k}"),
    }
    s
}

pub fn run(corpus: &str, out: &mut impl Write) {
    if std::env::var_os("PARITY_DEBUG").is_none() {
        std::panic::set_hook(Box::new(|_| {}));
    }
    for line in corpus.lines().filter(|l| !l.trim().is_empty()) {
        let t: Vec<&str> = line.split(' ').collect();
        let r = catch_unwind(AssertUnwindSafe(|| case(&t))).unwrap_or_else(|_| {
            if std::env::var_os("PARITY_DEBUG").is_some() {
                eprintln!("ERR for: {line}");
            }
            "ERR".to_string()
        });
        writeln!(out, "{r}").unwrap();
    }
}
