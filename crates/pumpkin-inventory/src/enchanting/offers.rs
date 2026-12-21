//! Pure enchanting-table logic: level costs, the enchantments offered for a slot and the clue shown to the
//! player.
//!
//! It follows vanilla's `EnchantmentMenu.slotsChanged` / `EnchantmentHelper` step by step, including every
//! random draw, so the same enchantment seed gives the same offers (`tools/parity/harnesses/enchanting.py`).

use pumpkin_data::Enchantment;
use pumpkin_data::data_component_impl::EnchantableImpl;
use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::tag::Enchantment as EnchantmentTag;
use pumpkin_util::random::{RandomImpl, legacy_rand::LegacyRand};

/// The three offered slots: level requirement (0 = none) and the clue enchantment shown on hover.
#[derive(Clone, Copy, Default)]
pub struct Offers {
    pub costs: [i32; 3],
    pub clues: [Option<(&'static Enchantment, i32)>; 3],
}

/// Java's `Math.round(float)` (round half up) saturating to `i32`.
fn java_round(x: f32) -> i32 {
    let floor = x.floor();
    let r = if x - floor >= 0.5 { floor + 1.0 } else { floor };
    r as i32
}

fn enchantability(item: &ItemStack) -> i32 {
    item.get_data_component::<EnchantableImpl>()
        .map_or(0, |e| e.value)
}

/// `EnchantmentHelper.getEnchantmentCost` for one slot.
pub fn enchantment_cost(
    random: &mut LegacyRand,
    slot: i32,
    bookshelves: i32,
    item: &ItemStack,
) -> i32 {
    if enchantability(item) <= 0 {
        return 0;
    }
    let bookshelves = bookshelves.min(15);
    let base = random.next_bounded_i32(8)
        + 1
        + (bookshelves >> 1)
        + random.next_bounded_i32(bookshelves + 1);
    match slot {
        0 => (base / 3).max(1),
        1 => base * 2 / 3 + 1,
        _ => base.max(bookshelves * 2),
    }
}

/// Enchantments the table may pick from, in the order of the `in_enchanting_table` tag.
fn table_enchantments() -> impl Iterator<Item = &'static Enchantment> {
    EnchantmentTag::MINECRAFT_IN_ENCHANTING_TABLE
        .names()
        .iter()
        .filter_map(|name| pumpkin_data::dynamic_enchantments::lookup(name))
}

/// `EnchantmentHelper.getAvailableEnchantmentResults` over the enchanting table candidates.
#[must_use]
pub fn available(level: i32, item: &ItemStack) -> Vec<(&'static Enchantment, i32)> {
    available_from(level, item, table_enchantments())
}

/// `EnchantmentHelper.getAvailableEnchantmentResults` over arbitrary candidates (loot `enchant_with_levels`).
pub fn available_from(
    level: i32,
    item: &ItemStack,
    candidates: impl IntoIterator<Item = &'static Enchantment>,
) -> Vec<(&'static Enchantment, i32)> {
    let is_book = item.item == &Item::BOOK;
    let mut out = Vec::new();
    for e in candidates {
        if !(is_book || e.is_primary_item(item.item)) {
            continue;
        }
        for l in (1..=e.max_level).rev() {
            if level >= e.min_cost.calculate(l) && level <= e.max_cost.calculate(l) {
                out.push((e, l));
                break;
            }
        }
    }
    out
}

/// `WeightedRandom.getRandomItem`: `None` when the list is empty or all weights are zero.
fn pick_weighted(
    random: &mut impl RandomImpl,
    list: &[(&'static Enchantment, i32)],
) -> Option<(&'static Enchantment, i32)> {
    let total: i32 = list.iter().map(|(e, _)| e.weight).sum();
    if total == 0 {
        return None;
    }
    let mut index = random.next_bounded_i32(total);
    for entry in list {
        index -= entry.0.weight;
        if index < 0 {
            return Some(*entry);
        }
    }
    None
}

/// `EnchantmentHelper.selectEnchantment` (the random must already be seeded).
pub fn select_enchantments(
    random: &mut impl RandomImpl,
    item: &ItemStack,
    cost: i32,
) -> Vec<(&'static Enchantment, i32)> {
    select_enchantments_from(
        random,
        item,
        cost,
        &table_enchantments().collect::<Vec<_>>(),
    )
}

/// `EnchantmentHelper.selectEnchantments` with explicit candidates.
pub fn select_enchantments_from(
    random: &mut impl RandomImpl,
    item: &ItemStack,
    cost: i32,
    candidate_pool: &[&'static Enchantment],
) -> Vec<(&'static Enchantment, i32)> {
    let mut results = Vec::new();
    let e = enchantability(item);
    if item.get_data_component::<EnchantableImpl>().is_none() {
        return results;
    }
    let mut level =
        cost + 1 + random.next_bounded_i32(e / 4 + 1) + random.next_bounded_i32(e / 4 + 1);
    let bonus = (random.next_f32() + random.next_f32() - 1.0) * 0.15;
    level = java_round(level as f32 + level as f32 * bonus).max(1);

    let mut candidates = available_from(level, item, candidate_pool.iter().copied());
    if candidates.is_empty() {
        return results;
    }
    if let Some(first) = pick_weighted(random, &candidates) {
        results.push(first);
    }
    while random.next_bounded_i32(50) <= level {
        if let Some(last) = results.last().copied() {
            candidates.retain(|(c, _)| c.are_compatible(last.0));
        }
        if candidates.is_empty() {
            break;
        }
        if let Some(next) = pick_weighted(random, &candidates) {
            results.push(next);
        }
        level /= 2;
    }
    results
}

/// `EnchantmentMenu.getEnchantmentList`: seeds the random with `seed + slot`; books lose one random
/// enchantment when several were selected. The (continued) random is returned for the clue draw.
#[must_use]
pub fn enchantment_list(
    seed: i32,
    slot: i32,
    cost: i32,
    item: &ItemStack,
) -> (Vec<(&'static Enchantment, i32)>, LegacyRand) {
    let mut random = LegacyRand::from_seed(i64::from(seed.wrapping_add(slot)) as u64);
    let mut list = select_enchantments(&mut random, item, cost);
    if item.item == &Item::BOOK && list.len() > 1 {
        let index = random.next_bounded_i32(list.len() as i32) as usize;
        list.remove(index);
    }
    (list, random)
}

/// `EnchantmentMenu.slotsChanged` for an enchantable stack.
#[must_use]
pub fn compute_offers(seed: i32, bookshelves: i32, item: &ItemStack) -> Offers {
    let mut offers = Offers::default();
    let mut random = LegacyRand::from_seed(i64::from(seed) as u64);
    for slot in 0..3 {
        let cost = enchantment_cost(&mut random, slot, bookshelves, item);
        offers.costs[slot as usize] = if cost < slot + 1 { 0 } else { cost };
    }
    for slot in 0..3 {
        let cost = offers.costs[slot];
        if cost > 0 {
            let (list, mut random) = enchantment_list(seed, slot as i32, cost, item);
            if !list.is_empty() {
                let index = random.next_bounded_i32(list.len() as i32) as usize;
                offers.clues[slot] = Some(list[index]);
            }
        }
    }
    offers
}
