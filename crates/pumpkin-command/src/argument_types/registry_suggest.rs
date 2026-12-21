//! Server-side suggestions backed by the static registries.
//!
//! These are vanilla's `BlockStateParser`, `ItemParser` and `ItemPredicateArgument` suggestion stages: the client parses
//! these arguments itself, the server side answers `ServerboundCommandSuggestion` and the `command_suggest` parity
//! harness compares it against vanilla.
//!
//! Deliberate limits (see `docs/parity/DEVIATIONS.md`): block entity NBT (`{`) and component values (`=value`) are not
//! suggested; tag *membership* is not checked (like vanilla, a tag is only resolved when the command runs).

use std::sync::OnceLock;

use pumpkin_data::Block;
use pumpkin_data::BlockId;
use pumpkin_data::data_component::DataComponent;
use pumpkin_data::item::Item;
use pumpkin_data::tag::{RegistryKey, get_latest_map, get_tag_values};

use crate::suggestion::suggestions::{Suggestions, SuggestionsBuilder};

const fn is_id_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | ':' | '/' | '.' | '-')
}

/// `minecraft:<name>` of every block, in registry order.
pub fn block_ids() -> &'static [String] {
    static IDS: OnceLock<Vec<String>> = OnceLock::new();
    IDS.get_or_init(|| {
        (0..BlockId::COUNT)
            .filter_map(BlockId::new)
            .map(|id| format!("minecraft:{}", Block::from_id(id).name))
            .collect()
    })
}

/// `minecraft:<name>` of every item, in id order.
pub fn item_ids() -> &'static [String] {
    static IDS: OnceLock<Vec<String>> = OnceLock::new();
    IDS.get_or_init(|| {
        let mut out = Vec::new();
        for id in 0..u16::MAX {
            if let Some(item) = Item::from_id(id) {
                out.push(format!("minecraft:{}", item.registry_key));
            }
        }
        out
    })
}

/// Tag ids of `key` in the `minecraft` namespace (`minecraft:planks`); the `c:` convention tags are not vanilla.
#[must_use]
pub fn tag_ids(key: RegistryKey) -> Vec<String> {
    get_latest_map(key)
        .keys()
        .filter(|name| name.starts_with("minecraft:"))
        .map(|name| (*name).to_owned())
        .collect()
}

/// Every component name the item argument can name (`minecraft:damage`, ...), vanilla's persistent set.
fn component_names() -> &'static [String] {
    static NAMES: OnceLock<Vec<String>> = OnceLock::new();
    NAMES.get_or_init(|| {
        (0..=u8::MAX)
            .filter_map(DataComponent::try_from_id)
            .filter(|c| {
                c.is_persistent()
                    && !matches!(
                        c.to_name(),
                        "minecraft:additional_trade_cost"
                            | "minecraft:creative_slot_lock"
                            | "minecraft:map_post_processing"
                    )
            })
            .map(|c| c.to_name().to_owned())
            .collect()
    })
}

