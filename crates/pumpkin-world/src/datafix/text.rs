//! Text components: `UnflattenTextComponentFix` (JSON string -> NBT, 4290), `LegacyHoverEventFix` and
//! `TextComponentStringifiedFlagsFix` (4291), `TextComponentHoverAndClickEventFix` (4292).

use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};
use serde_json::Value;

use super::item;
use super::nbt::{compound_mut, list_mut, namespaced, rename, string, take, take_string};

/// Upgrades the text component stored under `key`.
pub(super) fn fix_key(c: &mut NbtCompound, key: &str, v: i32) {
    if let Some(tag) = c.child_tags.get_mut(key) {
        fix(tag, v);
    }
}

/// Upgrades every component of the list under `key`.
pub(super) fn fix_list(c: &mut NbtCompound, key: &str, v: i32) {
    if let Some(list) = list_mut(c, key) {
        for tag in list {
            fix(tag, v);
        }
    }
}

/// Upgrades one component.
pub(super) fn fix(tag: &mut NbtTag, v: i32) {
    if v < 4290
        && let NbtTag::String(json) = tag
    {
        *tag = unflatten(json);
    }
    fix_tree(tag, v);
}

/// A JSON text (or anything that does not parse, which is kept as literal text) as a component tag.
pub(super) fn unflatten(json: &str) -> NbtTag {
    match serde_json::from_str::<Value>(json) {
        Ok(Value::Null) | Err(_) => string(json),
        Ok(value) => from_json(&value),
    }
}

fn from_json(value: &Value) -> NbtTag {
    match value {
        Value::Null => string(""),
        Value::Bool(b) => NbtTag::Byte(i8::from(*b)),
        Value::String(s) => string(s.clone()),
        // like `JsonOps`: an integral number (`1.0` too) becomes the smallest integer tag
        Value::Number(n) => n
            .as_i64()
            .or_else(|| {
                n.as_f64()
                    .filter(|d| d.fract() == 0.0 && d.abs() < 9.0e18)
                    .map(|d| d as i64)
            })
            .map_or_else(
                || {
                    let d = n.as_f64().unwrap_or(0.0);
                    if f64::from(d as f32) == d {
                        NbtTag::Float(d as f32)
                    } else {
                        NbtTag::Double(d)
                    }
                },
                integer,
            ),
        Value::Array(items) => {
            let mut out: Vec<NbtTag> = items.iter().map(from_json).collect();
            // an NBT list has one type: mixed JSON arrays become compounds
            if out.iter().any(|t| matches!(t, NbtTag::Compound(_)))
                && out.iter().any(|t| !matches!(t, NbtTag::Compound(_)))
            {
                for item in &mut out {
                    if let NbtTag::String(s) = item {
                        let mut wrapped = NbtCompound::new();
                        wrapped.put_string("text", s.to_string());
                        *item = NbtTag::Compound(wrapped);
                    }
                }
            }
            NbtTag::List(out)
        }
        Value::Object(map) => {
            let mut out = NbtCompound::new();
            for (key, value) in map {
                out.put(key, from_json(value));
            }
            NbtTag::Compound(out)
        }
    }
}

/// The smallest tag type that holds `i`.
fn integer(i: i64) -> NbtTag {
    i8::try_from(i).map_or_else(
        |_| {
            i16::try_from(i).map_or_else(
                |_| i32::try_from(i).map_or(NbtTag::Long(i), NbtTag::Int),
                NbtTag::Short,
            )
        },
        NbtTag::Byte,
    )
}

fn fix_tree(tag: &mut NbtTag, v: i32) {
    match tag {
        NbtTag::List(list) => {
            for tag in list {
                fix_tree(tag, v);
            }
        }
        NbtTag::Compound(c) => fix_component(c, v),
        _ => {}
    }
}

