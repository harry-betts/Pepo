use pumpkin_util::noise::{
    perlin::{Noise, NormalNoise, PerlinNoise, SmearedPerlinNoise},
    simplex::SimplexNoiseSampler,
};
use pumpkin_util::random::{RandomGenerator, legacy_rand::LegacyRand, xoroshiro128::Xoroshiro};
use std::io::Write;

fn d(s: &str) -> f64 {
    f64::from_bits(u64::from_str_radix(s, 16).unwrap())
}

pub fn run(corpus: &str, out: &mut impl Write) {
    for line in corpus.lines().filter(|l| !l.trim().is_empty()) {
        let t: Vec<&str> = line.split(' ').collect();
        let seed: i64 = t[2].parse().unwrap();
        let mut r = match t[1] {
            "legacy" => RandomGenerator::Legacy(LegacyRand::from_seed(seed as u64)),
            "xoro" => RandomGenerator::Xoroshiro(Xoroshiro::from_seed(seed as u64)),
            k => panic!("rng {k}"),
        };
        let k: Vec<&str> = t[0].split(':').collect();
        // a point sampler returning f32 bits
        let sampler: Box<dyn Fn(f64, f64, f64, bool) -> u32> = match k[0] {
            "perlin" => {
                let n = PerlinNoise::new(&mut r);
                Box::new(move |x, y, z, two| {
                    n.get(x, if two { 0.0 } else { y }, if two { y } else { z })
                        .to_bits()
                })
            }
            "smeared" => {
                let n = SmearedPerlinNoise::new(&mut r, d(k[1]));
                Box::new(move |x, y, z, two| {
                    n.get(x, if two { 0.0 } else { y }, if two { y } else { z })
                        .to_bits()
                })
            }
            "simplex" => {
                let n = SimplexNoiseSampler::new(&mut r);
                Box::new(move |x, y, z, two| {
                    let v = if two {
                        n.sample_2d(x + n.x_origin, y + n.y_origin)
                    } else {
                        n.sample_3d(x + n.x_origin, y + n.y_origin, z + n.z_origin)
                    };
                    (v as f32).to_bits()
                })
            }
            "normal" | "normal_legacy" => {
                let amps: Vec<f64> = k[2].split(',').map(d).collect();
                let n = NormalNoise::new(
                    &mut r,
                    k[1].parse().unwrap(),
                    &amps,
                    k[0] == "normal_legacy",
                );
                Box::new(move |x, y, z, two| {
                    n.get(x, if two { 0.0 } else { y }, if two { y } else { z })
                        .to_bits()
                })
            }
            o => panic!("noise {o}"),
        };
        let mut res = Vec::new();
        for p in &t[3..] {
            let c: Vec<&str> = p.split(':').collect();
            let v = if c.len() == 2 {
                sampler(d(c[0]), d(c[1]), 0.0, true)
            } else {
                sampler(d(c[0]), d(c[1]), d(c[2]), false)
            };
            res.push(format!("{v:x}"));
        }
        writeln!(out, "{}", res.join(" ")).unwrap();
    }
}
