use pumpkin_data::tag::{RegistryKey, get_registry_key_tags};
use pumpkin_util::version::JavaMinecraftVersion;
use std::io::Write;

/// "<registry>|<tag id>|<comma separated protocol ids>" for every network-synced tag (mirrors TagsOracle).
pub fn run(out: &mut impl Write) {
    let mut lines = Vec::new();
    for key in RegistryKey::NETWORK_KEYS {
        let Some(map) = get_registry_key_tags(JavaMinecraftVersion::V_26_4, *key) else {
            continue;
        };
        let reg = format!("{key:?}");
        for (name, tag) in map.entries() {
            let ids: String = tag.ids().iter().map(|i| format!("{i},")).collect();
            lines.push(format!("{reg}|{name}|{ids}"));
        }
    }
    lines.sort();
    for l in lines {
        writeln!(out, "{l}").unwrap();
    }
}
