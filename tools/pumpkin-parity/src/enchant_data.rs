use pumpkin_data::Enchantment;
use pumpkin_data::item::Item;
use std::io::Write;

pub fn run(corpus: &str, out: &mut impl Write) {
    for line in corpus.lines().filter(|l| !l.trim().is_empty()) {
        let t: Vec<&str> = line.split(' ').collect();
        let Some(e) = Enchantment::from_name(t[1])
            .or_else(|| Enchantment::from_name(&format!("minecraft:{}", t[1])))
        else {
            writeln!(out, "<unknown enchantment>").unwrap();
            continue;
        };
        let costs: Vec<String> = (1..=e.max_level)
            .map(|l| format!("{}:{}", e.min_cost.calculate(l), e.max_cost.calculate(l)))
            .collect();
        let all_items = |primary: bool| -> String {
            let mut v: Vec<&str> = Vec::new();
            for id in 0..=u16::MAX {
                let Some(it) = Item::from_id(id) else { break };
                if if primary {
                    e.is_primary_item(it)
                } else {
                    e.can_enchant(it)
                } {
                    v.push(it.registry_key.trim_start_matches("minecraft:"));
                }
            }
            v.sort_unstable();
            v.join("+")
        };
        let mut incompatible: Vec<&str> = Enchantment::all()
            .filter(|o| o.name != e.name && !e.are_compatible(o))
            .map(|o| o.name.trim_start_matches("minecraft:"))
            .collect();
        incompatible.sort_unstable();
        writeln!(
            out,
            "{}|{}|{}|{}|{}|{}|{}",
            e.weight,
            e.max_level,
            e.anvil_cost,
            costs.join(","),
            all_items(false),
            all_items(true),
            incompatible.join("+")
        )
        .unwrap();
    }
}
