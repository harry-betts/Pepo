//! Arguments the Java client parses with vanilla's parser.
//!
//! The server reads them with an existing argument type, while the client
//! is told the parser vanilla declares for that argument, so its
//! highlighting, validation and completion match vanilla's.

use pumpkin_protocol::java::client::play::SuggestionProviders;
use pumpkin_util::identifier::Identifier;

use crate::argument_types::FromStringReader;
use crate::argument_types::argument_type::{ArgumentType, JavaClientArgumentType};
use crate::context::command_context::CommandContext;
use crate::errors::command_syntax_error::CommandSyntaxError;
use crate::source::CommandSource;
use crate::string_reader::StringReader;
use crate::suggestion::suggestions::{Suggestions, SuggestionsBuilder};

/// Parses like `inner`, declared to the client as `client`.
pub struct ClientParsed<A> {
    pub inner: A,
    pub client: JavaClientArgumentType,
}

impl<A> ClientParsed<A> {
    pub const fn new(inner: A, client: JavaClientArgumentType) -> Self {
        Self { inner, client }
    }
}

impl<S: CommandSource, A: ArgumentType<S>> ArgumentType<S> for ClientParsed<A> {
    type Item = A::Item;

    fn parse(&self, reader: &mut StringReader) -> Result<Self::Item, CommandSyntaxError> {
        self.inner.parse(reader)
    }

    fn parse_with_source(
        &self,
        reader: &mut StringReader,
        source: &S,
    ) -> Result<Self::Item, CommandSyntaxError> {
        self.inner.parse_with_source(reader, source)
    }

    fn list_suggestions(
        &self,
        context: &CommandContext<S>,
        builder: SuggestionsBuilder,
    ) -> Suggestions {
        self.inner.list_suggestions(context, builder)
    }

    fn client_side_parser(&self) -> JavaClientArgumentType {
        self.client.clone()
    }

    fn override_suggestion_providers(&self) -> Option<SuggestionProviders> {
        self.inner.override_suggestion_providers()
    }

    fn examples(&self) -> Vec<String> {
        self.inner.examples()
    }
}

/// An identifier (`namespace:path`, the namespace defaulting to
/// `minecraft`), as its full string.
pub struct IdStringArgumentType;

impl<S: CommandSource> ArgumentType<S> for IdStringArgumentType {
    type Item = String;

    fn parse(&self, reader: &mut StringReader) -> Result<String, CommandSyntaxError> {
        Ok(Identifier::from_reader(reader)?.to_string())
    }

    fn client_side_parser(&self) -> JavaClientArgumentType {
        JavaClientArgumentType::ResourceLocation
    }

    fn examples(&self) -> Vec<String> {
        examples!("foo", "foo:bar")
    }
}

impl IdStringArgumentType {
    /// The parsed id, as `namespace:path`.
    pub fn get<'a, S: CommandSource>(
        context: &'a CommandContext<S>,
        name: &str,
    ) -> Result<&'a str, CommandSyntaxError> {
        Ok(context.get_argument::<String>(name)?.as_str())
    }
}

/// Vanilla's `ResourceOrIdArgument` grammar: an identifier, or else an inline SNBT value.
///
/// Yields the identifier as `namespace:path`, or the raw SNBT text for an inline definition
/// (which no registry lookup resolves yet). Empty or non-identifier, non-SNBT input fails with the
/// SNBT parser's error, like vanilla.
pub struct ResourceOrIdStringArgumentType;

impl<S: CommandSource> ArgumentType<S> for ResourceOrIdStringArgumentType {
    type Item = String;

    fn parse(&self, reader: &mut StringReader) -> Result<String, CommandSyntaxError> {
        let start = reader.cursor();
        let is_id_char = |c: char| matches!(c, '0'..='9' | 'a'..='z' | '_' | ':' | '/' | '.' | '-');
        if reader.peek().is_some_and(is_id_char) {
            return Ok(Identifier::from_reader(reader)?.to_string());
        }
        crate::snbt::SnbtParser::parse_for_commands(reader)?;
        Ok(reader.string()[start..reader.cursor()].to_owned())
    }

