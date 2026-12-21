use std::collections::HashMap;

use pumpkin_data::tag::{RegistryKey, get_tag_ids};
use pumpkin_data::{Block, BlockStateId, translation};
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_nbt::tag::NbtTag;
use pumpkin_util::text::TextComponent;

use crate::argument_types::argument_type::{ArgumentType, JavaClientArgumentType};
use crate::argument_types::block::INVALID_BLOCK_ERROR_TYPE;
use crate::argument_types::nbt::NbtCompoundArgumentType;
use crate::argument_types::nbt_path::compare_nbt;
use crate::context::command_context::CommandContext;
use crate::errors::command_syntax_error::CommandSyntaxError;
use crate::errors::error_types::CommandErrorType;
use crate::string_reader::StringReader;
use crate::suggestion::suggestions::{Suggestions, SuggestionsBuilder};

pub const ERROR_UNKNOWN_TAG: CommandErrorType<1> = CommandErrorType::new(
    translation::java::ARGUMENTS_BLOCK_TAG_UNKNOWN,
    translation::java::ARGUMENTS_BLOCK_TAG_UNKNOWN,
);

pub const ERROR_NO_VALUE: CommandErrorType<1> = CommandErrorType::new(
    translation::java::ARGUMENT_BLOCK_PROPERTY_NOVALUE,
    translation::java::ARGUMENT_BLOCK_PROPERTY_NOVALUE,
);

pub const ERROR_UNCLOSED_PROPERTIES: CommandErrorType<0> = CommandErrorType::new(
    translation::java::ARGUMENT_BLOCK_PROPERTY_UNCLOSED,
    translation::java::ARGUMENT_BLOCK_PROPERTY_UNCLOSED,
);

#[derive(Clone, Debug)]
pub enum BlockPredicate {
    Block {
        block: &'static Block,
        properties: HashMap<String, String>,
        nbt: Option<NbtCompound>,
    },
    Tag {
        tag_name: String,
        block_ids: Vec<u16>,
        properties: HashMap<String, String>,
        nbt: Option<NbtCompound>,
    },
}

impl BlockPredicate {
    /// Tests a block state; `block_entity_nbt` is only called when the predicate has NBT.
    #[must_use]
    pub fn test(
        &self,
        state_id: BlockStateId,
        block_entity_nbt: impl FnOnce() -> Option<NbtCompound>,
    ) -> bool {
        let block = Block::from_state_id(state_id);
        let (matches_block, properties, nbt) = match self {
            Self::Block {
                block: expected,
                properties,
                nbt,
            } => (block.id == expected.id, properties, nbt),
            Self::Tag {
                block_ids,
                properties,
                nbt,
                ..
            } => (block_ids.contains(&block.id.as_u16()), properties, nbt),
        };
        if !matches_block {
            return false;
        }

        if !properties.is_empty() {
            let Some(state_properties) = block.properties(state_id) else {
                return false;
            };
            let state_properties = state_properties.to_props();
            let all_match = properties.iter().all(|(key, value)| {
                state_properties
                    .iter()
                    .any(|p| p.key().to_str() == key && p.value_str() == value)
            });
            if !all_match {
                return false;
            }
        }

        nbt.as_ref().is_none_or(|expected| {
            block_entity_nbt().is_some_and(|actual| {
                compare_nbt(
                    &NbtTag::Compound(expected.clone()),
                    &NbtTag::Compound(actual),
                )
            })
        })
    }

    #[must_use]
    pub const fn requires_nbt(&self) -> bool {
        match self {
            Self::Block { nbt, .. } | Self::Tag { nbt, .. } => nbt.is_some(),
        }
    }
}

pub const ERROR_UNKNOWN_PROPERTY: CommandErrorType<2> = CommandErrorType::new(
    translation::java::ARGUMENT_BLOCK_PROPERTY_UNKNOWN,
    translation::java::ARGUMENT_BLOCK_PROPERTY_UNKNOWN,
);

