//! Attribute effects of enchantments as changed by data packs.
//!
//! The generated `Enchantment` table carries the `minecraft:attributes` entries of the built-in enchantment JSON. A data
//! pack that defines an enchantment with a built-in id replaces them; this overlay holds those replacements (one
//! relaxed atomic load while no pack touched an enchantment). The `minecraft:location_changed` and `minecraft:tick`
//! entries (soul speed) are evaluated from their JSON, see `pumpkin_core::enchantment::conditions`.
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

use crate::enchantment::{Enchantment, EnchantmentAttributeEffect};

struct Entry {
    enchantment_id: u8,
    attributes: &'static [EnchantmentAttributeEffect],
}

static ACTIVE: AtomicBool = AtomicBool::new(false);
static TABLE: AtomicPtr<Vec<Entry>> = AtomicPtr::new(std::ptr::null_mut());

/// Replaces the overlay: `(enchantment id, attributes effects)`.
pub fn install(entries: Vec<(u8, Vec<EnchantmentAttributeEffect>)>) {
    let table: Vec<Entry> = entries
        .into_iter()
        .map(|(enchantment_id, attributes)| Entry {
            enchantment_id,
            attributes: Vec::leak(attributes),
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
pub fn attribute_effects(
    enchantment: &'static Enchantment,
) -> &'static [EnchantmentAttributeEffect] {
    entry(enchantment).map_or(enchantment.effects.attributes, |e| e.attributes)
}

// ---------------------------------------------------------------------------------------------------------------
// Data pack enchantments with ids the build does not have (D105): they get internal ids after the built-in ones, can sit
// on item stacks (`EnchantmentsImpl` holds `&'static Enchantment`) and have the network id vanilla gives them: the index
// in the `minecraft:enchantment` registry the clients were sent (a pack entry sorts in among the built-in ones, so the
// built-in network ids shift too).
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

struct Registry {
    /// Full ids of the pack enchantments, in internal id order (`id = BUILT_IN + index`).
    declared: Vec<String>,
    /// The built `Enchantment`s (empty between `declare` and `install`).
    extras: Vec<&'static Enchantment>,
    /// The registry sync order: `network_order[network id]`.
    network_order: Vec<&'static Enchantment>,
    network_of: HashMap<u8, u32>,
    by_name: HashMap<String, &'static Enchantment>,
}

static REGISTRY: RwLock<Option<Arc<Registry>>> = RwLock::new(None);
static EXTRAS_ACTIVE: AtomicBool = AtomicBool::new(false);

fn registry() -> Option<Arc<Registry>> {
    if !EXTRAS_ACTIVE.load(Ordering::Acquire) {
        return None;
    }
    REGISTRY
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

fn built_in_count() -> usize {
    Enchantment::ALL.len()
}

/// Phase 1 of a data pack load: reserves the internal ids of the pack enchantments (full ids, deterministic order) so
/// that tags and exclusive sets can name them before the enchantments themselves are built. Clears the earlier pack
/// enchantments. Returns the id of each name.
pub fn declare(mut names: Vec<String>) -> Vec<u8> {
    names.sort();
    names.dedup();
    let capacity = usize::from(u8::MAX) + 1 - built_in_count();
    names.truncate(capacity);
    let ids = (0..names.len())
        .map(|i| (built_in_count() + i) as u8)
        .collect();
    let active = !names.is_empty();
    *REGISTRY
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = active.then(|| {
        Arc::new(Registry {
            declared: names,
            extras: Vec::new(),
            network_order: Vec::new(),
            network_of: HashMap::new(),
            by_name: HashMap::new(),
        })
    });
    EXTRAS_ACTIVE.store(active, Ordering::Release);
    ids
}

/// The internal id a declared pack enchantment (full id) was given.
#[must_use]
pub fn declared_id(name: &str) -> Option<u8> {
    let registry = registry()?;
    registry
        .declared
        .iter()
        .position(|n| n == name)
        .map(|i| (built_in_count() + i) as u8)
}

/// Phase 2: the built pack enchantments (one per declared name, in `declare` order) and the order of the registry the
/// clients get, as full ids (built-in and pack entries).
pub fn install_extras(extras: Vec<Enchantment>, registry_order: &[String]) {
    let Some(current) = registry() else {
        return;
    };
    let extras: Vec<&'static Enchantment> = extras
        .into_iter()
        .map(|e| &*Box::leak(Box::new(e)))
        .collect();
    let mut by_name = HashMap::new();
    for e in &extras {
        by_name.insert(e.name.to_owned(), *e);
    }
    let mut network_order: Vec<&'static Enchantment> = Vec::new();
    for id in registry_order {
        let found = if let Some(bare) = id.strip_prefix("minecraft:") {
            Enchantment::from_name(bare)
        } else {
            by_name.get(id.as_str()).copied()
        };
        if let Some(e) = found {
            network_order.push(e);
        }
    }
    let network_of = network_order
        .iter()
        .enumerate()
        .map(|(i, e)| (e.id, i as u32))
        .collect();
    *REGISTRY
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Arc::new(Registry {
        declared: current.declared.clone(),
        extras,
        network_order,
        network_of,
        by_name,
    }));
}

/// An enchantment by name: `minecraft:` ones with or without the prefix, pack ones with their full id.
#[must_use]
pub fn lookup(name: &str) -> Option<&'static Enchantment> {
    if let Some(found) = Enchantment::from_name(name) {
        return Some(found);
    }
    registry()?.by_name.get(name).copied()
}

/// An enchantment by internal id (built-in ones, then the pack ones).
#[must_use]
pub fn from_internal_id(id: u8) -> Option<&'static Enchantment> {
    if usize::from(id) < built_in_count() {
        return Enchantment::from_id(id);
    }
    registry()?
        .extras
        .get(usize::from(id) - built_in_count())
        .copied()
}

