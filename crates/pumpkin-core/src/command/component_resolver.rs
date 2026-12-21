//! Server-side resolution of `score`, `selector` and `nbt` components (vanilla `ComponentUtils.updateForEntity`): the
//! client never sees these contents, it gets the resolved text.
use std::borrow::Cow;

use pumpkin_nbt::tag::NbtTag;
use pumpkin_util::text::{TextComponent, TextComponentBase, TextContent};

use crate::command::CommandSource;
use crate::command::argument_types::argument_type::ArgumentType;
use crate::command::argument_types::entity_selector::EntitySelector;
use crate::command::argument_types::entity_selector::parser::EntitySelectorParser;
use crate::command::argument_types::nbt_path::NbtPathArgumentType;
use crate::command::string_reader::StringReader;
use crate::entity::EntityBase;

const MAX_DEPTH: u32 = 100;

fn parse_selector(text: &str) -> Option<EntitySelector> {
    let mut reader = StringReader::new(text);
    EntitySelectorParser::new(&mut reader, true)
        .parse_and_consume()
        .ok()
}

/// Entities a selector string names for `source` (`@s` is `entity`); an invalid selector names nothing.
fn select(source: &CommandSource, text: &str) -> Vec<std::sync::Arc<dyn EntityBase>> {
    parse_selector(text)
        .and_then(|selector| selector.find_entities(source).ok())
        .unwrap_or_default()
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "the signature matches its siblings"
)]
fn join(parts: Vec<TextComponentBase>, separator: TextComponentBase) -> Vec<TextComponentBase> {
    let mut out = Vec::new();
    for (i, part) in parts.into_iter().enumerate() {
        if i > 0 {
            out.push(separator.clone());
        }
        out.push(part);
    }
    out
}

fn resolve_score(
    source: &CommandSource,
    entity: Option<&dyn EntityBase>,
    name: &str,
    objective: &str,
) -> String {
    let holder = if name == "*" {
        entity
            .map(super::super::entity::EntityBase::get_scoreboard_name)
            .or_else(|| source.entity.as_ref().map(|e| e.get_scoreboard_name()))
    } else if name.starts_with('@') {
        select(source, name)
            .first()
            .map(|e| e.get_scoreboard_name())
    } else {
        Some(name.to_owned())
    };
    let (Some(holder), Some(world)) = (holder, source.world.as_ref()) else {
        return String::new();
    };
    let scoreboard = world
        .scoreboard
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    scoreboard
        .get_score_value(&holder, objective)
        .map_or_else(String::new, |v| v.to_string())
}

fn resolve_nbt(
    source: &CommandSource,
    nbt: &str,
    interpret: bool,
    storage: Option<&str>,
    separator: Option<&str>,
) -> Vec<TextComponentBase> {
    // Only command storage is read here; block entity and entity data are not resolved.
    let (Some(storage), Some(server)) = (storage, source.server.as_ref()) else {
        return Vec::new();
    };
    let compound = server
        .command_storage
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get(storage)
        .cloned()
        .unwrap_or_default();
    let mut reader = StringReader::new(nbt);
    let Ok(path) = <NbtPathArgumentType as ArgumentType<CommandSource>>::parse(
        &NbtPathArgumentType,
        &mut reader,
    ) else {
        return Vec::new();
    };
    let Ok(tags) = path.get(&NbtTag::Compound(compound)) else {
        return Vec::new();
    };
    let parts: Vec<TextComponentBase> = tags
        .iter()
        .map(|tag| {
            if interpret
                && let NbtTag::String(s) = tag
                && let Ok(parsed) = serde_json::from_str::<TextComponent>(s)
            {
                parsed.0
            } else {
                crate::command::commands::data::snbt_colorful_display(tag, 0).0
            }
        })
        .collect();
    join(
        parts,
        TextComponent::text(separator.unwrap_or(", ").to_owned()).0,
    )
}

#[expect(
    clippy::useless_let_if_seq,
    reason = "the branches follow vanilla's statements"
)]
fn resolve_base(
    source: &CommandSource,
    entity: Option<&dyn EntityBase>,
    base: &TextComponentBase,
    depth: u32,
) -> TextComponentBase {
    if depth > MAX_DEPTH {
        return base.clone();
    }
    let mut out = base.clone();
    let mut prefix: Vec<TextComponentBase> = Vec::new();
    match &*base.content {
        TextContent::Score { score } => {
            *out.content = TextContent::Text {
                text: Cow::Owned(resolve_score(source, entity, &score.name, &score.objective)),
            };
        }
        TextContent::EntityNames {
            selector,
            separator,
        } => {
            let names: Vec<TextComponentBase> = select(source, selector)
                .iter()
                .map(|e| e.get_display_name().0)
                .collect();
            let separator = separator.as_ref().map_or_else(
                || {
                    let mut sep = TextComponent::text(", ").0;
                    sep.style.color = Some(pumpkin_util::text::color::Color::Named(
                        pumpkin_util::text::color::NamedColor::Gray,
                    ));
                    sep
                },
                |s| TextComponent::text(s.to_string()).0,
            );
            *out.content = TextContent::Text {
                text: Cow::Borrowed(""),
            };
            prefix = join(names, separator);
        }
        TextContent::Nbt {
            nbt,
            interpret,
            storage,
            separator,
            ..
        } => {
            *out.content = TextContent::Text {
                text: Cow::Borrowed(""),
            };
            prefix = resolve_nbt(
                source,
                nbt,
                *interpret,
                storage.as_deref(),
                separator.as_deref(),
            );
        }
        TextContent::Translate {
            translate,
            bedrock_translate,
            with,
        } => {
            let with = with
                .iter()
                .map(|w| resolve_base(source, entity, w, depth + 1))
                .collect();
            *out.content = TextContent::Translate {
                translate: translate.clone(),
                bedrock_translate: bedrock_translate.clone(),
                with,
            };
        }
        _ => {}
    }
    // vanilla `ComponentUtils.formatList`: a single resolved element is the component itself (no wrapper)
    let mut replaced = false;
    if prefix.len() == 1
        && *base.style == pumpkin_util::text::style::Style::default()
        && let Some(only) = prefix.pop()
    {
        out = only;
        replaced = true;
    }
    // the replacing element keeps its own children, then the component's resolved siblings follow
    let mut extra = if replaced {
        std::mem::take(&mut out.extra)
    } else {
        prefix
    };
    extra.extend(
        base.extra
            .iter()
            .map(|c| resolve_base(source, entity, c, depth + 1)),
    );
    out.extra = extra;
    out
}

/// Resolves every `score`, `selector` and `nbt` content of `component` for `source` (`entity` is the `@s` of the
/// text, usually the command source's entity).
#[must_use]
pub fn resolve_component(
    source: &CommandSource,
    entity: Option<&dyn EntityBase>,
    component: &TextComponent,
) -> TextComponent {
    TextComponent(resolve_base(source, entity, &component.0, 0))
}
