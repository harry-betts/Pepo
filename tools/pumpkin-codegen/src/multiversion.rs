//! Per-version id tables for native multi-version Java support.
//!
//! Inputs are the compact `assets/multiversion/<version>.json.gz` files written by
//! `tools/multiversion/extract.py` from the official server jar's data generator (names, ids and block
//! property layouts only). The newest file is the version Pumpkin runs; every older file becomes one
//! `VersionTables` entry that maps current ids to that version's ids.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::Read;

use flate2::read::GzDecoder;
use proc_macro2::{Span, TokenStream};
use quote::quote;
use serde::Deserialize;
use syn::{Ident, LitStr};

/// One `[name, default state offset, [[property, [values]]]]` row, in state id order.
#[derive(Deserialize, Clone)]
pub struct BlockRow(pub String, pub usize, pub Vec<(String, Vec<String>)>);

#[derive(Deserialize)]
pub struct VersionData {
    pub version: String,
    pub protocol: u32,
    /// direction -> phase -> packet names in id order.
    pub packets: BTreeMap<String, BTreeMap<String, Vec<String>>>,
    pub blocks: Vec<BlockRow>,
    pub registries: BTreeMap<String, Vec<String>>,
    pub data_registries: BTreeMap<String, Vec<String>>,
    /// Entity type -> synched data fields of its class chain: (`Class.FIELD`, id, serializer name), in id order.
    /// Written by `tools/multiversion/extract.py`; absent in files made before the metadata remap.
    #[serde(default)]
    pub entity_data: BTreeMap<String, Vec<(String, u8, String)>>,
}

/// Packet tables in the order of the generated `PacketTable` enum.
pub const PACKET_TABLES: [(&str, &str, &str); 9] = [
    ("HandshakeServerbound", "serverbound", "handshake"),
    ("StatusServerbound", "serverbound", "status"),
    ("StatusClientbound", "clientbound", "status"),
    ("LoginServerbound", "serverbound", "login"),
    ("LoginClientbound", "clientbound", "login"),
    ("ConfigServerbound", "serverbound", "configuration"),
    ("ConfigClientbound", "clientbound", "configuration"),
    ("PlayServerbound", "serverbound", "play"),
    ("PlayClientbound", "clientbound", "play"),
];

/// Packets that were renamed without changing what they are: (direction, phase, current name, older name).
const PACKET_RENAMES: [(&str, &str, &str, &str); 4] = [
    ("clientbound", "login", "key", "hello"),
    (
        "clientbound",
        "login",
        "setup_compression",
        "login_compression",
    ),
    ("serverbound", "play", "punch", "swing"),
    ("serverbound", "play", "spectator_action", "spectate_entity"),
];

/// Built-in registry entries that were renamed without changing what they are:
/// (registry, current name, older name). `color` -> `team_color` happened after 26.2.
/// 26.4 dropped the `brigadier:` prefix and split `brigadier:string` into one type per behaviour.
const REGISTRY_RENAMES: [(&str, &str, &str); 10] = [
    ("command_argument_type", "team_color", "color"),
    ("command_argument_type", "bool", "brigadier:bool"),
    ("command_argument_type", "float", "brigadier:float"),
    ("command_argument_type", "double", "brigadier:double"),
    ("command_argument_type", "integer", "brigadier:integer"),
    ("command_argument_type", "long", "brigadier:long"),
    ("command_argument_type", "word", "brigadier:string"),
    ("command_argument_type", "quoted_string", "brigadier:string"),
    ("command_argument_type", "greedy_string", "brigadier:string"),
    ("command_argument_type", "pattern", "brigadier:string"),
];

/// Entity types an older version may lack, and the type of that version shown instead: (current name,
/// stand-in name). Both the spawn packet and the synched data indices follow the stand-in.
const ENTITY_FALLBACKS: [(&str, &str); 3] = [
    ("poplar_boat", "oak_boat"),
    ("poplar_chest_boat", "oak_chest_boat"),
    ("sulfur_cube", "slime"),
];

/// Registries whose ids appear on the wire and are remapped for older clients.
const WIRE_REGISTRIES: [&str; 23] = [
    "attribute",
    "block",
    "block_entity_type",
    "command_argument_type",
    "consume_effect_type",
    "data_component_type",
    "entity_data_serializer",
    "entity_type",
    "fluid",
    "game_event",
    "map_decoration_type",
    "menu",
    "mob_effect",
    "particle_type",
    "point_of_interest_type",
    "potion",
    "recipe_book_category",
    "recipe_display",
    "recipe_serializer",
    "slot_display",
    "sound_event",
    "stat_type",
    "villager_profession",
];

