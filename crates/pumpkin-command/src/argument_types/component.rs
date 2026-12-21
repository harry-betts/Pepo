use pumpkin_data::translation;
use pumpkin_util::text::TextComponent;

use crate::argument_types::argument_type::{ArgumentType, JavaClientArgumentType};
use crate::context::command_context::CommandContext;
use crate::errors::command_syntax_error::CommandSyntaxError;
use crate::errors::error_types::CommandErrorType;
use crate::string_reader::StringReader;
use pumpkin_nbt::tag::NbtTag;

/// Component content types the `TextComponent` deserializer does not model (`score`, `selector`,
/// `keybind`, `nbt`) are checked for their required string fields and replaced by empty text so the
/// remaining style fields are still validated.
fn neutralise_content_keys(value: &mut serde_json::Value) {
    use serde_json::Value;
    match value {
        Value::Array(items) => items.iter_mut().for_each(neutralise_content_keys),
        Value::Object(map) => {
            let ok = |v: Option<&Value>, keys: &[&str]| {
                v.and_then(Value::as_object)
                    .is_some_and(|o| keys.iter().all(|k| o.get(*k).is_some_and(Value::is_string)))
            };
            let replace = (map.contains_key("score")
                && ok(map.get("score"), &["name", "objective"]))
                || map.get("selector").is_some_and(Value::is_string)
                || map.get("keybind").is_some_and(Value::is_string)
                || (map.get("nbt").is_some_and(Value::is_string)
                    && (map.get("block").is_some_and(Value::is_string)
                        || map.get("entity").is_some_and(Value::is_string)
                        || map.get("storage").is_some_and(Value::is_string)));
            if replace {
                for k in [
                    "score",
                    "selector",
                    "keybind",
                    "nbt",
                    "block",
                    "entity",
                    "storage",
                    "interpret",
                    "separator",
                ] {
                    map.remove(k);
                }
                map.insert("text".to_string(), Value::String(String::new()));
            }
            if let Some(extra) = map.get_mut("extra") {
                neutralise_content_keys(extra);
            }
        }
        _ => {}
    }
}

fn nbt_to_json(tag: &NbtTag) -> serde_json::Value {
    use serde_json::Value;
    match tag {
        NbtTag::Byte(b) => Value::Bool(*b != 0),
        NbtTag::Short(v) => Value::from(*v),
        NbtTag::Int(v) => Value::from(*v),
        NbtTag::Long(v) => Value::from(*v),
        NbtTag::Float(v) => Value::from(f64::from(*v)),
        NbtTag::Double(v) => Value::from(*v),
        NbtTag::String(s) => Value::String(s.to_string()),
        NbtTag::List(items) => Value::Array(items.iter().map(nbt_to_json).collect()),
        NbtTag::Compound(c) => Value::Object(
            c.child_tags
                .iter()
                .map(|(k, v)| (k.to_string(), nbt_to_json(v)))
                .collect(),
        ),
        _ => Value::Null,
    }
}
use crate::suggestion::suggestions::{Suggestions, SuggestionsBuilder};

pub const ERROR_INVALID_JSON: CommandErrorType<1> = CommandErrorType::new(
    translation::java::ARGUMENT_COMPONENT_INVALID,
    translation::java::ARGUMENT_COMPONENT_INVALID,
);

#[derive(Clone, Copy)]
pub struct ComponentArgumentType;

impl<S: crate::source::CommandSource> ArgumentType<S> for ComponentArgumentType {
    type Item = TextComponent;

    fn parse(&self, reader: &mut StringReader) -> Result<Self::Item, CommandSyntaxError> {
        // Vanilla parses the SNBT grammar (no trailing whitespace is consumed) and decodes the
        // resulting tag with the component codec.
        let start = reader.cursor();
        let tag = crate::snbt::SnbtParser::parse_for_commands(reader)?;
        match &tag {
            NbtTag::String(s) => Ok(TextComponent::text(s.to_string())),
            NbtTag::Compound(_) | NbtTag::List(_) => {
                let invalid = |reader: &mut StringReader, message: String| {
                    reader.set_cursor(start);
                    ERROR_INVALID_JSON.create(reader, TextComponent::text(message))
                };
                let value = nbt_to_json(&tag);
                if let serde_json::Value::Array(items) = &value
                    && (items.is_empty()
                        || items.iter().any(|i| {
                            !matches!(
                                i,
                                serde_json::Value::String(_)
                                    | serde_json::Value::Object(_)
                                    | serde_json::Value::Array(_)
                            )
                        }))
                {
                    return Err(invalid(
                        reader,
                        "Don't know how to turn this into a Component".to_string(),
                    ));
                }
                serde_json::from_value::<TextComponent>(value.clone())
                    .or_else(|_| {
                        let mut neutral = value;
                        neutralise_content_keys(&mut neutral);
                        serde_json::from_value::<TextComponent>(neutral)
                    })
                    .map_err(|e| invalid(reader, e.to_string()))
            }
            _ => {
                reader.set_cursor(start);
                Err(ERROR_INVALID_JSON.create(
                    reader,
                    TextComponent::text("Don't know how to turn this into a Component"),
                ))
            }
        }
    }

    fn client_side_parser(&'_ self) -> JavaClientArgumentType {
        JavaClientArgumentType::Component
    }

    fn list_suggestions(
        &self,
        _context: &CommandContext<S>,
        builder: SuggestionsBuilder,
    ) -> Suggestions {
        // vanilla `ComponentArgument` reads its SNBT with the same suggesting parser as the NBT arguments
        crate::snbt::SnbtParser::parse_for_suggestions(builder)
    }
}

impl ComponentArgumentType {
    pub fn get<S: crate::source::CommandSource>(
        context: &CommandContext<S>,
        name: &str,
    ) -> Result<TextComponent, CommandSyntaxError> {
        context.get_argument::<TextComponent>(name).cloned()
    }
}
