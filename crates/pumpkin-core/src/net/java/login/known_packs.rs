#[allow(clippy::wildcard_imports)]
use super::*;
use pumpkin_data::registry::{REGISTRY_V_26_4, RegistryEntryData};
use pumpkin_protocol::KnownPack;
use pumpkin_util::version::JavaMinecraftVersion;
use std::collections::HashMap;
use std::sync::LazyLock;

type VanillaEntries = HashMap<&'static str, &'static [u8]>;

/// The vanilla synced registries by id and entry name (both without `minecraft:`), indexed once
/// and borrowing the static data.
static VANILLA_REGISTRIES: LazyLock<HashMap<&'static str, VanillaEntries>> = LazyLock::new(|| {
    REGISTRY_V_26_4
        .iter()
        .map(|registry| {
            let id = registry.registry_id;
            let entries = registry
                .entries
                .iter()
                .map(|entry| (entry.name, entry.data))
                .collect();
            (id.strip_prefix("minecraft:").unwrap_or(id), entries)
        })
        .collect()
});

/// (version, gzipped capture) per older version; an asset file is added together with its line here.
const CAPTURED_REGISTRY_DATA: &[(&str, &[u8])] = &[
    (
        "26.3",
        include_bytes!("../../../../../../assets/multiversion/26.3.registry_data.json.gz"),
    ),
    (
        "26.2",
        include_bytes!("../../../../../../assets/multiversion/26.2.registry_data.json.gz"),
    ),
    (
        "26.1.2",
        include_bytes!("../../../../../../assets/multiversion/26.1.2.registry_data.json.gz"),
    ),
    (
        "1.21.11",
        include_bytes!("../../../../../../assets/multiversion/1.21.11.registry_data.json.gz"),
    ),
];

/// (version, gzipped `update_tags` payload) per older version, captured by the same tool: that version's own vanilla
/// tags in its own ids. Translating the 26.3 tags instead gives wrong contents (tags whose members changed between
/// versions, e.g. `minecraft:boats`, `blocks_motion`).
const CAPTURED_TAGS: &[(&str, &[u8])] = &[
    (
        "26.3",
        include_bytes!("../../../../../../assets/multiversion/26.3.tags.bin.gz"),
    ),
    (
        "26.2",
        include_bytes!("../../../../../../assets/multiversion/26.2.tags.bin.gz"),
    ),
    (
        "26.1.2",
        include_bytes!("../../../../../../assets/multiversion/26.1.2.tags.bin.gz"),
    ),
    (
        "1.21.11",
        include_bytes!("../../../../../../assets/multiversion/1.21.11.tags.bin.gz"),
    ),
];

fn captured_tags(version: &str) -> Option<Vec<u8>> {
    use std::io::Read;
    let gz = CAPTURED_TAGS.iter().find(|(v, _)| *v == version)?.1;
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(gz)
        .read_to_end(&mut out)
        .ok()?;
    Some(out)
}

/// Registry id -> entries in order with their network NBT.
type CapturedRegistries = Vec<(String, Vec<(String, Box<[u8]>)>)>;

/// The full registry data the official server of an older version sends to a client without its core pack, captured
/// by `tools/multiversion/registry_capture.py` (gzipped JSON `[[registry, [[entry, nbt hex], ...]], ...]`). Decoded per
/// connection: such clients are rare (vanilla clients always have the core pack), so nothing is kept in memory.
fn captured_registry_data(version: &str) -> Option<CapturedRegistries> {
    use std::io::Read;
    let gz: &[u8] = CAPTURED_REGISTRY_DATA
        .iter()
        .find(|(v, _)| *v == version)?
        .1;
    let mut json = String::new();
    flate2::read::GzDecoder::new(gz)
        .read_to_string(&mut json)
        .ok()?;
    let raw: Vec<(String, Vec<(String, String)>)> = serde_json::from_str(&json).ok()?;
    raw.into_iter()
        .map(|(registry, entries)| {
            let entries = entries
                .into_iter()
                .map(|(entry, nbt)| Some((entry, hex::decode(nbt).ok()?.into_boxed_slice())))
                .collect::<Option<Vec<_>>>()?;
            Some((registry, entries))
        })
        .collect()
}

/// The version string of vanilla's core pack that a client without its own version table is offered. A 26.4 client has
/// the same data as 26.4.1 but knows its pack as "26.4".
pub(super) fn core_pack_version(client: JavaMinecraftVersion) -> String {
    if client == JavaMinecraftVersion::V_26_4 {
        client.to_string()
    } else {
        CURRENT_MC_VERSION.to_string()
    }
}