pub fn load_all() -> Vec<VersionData> {
    let dir = crate::asset_path("multiversion");
    let mut out = Vec::new();
    let mut entries: Vec<_> = fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("Failed to read {}: {e}", dir.display()))
        .filter_map(Result::ok)
        .map(|e| e.path())
        // `<version>.json.gz` only: `<version>.registry_data.json.gz` (captured registry data) is read at runtime.
        .filter(|p| {
            let name = p.file_name().unwrap_or_default().to_string_lossy();
            name.ends_with(".json.gz") && !name.ends_with(".registry_data.json.gz")
        })
        .collect();
    entries.sort();
    for path in entries {
        let bytes = fs::read(&path).unwrap();
        let mut json = String::new();
        GzDecoder::new(bytes.as_slice())
            .read_to_string(&mut json)
            .unwrap_or_else(|e| panic!("Failed to decompress {}: {e}", path.display()));
        let data: VersionData = serde_json::from_str(&json)
            .unwrap_or_else(|e| panic!("Failed to parse {}: {e}", path.display()));
        out.push(data);
    }
    // Newest first.
    out.sort_by(|a, b| b.protocol.cmp(&a.protocol));
    out
}

fn version_ident(protocol: u32) -> TokenStream {
    let v = pumpkin_util::version::JavaMinecraftVersion::from_protocol(protocol);
    assert!(
        v != pumpkin_util::version::JavaMinecraftVersion::Unknown,
        "protocol {protocol} has no JavaMinecraftVersion"
    );
    let ident = Ident::new(&format!("{v:?}"), Span::call_site());
    quote! { pumpkin_util::version::JavaMinecraftVersion::#ident }
}

/// `current id -> older id` for one packet table (-1 when the older version has no such packet).
fn packet_table(current: &VersionData, old: &VersionData, dir: &str, phase: &str) -> Vec<i16> {
    let empty = Vec::new();
    let cur = current
        .packets
        .get(dir)
        .and_then(|p| p.get(phase))
        .unwrap_or(&empty);
    let old_list = old
        .packets
        .get(dir)
        .and_then(|p| p.get(phase))
        .unwrap_or(&empty);
    let old_ids: HashMap<&str, usize> = old_list
        .iter()
        .enumerate()
        .map(|(i, n)| (n.as_str(), i))
        .collect();
    cur.iter()
        .map(|name| {
            let mut found = old_ids.get(name.as_str()).copied();
            if found.is_none() {
                for (d, p, new, older) in PACKET_RENAMES {
                    if d == dir && p == phase && new == name {
                        found = old_ids.get(older).copied();
                    }
                }
            }
            found.map_or(-1, |i| i as i16)
        })
        .collect()
}

fn tokens(name: &str) -> Vec<&str> {
    name.split('_').collect()
}

/// Reviewed fallbacks that beat the name heuristic (CONN-12h review, `tools/parity/harnesses/l3_mv_content.py`):
/// (current block or item, the older one shown instead), used when the older version has it. Cinnabar and sulfur are
/// stone-like families whose other members already fall back to tuff: without this the plain blocks matched `ice` (a
/// slippery surface the client would predict movement on) and their slabs and stairs matched oak (wood sounds).
const BLOCK_OVERRIDES: [(&str, &str); 8] = [
    ("cinnabar", "tuff"),
    ("sulfur", "tuff"),
    ("potent_sulfur", "tuff"),
    ("cinnabar_slab", "tuff_slab"),
    ("cinnabar_stairs", "tuff_stairs"),
    ("sulfur_slab", "tuff_slab"),
    ("sulfur_stairs", "tuff_stairs"),
    ("sulfur_spike", "pointed_dripstone"),
];
/// Items without a block: a music disc must stay a music disc (jukeboxes, the disc tooltip).
const ITEM_OVERRIDES: [(&str, &str); 1] = [("music_disc_bounce", "music_disc_cat")];

/// Picks the block an older client sees in place of a block it doesn't know: the old block with the same
/// property layout and the same last name token (`_slab`, `_log`, ...) sharing most name tokens, else one with
/// the same layout and the same collision class, else air or stone.
fn fallback_block<'a>(
    block: &BlockRow,
    old_blocks: &'a [BlockRow],
    has_collision: &HashMap<String, bool>,
) -> &'a BlockRow {
    if let Some(b) = BLOCK_OVERRIDES
        .iter()
        .find(|(cur, _)| *cur == block.0)
        .and_then(|(_, old)| old_blocks.iter().find(|b| b.0 == *old))
    {
        return b;
    }
    let schema = |b: &BlockRow| -> Vec<String> { b.2.iter().map(|(k, _)| k.clone()).collect() };
    let want = schema(block);
    let name_tokens = tokens(&block.0);
    let last = *name_tokens.last().unwrap();
    let score = |b: &BlockRow| -> (usize, std::cmp::Reverse<usize>) {
        let t = tokens(&b.0);
        let shared = name_tokens.iter().filter(|x| t.contains(x)).count();
        (shared, std::cmp::Reverse(b.0.len()))
    };
    let pick = |filter: &dyn Fn(&BlockRow) -> bool| -> Option<&'a BlockRow> {
        old_blocks
            .iter()
            .filter(|b| filter(b))
            .max_by(|a, b| score(a).cmp(&score(b)).then_with(|| b.0.cmp(&a.0)))
    };
    let solid = has_collision.get(&block.0).copied().unwrap_or(true);
    if let Some(b) = pick(&|b| schema(b) == want && tokens(&b.0).last() == Some(&last)) {
        return b;
    }
    if let Some(b) = pick(&|b| {
        schema(b) == want
            && has_collision.get(&b.0).copied().unwrap_or(true) == solid
            && b.0 != "air"
    }) {
        return b;
    }
    let name = if solid { "stone" } else { "air" };
    old_blocks.iter().find(|b| b.0 == name).unwrap()
}

