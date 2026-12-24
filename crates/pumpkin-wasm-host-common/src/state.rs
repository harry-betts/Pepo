use std::{
    future::Future,
    net::IpAddr,
    sync::{Arc, Weak},
};

use wasmtime::component::{Resource, ResourceTable};
use wasmtime_wasi::{WasiCtx, WasiCtxBuilder, WasiCtxView, WasiView};
use wasmtime_wasi_http::{
    RequestOptions, WasiBody, WasiHttpCtx, WasiHttpCtxView, WasiHttpHooks, WasiHttpView,
};

use crate::plugin::WasmPlugin;
use pumpkin_config::plugins::PluginOverride;
use pumpkin_core::{entity::player::Player, server::Server, world::World};

pub struct WasmCommand {
    pub names: Vec<String>,
    pub builder: pumpkin_core::command::argument_builder::CommandArgumentBuilder,
}

impl WasmCommand {
    #[must_use]
    pub fn new(names: Vec<String>, description: String) -> Self {
        let primary = names.first().cloned().unwrap_or_default();
        let builder = pumpkin_core::command::argument_builder::command(primary, description);
        Self { names, builder }
    }

    #[must_use]
    pub fn then(mut self, child: WasmCommandNode) -> Self {
        use pumpkin_core::command::argument_builder::ArgumentBuilder;
        self.builder = self.builder.then(child.into_detached_node());
        self
    }

    #[must_use]
    pub fn executes(
        mut self,
        executor: impl pumpkin_core::command::node::CommandExecutor + 'static,
    ) -> Self {
        use pumpkin_core::command::argument_builder::ArgumentBuilder;
        self.builder = self.builder.executes(executor);
        self
    }
}

pub enum WasmCommandNode {
    Literal(pumpkin_core::command::argument_builder::LiteralArgumentBuilder),
    Argument(pumpkin_core::command::argument_builder::RequiredArgumentBuilder),
}

impl WasmCommandNode {
    #[must_use]
    pub fn then(self, child: Self) -> Self {
        use pumpkin_core::command::argument_builder::ArgumentBuilder;
        match self {
            Self::Literal(b) => Self::Literal(b.then(child.into_detached_node())),
            Self::Argument(b) => Self::Argument(b.then(child.into_detached_node())),
        }
    }

    #[must_use]
    pub fn executes(
        self,
        executor: impl pumpkin_core::command::node::CommandExecutor + 'static,
    ) -> Self {
        use pumpkin_core::command::argument_builder::ArgumentBuilder;
        match self {
            Self::Literal(b) => Self::Literal(b.executes(executor)),
            Self::Argument(b) => Self::Argument(b.executes(executor)),
        }
    }

    #[must_use]
    pub fn suggests(
        self,
        provider: impl pumpkin_core::command::suggestion::provider::SuggestionProvider + 'static,
    ) -> Self {
        match self {
            Self::Literal(b) => Self::Literal(b),
            Self::Argument(b) => Self::Argument(b.suggests(provider)),
        }
    }

    #[must_use]
    pub fn into_detached_node(self) -> pumpkin_core::command::node::detached::DetachedNode {
        use pumpkin_core::command::argument_builder::ArgumentBuilder;
        match self {
            Self::Literal(b) => {
                pumpkin_core::command::node::detached::DetachedNode::Literal(b.build())
            }
            Self::Argument(b) => {
                pumpkin_core::command::node::detached::DetachedNode::Argument(b.build())
            }
        }
    }
}

#[derive(Clone)]
pub enum ScoreboardProvider {
    World(Arc<World>),
    Player(Arc<Player>),
}

#[derive(Clone)]
pub enum InventoryProvider {
    Generic(Arc<dyn pumpkin_inventory::Inventory>),
    PlayerMain(Arc<Player>),
    PlayerEnderChest(Arc<Player>),
}

#[derive(Clone)]
pub struct ContainerBlockEntity {
    pub provider: Arc<dyn pumpkin_core::block::entities::BlockEntity>,
    pub inventory: Arc<dyn pumpkin_inventory::Inventory>,
}

#[derive(Clone)]
pub struct ChunkBuffer {
    pub x: i32,
    pub z: i32,
    pub min_y: i32,
    pub height: u32,
    pub proto_chunk: Arc<std::sync::Mutex<pumpkin_world::ProtoChunk>>,
}

pub struct PluginHostState {
    pub wasi_ctx: WasiCtx,
    pub wasi_http_ctx: WasiHttpCtx,
    pub wasi_http_hooks: PluginHttpHooks,
    pub resource_table: ResourceTable,
    pub limits: wasmtime::StoreLimits,
    pub plugin: Option<Weak<WasmPlugin>>,
    pub server: Option<Arc<Server>>,
    pub permissions: Vec<String>,
    pub name: Option<String>,
    pub marketplace_metadata: Option<crate::signature::PumpkinMetadata>,
}