/// Vanilla `BlockStateParser` suggestions at the end of `builder.remaining()`.
/// `tags`: the argument is a block predicate (`#tag` allowed).
#[must_use]
#[expect(
    clippy::too_many_lines,
    reason = "one flat sequence that follows vanilla's source"
)]
pub fn suggest_block_state(builder: SuggestionsBuilder, tags: bool) -> Suggestions {
    let text = builder.remaining().to_owned();
    if let Some(tag) = text.strip_prefix('#') {
        if !tags {
            return builder.build();
        }
        let id_len = tag.find(|c: char| !is_id_char(c)).unwrap_or(tag.len());
        let name = &tag[..id_len];
        let normalized = if name.contains(':') {
            name.to_owned()
        } else {
            format!("minecraft:{name}")
        };
        let members = get_tag_values(RegistryKey::Block, &normalized);
        if id_len == tag.len() {
            if let Some(members) = members.filter(|_| !name.is_empty()) {
                // an existing tag: vanilla offers `[` / `{` when some member has properties / a block entity
                let blocks = tag_blocks(members);
                let mut b = builder.create_offset(builder.start + text.len());
                if blocks
                    .iter()
                    .any(|blk| !block_property_names(blk).is_empty())
                {
                    b = b.suggest("[");
                }
                if blocks
                    .iter()
                    .any(|blk| blk.default_state.block_entity_type != u16::MAX)
                {
                    b = b.suggest("{");
                }
                return b.build();
            }
            return suggest_ids_or_tags(builder, Vec::new(), tag_ids(RegistryKey::Block));
        }
        let Some(members) = members else {
            return builder.build();
        };
        let blocks = tag_blocks(members);
        let rest_at = builder.start + 1 + id_len;
        return suggest_vague_properties(builder, &tag[id_len..], rest_at, &blocks);
    }
    let id_len = text.find(|c: char| !is_id_char(c)).unwrap_or(text.len());
    let id = &text[..id_len];
    let normalized = if id.contains(':') {
        id.to_owned()
    } else {
        format!("minecraft:{id}")
    };
    let block = Block::from_name(&normalized).filter(|_| !id.is_empty());
    if id_len == text.len() {
        let Some(block) = block else {
            let tag_list = if tags {
                tag_ids(RegistryKey::Block)
            } else {
                Vec::new()
            };
            return suggest_ids_or_tags(builder, block_ids().to_vec(), tag_list);
        };
        let mut b = builder.create_offset(builder.start + text.len());
        if !block_property_names(block).is_empty() {
            b = b.suggest("[");
        }
        if block.default_state.block_entity_type != u16::MAX {
            b = b.suggest("{");
        }
        return b.build();
    }
    let Some(block) = block else {
        return builder.build();
    };
    let rest = &text[id_len..];
    let has_be = block.default_state.block_entity_type != u16::MAX;
    if !rest.starts_with('[') {
        return builder.build();
    }
    let props = block_property_names(block);
    let body = &rest[1..];
    let body_start = builder.start + id_len + 1;
    // walk `key=value,` pairs
    let mut used: Vec<&str> = Vec::new();
    let mut pos = 0usize;
    let mut first = true;
    loop {
        let ws = body[pos..].len() - body[pos..].trim_start().len();
        pos += ws;
        let tail = &body[pos..];
        let key_len = tail
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(tail.len());
        let key = &tail[..key_len];
        let after_key = &tail[key_len..];
        let at = body_start + pos;
        if after_key.is_empty() {
            let b = builder.create_offset(at);
            if props.iter().any(|p| p == key) && !used.contains(&key) {
                return builder
                    .create_offset(builder.start + text.len())
                    .suggest("=")
                    .build();
            }
            let mut b = b;
            if first && key.is_empty() {
                b = b.suggest("]");
            }
            let names = props
                .iter()
                .filter(|p| !used.contains(&p.as_str()))
                .map(|p| format!("{p}="));
            return b.filter_and_suggest_iter(names).build();
        }
        if key.is_empty() {
            // `]` directly after `[` or `,` handled below; anything else is an error
            if let Some(next) = after_key.strip_prefix(']') {
                return after_close(builder, at + 1, next, has_be);
            }
            return builder.build();
        }
        if !props.iter().any(|p| p == key) || used.contains(&key) {
            return builder.build();
        }
        let Some(after_eq) = after_key.strip_prefix('=') else {
            return builder.build();
        };
        let val_at = at + key_len + 1;
        let val_len = after_eq
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(after_eq.len());
        let value = &after_eq[..val_len];
        let values = block_property_values(block, key);
        let after_val = &after_eq[val_len..];
        if !values.iter().any(|v| v == value) {
            // vanilla re-offers every value of the property (unfiltered) over whatever was typed
            let mut b = builder.create_offset(val_at);
            for v in &values {
                b = b.suggest(v.clone());
            }
            return b.build();
        }
        used.push(key);
        let rem = props.iter().filter(|p| !used.contains(&p.as_str())).count();
        let after_at = val_at + val_len;
        let after_val_trim = after_val.trim_start();
        if after_val_trim.is_empty() {
            let mut b = builder.create_offset(builder.start + text.len());
            let _ = after_at;
            if rem > 0 {
                b = b.suggest(",");
            }
            return b.suggest("]").build();
        }
        if let Some(next) = after_val_trim.strip_prefix(',') {
            pos = body.len() - next.len();
            first = false;
            continue;
        }
        if let Some(next) = after_val_trim.strip_prefix(']') {
            return after_close(builder, body_start + body.len() - next.len(), next, has_be);
        }
        return builder.build();
    }
}

