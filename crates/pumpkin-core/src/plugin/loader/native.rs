use std::{
    any::Any,
    sync::{Arc, LazyLock},
};

use libloading::Library;

use crate::plugin::{
    PLUGIN_API_VERSION,
    cache::calculate_hash_for_bytes,
    loader::{PluginLoadFuture, PluginUnloadFuture},
};

use super::{LoaderError, Path, Plugin, PluginLoader, PluginMetadata};

pub struct NativePluginLoader;

/// Decides whether the native plugin file at `path` may be opened, without opening it.
///
/// `allowed_digests` holds hex SHA-256 digests; when it is not empty the file's digest has to
/// be one of them.
///
/// # Errors
/// Returns why the file is refused.
pub fn check_native_plugin(
    path: &Path,
    allow_native: bool,
    allowed_digests: &[String],
) -> Result<(), String> {
    if !allow_native {
        return Err("native plugins are turned off (plugins.allow_native)".to_string());
    }
    if allowed_digests.is_empty() {
        return Ok(());
    }
    let bytes = std::fs::read(path).map_err(|error| format!("it cannot be read: {error}"))?;
    let digest = calculate_hash_for_bytes(&bytes);
    if allowed_digests
        .iter()
        .any(|allowed| allowed.trim().eq_ignore_ascii_case(&digest))
    {
        Ok(())
    } else {
        Err(format!(
            "its SHA-256 digest {digest} is not listed in plugins.native_sha256"
        ))
    }
}

impl PluginLoader for NativePluginLoader {
    fn load<'a>(&'a self, path: &'a Path) -> PluginLoadFuture<'a> {
        Box::pin(async {
            let path = path.to_owned();

            // SAFETY: Loading dynamic library from path configured by server administrator.
            let library = unsafe { Library::new(&path) }
                .map_err(|e| LoaderError::LibraryLoad(e.to_string()))?;

            // Ensure this plugin was built against a compatible Pumpkin plugin API version
            // SAFETY: `PUMPKIN_API_VERSION` is an exported `u32` constant symbol created by `#[plugin_impl]`.
            let plugin_api_version = unsafe {
                match library.get::<*const u32>(b"PUMPKIN_API_VERSION") {
                    Ok(symbol) => **symbol,
                    Err(_) => return Err(LoaderError::ApiVersionMissing),
                }
            };

            if plugin_api_version != PLUGIN_API_VERSION {
                return Err(LoaderError::ApiVersionMismatch {
                    plugin_version: plugin_api_version,
                    server_version: PLUGIN_API_VERSION,
                });
            }

            // 2. Extract Metadata (METADATA)
            // `#[plugin_impl]` exports this as a `LazyLock`, since `PluginMetadata`
            // owns its strings and can't be built in a const.
            // SAFETY: `METADATA` is an exported `LazyLock<PluginMetadata>` symbol created by `#[plugin_impl]`.
            let metadata = unsafe {
                let metadata = library
                    .get::<*const LazyLock<PluginMetadata>>(b"METADATA")
                    .map_err(|_| LoaderError::MetadataMissing)?;
                (**metadata).clone()
            };

            // 3. Extract Plugin Factory (plugin)
            // SAFETY: `plugin` is an exported constructor function symbol with signature `fn() -> Box<dyn Plugin>` created by `#[plugin_impl]`.
            let plugin_factory = unsafe {
                library
                    .get::<fn() -> Box<dyn Plugin>>(b"plugin")
                    .map_err(|_| LoaderError::EntrypointMissing)?
            };

            Ok((
                Arc::from(plugin_factory()),
                metadata,
                Box::new(library) as Box<dyn Any + Send + Sync>,
            ))
        })
    }

    fn can_load(&self, path: &Path) -> bool {
        let ext = path.extension().unwrap_or_default();

        if cfg!(target_os = "windows") {
            ext.eq_ignore_ascii_case("dll")
        } else if cfg!(target_os = "macos") {
            ext.eq_ignore_ascii_case("dylib")
        } else {
            ext.eq_ignore_ascii_case("so")
        }
    }

    fn unload(&self, data: Box<dyn Any + Send + Sync>) -> PluginUnloadFuture<'_> {
        Box::pin(async {
            data.downcast::<Library>()
                .map_or(Err(LoaderError::InvalidLoaderData), |library| {
                    drop(library);
                    Ok(())
                })
        })
    }

    /// Windows specific issue: Windows locks DLLs, so we must indicate they cannot be unloaded.
    fn can_unload(&self) -> bool {
        !cfg!(target_os = "windows")
    }

    fn binding_language(&self, _data: &(dyn Any + Send + Sync)) -> Option<String> {
        Some("native".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::check_native_plugin;
    use crate::plugin::cache::calculate_hash_for_bytes;

    #[test]
    fn native_plugin_needs_the_switch_and_a_listed_digest() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("plugin.so");
        std::fs::write(&path, b"library bytes").unwrap();
        let digest = calculate_hash_for_bytes(b"library bytes");
        let other = calculate_hash_for_bytes(b"other bytes");

        assert!(check_native_plugin(&path, false, &[]).is_err());
        assert!(check_native_plugin(&path, false, std::slice::from_ref(&digest)).is_err());
        assert!(check_native_plugin(&path, true, &[]).is_ok());
        assert!(check_native_plugin(&path, true, &[other.clone(), digest.to_uppercase()]).is_ok());

        let refusal = check_native_plugin(&path, true, &[other]).unwrap_err();
        assert!(refusal.contains(&digest), "{refusal}");
    }
}
