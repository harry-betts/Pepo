//! Parse-time existence checks of registry ids.
//!
//! Vanilla's `ResourceArgument` and `ResourceOrIdArgument` reject an unknown id while the command is parsed, not when
//! it runs. The command crate has no view of the data the server holds (data packs, recipes), so the server installs one
//! lookup.

use std::sync::OnceLock;

/// `Some(true)` when `registry` holds `id` (as `namespace:path`), `Some(false)` when it does not, `None` when the
/// registry is not one the lookup knows (nothing is rejected then).
pub type ResourceLookup = fn(registry: &str, id: &str) -> Option<bool>;

static LOOKUP: OnceLock<ResourceLookup> = OnceLock::new();

/// Installs the lookup (the first call wins).
pub fn set_resource_lookup(lookup: ResourceLookup) {
    let _ = LOOKUP.set(lookup);
}

/// `false` only when the lookup knows the registry and it does not hold `id`.
#[must_use]
pub fn resource_known(registry: &str, id: &str) -> bool {
    LOOKUP
        .get()
        .and_then(|lookup| lookup(registry, id))
        .unwrap_or(true)
}