fn fix_component(c: &mut NbtCompound, v: i32) {
    if v < 4291 {
        for flag in [
            "bold",
            "italic",
            "underlined",
            "strikethrough",
            "obfuscated",
        ] {
            if let Some(NbtTag::String(s)) = c.get(flag) {
                let value = s.eq_ignore_ascii_case("true");
                c.put_bool(flag, value);
            }
        }
        legacy_hover(c);
    }
    hover_and_click(c);
    if let Some(hover) = compound_mut(c, "hover_event")
        && hover.get_string("action") == Some("show_item")
    {
        // the stack of a hover is inside the JSON text until 4290: only later fixes reach it
        item::fix(hover, v.max(4290));
    }
    for key in ["extra", "separator", "with"] {
        if let Some(tag) = c.child_tags.get_mut(key) {
            fix_tree(tag, v);
        }
    }
    if let Some(hover) = compound_mut(c, "hover_event")
        && hover.get_string("action") == Some("show_text")
        && let Some(value) = hover.child_tags.get_mut("value")
    {
        fix_tree(value, v);
    }
}

/// `hoverEvent.value` (before 1.16) -> `contents`; only `show_text` can be carried over.
fn legacy_hover(c: &mut NbtCompound) {
    let Some(hover) = compound_mut(c, "hoverEvent") else {
        return;
    };
    let Some(value) = take(hover, "value") else {
        return;
    };
    if hover.get_string("action") == Some("show_text") {
        hover.put("contents", value);
    } else {
        // vanilla shows the event it cannot read as text
        let value = match value {
            NbtTag::String(s) => Value::String(s.to_string()).to_string(),
            other => other.to_string(),
        };
        let action = Value::String(hover.get_string("action").unwrap_or_default().to_string());
        let mut text = NbtCompound::new();
        text.put_string(
            "text",
            format!("Legacy hoverEvent: {{\"action\":{action},\"value\":{value}}}"),
        );
        hover.put_string("action", "show_text".to_string());
        hover.put_compound("contents", text);
    }
}

fn hover_and_click(c: &mut NbtCompound) {
    if let Some(NbtTag::Compound(mut hover)) = take(c, "hoverEvent") {
        fix_hover(&mut hover);
        c.put_compound("hover_event", hover);
    }
    if let Some(NbtTag::Compound(mut click)) = take(c, "clickEvent")
        && fix_click(&mut click)
    {
        c.put_compound("click_event", click);
    }
}

fn fix_hover(hover: &mut NbtCompound) {
    match hover.get_string("action") {
        Some("show_text") => rename(hover, "contents", "value"),
        Some("show_item") => match take(hover, "contents") {
            Some(NbtTag::String(id)) => {
                hover.put_string("id", namespaced(&id));
                hover.put_int("count", 1);
            }
            Some(NbtTag::Compound(mut contents)) => {
                // the pre-component `tag` of a hover is dropped
                take(&mut contents, "tag");
                for (key, value) in contents.child_tags {
                    hover.put(&key, value);
                }
                if let Some(id) = hover.get_string("id").map(namespaced) {
                    hover.put_string("id", id);
                }
            }
            _ => {}
        },
        Some("show_entity") => {
            if let Some(NbtTag::Compound(mut contents)) = take(hover, "contents") {
                if let Some(id) = take(&mut contents, "id") {
                    hover.put("uuid", id);
                }
                if let Some(kind) = take(&mut contents, "type") {
                    hover.put("id", kind);
                }
                if let Some(name) = take(&mut contents, "name") {
                    hover.put("name", name);
                }
            }
        }
        _ => {}
    }
}

/// Returns `false` when the event cannot be expressed in the current format (vanilla drops it).
fn fix_click(click: &mut NbtCompound) -> bool {
    let Some(action) = click.get_string("action").map(str::to_string) else {
        return false;
    };
    let value = take_string(click, "value");
    match (action.as_str(), value) {
        ("open_url", Some(url)) => {
            let ok = url.split_once(':').is_some_and(|(scheme, _)| {
                scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
            });
            click.put_string("url", url);
            ok
        }
        ("open_file", Some(path)) => {
            click.put_string("path", path);
            true
        }
        ("run_command" | "suggest_command", Some(command)) => {
            let ok = command
                .chars()
                .all(|c| c != '\u{a7}' && c >= ' ' && c != '\u{7f}');
            click.put_string("command", command);
            ok
        }
        ("change_page", Some(page)) => {
            click.put_int("page", page.parse::<i32>().unwrap_or(1).max(1));
            true
        }
        (_, Some(value)) => {
            click.put_string("value", value);
            true
        }
        (_, None) => true,
    }
}