pub const ERROR_DUPLICATE_PROPERTY: CommandErrorType<2> = CommandErrorType::new(
    translation::java::ARGUMENT_BLOCK_PROPERTY_DUPLICATE,
    translation::java::ARGUMENT_BLOCK_PROPERTY_DUPLICATE,
);

pub const ERROR_INVALID_VALUE: CommandErrorType<3> = CommandErrorType::new(
    translation::java::ARGUMENT_BLOCK_PROPERTY_INVALID,
    translation::java::ARGUMENT_BLOCK_PROPERTY_INVALID,
);

pub const ERROR_NO_VALUE_2: CommandErrorType<2> = CommandErrorType::new(
    translation::java::ARGUMENT_BLOCK_PROPERTY_NOVALUE,
    translation::java::ARGUMENT_BLOCK_PROPERTY_NOVALUE,
);

/// Every property of `block` with the values its states can take.
fn block_property_values(block: &'static Block) -> Vec<(String, Vec<String>)> {
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    for state in block.states {
        let Some(props) = block.properties(state.id) else {
            continue;
        };
        for p in props.to_props() {
            let key = p.key().to_str().to_string();
            let value = p.value_str().to_string();
            match out.iter_mut().find(|(k, _)| *k == key) {
                Some((_, values)) => {
                    if !values.contains(&value) {
                        values.push(value);
                    }
                }
                None => out.push((key, vec![value])),
            }
        }
    }
    out
}

/// Vanilla `BlockStateParser.readProperties` (validated against `block`) when `block` is given,
/// else `readVagueProperties` (tags: names and values are not validated).
pub(crate) fn parse_properties(
    reader: &mut StringReader,
    block: Option<&'static Block>,
) -> Result<HashMap<String, String>, CommandSyntaxError> {
    let mut properties: HashMap<String, String> = HashMap::new();
    if reader.peek() != Some('[') {
        return Ok(properties);
    }
    let known = block.map(block_property_values);
    let block_name = block
        .map(|b| format!("minecraft:{}", b.name))
        .unwrap_or_default();
    reader.skip();
    reader.skip_whitespace();
    while reader.can_read_char() && reader.peek() != Some(']') {
        reader.skip_whitespace();
        let start_key = reader.cursor();
        let key = reader.read_string()?;
        let values = if let Some(known) = &known {
            if let Some((_, values)) = known.iter().find(|(k, _)| *k == key) {
                Some(values)
            } else {
                reader.set_cursor(start_key);
                return Err(ERROR_UNKNOWN_PROPERTY.create(
                    reader,
                    TextComponent::text(block_name),
                    TextComponent::text(key),
                ));
            }
        } else {
            None
        };
        if properties.contains_key(&key) {
            reader.set_cursor(start_key);
            return Err(ERROR_DUPLICATE_PROPERTY.create(
                reader,
                TextComponent::text(key),
                TextComponent::text(block_name),
            ));
        }
        reader.skip_whitespace();
        if !reader.can_read_char() || reader.peek() != Some('=') {
            return Err(ERROR_NO_VALUE_2.create(
                reader,
                TextComponent::text(block_name),
                TextComponent::text(key),
            ));
        }
        reader.skip();
        reader.skip_whitespace();
        let start_val = reader.cursor();
        let value = reader.read_string()?;
        if let Some(values) = values
            && !values.contains(&value)
        {
            reader.set_cursor(start_val);
            return Err(ERROR_INVALID_VALUE.create(
                reader,
                TextComponent::text(block_name),
                TextComponent::text(value),
                TextComponent::text(key),
            ));
        }
        properties.insert(key, value);
        reader.skip_whitespace();
        if reader.can_read_char() {
            if reader.peek() == Some(',') {
                reader.skip();
            } else if reader.peek() != Some(']') {
                return Err(ERROR_UNCLOSED_PROPERTIES.create(reader));
            }
        }
    }
    if reader.can_read_char() {
        reader.skip();
    } else {
        return Err(ERROR_UNCLOSED_PROPERTIES.create(reader));
    }
    Ok(properties)
}

