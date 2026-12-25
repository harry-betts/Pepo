use crate::{
    argument_types::argument_type::{ArgumentType, JavaClientArgumentType},
    errors::command_syntax_error::CommandSyntaxError,
    string_reader::StringReader,
};

/// Represents an argument type parsing a [`bool`].
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub struct BoolArgumentType;

impl<S: crate::source::CommandSource> ArgumentType<S> for BoolArgumentType {
    type Item = bool;

    fn parse(&self, reader: &mut StringReader) -> Result<bool, CommandSyntaxError> {
        reader.read_bool()
    }

    fn client_side_parser(&'_ self) -> JavaClientArgumentType {
        JavaClientArgumentType::Bool
    }

    fn list_suggestions(
        &self,
        _context: &crate::context::command_context::CommandContext<S>,
        mut builder: crate::suggestion::suggestions::SuggestionsBuilder,
    ) -> crate::suggestion::suggestions::Suggestions {
        // Brigadier `BoolArgumentType.listSuggestions`: `true`/`false` matching the typed prefix.
        for word in ["true", "false"] {
            if word.starts_with(builder.remaining_lowercase()) {
                builder = builder.suggest(word);
            }
        }
        builder.build()
    }

    fn examples(&self) -> Vec<String> {
        examples!("true", "false")
    }
}

impl_copy_get!(BoolArgumentType, bool);

#[cfg(test)]
mod test {
    use crate::{
        argument_types::core::bool::BoolArgumentType, errors::error_types,
        string_reader::StringReader,
    };

    #[test]
    fn parse_test() {
        let mut reader = StringReader::new("true");
        assert_parse_ok_reset!(&mut reader, BoolArgumentType, true);

        reader = StringReader::new("false");
        assert_parse_ok_reset!(&mut reader, BoolArgumentType, false);

        reader = StringReader::new("1");
        assert_parse_err_reset!(
            &mut reader,
            BoolArgumentType,
            &error_types::READER_INVALID_BOOL
        );
    }
}