fn after_close(builder: SuggestionsBuilder, at: usize, rest: &str, has_be: bool) -> Suggestions {
    if rest.is_empty() && has_be {
        return builder.create_offset(at).suggest("{").build();
    }
    builder.build()
}

fn block_property_names(block: &Block) -> Vec<String> {
    block
        .properties(block.default_state.id)
        .map_or_else(Vec::new, |p| {
            p.to_props()
                .iter()
                .map(|prop| prop.key_str().to_owned())
                .collect()
        })
}

fn block_property_values(block: &Block, key: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for state in block.states {
        if let Some(props) = block.properties(state.id) {
            for prop in props.to_props() {
                if prop.key_str() == key {
                    let v = prop.value_str();
                    if !out.iter().any(|x| x == v) {
                        out.push(v.to_owned());
                    }
                }
            }
        }
    }
    out
}

/// Vanilla `ItemParser` / `ItemPredicateArgument` suggestions at the end of `builder.remaining()`.
/// `predicate`: `#tag` and `*` are allowed and components take `~`, `|` and `,`.
#[must_use]
pub fn suggest_item(builder: SuggestionsBuilder, predicate: bool) -> Suggestions {
    let text = builder.remaining().to_owned();
    let ws = text.len() - text.trim_start().len();
    if ws > 0 && predicate {
        // the item predicate parser skips leading whitespace (`clear @s  `)
        let offset = builder.start + ws;
        return suggest_item(builder.create_offset(offset), predicate);
    }
    let end = builder.start + text.len();
    // item id / tag / wildcard
    let (head_len, kind) = if let Some(tag) = text.strip_prefix('#') {
        if !predicate {
            return builder.build();
        }
        let n = tag.find(|c: char| !is_id_char(c)).unwrap_or(tag.len());
        (1 + n, Head::Tag)
    } else if text.starts_with('*') && predicate {
        (1, Head::Wildcard)
    } else {
        let n = text.find(|c: char| !is_id_char(c)).unwrap_or(text.len());
        (n, Head::Item)
    };
    let head = &text[..head_len];
    if head_len == text.len() {
        match kind {
            Head::Tag => {
                let tag = &head[1..];
                if tag_ids(RegistryKey::Item).iter().any(|t| t == tag) {
                    return builder.create_offset(end).suggest("[").build();
                }
                let names = tag_ids(RegistryKey::Item);
                return builder
                    .create_offset(builder.start + 1)
                    .filter_and_suggest_iter(names)
                    .build();
            }
            Head::Wildcard => return builder.create_offset(end).suggest("[").build(),
            Head::Item => {
                let normalized = if head.contains(':') {
                    head.to_owned()
                } else {
                    format!("minecraft:{head}")
                };
                if !head.is_empty() && item_ids().contains(&normalized) {
                    return builder.create_offset(end).suggest("[").build();
                }
                let mut b = builder;
                if predicate && text.is_empty() {
                    b = b.suggest("#").suggest("*");
                }
                return b.filter_and_suggest_iter(item_ids().to_vec()).build();
            }
        }
    }
    // a head followed by something: only a valid head continues
    let valid = match kind {
        Head::Tag | Head::Wildcard => true,
        Head::Item => {
            let normalized = if head.contains(':') {
                head.to_owned()
            } else {
                format!("minecraft:{head}")
            };
            item_ids().contains(&normalized)
        }
    };
    if !valid || !text[head_len..].starts_with('[') {
        return builder.build();
    }
    suggest_components(builder, &text, head_len + 1, predicate)
}