impl Default for PluginHostState {
    fn default() -> Self {
        Self::new()
    }
}

impl PluginHostState {
    #[must_use]
    pub fn new() -> Self {
        let resource_table = ResourceTable::new();
        Self {
            wasi_ctx: WasiCtxBuilder::new()
                .inherit_stdout() // allow messages & errors to be printed
                .inherit_stderr() // before `on_load`, e.g. during metadata retrieval
                .build(),
            wasi_http_ctx: WasiHttpCtx::new(),
            wasi_http_hooks: PluginHttpHooks::new(),
            resource_table,
            limits: wasmtime::StoreLimitsBuilder::new().build(),
            plugin: None,
            server: None,
            permissions: Vec::new(),
            name: None,
            marketplace_metadata: None,
        }
    }

    /// Why the plugin may not do `action`, when it does not hold `permission`. The refusal is
    /// also logged, so the server owner sees which permission the plugin is missing.
    #[must_use]
    pub fn permission_denial(&self, permission: &str, action: &str) -> Option<String> {
        if self.permissions.iter().any(|held| held == permission) {
            return None;
        }
        let denial = format!(
            "plugin \"{}\" may not {action}: it does not hold the permission {permission}",
            self.name.as_deref().unwrap_or("<not loaded>")
        );
        tracing::warn!("Refused: {denial}");
        Some(denial)
    }

    /// get a **borrowed** (or **owned**) [`Resource`]'s value from the resource table
    pub fn get<T: FromResource>(&self, res: &Resource<T>) -> wasmtime::Result<&T::Internal> {
        Ok(self.resource_table.get(&Resource::new_borrow(res.rep()))?)
    }

    pub fn get_mut<T: FromResource>(
        &mut self,
        res: &Resource<T>,
    ) -> wasmtime::Result<&mut T::Internal> {
        Ok(self
            .resource_table
            .get_mut(&Resource::new_borrow(res.rep()))?)
    }

    /// always returns an owned [`Resource`]
    pub fn add<T: FromResource>(&mut self, item: T::Internal) -> wasmtime::Result<Resource<T>> {
        Ok(Resource::new_own(self.resource_table.push(item)?.rep()))
    }

    /// take the value of an **owned** [`Resource`] from the resource table
    #[expect(
        clippy::needless_pass_by_value,
        reason = "Our 'cloning' then deletion of the handle wouldn't be sound if it still exists"
    )]
    pub fn take<T: FromResource>(&mut self, res: Resource<T>) -> wasmtime::Result<T::Internal> {
        debug_assert!(res.owned());
        Ok(self.resource_table.delete(Resource::new_own(res.rep()))?)
    }

    /// requires an **owned** [`Resource`]
    pub fn drop<T: FromResource>(&mut self, res: Resource<T>) -> wasmtime::Result<()> {
        self.take(res)?;
        Ok(())
    }

    pub fn discard<T: FromResource>(&mut self, res: Resource<T>) {
        let _ = self.drop(res);
    }

    pub fn discard_to_be_removed<T: FromResource>(&mut self, res: &Resource<T>) {
        assert!(res.owned());
        let _ = self
            .resource_table
            .delete::<T::Internal>(Resource::new_own(res.rep()));
    }
}

/// Prefix of the permissions that guard the server's own functions.
const SERVER_PERMISSION_PREFIX: &str = "server.";

/// The permissions a plugin holds: the ones it declares, plus the `server.*` ones the server
/// owner lists for it by name, without any that are blocked.
#[must_use]
pub fn granted_permissions(
    declared: &[String],
    blocked: &[String],
    plugin_override: Option<&PluginOverride>,
) -> Vec<String> {
    let listed = plugin_override
        .map_or(&[][..], |plugin| &plugin.allowed_permissions[..])
        .iter()
        .filter(|permission| permission.starts_with(SERVER_PERMISSION_PREFIX));
    let mut granted: Vec<String> = Vec::new();
    for permission in declared.iter().chain(listed) {
        let is_blocked = blocked.contains(permission)
            || plugin_override
                .is_some_and(|plugin| plugin.blocked_permissions.contains(permission));
        if !is_blocked && !granted.contains(permission) {
            granted.push(permission.clone());
        }
    }
    granted
}

/// The slot a plugin named, when the inventory it is meant for has one with that number.
#[must_use]
pub fn checked_slot(slot: u32, size: usize) -> Option<usize> {
    usize::try_from(slot).ok().filter(|slot| *slot < size)
}

/// The position inside its chunk column of block coordinates a plugin gave. Coordinates
/// outside 0 to 15 wrap around, so world coordinates name the same block.
#[must_use]
pub const fn chunk_local_xz(x: i32, z: i32) -> (usize, usize) {
    (x.rem_euclid(16) as usize, z.rem_euclid(16) as usize)
}

