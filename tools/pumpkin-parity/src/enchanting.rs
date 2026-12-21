use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_inventory::enchanting::offers::{compute_offers, enchantment_list};
use std::io::Write;

pub fn run(corpus: &str, out: &mut impl Write) {
    for line in corpus.lines().filter(|l| !l.trim().is_empty()) {
        let t: Vec<&str> = line.split(' ').collect();
        if t[0] == "list" {
            writeln!(out, "-").unwrap();
            continue;
        }
        let item = Item::from_registry_key(t[1])
            .or_else(|| Item::from_registry_key(&format!("minecraft:{}", t[1])))
            .unwrap_or_else(|| panic!("item {}", t[1]));
        let stack = ItemStack::new(1, item);
        if t[0] == "avail" {
            use pumpkin_util::random::{RandomImpl, legacy_rand::LegacyRand};
            let mut r = LegacyRand::from_seed(i64::from(
                t[2].parse::<i32>()
                    .unwrap()
                    .wrapping_add(t[3].parse::<i32>().unwrap()),
            ) as u64);
            let cost: i32 = t[4].parse().unwrap();
            let ev = stack
                .get_data_component::<pumpkin_data::data_component_impl::EnchantableImpl>()
                .unwrap()
                .value;
            let mut level =
                cost + 1 + r.next_bounded_i32(ev / 4 + 1) + r.next_bounded_i32(ev / 4 + 1);
            let bonus = (r.next_f32() + r.next_f32() - 1.0) * 0.15;
            level = ((level as f32 + level as f32 * bonus + 0.5).floor() as i32).max(1);
            let list = pumpkin_inventory::enchanting::offers::available(level, &stack);
            writeln!(
                out,
                "{}:{}",
                level,
                list.iter()
                    .map(|(e, l)| format!("{}:{}", e.name.trim_start_matches("minecraft:"), l))
                    .collect::<Vec<_>>()
                    .join("+")
            )
            .unwrap();
            continue;
        }
        let seed: i32 = t[2].parse().unwrap();
        let books: i32 = t[3].parse().unwrap();
        let offers = compute_offers(seed, books, &stack);
        let mut slots = Vec::new();
        for j in 0..3usize {
            let cost = offers.costs[j];
            let clue = offers.clues[j].map_or("-".to_string(), |(e, l)| {
                format!("{}:{}", e.name.trim_start_matches("minecraft:"), l)
            });
            let full = if cost > 0 {
                enchantment_list(seed, j as i32, cost, &stack)
                    .0
                    .iter()
                    .map(|(e, l)| format!("{}:{}", e.name.trim_start_matches("minecraft:"), l))
                    .collect::<Vec<_>>()
                    .join("+")
            } else {
                String::new()
            };
            slots.push(format!("{cost},{clue},[{full}]"));
        }
        writeln!(out, "{}", slots.join("|")).unwrap();
    }
}
