#[allow(clippy::wildcard_imports)]
use super::*;
use pumpkin_data::registry::RegistryEntryData;
use pumpkin_protocol::KnownPack;

impl PendingConnection {
    /// Registries and tags are sent in the 26.3 format; for older clients the multiversion
    /// plugin rewrites them in `JavaConnectionPacketSentEvent`.
    pub async fn handle_known_packs(&mut self, server: &Server, client_packs: &[KnownPack<'_>]) {
        let version = CURRENT_MC_VERSION;
        let synced = server.datapack_manager.get_all_synced_registries();
        if let Some(tables) = pumpkin_data::multiversion::tables(self.wire_version()) {
            if !client_packs
                .iter()
                .any(|p| p.namespace == "minecraft" && p.id == "core" && p.version == tables.name)
            {
                self.kick(TextComponent::text(format!(
                    "Client does not have the vanilla {} data pack",
                    tables.name
                )))
                .await;
                return;
            }
            for reg in &synced {
                let name = reg
                    .registry_id
                    .strip_prefix("minecraft:")
                    .unwrap_or(&reg.registry_id);
                let Some(entries) = tables.data_registry(name) else {
                    continue;
                };
                let mut entries: Vec<RegistryEntryData> = entries
                    .iter()
                    .map(|entry| RegistryEntryData {
                        entry_id: format!("minecraft:{entry}"),
                        data: None,
                    })
                    .collect();
                // Server-added entries (not in vanilla) follow with their data, in server order.
                let vanilla_now = pumpkin_data::multiversion::current_data_registry(name);
                entries.extend(
                    reg.registry_entries
                        .iter()
                        .filter(|e| {
                            let id = e.entry_id.strip_prefix("minecraft:").unwrap_or(&e.entry_id);
                            !vanilla_now.is_some_and(|v| v.contains(&id))
                        })
                        .cloned(),
                );
                self.send_packet_now(&CRegistryData::new(&reg.registry_id, &entries))
                    .await;
            }
        } else {
            for reg in &synced {
                self.send_packet_now(&CRegistryData::new(&reg.registry_id, &reg.registry_entries))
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
        self.send_packet_now(&CUpdateTags::new(&tags)).await;
        self.send_packet_now(&CFinishConfig).await;
    }
}
