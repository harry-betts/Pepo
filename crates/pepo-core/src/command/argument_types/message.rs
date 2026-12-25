use crate::command::{
    CommandSource,
    argument_types::{
        argument_type::{ArgumentType, JavaClientArgumentType},
        entity_selector::parser::EntitySelectorParser,
    },
    errors::command_syntax_error::CommandSyntaxError,
    string_reader::StringReader,
};

/// Vanilla `MessageArgument`: the rest of the line; every `@` starts an entity selector which is
/// parsed (and may fail) exactly like a selector argument.
pub struct MessageArgumentType;

impl ArgumentType<CommandSource> for MessageArgumentType {
    type Item = String;

    fn parse(&self, reader: &mut StringReader) -> Result<String, CommandSyntaxError> {
        let start = reader.cursor();
        while reader.can_read_char() {
            if reader.peek() == Some('@') && reader.remaining_length() > 1 {
                EntitySelectorParser::new(reader, true).parse()?;
            } else {
                reader.skip();
            }
        }
        Ok(reader.string()[start..reader.cursor()].to_owned())
    }

    fn client_side_parser(&self) -> JavaClientArgumentType {
        JavaClientArgumentType::Message
    }

    fn examples(&self) -> Vec<String> {
        vec![
            "Hello world!".into(),
            "foo".into(),
            "@e".into(),
            "Hello @p :)".into(),
        ]
    }
}
