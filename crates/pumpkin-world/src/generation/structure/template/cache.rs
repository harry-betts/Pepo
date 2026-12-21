//! Template caching for embedded structure templates.
//!
//! This module provides a lazy-loading cache for structure templates that are
//! embedded in the binary at compile time using `include_bytes!`.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use dashmap::DashMap;

use super::{StructureTemplate, structure_template::TemplateError};

/// Vanilla's implicit namespace.
const DEFAULT_NAMESPACE: &str = "minecraft";

/// Canonicalizes a resource id to fully-qualified `namespace:path` form.
///
/// A bare `foo` becomes `minecraft:foo`, matching vanilla resolution.
fn canonicalize(name: &str) -> String {
    if name.contains(':') {
        name.to_owned()
    } else {
        format!("{DEFAULT_NAMESPACE}:{name}")
    }
}

/// A cache for loaded structure templates.
///
/// Templates are loaded lazily on first access and stored for reuse.
/// Keys are fully-qualified resource ids, so `foo` and `minecraft:foo`
/// share a single entry.
/// The cache is thread-safe and can be accessed from multiple threads.
pub struct TemplateCache {
    cache: DashMap<String, CachedTemplate>,
    clock: AtomicU64,
    dynamic_templates: DashMap<String, Arc<[u8]>>,
}

struct CachedTemplate {
    template: Arc<StructureTemplate>,
    bytes: usize,
    last_used: AtomicU64,
}

/// Approximate heap size at which unused templates start being evicted. A parsed template costs
/// roughly 200 bytes per block (the `palettes` view plus the flat `blocks` view), and the full set of
/// vanilla templates is far larger than any one area needs, so keeping all of them forever dominated
/// the server's steady-state memory. An evicted template is re-parsed from the embedded data on its
/// next use; pieces being placed hold their own `Arc`.
const CACHE_BUDGET_BYTES: usize = 12 << 20;

fn approx_bytes(template: &StructureTemplate) -> usize {
    template.blocks.len() * 64
        + template
            .palettes
            .iter()
            .map(|p| p.blocks().len() * 130)
            .sum::<usize>()
        + template.palette.len() * 64
}

impl Default for TemplateCache {
    fn default() -> Self {
        Self::new()
    }
}

impl TemplateCache {
    /// Creates a new empty template cache.
    #[must_use]
    pub fn new() -> Self {
        Self {
            cache: DashMap::new(),
            clock: AtomicU64::new(0),
            dynamic_templates: DashMap::new(),
        }
    }

    /// Registers raw template NBT bytes from a dynamic datapack.
    pub fn register_template(&self, name: &str, bytes: Arc<[u8]>) {
        let key = canonicalize(name);
        self.dynamic_templates.insert(key.clone(), bytes);
        self.cache.remove(&key);
    }

    /// Removes a dynamically registered or cached template by name.
    pub fn remove_dynamic(&self, name: &str) {
        let key = canonicalize(name);
        self.dynamic_templates.remove(&key);
        self.cache.remove(&key);
    }

    /// Returns whether a dynamic template is currently registered for `name`.
    #[must_use]
    pub fn has_dynamic(&self, name: &str) -> bool {
        let key = canonicalize(name);
        self.dynamic_templates.contains_key(&key)
    }

    /// Clears all dynamically registered templates (e.g. during datapack reload).
    pub fn clear_dynamic(&self) {
        self.dynamic_templates.clear();
        self.cache.clear();
    }

    /// Gets a template by `name`, loading it from embedded resources if not cached.
    ///
    /// `name` may be bare (`foo`) or namespaced (`minecraft:foo`, `pumpkin:foo`).
    ///
    /// Returns the loaded template wrapped in an `Arc`, or `None` if the template
    /// doesn't exist or failed to load.
    pub fn get(&self, name: &str) -> Option<Arc<StructureTemplate>> {
        match self.get_or_error(name) {
            Ok(template) => Some(template),
            Err(TemplateError::MissingField("template file not found")) => None,
            Err(e) => {
                tracing::error!("Failed to load template '{}': {}", name, e);
                None
            }
        }
    }