/// `current state id -> older state id`.
fn block_state_table(current: &VersionData, old: &VersionData) -> Vec<u16> {
    let pumpkin_blocks: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(crate::asset_path("blocks.json")).unwrap())
            .unwrap();
    let mut has_collision = HashMap::new();
    for b in pumpkin_blocks["blocks"].as_array().unwrap() {
        let solid = b["states"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| !s["collision_shapes"].as_array().unwrap().is_empty());
        has_collision.insert(b["name"].as_str().unwrap().to_string(), solid);
    }
    let mut old_first = HashMap::new();
    let mut next = 0usize;
    for b in &old.blocks {
        old_first.insert(b.0.as_str(), (next, b));
        next += b.2.iter().map(|(_, v)| v.len()).product::<usize>();
    }
    let mut table = Vec::new();
    for block in &current.blocks {
        let (old_start, old_block) = match old_first.get(block.0.as_str()) {
            Some(&(start, b)) => (start, b),
            None => {
                let b = fallback_block(block, &old.blocks, &has_collision);
                (old_first[b.0.as_str()].0, b)
            }
        };
        let count: usize = block.2.iter().map(|(_, v)| v.len()).product();
        for offset in 0..count {
            // Decode the current state's property values (last property varies fastest).
            let mut rest = offset;
            let mut values = HashMap::new();
            for (name, vals) in block.2.iter().rev() {
                values.insert(name.as_str(), vals[rest % vals.len()].as_str());
                rest /= vals.len();
            }
            // Encode them in the old block, taking its default for anything missing.
            let mut default_rest = old_block.1;
            let mut defaults = HashMap::new();
            for (name, vals) in old_block.2.iter().rev() {
                defaults.insert(name.as_str(), default_rest % vals.len());
                default_rest /= vals.len();
            }
            let mut old_offset = 0usize;
            for (name, vals) in &old_block.2 {
                let index = values
                    .get(name.as_str())
                    .and_then(|v| vals.iter().position(|x| x == v))
                    .unwrap_or(defaults[name.as_str()]);
                old_offset = old_offset * vals.len() + index;
            }
            table.push((old_start + old_offset) as u16);
        }
    }
    table
}

fn bits_for(count: usize) -> u8 {
    (usize::BITS - (count.max(2) - 1).leading_zeros()) as u8
}

