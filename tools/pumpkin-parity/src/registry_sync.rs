use pumpkin_data::registry::Registry;
use pumpkin_util::version::JavaMinecraftVersion;
use std::io::Write;

/// Prints "<registry>|<entry id>|<hex of network NBT>" for every synced registry entry, in send order
/// (mirrors RegistrySyncOracle).
pub fn run(out: &mut impl Write) {
    for reg in Registry::get_synced(JavaMinecraftVersion::V_26_3) {
        for e in &reg.registry_entries {
            let hex = match &e.data {
                Some(d) => d.iter().map(|b| format!("{b:02x}")).collect::<String>(),
                None => "-".to_string(),
            };
            writeln!(out, "{}|{}|{}", reg.registry_id, e.entry_id, hex).unwrap();
        }
    }
}
