use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::data_component::DataComponent;
use pumpkin_data::data_component_impl::DataComponentImpl;
use pumpkin_data::tag::{RegistryKey, get_tag_ids};
use pumpkin_data::translation;
use pumpkin_util::text::TextComponent;

use crate::argument_types::argument_type::{ArgumentType, JavaClientArgumentType};
use crate::context::command_context::CommandContext;
use crate::errors::command_syntax_error::CommandSyntaxError;
use crate::errors::error_types::CommandErrorType;
use crate::string_reader::StringReader;
use crate::suggestion::suggestions::{Suggestions, SuggestionsBuilder};

pub const ERROR_UNKNOWN_ITEM: CommandErrorType<1> = CommandErrorType::new(
    translation::java::ARGUMENT_ITEM_ID_INVALID,
    translation::java::ARGUMENT_ITEM_ID_INVALID,
);

pub const ERROR_UNKNOWN_TAG: CommandErrorType<1> = CommandErrorType::new(
    translation::java::ARGUMENTS_ITEM_TAG_UNKNOWN,
    translation::java::ARGUMENTS_ITEM_TAG_UNKNOWN,
);

#[derive(Clone)]
pub enum ItemPredicate {
    Item(&'static Item, super::item::ComponentPatch),
    Tag(Vec<u16>, super::item::ComponentPatch),
    Any,
    AnyComponents(super::item::ComponentPatch),
}

impl ItemPredicate {
    fn components_match(stack: &ItemStack, components: &[(DataComponent, Option<Box<dyn DataComponentImpl>>)]) -> bool {
        components.iter().all(|(id, expected)| match expected {
            Some(expected) => stack.get_data_component_by_id(*id)
                .is_some_and(|actual| expected.equal(actual)),
            None => stack.get_data_component_by_id(*id).is_none(),
        })
    }

    #[must_use]
    pub fn test(&self, stack: &ItemStack) -> bool {
        match self {
            Self::Any => true,
            Self::AnyComponents(components) => Self::components_match(stack, components),
            Self::Item(item, components) => stack.get_item().id == item.id
                && Self::components_match(stack, components),
            Self::Tag(tag, components) => tag.contains(&stack.get_item().id)
                && Self::components_match(stack, components),
        }
    }
}

fn parse_components(reader: &mut StringReader) -> Result<super::item::ComponentPatch, CommandSyntaxError> {
    if reader.peek() == Some('[') {
        super::item::read_components(reader)
    } else {
        Ok(Vec::new())
    }
}

pub struct ItemPredicateArgumentType;

impl<S: crate::source::CommandSource> ArgumentType<S> for ItemPredicateArgumentType {
    type Item = ItemPredicate;

    fn parse(&self, reader: &mut StringReader) -> Result<Self::Item, CommandSyntaxError> {
        if reader.peek() == Some('#') {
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

            let tag_ids = get_tag_ids(RegistryKey::Item, &normalized)
                .or_else(|| get_tag_ids(RegistryKey::Item, stripped));

            let items = match tag_ids {
                Some(ids) => ids.to_vec(),
                None => {
                    return Err(ERROR_UNKNOWN_TAG.create(reader, TextComponent::text(normalized)));
                }
            };

            let components = parse_components(reader)?;
            skip_nbt(reader);
            Ok(ItemPredicate::Tag(items, components))
        } else {
            let start = reader.cursor();
            while let Some(c) = reader.peek() {
                if c.is_alphanumeric()
                    || c == '_'
                    || c == ':'
                    || c == '/'
                    || c == '.'
                    || c == '-'
                    || c == '*'
                {
                    reader.skip();
                } else {
                    break;
                }
            }
            let item_str = &reader.string()[start..reader.cursor()];
            if item_str == "*" {
                let components = parse_components(reader)?;
                skip_nbt(reader);
                return Ok(if components.is_empty() {
                    ItemPredicate::Any
                } else {
                    ItemPredicate::AnyComponents(components)
                });
            }

            let normalized = if item_str.contains(':') {
                item_str.to_string()
            } else {
                format!("minecraft:{item_str}")
            };
            let stripped = normalized.strip_prefix("minecraft:").unwrap_or(&normalized);

            let item = Item::from_registry_key(&normalized)
                .or_else(|| Item::from_registry_key(stripped))
                .ok_or_else(|| {
                    reader.set_cursor(start);
                    ERROR_UNKNOWN_ITEM.create(reader, TextComponent::text(normalized))
                })?;

            let components = parse_components(reader)?;
            skip_nbt(reader);
            Ok(ItemPredicate::Item(item, components))
        }
    }

    fn client_side_parser(&self) -> JavaClientArgumentType {
        JavaClientArgumentType::ItemPredicate
    }

    fn examples(&self) -> Vec<String> {
        vec![
            "stick".to_string(),
            "minecraft:stick".to_string(),
            "#stick".to_string(),
            "#stick{foo:'bar'}".to_string(),
        ]
    }

    fn list_suggestions(
        &self,
        _context: &CommandContext<S>,
        builder: SuggestionsBuilder,
    ) -> Suggestions {
        builder.build()
    }
}

fn skip_nbt(reader: &mut StringReader) {
    if reader.peek() == Some('{') {
        reader.skip();
        let mut depth = 1;
        while reader.can_read_char() && depth > 0 {
            match reader.read() {
                Some('{') => depth += 1,
                Some('}') => depth -= 1,
                _ => {}
            }
        }
    }
}

impl ItemPredicateArgumentType {
    pub fn get<S: crate::source::CommandSource>(
        context: &CommandContext<S>,
        name: &str,
    ) -> Result<ItemPredicate, CommandSyntaxError> {
        Ok(context.get_argument::<ItemPredicate>(name)?.clone())
    }
}