/// Every enchantment: the built-in ones, then the pack ones.
#[must_use]
pub fn all() -> Vec<&'static Enchantment> {
    let mut all: Vec<&'static Enchantment> = Enchantment::ALL.to_vec();
    if let Some(registry) = registry() {
        all.extend(registry.extras.iter().copied());
    }
    all
}

/// The id a client knows the enchantment by (vanilla `Registry.getId`): its index in the registry data it was sent.
#[must_use]
pub fn network_id(enchantment: &Enchantment) -> u32 {
    if let Some(registry) = registry()
        && let Some(id) = registry.network_of.get(&enchantment.id)
    {
        return *id;
    }
    u32::from(enchantment.id)
}

/// The enchantment a client id names.
#[must_use]
pub fn from_network_id(id: u32) -> Option<&'static Enchantment> {
    if let Some(registry) = registry()
        && !registry.network_order.is_empty()
    {
        return registry.network_order.get(id as usize).copied();
    }
    u8::try_from(id).ok().and_then(Enchantment::from_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pack_enchantment_gets_the_next_id_and_shifts_the_network_ids_after_it() {
        let ids = declare(vec!["custom:aardvark".to_owned()]);
        assert_eq!(ids, vec![Enchantment::ALL.len() as u8]);
        assert_eq!(declared_id("custom:aardvark"), Some(ids[0]));

        let base = &Enchantment::SOUL_SPEED;
        let extra = Enchantment {
            id: ids[0],
            name: "custom:aardvark",
            registry_key: "custom:aardvark",
            description: base.description,
            anvil_cost: base.anvil_cost,
            supported_items: base.supported_items,
            primary_items: base.primary_items,
            exclusive_set: base.exclusive_set,
            max_level: base.max_level,
            slots: base.slots,
            weight: base.weight,
            min_cost: base.min_cost,
            max_cost: base.max_cost,
            effects: base.effects.clone(),
        };
        // vanilla sorts a registry by path: `aardvark` goes before `aqua_affinity`
        let mut order: Vec<String> = Enchantment::ALL
            .iter()
            .map(|e| {
                format!(
                    "minecraft:{}",
                    e.name.strip_prefix("minecraft:").unwrap_or(e.name)
                )
            })
            .collect();
        order.insert(0, "custom:aardvark".to_owned());
        install_extras(vec![extra], &order);

        let aardvark = lookup("custom:aardvark").unwrap();
        assert_eq!(network_id(aardvark), 0);
        assert_eq!(network_id(&Enchantment::AQUA_AFFINITY), 1);
        assert_eq!(from_network_id(0).unwrap().name, "custom:aardvark");
        assert_eq!(
            from_network_id(1).unwrap().name,
            Enchantment::AQUA_AFFINITY.name
        );
        assert_eq!(from_internal_id(ids[0]).unwrap().name, "custom:aardvark");
        assert_eq!(all().len(), Enchantment::ALL.len() + 1);

        declare(Vec::new());
        assert_eq!(
            network_id(&Enchantment::AQUA_AFFINITY),
            u32::from(Enchantment::AQUA_AFFINITY.id)
        );
        assert!(lookup("custom:aardvark").is_none());
    }
}