impl PendingConnection {
    /// Registries and tags are sent in the 26.4 format; for older clients the multiversion
    /// plugin rewrites them in `JavaConnectionPacketSentEvent`.
    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    pub async fn handle_known_packs(&mut self, server: &Server, client_packs: &[KnownPack<'_>]) {
        let version = CURRENT_MC_VERSION;
        let synced = server.datapack_manager.get_all_synced_registries();
        if let Some(tables) = pumpkin_data::multiversion::tables(self.wire_version()) {
            // A client without its version's core pack gets every vanilla entry with data, as the official server of
            // that version sends it (`RegistrySynchronization.packRegistry`); a client with it gets ids only.
            let captured = if client_packs
                .iter()
                .any(|p| p.namespace == "minecraft" && p.id == "core" && p.version == tables.name)
            {
                None
            } else if let Some(captured) = captured_registry_data(tables.name) {
                Some(captured)
            } else {
                self.kick(TextComponent::text(format!(
                    "Client does not have the vanilla {} data pack",
                    tables.name
                )))
                .await;
                return;
            };
            // Registries 26.4 still synchronises but the table of an older version does not list (26.3 syncs
            // `block_transformer` and `worldgen/block_state_provider` too): their ids come from the capture.
            let core_extra = captured
                .is_none()
                .then(|| captured_registry_data(tables.name))
                .flatten();
            for reg in &synced {
                let name = reg
                    .registry_id
                    .strip_prefix("minecraft:")
                    .unwrap_or(&reg.registry_id);
                let mut entries: Vec<RegistryEntryData> = if let Some(captured) = &captured {
                    let Some((_, entries)) = captured.iter().find(|(id, _)| *id == reg.registry_id)
                    else {
                        continue;
                    };
                    entries
                        .iter()
                        .map(|(entry, nbt)| RegistryEntryData {
                            entry_id: entry.clone(),
                            data: Some(nbt.clone()),
                        })
                        .collect()
                } else if let Some(entries) = tables.data_registry(name) {
                    entries
                        .iter()
                        .map(|entry| RegistryEntryData {
                            entry_id: format!("minecraft:{entry}"),
                            data: None,
                        })
                        .collect()
                } else if let Some((_, entries)) = core_extra
                    .as_ref()
                    .and_then(|all| all.iter().find(|(id, _)| *id == reg.registry_id))
                {
                    entries
                        .iter()
                        .map(|(entry, _)| RegistryEntryData {
                            entry_id: entry.clone(),
                            data: None,
                        })
                        .collect()
                } else {
                    continue;
                };
                // Server-added entries (not in vanilla) follow with their data, in server order.
                let vanilla_now = pumpkin_data::multiversion::current_data_registry(name);
                let added: Vec<RegistryEntryData> = reg
                    .registry_entries
                    .iter()
                    .filter(|e| {
                        let id = e.entry_id.strip_prefix("minecraft:").unwrap_or(&e.entry_id);
                        !vanilla_now.is_some_and(|v| v.contains(&id))
                            && !VANILLA_REGISTRIES
                                .get(name)
                                .is_some_and(|vanilla| vanilla.contains_key(id))
                            && !entries.iter().any(|known| {
                                known
                                    .entry_id
                                    .strip_prefix("minecraft:")
                                    .unwrap_or(&known.entry_id)
                                    == id
                            })
                    })
                    .cloned()
                    .collect();
                if crate::data::datapack::dynamic_registry_loader::VANILLA_ORDERED_REGISTRIES
                    .contains(&reg.registry_id.as_str())
                {
                    // same positions as in the server registry (`Server::dimension_type_network_id`) as long as this
                    // version's vanilla entries are the current ones
                    entries =
                        crate::data::datapack::dynamic_registry_loader::insert_in_vanilla_order(
                            entries, added,
                        );
                } else {
                    entries.extend(added);
                }
                self.send_packet_now(&CRegistryData::new(&reg.registry_id, &entries))
                    .await;
            }
        } else {
            // Vanilla `RegistrySynchronization.packRegistry`: an entry the client has from a known pack goes without
            // data. Only unmodified vanilla entries are omitted; datapack additions and overrides keep their data.
            let current = core_pack_version(self.wire_version());
            let knows_core = client_packs
                .iter()
                .any(|p| p.namespace == "minecraft" && p.id == "core" && p.version == current);
            for reg in &synced {
                let base = reg
                    .registry_id
                    .strip_prefix("minecraft:")
                    .filter(|_| knows_core)
                    .and_then(|id| VANILLA_REGISTRIES.get(id));
                let Some(base) = base else {
                    self.send_packet_now(&CRegistryData::new(
                        &reg.registry_id,
                        &reg.registry_entries,
                    ))
                    .await;
                    continue;
                };
                let entries: Vec<RegistryEntryData> = reg
                    .registry_entries
                    .iter()
                    .map(|entry| RegistryEntryData {
                        entry_id: entry.entry_id.clone(),
                        data: if entry
                            .entry_id
                            .strip_prefix("minecraft:")
                            .and_then(|name| base.get(name))
                            .is_some_and(|data| entry.data.as_deref() == Some(*data))
                        {
                            None
                        } else {
                            entry.data.clone()
                        },
                    })
                    .collect();
                self.send_packet_now(&CRegistryData::new(&reg.registry_id, &entries))
                    .await;
            }
        }
        let mut tags = Vec::new();
        for &key in pumpkin_data::tag::RegistryKey::NETWORK_KEYS {
            if pumpkin_data::tag::get_registry_key_tags(version, key)
                .is_some_and(|map| !map.is_empty())
            {
                tags.push(key);
            }
        }
        // Server-added (datapack) tags exist only in the 26.3 data, so an older client gets its version's vanilla
        // tags only when there are none.
        let captured = pumpkin_data::multiversion::tables(self.wire_version())
            .filter(|_| !pumpkin_data::dynamic_tags::is_active())
            .and_then(|tables| captured_tags(tables.name));
        if let Some(raw) = &captured {
            self.send_packet_now(&CUpdateTags::raw(raw)).await;
        } else {
            self.send_packet_now(&CUpdateTags::new(&tags)).await;
        }
        self.send_packet_now(&CFinishConfig).await;
        self.finish_config_sent = true;
    }
}
