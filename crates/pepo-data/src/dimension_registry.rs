//! Data-pack dimensions (vanilla `LevelStem` entries of `data/<ns>/dimension/*.json`) registered at startup.
//!
//! A registered [`Dimension`] carries the data of its dimension type with `id` set to the type's network id and
//! `minecraft_name` set to the dimension key, like the built-in constants. [`Dimension::from_name`] falls back to
//! this list, so every lookup by key also finds the data-pack dimensions.

use std::sync::RwLock;

use crate::dimension::Dimension;

static CUSTOM_DIMENSIONS: RwLock<Vec<&'static Dimension>> = RwLock::new(Vec::new());

/// Registers a data-pack dimension and returns its `'static` entry. A key that is already registered keeps its first
/// entry (data-pack dimensions are loaded once, at startup, like vanilla's worldgen registries).
pub fn register_custom_dimension(dimension: Dimension) -> &'static Dimension {
    let mut guard = CUSTOM_DIMENSIONS
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(existing) = guard
        .iter()
        .find(|d| d.minecraft_name == dimension.minecraft_name)
    {
        return existing;
    }
    let leaked: &'static Dimension = Box::leak(Box::new(dimension));
    guard.push(leaked);
    leaked
}

/// The registered data-pack dimension with this key.
#[must_use]
pub fn custom_dimension(name: &str) -> Option<&'static Dimension> {
    CUSTOM_DIMENSIONS
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .iter()
        .find(|d| d.minecraft_name == name)
        .copied()
}

/// All registered data-pack dimensions, in registration order.
#[must_use]
pub fn custom_dimensions() -> Vec<&'static Dimension> {
    CUSTOM_DIMENSIONS
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}