    /// Gets a template by name, returning an error if loading fails.
    ///
    /// # Errors
    ///
    /// Returns an error if the template doesn't exist or fails to parse.
    pub fn get_or_error(&self, name: &str) -> Result<Arc<StructureTemplate>, TemplateError> {
        let key = canonicalize(name);

        // Check cache first
        if let Some(entry) = self.cache.get(&key) {
            entry.last_used.store(
                self.clock.fetch_add(1, Ordering::Relaxed),
                Ordering::Relaxed,
            );
            return Ok(Arc::clone(&entry.template));
        }

        let mut template = if let Some(bytes) = self.dynamic_templates.get(&key) {
            StructureTemplate::from_nbt_bytes(&bytes)?
        } else if let Some(static_template) =
            pumpkin_data::structure_template::get_structure_template(&key)
        {
            StructureTemplate::from_static(static_template)?
        } else {
            return Err(TemplateError::MissingField("template file not found"));
        };
        template.name = Some(key.clone());

        let arc = Arc::new(template);
        self.cache.insert(
            key.clone(),
            CachedTemplate {
                template: Arc::clone(&arc),
                bytes: approx_bytes(&arc),
                last_used: AtomicU64::new(self.clock.fetch_add(1, Ordering::Relaxed)),
            },
        );
        self.evict_over_budget(&key);
        Ok(arc)
    }

    /// Drops the least recently used templates until the cache fits its budget (never `keep`).
    fn evict_over_budget(&self, keep: &str) {
        let mut total: usize = self.cache.iter().map(|e| e.bytes).sum();
        while total > CACHE_BUDGET_BYTES {
            let victim = self
                .cache
                .iter()
                .filter(|e| e.key() != keep)
                .min_by_key(|e| e.last_used.load(Ordering::Relaxed))
                .map(|e| e.key().clone());
            let Some(victim) = victim else { break };
            if let Some((_, removed)) = self.cache.remove(&victim) {
                total = total.saturating_sub(removed.bytes);
            }
        }
    }

    /// Preloads a list of templates into the cache.
    ///
    /// This can be useful during server startup to avoid loading delays
    /// during gameplay.
    pub fn preload(&self, names: &[&str]) {
        for name in names {
            if let Err(e) = self.get_or_error(name) {
                tracing::warn!("Failed to preload template '{}': {}", name, e);
            }
        }
    }

    /// Returns the number of cached templates.
    #[must_use]
    pub fn len(&self) -> usize {
        self.cache.len()
    }

    /// Returns whether the cache is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.cache.is_empty()
    }

    /// Clears all cached templates.
    pub fn clear(&self) {
        self.cache.clear();
    }
}

/// Global template cache instance.
///
/// This provides a singleton cache that can be used throughout the codebase
/// without needing to pass around a cache reference.
static GLOBAL_CACHE: std::sync::LazyLock<TemplateCache> =
    std::sync::LazyLock::new(TemplateCache::new);

/// Gets the global template cache.
#[must_use]
pub fn global_cache() -> &'static TemplateCache {
    &GLOBAL_CACHE
}

/// Gets a template by `name` from the global cache.
///
/// Returns the loaded template wrapped in an `Arc`, or `None` if not found.
#[must_use]
pub fn get_template(name: &str) -> Option<Arc<StructureTemplate>> {
    global_cache().get(name)
}

/// Returns a list of all available template names that can be loaded.
///
/// These are derived from the embedded structure files at compile time.
/// Names are fully qualified (e.g. `minecraft:village/plains/houses/...`).
/// Useful for tab-completion in commands.
#[must_use]
pub const fn all_template_names() -> &'static [&'static str] {
    pumpkin_data::structure_template::all_template_names()
}

/// Returns a list of all available structure names for `/place structure` tab-completion.
#[must_use]
pub const fn all_structure_names() -> &'static [&'static str] {
    pumpkin_data::structures::StructureKeys::all_names()
}

/// Returns a list of all available pool names for `/place jigsaw` tab-completion.
#[must_use]
pub const fn all_pool_names() -> &'static [&'static str] {
    pumpkin_data::template_pool::StaticTemplatePool::all_names()
}

#[must_use]
pub const fn all_embedded_datapack_names() -> &'static [&'static str] {
    pumpkin_data::structure_template::all_embedded_datapack_names()
}
