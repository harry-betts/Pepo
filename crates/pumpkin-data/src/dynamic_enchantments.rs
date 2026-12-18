//! Attribute effects of enchantments as changed by data packs.
//!
//! The generated `Enchantment` table carries the `minecraft:attributes` entries and the attribute effects of
//! `minecraft:location_changed` (soul speed) of the built-in enchantment JSON. A data pack that defines an
//! enchantment with a built-in id replaces them; this overlay holds those replacements (one relaxed atomic load while
//! no pack touched an enchantment). Enchantments with ids the build does not have cannot exist on item stacks, so only
//! replacements of built-in ids are kept.
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

use crate::enchantment::{Enchantment, EnchantmentAttributeEffect, EnchantmentEntityEffect};

struct Entry {
    enchantment_id: u8,
    attributes: &'static [EnchantmentAttributeEffect],
    location_changed: &'static [EnchantmentAttributeEffect],
}

static ACTIVE: AtomicBool = AtomicBool::new(false);
static TABLE: AtomicPtr<Vec<Entry>> = AtomicPtr::new(std::ptr::null_mut());

/// Replaces the overlay: `(enchantment id, attributes effects, location_changed attribute effects)`.
pub fn install(
    entries: Vec<(
        u8,
        Vec<EnchantmentAttributeEffect>,
        Vec<EnchantmentAttributeEffect>,
    )>,
) {
    let table: Vec<Entry> = entries
        .into_iter()
        .map(|(enchantment_id, attributes, location_changed)| Entry {
            enchantment_id,
            attributes: Vec::leak(attributes),
            location_changed: Vec::leak(location_changed),
        })
        .collect();
    let active = !table.is_empty();
    let ptr = if active {
        Box::into_raw(Box::new(table))
    } else {
        std::ptr::null_mut()
    };
    // The previous table stays allocated (its slices were handed out as `'static`); a reload leaks the few
    // effects of the replaced enchantments.
    TABLE.store(ptr, Ordering::Release);
    ACTIVE.store(active, Ordering::Release);
}

fn entry(enchantment: &Enchantment) -> Option<&'static Entry> {
    if !ACTIVE.load(Ordering::Relaxed) {
        return None;
    }
    // SAFETY: tables are leaked and never mutated after publication.
    let table = unsafe { TABLE.load(Ordering::Acquire).as_ref()? };
    table.iter().find(|e| e.enchantment_id == enchantment.id)
}

/// The `minecraft:attributes` effects in force for the enchantment.
#[must_use]
pub fn attribute_effects(enchantment: &'static Enchantment) -> &'static [EnchantmentAttributeEffect] {
    entry(enchantment).map_or(enchantment.effects.attributes, |e| e.attributes)
}

fn collect(effect: &'static EnchantmentEntityEffect, out: &mut Vec<&'static EnchantmentAttributeEffect>) {
    match effect {
        EnchantmentEntityEffect::Attribute(a) => out.push(a),
        EnchantmentEntityEffect::AllOf(inner) => inner.iter().for_each(|e| collect(e, out)),
        _ => {}
    }
}

/// The attribute effects of the enchantment's `minecraft:location_changed` entries (soul speed's two modifiers).
#[must_use]
pub fn location_changed_attribute_effects(
    enchantment: &'static Enchantment,
) -> Vec<&'static EnchantmentAttributeEffect> {
    if let Some(e) = entry(enchantment) {
        return e.location_changed.iter().collect();
    }
    let mut out = Vec::new();
    for conditional in enchantment.effects.location_changed {
        collect(&conditional.effect, &mut out);
    }
    out
}
