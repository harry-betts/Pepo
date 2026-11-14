use pumpkin_nbt::compound::NbtCompound;
use pumpkin_util::identifier::Identifier;

use crate::{
    argument_types::{
        FromStringReader,
        argument_type::{ArgumentType, JavaClientArgumentType},
        nbt::NbtCompoundArgumentType,
    },
    context::command_context::CommandContext,
    errors::command_syntax_error::CommandSyntaxError,
    string_reader::StringReader,
};

#[derive(Clone, Debug, PartialEq)]
pub enum DialogArg {
    Id(Identifier),
    Nbt(NbtCompound),
}

const BUILTIN_DIALOGS: [&str; 3] = [
    "minecraft:custom_options",
    "minecraft:quick_actions",
    "minecraft:server_links",
];

static ERROR_NO_SUCH_ELEMENT: crate::errors::error_types::CommandErrorType<2> =
    crate::errors::error_types::CommandErrorType::new(
        pumpkin_data::translation::java::ARGUMENT_RESOURCE_OR_ID_NO_SUCH_ELEMENT,
        pumpkin_data::translation::java::ARGUMENT_RESOURCE_OR_ID_NO_SUCH_ELEMENT,
    );

pub struct DialogArgumentType;

impl<S: crate::source::CommandSource> ArgumentType<S> for DialogArgumentType {
    type Item = DialogArg;

    fn parse(&self, reader: &mut StringReader) -> Result<Self::Item, CommandSyntaxError> {
        if reader.peek() == Some('{') {
            let compound = ArgumentType::<S>::parse(&NbtCompoundArgumentType, reader)?;
            Ok(DialogArg::Nbt(compound))
        } else {
            let id = Identifier::from_reader(reader)?;
            // Vanilla looks the id up in the dialog registry at parse time; only the built-in
            // dialogs are known here (datapack dialogs are not supported yet).
            if !BUILTIN_DIALOGS.contains(&id.to_string().as_str()) {
                return Err(ERROR_NO_SUCH_ELEMENT.create(
                    reader,
                    pumpkin_util::text::TextComponent::text(id.to_string()),
                    pumpkin_util::text::TextComponent::text("minecraft:dialog"),
                ));
            }
            Ok(DialogArg::Id(id))
        }
    }

    fn client_side_parser(&'_ self) -> JavaClientArgumentType {
        JavaClientArgumentType::Dialog
    }

    fn examples(&self) -> Vec<String> {
        examples!(
            "minecraft:server_links",
            "custom:my_dialog",
            "{type:\"minecraft:notice\",title:\"Hello\"}"
        )
    }
}

impl DialogArgumentType {
    /// Returns the parsed [`DialogArg`] from the name of the argument.
    pub fn get<'a, S: crate::source::CommandSource>(
        context: &'a CommandContext<S>,
        name: &'_ str,
    ) -> Result<&'a DialogArg, CommandSyntaxError> {
        context.get_argument(name)
    }
}