/// `current entry id -> older entry id` by name (-1 when missing).
fn by_name(current: &[String], old: &[String]) -> Vec<i32> {
    let ids: HashMap<&str, usize> = old
        .iter()
        .enumerate()
        .map(|(i, n)| (n.as_str(), i))
        .collect();
    current
        .iter()
        .map(|n| ids.get(n.as_str()).map_or(-1, |&i| i as i32))
        .collect()
}

/// Like [`by_name`] for a wire registry, following [`REGISTRY_RENAMES`]. `to_current` maps `from` (an older
/// version's entries) to ids in `to` (the current entries), otherwise `from` is the current list.
fn by_name_renamed(registry: &str, from: &[String], to: &[String], to_current: bool) -> Vec<i32> {
    let ids: HashMap<&str, usize> = to
        .iter()
        .enumerate()
        .map(|(i, n)| (n.as_str(), i))
        .collect();
    from.iter()
        .map(|n| {
            let mut found = ids.get(n.as_str()).copied();
            if found.is_none() {
                for (reg, new, older) in REGISTRY_RENAMES {
                    if reg != registry {
                        continue;
                    }
                    let (want_from, want_to) = if to_current {
                        (older, new)
                    } else {
                        (new, older)
                    };
                    if n == want_from {
                        found = ids.get(want_to).copied();
                    }
                }
            }
            found.map_or(-1, |i| i as i32)
        })
        .collect()
}

/// Item ids with a fallback for items the older version doesn't have: the item of the fallback block, else
/// the old item sharing the last name token and most tokens, else stone.
fn item_table(
    current: &VersionData,
    old: &VersionData,
    block_map: &HashMap<String, String>,
) -> Vec<u16> {
    let cur = &current.registries["item"];
    let old_items = &old.registries["item"];
    let ids: HashMap<&str, usize> = old_items
        .iter()
        .enumerate()
        .map(|(i, n)| (n.as_str(), i))
        .collect();
    cur.iter()
        .map(|n| {
            if let Some(&i) = ids.get(n.as_str()) {
                return i as u16;
            }
            if let Some(&i) = ITEM_OVERRIDES
                .iter()
                .find(|(cur, _)| *cur == n.as_str())
                .and_then(|(_, old)| ids.get(old))
            {
                return i as u16;
            }
            if let Some(b) = block_map.get(n)
                && let Some(&i) = ids.get(b.as_str())
            {
                return i as u16;
            }
            let t = tokens(n);
            let last = *t.last().unwrap();
            let best = old_items
                .iter()
                .enumerate()
                .filter(|(_, o)| tokens(o).last() == Some(&last))
                .max_by_key(|(_, o)| {
                    let ot = tokens(o);
                    (
                        t.iter().filter(|x| ot.contains(x)).count(),
                        std::cmp::Reverse(o.len()),
                    )
                });
            best.map_or(ids["stone"], |(i, _)| i) as u16
        })
        .collect()
}

/// Per current entity type id: current synched data index -> this version's index (255 = the client has no such
/// field). Fields are matched by name along the class chain (classes get renamed and moved between versions, the
/// field names stay) and must keep their serializer; equal names are paired in order. A type the version lacks
/// follows its [`ENTITY_FALLBACKS`] stand-in. Empty when nothing changes for that type or no data is known.
fn entity_data_table(current: &VersionData, old: &VersionData) -> Vec<Vec<u8>> {
    current.registries["entity_type"]
        .iter()
        .map(|ty| {
            let Some(cur) = current.entity_data.get(ty) else {
                return Vec::new();
            };
            let old_type = if old.entity_data.contains_key(ty) {
                Some(ty.as_str())
            } else {
                ENTITY_FALLBACKS
                    .iter()
                    .find(|(name, _)| *name == ty.as_str())
                    .map(|(_, stand_in)| *stand_in)
                    .filter(|stand_in| old.entity_data.contains_key(*stand_in))
            };
            let Some(old_fields) = old_type.and_then(|t| old.entity_data.get(t)) else {
                return Vec::new();
            };
            let field = |f: &str| f.rsplit('.').next().unwrap_or(f).to_string();
            let mut by_name: HashMap<String, Vec<(u8, &str)>> = HashMap::new();
            for (f, id, ser) in old_fields {
                by_name
                    .entry(field(f))
                    .or_default()
                    .push((*id, ser.as_str()));
            }
            let len = cur
                .iter()
                .map(|(_, id, _)| usize::from(*id) + 1)
                .max()
                .unwrap_or(0);
            let mut table = vec![255u8; len];
            let mut identity = true;
            for (f, id, ser) in cur {
                let mapped = by_name
                    .get_mut(&field(f))
                    .and_then(|c| (!c.is_empty()).then(|| c.remove(0)))
                    .filter(|(_, old_ser)| *old_ser == ser.as_str())
                    .map_or(255, |(old_id, _)| old_id);
                identity &= mapped == *id;
                table[usize::from(*id)] = mapped;
            }
            if identity { Vec::new() } else { table }
        })
        .collect()
}

