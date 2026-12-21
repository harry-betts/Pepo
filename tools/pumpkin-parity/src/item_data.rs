use pumpkin_data::AttributeModifierSlot;
use pumpkin_data::data_component_impl::{
    AttributeModifiersImpl, ConsumableImpl, EnchantableImpl, EquippableImpl, FoodImpl, IDSet,
    IDSetContent, MaxDamageImpl, MaxStackSizeImpl, Operation, ToolImpl, UseCooldownImpl,
};
use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use std::io::Write;

fn fb(v: f32) -> String {
    format!("0x{:08x}", v.to_bits())
}
fn strip(s: &str) -> String {
    s.replace("minecraft:", "")
}

pub fn run(corpus: &str, out: &mut impl Write) {
    for line in corpus.lines().filter(|l| !l.trim().is_empty()) {
        let t: Vec<&str> = line.split(' ').collect();
        let Some(item) = Item::from_registry_key(t[1])
            .or_else(|| Item::from_registry_key(&format!("minecraft:{}", t[1])))
        else {
            writeln!(out, "<unknown item>").unwrap();
            continue;
        };
        let s = ItemStack::new(1, item);
        let mut f: Vec<String> = Vec::new();
        f.push(
            s.get_data_component::<MaxStackSizeImpl>()
                .map_or(String::new(), |c| c.size.to_string()),
        );
        f.push(
            s.get_data_component::<MaxDamageImpl>()
                .map_or(String::new(), |c| c.max_damage.to_string()),
        );
        f.push(
            s.get_data_component::<FoodImpl>()
                .map_or(String::new(), |c| {
                    format!("{},{},{}", c.nutrition, fb(c.saturation), c.can_always_eat)
                }),
        );
        f.push(
            s.get_data_component::<ConsumableImpl>()
                .map_or(String::new(), |c| {
                    let anim = match c.animation.to_str() {
                        "horn" => "toot_horn",
                        o => o,
                    };
                    format!("{},{},{}", fb(c.consume_seconds), anim, c.consume_particles)
                }),
        );
        f.push(
            s.get_data_component::<EnchantableImpl>()
                .map_or(String::new(), |c| c.value.to_string()),
        );
        f.push(
            s.get_data_component::<ToolImpl>()
                .map_or(String::new(), |c| {
                    let mut sb = format!(
                        "{},{},{}",
                        fb(c.default_mining_speed),
                        c.damage_per_block,
                        c.can_destroy_blocks_in_creative
                    );
                    for r in c.rules.iter() {
                        let blocks = match &r.blocks {
                            IDSet::Tag(tag) => format!("#{}", strip(tag)),
                            IDSet::IDs(ids) => ids
                                .iter()
                                .map(|b| strip(&b.to_string()))
                                .collect::<Vec<_>>()
                                .join("+"),
                        };
                        sb.push_str(&format!(
                            ";{},{},{}",
                            blocks,
                            r.speed.map_or("-".to_string(), fb),
                            r.correct_for_drops
                                .map_or("-".to_string(), |b| b.to_string())
                        ));
                    }
                    sb
                }),
        );
        f.push(
            s.get_data_component::<AttributeModifiersImpl>()
                .map_or(String::new(), |c| {
                    c.attribute_modifiers
                        .iter()
                        .map(|m| {
                            let op = match m.operation {
                                Operation::AddValue => "ADD_VALUE",
                                Operation::AddMultipliedBase => "ADD_MULTIPLIED_BASE",
                                Operation::AddMultipliedTotal => "ADD_MULTIPLIED_TOTAL",
                            };
                            let slot = match m.slot {
                                AttributeModifierSlot::Any => "any",
                                AttributeModifierSlot::MainHand => "mainhand",
                                AttributeModifierSlot::OffHand => "offhand",
                                AttributeModifierSlot::Hand => "hand",
                                AttributeModifierSlot::Feet => "feet",
                                AttributeModifierSlot::Legs => "legs",
                                AttributeModifierSlot::Chest => "chest",
                                AttributeModifierSlot::Head => "head",
                                AttributeModifierSlot::Armor => "armor",
                                AttributeModifierSlot::Body => "body",
                                AttributeModifierSlot::Saddle => "saddle",
                            };
                            format!(
                                "{},{},0x{:016x},{},{}",
                                strip(m.r#type.name),
                                strip(m.id),
                                m.amount.to_bits(),
                                op,
                                slot
                            )
                        })
                        .collect::<Vec<_>>()
                        .join(";")
                }),
        );
        f.push(
            s.get_data_component::<EquippableImpl>()
                .map_or(String::new(), |c| match c.slot {
                    pumpkin_data::data_component_impl::EquipmentSlot::MainHand(d)
                    | pumpkin_data::data_component_impl::EquipmentSlot::OffHand(d)
                    | pumpkin_data::data_component_impl::EquipmentSlot::Feet(d)
                    | pumpkin_data::data_component_impl::EquipmentSlot::Legs(d)
                    | pumpkin_data::data_component_impl::EquipmentSlot::Chest(d)
                    | pumpkin_data::data_component_impl::EquipmentSlot::Head(d)
                    | pumpkin_data::data_component_impl::EquipmentSlot::Body(d)
                    | pumpkin_data::data_component_impl::EquipmentSlot::Saddle(d) => {
                        d.name.to_string()
                    }
                }),
        );
        f.push(
            s.get_data_component::<UseCooldownImpl>()
                .map_or(String::new(), |c| {
                    format!(
                        "{},{}",
                        fb(c.seconds),
                        c.cooldown_group.as_ref().map_or("-".to_string(), |g| {
                            if g.contains(':') {
                                g.clone()
                            } else {
                                format!("minecraft:{g}")
                            }
                        })
                    )
                }),
        );
        writeln!(out, "{}", f.join("|")).unwrap();
    }
}