    fn client_side_parser(&self) -> JavaClientArgumentType {
        JavaClientArgumentType::ResourceLocation
    }

    fn examples(&self) -> Vec<String> {
        examples!("foo", "foo:bar", "{}")
    }
}

static ERROR_NO_SUCH_ELEMENT: crate::errors::error_types::CommandErrorType<2> =
    crate::errors::error_types::CommandErrorType::new(
        pumpkin_data::translation::java::ARGUMENT_RESOURCE_OR_ID_NO_SUCH_ELEMENT,
        pumpkin_data::translation::java::ARGUMENT_RESOURCE_OR_ID_NO_SUCH_ELEMENT,
    );

/// [`ResourceOrIdStringArgumentType`] over a registry.
///
/// An id the server's registry lookup does not know fails at parse time with `argument.resource_or_id.no_such_element` (the cursor after the id), like vanilla's `ResourceOrIdArgument`.
///
pub struct CheckedResourceOrIdArgumentType(pub &'static str);

impl<S: CommandSource> ArgumentType<S> for CheckedResourceOrIdArgumentType {
    type Item = String;

    fn parse(&self, reader: &mut StringReader) -> Result<String, CommandSyntaxError> {
        let value = <ResourceOrIdStringArgumentType as ArgumentType<S>>::parse(
            &ResourceOrIdStringArgumentType,
            reader,
        )?;
        if !value.starts_with('{') && !crate::resource_lookup::resource_known(self.0, &value) {
            return Err(ERROR_NO_SUCH_ELEMENT.create(
                reader,
                pumpkin_util::text::TextComponent::text(value),
                pumpkin_util::text::TextComponent::text(format!("minecraft:{}", self.0)),
            ));
        }
        Ok(value)
    }

    fn client_side_parser(&self) -> JavaClientArgumentType {
        JavaClientArgumentType::ResourceLocation
    }

    fn examples(&self) -> Vec<String> {
        examples!("foo", "foo:bar", "{}")
    }
}

static ERROR_INVALID_ENUM: crate::errors::error_types::CommandErrorType<1> =
    crate::errors::error_types::CommandErrorType::new(
        pumpkin_data::translation::java::ARGUMENT_ENUM_INVALID,
        pumpkin_data::translation::java::ARGUMENT_ENUM_INVALID,
    );

/// Vanilla's `StringRepresentableArgument`: one of a fixed set of names; anything else fails with
/// `argument.enum.invalid` after the word was read.
pub struct EnumNameArgumentType(pub &'static [&'static str]);

impl<S: CommandSource> ArgumentType<S> for EnumNameArgumentType {
    type Item = String;

    fn parse(&self, reader: &mut StringReader) -> Result<String, CommandSyntaxError> {
        let name = reader.read_unquoted_string();
        if self.0.contains(&name.as_str()) {
            Ok(name)
        } else {
            Err(ERROR_INVALID_ENUM.create(reader, pumpkin_util::text::TextComponent::text(name)))
        }
    }

    fn client_side_parser(&self) -> JavaClientArgumentType {
        JavaClientArgumentType::String(
            pumpkin_protocol::java::client::play::StringProtoArgBehavior::SingleWord,
        )
    }

    fn list_suggestions(
        &self,
        _context: &CommandContext<S>,
        builder: SuggestionsBuilder,
    ) -> Suggestions {
        builder
            .filter_and_suggest_iter(self.0.iter().map(|s| (*s).to_owned()))
            .build()
    }
}

/// A word (up to the next space) checked by `valid`; invalid words fail with `error` carrying the
/// word, with the cursor at the word's start or end (as the vanilla argument does).
pub struct CheckedWordArgumentType {
    pub valid: fn(&str) -> bool,
    pub error: &'static crate::errors::error_types::CommandErrorType<1>,
    pub cursor_at_start: bool,
}

