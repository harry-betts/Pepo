use crate::argument_types::argument_type::{ArgumentType, JavaClientArgumentType};
use crate::context::command_context::CommandContext;
use crate::errors::command_syntax_error::CommandSyntaxError;
use crate::errors::error_types::CommandErrorType;
use crate::source::CommandSource;
use crate::string_reader::StringReader;
use crate::suggestion::suggestions::{Suggestions, SuggestionsBuilder};
use pumpkin_data::data_component_impl::combat::SwingAnimationType;
use pumpkin_data::translation;
use pumpkin_util::text::TextComponent;

const INVALID_ERROR: CommandErrorType<1> = CommandErrorType::new(
    translation::java::ARGUMENT_SWING_ANIMATION_INVALID,
    translation::java::ARGUMENT_SWING_ANIMATION_INVALID,
);

/// Parses the vanilla `swing` command's animation argument.
#[derive(Debug, Clone, Copy, Default)]
pub struct SwingAnimationArgumentType;

impl<S: CommandSource> ArgumentType<S> for SwingAnimationArgumentType {
    type Item = SwingAnimationType;

    fn parse(&self, reader: &mut StringReader) -> Result<Self::Item, CommandSyntaxError> {
        let value = reader.read_unquoted_string();
        SwingAnimationType::from_name(&value)
            .ok_or_else(|| INVALID_ERROR.create(reader, TextComponent::text(value)))
    }

    fn client_side_parser(&self) -> JavaClientArgumentType {
        JavaClientArgumentType::SwingAnimation
    }

    fn list_suggestions(
        &self,
        _context: &CommandContext<S>,
        builder: SuggestionsBuilder,
    ) -> Suggestions {
        builder
            .filter_and_suggest(&["none", "whack", "stab"])
            .build()
    }

    fn examples(&self) -> Vec<String> {
        examples!("whack", "stab", "none")
    }
}

impl SwingAnimationArgumentType {
    pub fn get<S: CommandSource>(
        context: &CommandContext<S>,
        name: &str,
    ) -> Result<SwingAnimationType, CommandSyntaxError> {
        Ok(*context.get_argument(name)?)
    }
}