/// (current entity type id, this version's type id shown instead) for the current types the version lacks.
fn entity_fallbacks(current: &VersionData, old: &VersionData) -> Vec<(u16, i32)> {
    let cur = &current.registries["entity_type"];
    let old_ids: HashMap<&str, usize> = old.registries["entity_type"]
        .iter()
        .enumerate()
        .map(|(i, n)| (n.as_str(), i))
        .collect();
    ENTITY_FALLBACKS
        .iter()
        .filter_map(|(name, stand_in)| {
            if old_ids.contains_key(*name) {
                return None;
            }
            let id = cur.iter().position(|n| n.as_str() == *name)?;
            let old_id = *old_ids.get(*stand_in)?;
            Some((id as u16, old_id as i32))
        })
        .collect()
}

fn i32_slice(v: &[i32]) -> TokenStream {
    quote! { &[#(#v),*] }
}

pub(crate) fn build() -> TokenStream {
    let all = load_all();
    let current = &all[0];
    // The newest dump is 26.4's. 26.4.1 has the same blocks, items, registries and packet ids, so it is the current
    // version and both use the current tables.
    let current_ident = version_ident(
        pumpkin_util::version::JavaMinecraftVersion::V_26_4_1.protocol_version() as u32,
    );
    let current_states: usize = current
        .blocks
        .iter()
        .map(|b| b.2.iter().map(|(_, v)| v.len()).product::<usize>())
        .sum();

    let mut version_defs = Vec::new();
    let mut match_arms = Vec::new();
    let mut native = Vec::new();
    for old in &all[1..] {
        let ident = version_ident(old.protocol);
        let static_ident = Ident::new(
            &format!("V{}", old.version.replace('.', "_")),
            Span::call_site(),
        );
        let name = LitStr::new(&old.version, Span::call_site());

        let packet_tables = PACKET_TABLES.iter().map(|(_, dir, phase)| {
            let t = packet_table(current, old, dir, phase);
            quote! { &[#(#t),*] }
        });

        let states = block_state_table(current, old);
        assert_eq!(states.len(), current_states);
        let old_states: usize = old
            .blocks
            .iter()
            .map(|b| b.2.iter().map(|(_, v)| v.len()).product::<usize>())
            .sum();
        let state_bits = bits_for(old_states);

        // Block name -> the old block it is shown as, so new block items follow their block.
        let mut block_map = HashMap::new();
        {
            let mut old_names = Vec::new();
            for b in &old.blocks {
                let count: usize = b.2.iter().map(|(_, v)| v.len()).product();
                for _ in 0..count {
                    old_names.push(b.0.clone());
                }
            }
            let mut state = 0usize;
            for b in &current.blocks {
                block_map.insert(b.0.clone(), old_names[states[state] as usize].clone());
                state += b.2.iter().map(|(_, v)| v.len()).product::<usize>();
            }
        }
        let items = item_table(current, old, &block_map);
        let items_back: Vec<u16> = {
            let ids: HashMap<&str, usize> = current.registries["item"]
                .iter()
                .enumerate()
                .map(|(i, n)| (n.as_str(), i))
                .collect();
            old.registries["item"]
                .iter()
                .map(|n| ids.get(n.as_str()).copied().unwrap_or(0) as u16)
                .collect()
        };

        let mut registry_rows = Vec::new();
        let mut registry_back_rows = Vec::new();
        for reg in WIRE_REGISTRIES {
            let (Some(cur), Some(o)) = (current.registries.get(reg), old.registries.get(reg))
            else {
                continue;
            };
            if cur == o {
                continue;
            }
            let fwd = i32_slice(&by_name_renamed(reg, cur, o, false));
            let back = i32_slice(&by_name_renamed(reg, o, cur, true));
            let lit = LitStr::new(reg, Span::call_site());
            registry_rows.push(quote! { (#lit, #fwd) });
            registry_back_rows.push(quote! { (#lit, #back) });
        }

        let mut data_lists = Vec::new();
        let mut data_remaps = Vec::new();
        for (reg, names) in &old.data_registries {
            let lit = LitStr::new(reg, Span::call_site());
            let entries = names.iter().map(|n| LitStr::new(n, Span::call_site()));
            data_lists.push(quote! { (#lit, &[#(#entries),*]) });
            if let Some(cur) = current.data_registries.get(reg)
                && cur != names
            {
                let fwd = i32_slice(&by_name(cur, names));
                data_remaps.push(quote! { (#lit, #fwd) });
            }
        }
        let biome_count = old
            .data_registries
            .get("worldgen/biome")
            .map_or(1, Vec::len);
        let biome_bits = bits_for(biome_count);

        let entity_data = entity_data_table(current, old)
            .into_iter()
            .map(|t| quote! { &[#(#t),*] });
        let entity_fallbacks = entity_fallbacks(current, old)
            .into_iter()
            .map(|(cur_id, old_id)| quote! { (#cur_id, #old_id) });

        let builtin_names = old
            .registries
            .keys()
            .map(|n| LitStr::new(n, Span::call_site()));
        version_defs.push(quote! {
            pub static #static_ident: VersionTables = VersionTables {
                version: #ident,
                name: #name,
                packets: [#(#packet_tables),*],
                block_states: &[#(#states),*],
                block_state_bits: #state_bits,
                biome_bits: #biome_bits,
                items: &[#(#items),*],
                items_to_current: &[#(#items_back),*],
                registries: &[#(#registry_rows),*],
                registries_to_current: &[#(#registry_back_rows),*],
                data_registries: &[#(#data_lists),*],
                data_remaps: &[#(#data_remaps),*],
                builtin_registries: &[#(#builtin_names),*],
                entity_data: &[#(#entity_data),*],
                entity_fallbacks: &[#(#entity_fallbacks),*],
            };
        });
        match_arms.push(quote! { #ident => Some(&#static_ident), });
        native.push(ident);
    }
    let lowest = native
        .last()
        .cloned()
        .unwrap_or_else(|| current_ident.clone());
    let current_lists = current.data_registries.iter().map(|(reg, names)| {
        let lit = LitStr::new(reg, Span::call_site());
        let entries = names.iter().map(|n| LitStr::new(n, Span::call_site()));
        quote! { (#lit, &[#(#entries),*]) }
    });

    quote! {
        use pumpkin_util::version::JavaMinecraftVersion;

        /// Id tables that turn the current version's ids into one older version's ids.
        pub struct VersionTables {
            pub version: JavaMinecraftVersion,
            /// Version name, also the `minecraft:core` known pack version of that client.
            pub name: &'static str,
            /// Per `PacketTable`: current packet id -> this version's id, -1 when the packet does not exist.
            pub packets: [&'static [i16]; 9],
            /// Current block state id -> this version's block state id.
            pub block_states: &'static [u16],
            /// Bits per entry of a direct (global) block palette in this version.
            pub block_state_bits: u8,
            /// Bits per entry of a direct biome palette in this version.
            pub biome_bits: u8,
            /// Current item id -> this version's item id.
            pub items: &'static [u16],
            /// This version's item id -> current item id.
            pub items_to_current: &'static [u16],
            /// Built-in registries that differ: current id -> this version's id (-1 when missing).
            pub registries: &'static [(&'static str, &'static [i32])],
            /// Built-in registries that differ: this version's id -> current id (-1 when missing).
            pub registries_to_current: &'static [(&'static str, &'static [i32])],
            /// Data-driven registry entries of this version, in network id order.
            pub data_registries: &'static [(&'static str, &'static [&'static str])],
            /// Data-driven registries that differ: current id -> this version's id (-1 when missing).
            pub data_remaps: &'static [(&'static str, &'static [i32])],
            /// Names of this version's built-in registries.
            pub builtin_registries: &'static [&'static str],
            /// Per current entity type id: current synched data index -> this version's index (255 = the client
            /// has no such field on that type). An empty row means the indices are the same.
            pub entity_data: &'static [&'static [u8]],
            /// (current entity type id, this version's type id shown instead) for the types it lacks.
            pub entity_fallbacks: &'static [(u16, i32)],
        }

        impl VersionTables {
            /// Current id -> this version's id in a built-in registry; unchanged when the registry is equal.
            #[must_use]
            pub fn registry_id(&self, registry: &str, id: i32) -> i32 {
                lookup(self.registries, registry, id)
            }

            /// This version's id -> current id in a built-in registry.
            #[must_use]
            pub fn registry_id_to_current(&self, registry: &str, id: i32) -> i32 {
                lookup(self.registries_to_current, registry, id)
            }

            /// Current id -> this version's id in a data-driven registry.
            #[must_use]
            ///
            /// Ids past the vanilla entries are server-added entries (Pumpkin's `raw` chat type, datapack
            /// entries); they are sent after this version's vanilla entries, in the same order.
            pub fn data_registry_id(&self, registry: &str, id: i32) -> i32 {
                let Some((_, table)) = self.data_remaps.iter().find(|(name, _)| *name == registry) else {
                    return id;
                };
                match usize::try_from(id) {
                    Ok(i) if i < table.len() => table[i],
                    Ok(i) => {
                        let old_len = self.data_registry(registry).map_or(0, <[_]>::len);
                        (i - table.len() + old_len) as i32
                    }
                    Err(_) => -1,
                }
            }

            /// This version's synched data index for a current index of an entity type, `None` when the client
            /// has no such field on that type. Unchanged for an unknown type (`u16::MAX`).
            #[must_use]
            #[inline]
            pub fn entity_data_index(&self, entity_type: u16, index: u8) -> Option<u8> {
                let table = self.entity_data.get(usize::from(entity_type)).copied().unwrap_or(&[]);
                if table.is_empty() {
                    return Some(index);
                }
                table.get(usize::from(index)).copied().filter(|&i| i != 255)
            }

            /// This version's entity type id for a current one: the type itself, else the stand-in it shows
            /// instead (a slime for a sulfur cube), else -1 (the entity is not sent).
            #[must_use]
            pub fn entity_type_id(&self, id: i32) -> i32 {
                let mapped = self.registry_id("entity_type", id);
                if mapped >= 0 {
                    return mapped;
                }
                self.entity_fallbacks
                    .iter()
                    .find(|(current, _)| i32::from(*current) == id)
                    .map_or(-1, |(_, old)| *old)
            }

            /// Whether this version has a built-in registry of that name.
            #[must_use]
            pub fn has_registry(&self, registry: &str) -> bool {
                self.builtin_registries.contains(&registry)
            }

            /// This version's entries of a data-driven registry, `None` when it has no such registry.
            #[must_use]
            pub fn data_registry(&self, registry: &str) -> Option<&'static [&'static str]> {
                self.data_registries
                    .iter()
                    .find(|(name, _)| *name == registry)
                    .map(|(_, entries)| *entries)
            }
        }

        fn lookup(rows: &[(&str, &[i32])], registry: &str, id: i32) -> i32 {
            match rows.iter().find(|(name, _)| *name == registry) {
                Some((_, table)) => usize::try_from(id)
                    .ok()
                    .and_then(|i| table.get(i))
                    .copied()
                    .unwrap_or(-1),
                None => id,
            }
        }

        /// The version Pumpkin runs; its ids are the ones used everywhere inside the server.
        pub const CURRENT: JavaMinecraftVersion = #current_ident;
        /// The oldest version Pumpkin can talk to natively.
        pub const LOWEST_NATIVE: JavaMinecraftVersion = #lowest;
        /// Older versions with native support, newest first.
        pub const NATIVE_VERSIONS: &[JavaMinecraftVersion] = &[#(#native),*];

        /// Vanilla entries of the current version's data-driven registries, in network id order.
        pub static CURRENT_DATA_REGISTRIES: &[(&str, &[&str])] = &[#(#current_lists),*];

        /// Vanilla entries of a current data-driven registry.
        #[must_use]
        pub fn current_data_registry(registry: &str) -> Option<&'static [&'static str]> {
            CURRENT_DATA_REGISTRIES
                .iter()
                .find(|(name, _)| *name == registry)
                .map(|(_, entries)| *entries)
        }

        #(#version_defs)*

        /// Tables for an older natively supported version, `None` for the current or an unsupported version.
        #[must_use]
        #[inline]
        pub const fn tables(version: JavaMinecraftVersion) -> Option<&'static VersionTables> {
            match version {
                #(#match_arms)*
                _ => None,
            }
        }
    }
}
