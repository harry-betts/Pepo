//! BlockBox (vanilla BoundingBox) and BoundingBox (vanilla AABB) vs vanilla.
use pumpkin_util::BlockDirection;
use pumpkin_util::math::block_box::BlockBox;
use pumpkin_util::math::boundingbox::BoundingBox;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector3::Vector3;
use std::io::Write;

fn i(s: &str) -> i32 {
    s.parse().unwrap()
}
fn d(s: &str) -> f64 {
    f64::from_bits(u64::from_str_radix(&s[2..], 16).unwrap())
}
fn h(v: f64) -> String {
    format!("0x{:016x}", v.to_bits())
}
fn bb(b: &BlockBox) -> String {
    format!(
        "{} {} {} {} {} {}",
        b.min.x, b.min.y, b.min.z, b.max.x, b.max.y, b.max.z
    )
}
fn ab(b: &BoundingBox) -> String {
    format!(
        "{} {} {} {} {} {}",
        h(b.min.x),
        h(b.min.y),
        h(b.min.z),
        h(b.max.x),
        h(b.max.y),
        h(b.max.z)
    )
}
fn v(v: Vector3<f64>) -> String {
    format!("{} {} {}", h(v.x), h(v.y), h(v.z))
}
fn dir(s: &str) -> BlockDirection {
    match s {
        "n" => BlockDirection::North,
        "s" => BlockDirection::South,
        "e" => BlockDirection::East,
        "w" => BlockDirection::West,
        "u" => BlockDirection::Up,
        _ => BlockDirection::Down,
    }
}
fn box6(t: &[&str], o: usize) -> BlockBox {
    BlockBox::new(
        i(t[o]),
        i(t[o + 1]),
        i(t[o + 2]),
        i(t[o + 3]),
        i(t[o + 4]),
        i(t[o + 5]),
    )
}
fn abox(t: &[&str], o: usize) -> BoundingBox {
    BoundingBox::new(
        Vector3::new(d(t[o]), d(t[o + 1]), d(t[o + 2])),
        Vector3::new(d(t[o + 3]), d(t[o + 4]), d(t[o + 5])),
    )
}

fn case(t: &[&str]) -> String {
    match t[0] {
        "bb_new" => bb(&box6(t, 1)),
        "bb_orient" => bb(&BlockBox::rotated(
            i(t[1]),
            i(t[2]),
            i(t[3]),
            i(t[4]),
            i(t[5]),
            i(t[6]),
            i(t[7]),
            i(t[8]),
            i(t[9]),
            &dir(t[10]),
        )),
        "bb" => {
            let b = box6(t, 1);
            match t[7] {
                "center" => {
                    let c = b.get_center();
                    format!("{} {} {}", c.x, c.y, c.z)
                }
                "spans" => format!(
                    "{} {} {}",
                    b.get_block_count_x(),
                    b.get_block_count_y(),
                    b.get_block_count_z()
                ),
                "inside" => b.contains(i(t[8]), i(t[9]), i(t[10])).to_string(),
                "intersects" => b.intersects(&box6(t, 8)).to_string(),
                "intersects_xz" => b
                    .intersects_raw_xz(i(t[8]), i(t[9]), i(t[10]), i(t[11]))
                    .to_string(),
                "encaps" => {
                    let mut c = b;
                    c.encompass(&box6(t, 8));
                    bb(&c)
                }
                "encaps_pos" => {
                    let mut c = b;
                    c.encompass(&BlockBox::from_pos(BlockPos::new(
                        i(t[8]),
                        i(t[9]),
                        i(t[10]),
                    )));
                    bb(&c)
                }
                "move" => {
                    let mut c = b;
                    c.move_pos(i(t[8]), i(t[9]), i(t[10]));
                    bb(&c)
                }
                "inflate" => bb(&b.expand(i(t[8]), i(t[8]), i(t[8]))),
                "inflate3" => bb(&b.expand(i(t[8]), i(t[9]), i(t[10]))),
                k => panic!("{k}"),
            }
        }
        "ab" => {
            let b = abox(t, 1);
            match t[7] {
                "inflate3" => ab(&b.expand(d(t[8]), d(t[9]), d(t[10]))),
                "inflate" => ab(&b.expand_all(d(t[8]))),
                "deflate" => ab(&b.contract_all(d(t[8]))),
                "towards" => ab(&b.expand_towards(d(t[8]), d(t[9]), d(t[10]))),
                "move" => ab(&b.shift(Vector3::new(d(t[8]), d(t[9]), d(t[10])))),
                "minmax" => ab(&b.minmax(&abox(t, 8))),
                "intersects" => b.intersects(&abox(t, 8)).to_string(),
                "dist" => h(b.squared_magnitude(Vector3::new(d(t[8]), d(t[9]), d(t[10])))),
                "clip" => {
                    let s = Vector3::new(d(t[8]), d(t[9]), d(t[10]));
                    let e = Vector3::new(d(t[11]), d(t[12]), d(t[13]));
                    b.clip(s, e).map(v).unwrap_or_else(|| "none".to_string())
                }
                k => panic!("{k}"),
            }
        }
        k => panic!("{k}"),
    }
}

pub fn run(corpus: &str, out: &mut impl Write) {
    std::panic::set_hook(Box::new(|_| {}));
    for line in corpus.lines().filter(|l| !l.trim().is_empty()) {
        let t: Vec<&str> = line.split(' ').collect();
        let r = std::panic::catch_unwind(|| case(&t)).unwrap_or_else(|_| "ERR".into());
        writeln!(out, "{r}").unwrap();
    }
}