enum Head {
    Tag,
    Wildcard,
    Item,
}

#[expect(
    clippy::too_many_lines,
    reason = "one flat sequence that follows vanilla's source"
)]
fn suggest_components(
    builder: SuggestionsBuilder,
    text: &str,
    from: usize,
    predicate: bool,
) -> Suggestions {
    let names = component_names();
    let mut pos = from;
    let mut first = true;
    let mut used: Vec<String> = Vec::new();
    loop {
        pos += text[pos..].len() - text[pos..].trim_start().len();
        let tail = &text[pos..];
        let at = builder.start + pos;
        let removal = tail.starts_with('!');
        let name_from = pos + usize::from(removal);
        let ntail = &text[name_from..];
        let n = ntail.find(|c: char| !is_id_char(c)).unwrap_or(ntail.len());
        let name = &ntail[..n];
        let after = &ntail[n..];
        let nat = builder.start + name_from;
        if after.is_empty() {
            let normalized = if name.contains(':') {
                name.to_owned()
            } else {
                format!("minecraft:{name}")
            };
            let known = !name.is_empty()
                && (names.contains(&normalized) || (predicate && normalized == "minecraft:count"));
            if known && !removal {
                let b = builder.create_offset(builder.start + text.len());
                return if predicate {
                    b.suggest(",")
                        .suggest("=")
                        .suggest("]")
                        .suggest("|")
                        .suggest("~")
                        .build()
                } else {
                    b.suggest("=").build()
                };
            }
            if known && removal {
                return builder.build();
            }
            let mut b = builder.create_offset(nat);
            let mut list: Vec<String> = names
                .iter()
                .map(|c| {
                    if removal || predicate {
                        c.clone()
                    } else {
                        format!("{c}=")
                    }
                })
                .collect();
            if predicate && removal {
                list.push("minecraft:count".to_owned());
                list.sort();
            }
            if !removal {
                if !predicate || name.is_empty() {
                    b = builder.create_offset(nat).suggest("!");
                }
                if predicate && first && name.is_empty() {
                    b = b.suggest("]");
                }
                if predicate && name.is_empty() {
                    // `count` is a predicate-only component
                }
                if predicate {
                    list.push("minecraft:count".to_owned());
                }
            }
            return b.filter_and_suggest_iter(list).build();
        }
        // the name is complete and something follows: only `=value` / `~` / `|` / `,` / `]` continue, none of which is suggested
        let normalized = if name.contains(':') {
            name.to_owned()
        } else {
            format!("minecraft:{name}")
        };
        let known = names.contains(&normalized) || (predicate && normalized == "minecraft:count");
        let repeated = used.contains(&normalized);
        if name.is_empty() && !removal && after.starts_with(']') {
            return builder.build();
        }
        if !known || (repeated && !removal) {
            // vanilla re-offers the component name stage over the rest of the text: only `!` can still match
            if !predicate && !removal {
                let from = if repeated { nat + n } else { nat };
                return builder.create_offset(from).suggest("!").build();
            }
            return builder.build();
        }
        used.push(normalized);
        if removal {
            if let Some(next) = after.trim_start().strip_prefix(',') {
                pos = text.len() - next.len();
                first = false;
                continue;
            }
            return builder.build();
        }
        // skip the value: nothing is suggested inside it, and after a `,` the next component starts
        let _ = at;
        if let Some(idx) = find_top_level_comma(after) {
            pos = text.len() - after[idx + 1..].len();
            first = false;
            continue;
        }
        return builder.build();
    }
}

