#![deny(clippy::unwrap_used)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]
#![allow(clippy::significant_drop_in_scrutinee)]
// Not warn event sending macros
#![allow(unused_labels, deprecated)]

use std::{any::Any, path::Path, sync::Arc, time::Duration};

use pumpkin_core::server::Server;
use pumpkin_wasm_host_common::{
    concurrent_store::{LegacySyncReentry, TokioSpawner},
    plugin::WasmPlugin,
    scheduler::TaskScheduler,
    signature::is_wasm_signed,
};
use runtime::PluginRuntime;
use tracing::warn;

use pumpkin_core::plugin::{
    Context, Plugin, PluginFuture,
    loader::{LoaderError, PluginLoadFuture, PluginLoader, PluginUnloadFuture},
};

mod runtime;
mod scheduler;

/// The plugin handed to the plugin manager for a loaded wasm plugin.
struct WasmPluginHandle(Arc<WasmPlugin>);

impl Plugin for WasmPluginHandle {
    fn on_load(&self, context: Arc<Context>) -> PluginFuture<'_, Result<(), String>> {
        Box::pin(async move {
            runtime::on_load(&self.0, context)
                .await
                .map_err(|err| err.to_string())
                .flatten()
        })
    }

    fn on_unload(&self, context: Arc<Context>) -> PluginFuture<'_, Result<(), String>> {
        Box::pin(async move {
            // Done first and on its own: a plugin whose store has failed cannot run its
            // unload code, and its scheduled tasks must still stop.
            self.0.task_scheduler.disable_plugin(&self.0);
            runtime::on_unload(&self.0, context)
                .await
                .map_err(|err| err.to_string())
                .flatten()
        })
    }

    fn on_ipc_message(
        &self,
        sender: &str,
        message: &[u8],
    ) -> PluginFuture<'_, Result<Vec<u8>, String>> {
        let sender_own = sender.to_owned();
        let message_own = message.to_owned();
        Box::pin(async move {
            runtime::handle_ipc_message(&self.0, &sender_own, &message_own)
                .await
                .map_err(|err| err.to_string())
                .flatten()
        })
    }
}

/// Memory a plugin may use during start-up when no plugin memory limit is configured.
const DEFAULT_START_UP_MEMORY_MB: u64 = 1024;

pub struct WasmPluginLoader {
    verify_signatures: bool,
    /// Hex-encoded Ed25519 public keys whose signatures the server accepts.
    trusted_keys: Vec<String>,
    /// How long one call into a plugin may run; `None` for no limit.
    max_call_time: Option<Duration>,
    /// The most megabytes one linear memory of a plugin may grow to before it is approved.
    start_up_memory_mb: u64,
    legacy_sync_reentry: LegacySyncReentry,
    task_scheduler: Arc<TaskScheduler>,
}

impl WasmPluginLoader {
    /// `trusted_keys` holds the hex-encoded Ed25519 public keys a plugin signature is checked
    /// against. A plugin signed with any other key counts as unsigned.
    #[must_use]
    pub fn new(verify_signatures: bool, trusted_keys: Vec<String>) -> Self {
        if !verify_signatures {
            warn!(
                "Plugin signature verification is disabled. Only do this if you fully trust your plugins and their sources, because unsigned or tampered WASM plugins will be loaded without verification."
            );
        }
        Self {
            verify_signatures,
            trusted_keys,
            max_call_time: None,
            start_up_memory_mb: DEFAULT_START_UP_MEMORY_MB,
            legacy_sync_reentry: LegacySyncReentry::new(),
            task_scheduler: Arc::new(TaskScheduler::new()),
        }
    }

    /// Sets the memory a plugin may use while it is instantiated and asked for its metadata,
    /// which happens before the server knows the plugin's name and its own memory limit.
    /// Pass the largest configured plugin memory limit; `None` keeps the default.
    #[must_use]
    pub fn with_start_up_memory_mb(mut self, megabytes: Option<u64>) -> Self {
        self.start_up_memory_mb = megabytes.unwrap_or(DEFAULT_START_UP_MEMORY_MB);
        self
    }

    /// Limits how long one call into a plugin may run. A plugin whose call runs longer is
    /// stopped and unloaded. Zero means no limit.
    #[must_use]
    pub fn with_max_call_time(mut self, max_call_time: Duration) -> Self {
        self.max_call_time = (!max_call_time.is_zero()).then_some(max_call_time);
        self
    }
}

impl PluginLoader for WasmPluginLoader {
    fn load<'a>(&'a self, path: &'a Path) -> PluginLoadFuture<'a> {
        Box::pin(async {
            let path = path.to_owned();

            let spawner = Arc::new(TokioSpawner::new(tokio::runtime::Handle::current()));
            let runtime = PluginRuntime::new(
                &path,
                self.legacy_sync_reentry.clone(),
                Arc::clone(&self.task_scheduler),
                spawner,
                self.max_call_time,
                usize::try_from(self.start_up_memory_mb)
                    .unwrap_or(usize::MAX)
                    .saturating_mul(1024 * 1024),
            )
            .map_err(|error| LoaderError::WasmInitializationError(Box::new(error)))?;
            let (plugin, metadata) = runtime
                .init_plugin(&path, self.verify_signatures, &self.trusted_keys)
                .await
                .map_err(|error| LoaderError::WasmInitializationError(Box::new(error)))?;

            let language = plugin
                .binding_language
                .clone()
                .unwrap_or_else(|| "wasm".to_string());

            Ok((
                Arc::new(WasmPluginHandle(plugin)) as Arc<dyn Plugin>,
                metadata,
                Box::new(language) as Box<dyn Any + Send + Sync>,
            ))
        })
    }

    fn can_load(&self, path: &Path) -> bool {
        let ext = path.extension().unwrap_or_default();

        ext.eq_ignore_ascii_case("wasm")
    }

    fn unload(&self, _data: Box<dyn Any + Send + Sync>) -> PluginUnloadFuture<'_> {
        Box::pin(async { Ok(()) })
    }

    fn can_unload(&self) -> bool {
        true
    }

    fn is_signed(&self, path: &Path) -> bool {
        let wasm_bytes = std::fs::read(path).unwrap_or_default();
        is_wasm_signed(&wasm_bytes, &self.trusted_keys)
    }

    fn on_tick(&self, server: &Arc<Server>) {
        scheduler::tick(&self.task_scheduler, server);
    }

    fn binding_language(&self, data: &(dyn Any + Send + Sync)) -> Option<String> {
        data.downcast_ref::<String>().cloned()
    }
}
