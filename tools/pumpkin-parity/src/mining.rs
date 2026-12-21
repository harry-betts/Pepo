use pumpkin_core::entity::mining::player_destroy_speed;
use pumpkin_data::Block;
use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use std::io::Write;

fn d(s: &str) -> f64 {
    f64::from_bits(u64::from_str_radix(&s[2..], 16).unwrap())
}
fn fb(v: f32) -> String {
    format!("0x{:08x}", v.to_bits())
}
fn opt(s: &str) -> Option<i32> {
    let v: i32 = s.parse().unwrap();
    (v >= 0).then_some(v)
}

fn item(n: &str) -> &'static Item {
    Item::from_registry_key(n)
        .or_else(|| Item::from_registry_key(&format!("minecraft:{n}")))
        .unwrap_or_else(|| panic!("item {n}"))
}
fn block(n: &str) -> &'static Block {
    Block::from_name(n)
        .or_else(|| Block::from_name(&format!("minecraft:{n}")))
        .unwrap_or_else(|| panic!("block {n}"))
}

pub fn run(corpus: &str, out: &mut impl Write) {
    for line in corpus.lines().filter(|l| !l.trim().is_empty()) {
        let t: Vec<&str> = line.split(' ').collect();
        match t[0] {
            "list" => writeln!(out, "-").unwrap(),
            "tool" => {
                let s = ItemStack::new(1, item(t[1]));
                let b = block(t[2]);
                let state = b.default_state;
                writeln!(
                    out,
                    "{}|{}|{}|{}",
                    fb(s.get_speed(b)),
                    s.is_correct_for_drops(b),
                    fb(state.hardness),
                    state.tool_required()
                )
                .unwrap();
            }
            "player" => {
                let s = ItemStack::new(1, item(t[1]));
                let b = block(t[2]);
                let dig = match (opt(t[4]), opt(t[5])) {
                    (None, None) => None,
                    (h, c) => Some(h.unwrap_or(0).max(c.unwrap_or(0))),
                };
                // optional tail `<eye in water> <submerged_mining_speed>`: the attribute value is applied only with the eyes in water
                let submerged = (t.len() > 10 && t[9] == "1").then(|| d(t[10]));
                let v = player_destroy_speed(
                    s.get_speed(b),
                    d(t[3]),
                    dig,
                    opt(t[6]),
                    d(t[7]),
                    submerged,
                    t[8] == "1",
                );
                writeln!(out, "{}", fb(v)).unwrap();
            }
            _ => panic!("op"),
        }
    }
}