/// The part of `min_y..=max_y` that lies inside a chunk starting at `bottom_y` and `height`
/// blocks tall.
#[must_use]
pub fn clamp_y_range(
    min_y: i32,
    max_y: i32,
    bottom_y: i16,
    height: u16,
) -> std::ops::RangeInclusive<i32> {
    let bottom = i32::from(bottom_y);
    let top = bottom + i32::from(height) - 1;
    min_y.max(bottom)..=max_y.min(top)
}

/// Fails unless `name` is a single plain file name, so it cannot point outside the folder it
/// is joined to.
pub fn require_plain_name(kind: &str, name: &str) -> wasmtime::Result<()> {
    let mut components = std::path::Path::new(name).components();
    let plain = matches!(
        (components.next(), components.next()),
        (Some(std::path::Component::Normal(_)), None)
    ) && !name.contains(['/', '\\', ':', '\0']);
    if plain {
        Ok(())
    } else {
        Err(wasmtime::Error::msg(format!(
            "{name:?} is not a valid {kind} name"
        )))
    }
}

/// This trait could also be replaced with a bunch of `with: {}` definitions in the-
/// bindgen! macro. That would however enforce that said macro stays in this crate.
pub trait FromResource: Sized + 'static
where
    Resource<Self>: Send + Sync + 'static,
{
    type Internal: Send + Sync + 'static;
}

pub struct PluginHttpHooks {
    pub allow_outbound: bool,
    /// Limits requests to this machine, like the socket policy does for `wasi:sockets`.
    pub loopback_only: bool,
}

impl PluginHttpHooks {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            allow_outbound: false,
            loopback_only: false,
        }
    }
}

impl PluginHttpHooks {
    /// The error a request to `uri` is answered with when the plugin may not send it.
    #[must_use]
    pub fn refusal(&self, uri: &hyper::Uri) -> Option<wasmtime_wasi_http::Error> {
        if !self.allow_outbound {
            return Some(wasmtime_wasi_http::Error::HttpRequestDenied);
        }
        if self.loopback_only && !uri.host().is_some_and(is_loopback_host) {
            return Some(wasmtime_wasi_http::Error::DestinationIpProhibited);
        }
        None
    }
}

impl Default for PluginHttpHooks {
    fn default() -> Self {
        Self::new()
    }
}

/// Whether a request to `host` (the host part of a request URI) stays on this machine.
///
/// Only loopback IP literals and the name `localhost` count. Other names are refused even when
/// they currently resolve to a loopback address, because the address is looked up again when
/// the connection is made.
#[must_use]
pub fn is_loopback_host(host: &str) -> bool {
    let host = host
        .strip_prefix('[')
        .and_then(|host| host.strip_suffix(']'))
        .unwrap_or(host);
    host.parse::<IpAddr>().map_or_else(
        |_| host.eq_ignore_ascii_case("localhost"),
        |ip| ip.to_canonical().is_loopback(),
    )
}

impl WasiHttpHooks for PluginHttpHooks {
    fn send_request(
        &mut self,
        request: hyper::Request<WasiBody>,
        options: Option<RequestOptions>,
        fut: Box<dyn Future<Output = wasmtime_wasi_http::Result<()>> + Send>,
    ) -> Box<
        dyn Future<
                Output = wasmtime_wasi_http::Result<(
                    hyper::Response<WasiBody>,
                    Box<dyn Future<Output = wasmtime_wasi_http::Result<()>> + Send>,
                )>,
            > + Send,
    > {
        if let Some(refusal) = self.refusal(request.uri()) {
            return Box::new(async { Err(refusal) });
        }

        wasmtime_wasi_http::default_hooks().send_request(request, options, fut)
    }
}

impl WasiView for PluginHostState {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView {
            ctx: &mut self.wasi_ctx,
            table: &mut self.resource_table,
        }
    }
}

impl WasiHttpView for PluginHostState {
    fn http(&mut self) -> WasiHttpCtxView<'_> {
        WasiHttpCtxView {
            ctx: &mut self.wasi_http_ctx,
            table: &mut self.resource_table,
            hooks: &mut self.wasi_http_hooks,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        PluginHostState, PluginHttpHooks, checked_slot, chunk_local_xz, clamp_y_range,
        granted_permissions, is_loopback_host, require_plain_name,
    };
    use pumpkin_config::plugins::PluginOverride;
    use wasmtime_wasi_http::Error;