fn parse_nbt(reader: &mut StringReader) -> Result<Option<NbtCompound>, CommandSyntaxError> {
    if reader.peek() == Some('{') {
        let tag =
            ArgumentType::<crate::source::DummySource>::parse(&NbtCompoundArgumentType, reader)?;
        Ok(Some(tag))
    } else {
        Ok(None)
    }
}

pub struct BlockPredicateArgumentType;

impl<S: crate::source::CommandSource> ArgumentType<S> for BlockPredicateArgumentType {
    type Item = BlockPredicate;

    fn parse(&self, reader: &mut StringReader) -> Result<Self::Item, CommandSyntaxError> {
        if reader.peek() == Some('#') {
            let tag_start = reader.cursor();
            reader.skip();
            let start = reader.cursor();
            while let Some(c) = reader.peek() {
                if c.is_alphanumeric() || c == '_' || c == ':' || c == '/' || c == '.' || c == '-' {
                    reader.skip();
                } else {
                    break;
                }
            }
            let tag_str = &reader.string()[start..reader.cursor()];
            let normalized = if tag_str.contains(':') {
                tag_str.to_string()
            } else {
                format!("minecraft:{tag_str}")
            };
            let stripped = normalized.strip_prefix("minecraft:").unwrap_or(&normalized);

            let tag_ids = get_tag_ids(RegistryKey::Block, &normalized)
                .or_else(|| get_tag_ids(RegistryKey::Block, stripped));

            // vanilla `BlockStateParser.readTag`: a tag the registry does not have is a parse error
            let Some(tag_ids) = tag_ids else {
                reader.set_cursor(tag_start);
                return Err(ERROR_UNKNOWN_TAG.create(reader, TextComponent::text(normalized)));
            };
            let block_ids = tag_ids.to_vec();

            let properties = parse_properties(reader, None)?;
            let nbt = parse_nbt(reader)?;

            Ok(BlockPredicate::Tag {
                tag_name: normalized,
                block_ids,
                properties,
                nbt,
            })
        } else {
            let start = reader.cursor();
            while let Some(c) = reader.peek() {
                if c.is_alphanumeric() || c == '_' || c == ':' || c == '/' || c == '.' || c == '-' {
                    reader.skip();
                } else {
                    break;
                }
            }
            let block_str = &reader.string()[start..reader.cursor()];
            let normalized = if block_str.contains(':') {
                block_str.to_string()
            } else {
                format!("minecraft:{block_str}")
            };

            let Some(block) = Block::from_name(&normalized) else {
                reader.set_cursor(start);
                return Err(
                    INVALID_BLOCK_ERROR_TYPE.create(reader, TextComponent::text(normalized))
                );
            };

            let properties = parse_properties(reader, Some(block))?;
            let nbt = parse_nbt(reader)?;

            Ok(BlockPredicate::Block {
                block,
                properties,
                nbt,
            })
        }
    }

    fn client_side_parser(&self) -> JavaClientArgumentType {
        JavaClientArgumentType::BlockPredicate
    }

    fn examples(&self) -> Vec<String> {
        vec![
            "stone".to_string(),
            "minecraft:stone".to_string(),
            "stone[foo=bar]".to_string(),
            "#stone".to_string(),
            "#stone[foo=bar]{baz=nbt}".to_string(),
        ]
    }

    fn list_suggestions(
        &self,
        _context: &CommandContext<S>,
        builder: SuggestionsBuilder,
    ) -> Suggestions {
        crate::argument_types::registry_suggest::suggest_block_state(builder, true)
    }
}

impl BlockPredicateArgumentType {
    pub fn get<S: crate::source::CommandSource>(
        context: &CommandContext<S>,
        name: &str,
    ) -> Result<BlockPredicate, CommandSyntaxError> {
        Ok(context.get_argument::<BlockPredicate>(name)?.clone())
    }
}