impl<S: CommandSource> ArgumentType<S> for CheckedWordArgumentType {
    type Item = String;

    fn parse(&self, reader: &mut StringReader) -> Result<String, CommandSyntaxError> {
        let start = reader.cursor();
        while reader.peek().is_some_and(|c| c != ' ') {
            reader.skip();
        }
        let word = reader.string()[start..reader.cursor()].to_owned();
        if (self.valid)(&word) {
            return Ok(word);
        }
        if self.cursor_at_start {
            reader.set_cursor(start);
        }
        Err(self
            .error
            .create(reader, pumpkin_util::text::TextComponent::text(word)))
    }

    fn client_side_parser(&self) -> JavaClientArgumentType {
        JavaClientArgumentType::String(
            pumpkin_protocol::java::client::play::StringProtoArgBehavior::SingleWord,
        )
    }
}

/// Everything up to the next space: what vanilla's criteria and similar
/// arguments read (`ObjectiveCriteriaArgument` reads up to whitespace).
pub struct WordArgumentType;

impl<S: CommandSource> ArgumentType<S> for WordArgumentType {
    type Item = String;

    fn parse(&self, reader: &mut StringReader) -> Result<String, CommandSyntaxError> {
        let start = reader.cursor();
        while reader.peek().is_some_and(|c| c != ' ') {
            reader.skip();
        }
        Ok(reader.string()[start..reader.cursor()].to_owned())
    }

    fn client_side_parser(&self) -> JavaClientArgumentType {
        JavaClientArgumentType::String(
            pumpkin_protocol::java::client::play::StringProtoArgBehavior::SingleWord,
        )
    }

    fn examples(&self) -> Vec<String> {
        examples!("foo", "foo.bar:baz")
    }
}

/// `MessageArgument`: the rest of the line, as the client's `message`
/// parser reads it.
pub struct MessageArgumentType;

impl<S: CommandSource> ArgumentType<S> for MessageArgumentType {
    type Item = String;

    fn parse(&self, reader: &mut StringReader) -> Result<String, CommandSyntaxError> {
        let text = reader.remaining_part().to_owned();
        reader.set_cursor(reader.total_length());
        Ok(text)
    }

    fn client_side_parser(&self) -> JavaClientArgumentType {
        JavaClientArgumentType::Message
    }

    fn examples(&self) -> Vec<String> {
        examples!("Hello world!", "foo", "@e", "Hello @p :)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::DummySource;

    #[test]
    fn ids_and_words_read_what_vanilla_does() {
        let mut reader = StringReader::new("minecraft:chests/simple_dungeon rest");
        assert_eq!(
            ArgumentType::<DummySource>::parse(&IdStringArgumentType, &mut reader).unwrap(),
            "minecraft:chests/simple_dungeon"
        );
        let mut reader = StringReader::new("chests/simple_dungeon");
        assert_eq!(
            ArgumentType::<DummySource>::parse(&IdStringArgumentType, &mut reader).unwrap(),
            "minecraft:chests/simple_dungeon"
        );
        let mut reader = StringReader::new("minecraft.mined:minecraft.stone next");
        assert_eq!(
            ArgumentType::<DummySource>::parse(&WordArgumentType, &mut reader).unwrap(),
            "minecraft.mined:minecraft.stone"
        );
        let mut reader = StringReader::new("hello there @a");
        assert_eq!(
            ArgumentType::<DummySource>::parse(&MessageArgumentType, &mut reader).unwrap(),
            "hello there @a"
        );
        let typed = ClientParsed::new(WordArgumentType, JavaClientArgumentType::ObjectiveCriteria);
        assert!(matches!(
            ArgumentType::<DummySource>::client_side_parser(&typed),
            JavaClientArgumentType::ObjectiveCriteria
        ));
    }
}