    #[test]
    fn only_this_machine_counts_as_loopback() {
        for host in [
            "127.0.0.1",
            "127.8.9.10",
            "[::1]",
            "::1",
            "localhost",
            "LOCALHOST",
        ] {
            assert!(is_loopback_host(host), "{host}");
        }
        for host in [
            "192.0.2.1",
            "10.0.0.1",
            "169.254.169.254",
            "0.0.0.0",
            "[2001:db8::1]",
            "example.com",
            "localhost.example.com",
            "127.0.0.1.example.com",
            "",
        ] {
            assert!(!is_loopback_host(host), "{host}");
        }
        assert!(is_loopback_host("[::ffff:127.0.0.1]"));
        assert!(!is_loopback_host("[::ffff:192.0.2.1]"));
    }

    fn refusal(hooks: &PluginHttpHooks, uri: &str) -> Option<Error> {
        hooks.refusal(&uri.parse().unwrap())
    }

    #[test]
    fn loopback_only_refuses_other_hosts() {
        let mut hooks = PluginHttpHooks {
            allow_outbound: true,
            loopback_only: true,
        };
        for uri in [
            "http://192.0.2.1/",
            "https://example.com/",
            "http://[2001:db8::1]:8080/x",
            "/no-host",
        ] {
            assert!(
                matches!(refusal(&hooks, uri), Some(Error::DestinationIpProhibited)),
                "{uri}"
            );
        }
        for uri in [
            "http://127.0.0.1:8080/",
            "http://localhost/x",
            "https://[::1]/",
        ] {
            assert!(refusal(&hooks, uri).is_none(), "{uri}");
        }

        hooks.loopback_only = false;
        assert!(refusal(&hooks, "https://example.com/").is_none());

        hooks.allow_outbound = false;
        assert!(matches!(
            refusal(&hooks, "http://127.0.0.1/"),
            Some(Error::HttpRequestDenied)
        ));
    }

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn a_plugin_without_a_permission_is_refused() {
        let mut state = PluginHostState::new();
        state.name = Some("chat".to_string());
        let denial = state
            .permission_denial("server.operators", "change operators")
            .unwrap();
        assert!(
            denial.contains("chat") && denial.contains("server.operators"),
            "{denial}"
        );

        state.permissions = strings(&["server.bans"]);
        assert!(state.permission_denial("server.operators", "x").is_some());
        state.permissions = strings(&["server.bans", "server.operators"]);
        assert!(state.permission_denial("server.operators", "x").is_none());
    }

    #[test]
    fn granted_permissions_are_declared_or_listed_and_never_blocked() {
        let declared = strings(&["fs.read.data", "server.bans", "network.tcp"]);
        let blocked = strings(&["network.tcp"]);
        assert_eq!(
            granted_permissions(&declared, &blocked, None),
            strings(&["fs.read.data", "server.bans"])
        );

        // Listing a permission for a plugin grants the server ones only; file and network
        // access still has to be asked for by the plugin itself.
        let plugin = PluginOverride {
            allowed_permissions: strings(&[
                "server.command.console",
                "server.bans",
                "network.tcp",
                "fs.write.data",
            ]),
            blocked_permissions: strings(&["fs.read.data"]),
            ..PluginOverride::default()
        };
        assert_eq!(
            granted_permissions(&declared, &blocked, Some(&plugin)),
            strings(&["server.bans", "server.command.console"])
        );
        assert!(granted_permissions(&[], &[], None).is_empty());
    }

    #[test]
    fn only_a_plain_name_is_accepted() {
        for name in ["lobby", "world_2", "my world", "a.b"] {
            assert!(require_plain_name("world", name).is_ok(), "{name}");
        }
        for name in ["", ".", "..", "../x", "a/b", "/abs", "a\\b", "C:x", "x/.."] {
            assert!(require_plain_name("world", name).is_err(), "{name}");
        }
    }

    #[test]
    fn slots_and_chunk_positions_from_a_plugin_are_checked() {
        assert_eq!(checked_slot(0, 27), Some(0));
        assert_eq!(checked_slot(26, 27), Some(26));
        assert_eq!(checked_slot(27, 27), None);
        assert_eq!(checked_slot(u32::MAX, 27), None);
        assert_eq!(checked_slot(0, 0), None);

        assert_eq!(chunk_local_xz(0, 15), (0, 15));
        assert_eq!(chunk_local_xz(16, 33), (0, 1));
        assert_eq!(chunk_local_xz(-1, -16), (15, 0));
        let (x, z) = chunk_local_xz(i32::MAX, i32::MIN);
        assert!(x < 16 && z < 16);
    }

    #[test]
    fn a_fill_range_is_cut_to_the_chunk_height() {
        assert_eq!(clamp_y_range(i32::MIN, i32::MAX, -64, 384), -64..=319);
        assert_eq!(clamp_y_range(0, 10, -64, 384), 0..=10);
        assert_eq!(clamp_y_range(300, 400, -64, 384).count(), 20);
        assert_eq!(clamp_y_range(400, 500, -64, 384).count(), 0);
        assert_eq!(clamp_y_range(10, 0, -64, 384).count(), 0);
    }
}
