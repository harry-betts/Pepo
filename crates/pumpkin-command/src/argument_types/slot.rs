use crate::argument_types::argument_type::{ArgumentType, JavaClientArgumentType};
use crate::context::command_context::CommandContext;
use crate::errors::command_syntax_error::CommandSyntaxError;
use crate::errors::error_types::CommandErrorType;
use crate::string_reader::StringReader;
use crate::suggestion::suggestions::{Suggestions, SuggestionsBuilder};
use pumpkin_data::slot_ranges::{
    SLOT_RANGE_ALL_NAMES, SLOT_RANGE_SINGLE_SLOT_NAMES, get_slot_range,
};
use pumpkin_data::translation;
use pumpkin_util::text::TextComponent;

pub const UNKNOWN_SLOT_ERROR_TYPE: CommandErrorType<1> = CommandErrorType::new(
    translation::java::SLOT_UNKNOWN,
    translation::java::SLOT_UNKNOWN,
);

pub const ONLY_SINGLE_SLOT_ALLOWED_ERROR_TYPE: CommandErrorType<1> = CommandErrorType::new(
    translation::java::SLOT_ONLY_SINGLE_ALLOWED,
    translation::java::SLOT_ONLY_SINGLE_ALLOWED,
);

static ERROR_UNKNOWN_SLOT_SOURCE: CommandErrorType<1> = CommandErrorType::new(
    translation::java::COMMAND_EXCEPTION,
    translation::java::COMMAND_EXCEPTION,
);

pub struct SlotArgumentType;

impl<S: crate::source::CommandSource> ArgumentType<S> for SlotArgumentType {
    type Item = usize;

    fn parse(&self, reader: &mut StringReader) -> Result<Self::Item, CommandSyntaxError> {
        let start = reader.cursor();
        reader.read_until_space();
        let name = &reader.string()[start..reader.cursor()];

        match get_slot_range(name) {
            Some([slot]) => Ok(*slot),
            Some(_) => Err(ONLY_SINGLE_SLOT_ALLOWED_ERROR_TYPE
                .create(reader, TextComponent::text(name.to_string()))),
            None => {
                Err(UNKNOWN_SLOT_ERROR_TYPE.create(reader, TextComponent::text(name.to_string())))
            }
        }
    }

    fn client_side_parser(&'_ self) -> JavaClientArgumentType {
        JavaClientArgumentType::ItemSlot
    }

    fn list_suggestions(
        &self,
        _context: &CommandContext<S>,
        builder: SuggestionsBuilder,
    ) -> Suggestions {
        builder
            .filter_and_suggest(&SLOT_RANGE_SINGLE_SLOT_NAMES)
            .build()
    }

    fn examples(&self) -> Vec<String> {
        examples!("weapon", "container.2", "enderchest.0")
    }
}

impl_copy_get!(SlotArgumentType, usize);

/// Mirrors vanilla's `SlotSourceArgument`: a slot range name, else a slot-source resource id,
/// else an inline SNBT slot source.
///
/// Only slot range names resolve here; anything else yields an
/// empty range that is rejected with `slot.unknown` when the argument is read at execution.
pub struct SlotsArgumentType;

const fn is_identifier_char(c: char) -> bool {
    matches!(c, '0'..='9' | 'a'..='z' | '_' | ':' | '/' | '.' | '-')
}

impl<S: crate::source::CommandSource> ArgumentType<S> for SlotsArgumentType {
    type Item = &'static [usize];

    fn parse(&self, reader: &mut StringReader) -> Result<Self::Item, CommandSyntaxError> {
        let start = reader.cursor();
        reader.read_until_space();
        let name = reader.string()[start..reader.cursor()].to_string();
        if let Some(slots) = get_slot_range(&name) {
            return Ok(slots);
        }
        reader.set_cursor(start);
        if reader.peek().is_some_and(is_identifier_char) {
            while reader.peek().is_some_and(is_identifier_char) {
                reader.skip();
            }
            // vanilla resolves the id against the slot source registry while parsing
            let id = &reader.string()[start..reader.cursor()];
            let id = if id.contains(':') {
                id.to_owned()
            } else {
                format!("minecraft:{id}")
            };
            if !crate::resource_lookup::resource_known("slot_source", &id) {
                return Err(ERROR_UNKNOWN_SLOT_SOURCE.create(
                    reader,
                    TextComponent::text(format!(
                        "Unknown element {id} in registry minecraft:slot_source"
                    )),
                ));
            }
            return Ok(&[]);
        }
        crate::snbt::SnbtParser::parse_for_commands(reader).map(|_| &[][..])
    }

    fn client_side_parser(&'_ self) -> JavaClientArgumentType {
        JavaClientArgumentType::ItemSlots
    }

    fn list_suggestions(
        &self,
        _context: &CommandContext<S>,
        builder: SuggestionsBuilder,
    ) -> Suggestions {
        builder.filter_and_suggest(&SLOT_RANGE_ALL_NAMES).build()
    }

    fn examples(&self) -> Vec<String> {
        examples!("weapon", "container.2", "enderchest.*")
    }
}

impl SlotsArgumentType {
    /// Returns the parsed slots; an unresolved slot source is `slot.unknown`.
    pub fn get<S: crate::source::CommandSource>(
        context: &CommandContext<S>,
        name: &str,
    ) -> Result<&'static [usize], CommandSyntaxError> {
        let slots: &'static [usize] = context.get_argument::<&'static [usize]>(name)?;
        if slots.is_empty() {
            let text = context
                .arguments
                .get(name)
                .map(|a| a.range.substring_slice(context.input.as_str()).to_string())
                .unwrap_or_default();
            return Err(UNKNOWN_SLOT_ERROR_TYPE.create_without_context(TextComponent::text(text)));
        }
        Ok(slots)
    }
}

impl SlotsArgumentType {
    /// Vanilla's `SlotArgument`-style resolution at execution time: a wildcard range is rejected
    /// with `slot.only_single_allowed`, not at parse time.
    pub fn get_single<S: crate::source::CommandSource>(
        context: &CommandContext<S>,
        name: &str,
    ) -> Result<usize, CommandSyntaxError> {
        let slots = Self::get(context, name)?;
        if let [slot] = slots {
            Ok(*slot)
        } else {
            let text = context
                .arguments
                .get(name)
                .map(|a| a.range.substring_slice(context.input.as_str()).to_string())
                .unwrap_or_default();
            Err(ONLY_SINGLE_SLOT_ALLOWED_ERROR_TYPE
                .create_without_context(TextComponent::text(text)))
        }
    }
}