fn find_top_level_comma(s: &str) -> Option<usize> {
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    for (i, c) in s.char_indices() {
        match (quote, c) {
            (Some(q), _) if c == q => quote = None,
            (None, '"' | '\'') => quote = Some(c),
            (None, '{' | '[') => depth += 1,
            (None, ']') if depth == 0 => return None,
            (None, '}' | ']') => depth -= 1,
            (None, ',') if depth == 0 => return Some(i),
            _ => {}
        }
    }
    None
}

/// The blocks a block tag names (entries that are not blocks are ignored).
fn tag_blocks(members: &[&str]) -> Vec<&'static Block> {
    members
        .iter()
        .filter_map(|name| Block::from_name(name))
        .collect()
}

/// Vanilla `suggestIdsOrTags`: nothing typed offers ids and `#tags`, `#` offers only tags (matched on the text after
/// the `#`), anything else offers only ids. Tags are given without the `#`.
#[must_use]
pub fn suggest_ids_or_tags(
    builder: SuggestionsBuilder,
    ids: Vec<String>,
    tags: Vec<String>,
) -> Suggestions {
    let rem = builder.remaining().to_owned();
    if rem.is_empty() {
        let all = ids
            .into_iter()
            .chain(tags.into_iter().map(|t| format!("#{t}")));
        return builder.filter_and_suggest_iter(all).build();
    }
    if let Some(pattern) = rem.strip_prefix('#') {
        let pattern = pattern.to_lowercase();
        let mut b = builder;
        for t in tags {
            if SuggestionsBuilder::matches_substr(&pattern, &t.to_lowercase()) {
                b = b.suggest(format!("#{t}"));
            }
        }
        return b.build();
    }
    builder.filter_and_suggest_iter(ids).build()
}

/// `[key=value,...]` of a block tag: the keys are the union of its members' properties, values are free text.
fn suggest_vague_properties(
    builder: SuggestionsBuilder,
    rest: &str,
    rest_at: usize,
    blocks: &[&'static Block],
) -> Suggestions {
    let has_be = blocks
        .iter()
        .any(|b| b.default_state.block_entity_type != u16::MAX);
    let mut names: Vec<String> = Vec::new();
    for blk in blocks {
        for n in block_property_names(blk) {
            if !names.contains(&n) {
                names.push(n);
            }
        }
    }
    let Some(body) = rest.strip_prefix('[') else {
        return builder.build();
    };
    let body_start = rest_at + 1;
    let end = body_start + body.len();
    let mut used: Vec<String> = Vec::new();
    let mut pos = 0usize;
    let mut first = true;
    loop {
        pos += body[pos..].len() - body[pos..].trim_start().len();
        let tail = &body[pos..];
        let key_len = tail
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(tail.len());
        let key = &tail[..key_len];
        let after_key = &tail[key_len..];
        let at = body_start + pos;
        if after_key.is_empty() {
            let b = builder.create_offset(at);
            if names.iter().any(|n| n == key) && !used.iter().any(|u| u == key) {
                return builder.create_offset(end).suggest("=").build();
            }
            let mut b = b;
            if first && key.is_empty() {
                b = b.suggest("]");
            }
            let list = names
                .iter()
                .filter(|n| !used.contains(n))
                .map(|n| format!("{n}="));
            return b.filter_and_suggest_iter(list).build();
        }
        if key.is_empty() {
            if let Some(next) = after_key.strip_prefix(']') {
                return after_close(builder, at + 1, next, has_be);
            }
            return builder.build();
        }
        used.push(key.to_owned());
        let Some(after_eq) = after_key.strip_prefix('=') else {
            return builder.build();
        };
        let val_len = after_eq.find([',', ']']).unwrap_or(after_eq.len());
        let after_val = &after_eq[val_len..];
        if after_val.is_empty() {
            return builder.create_offset(end).suggest(",").suggest("]").build();
        }
        if let Some(next) = after_val.strip_prefix(',') {
            pos = body.len() - next.len();
            first = false;
            continue;
        }
        if let Some(next) = after_val.strip_prefix(']') {
            return after_close(builder, body_start + body.len() - next.len(), next, has_be);
        }
        return builder.build();
    }
}
