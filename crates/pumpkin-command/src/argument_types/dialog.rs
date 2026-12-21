use pumpkin_nbt::compound::NbtCompound;
use pumpkin_nbt::tag::NbtTag;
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
    suggestion::suggestions::{Suggestions, SuggestionsBuilder},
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

static ERROR_FAILED_TO_PARSE: crate::errors::error_types::CommandErrorType<1> =
    crate::errors::error_types::CommandErrorType::new(
        pumpkin_data::translation::java::ARGUMENT_RESOURCE_OR_ID_FAILED_TO_PARSE,
        pumpkin_data::translation::java::ARGUMENT_RESOURCE_OR_ID_FAILED_TO_PARSE,
    );

fn num(tag: &NbtTag) -> Option<i64> {
    match tag {
        NbtTag::Byte(v) => Some(i64::from(*v)),
        NbtTag::Short(v) => Some(i64::from(*v)),
        NbtTag::Int(v) => Some(i64::from(*v)),
        NbtTag::Long(v) => Some(*v),
        _ => None,
    }
}

/// A text component: string, list or compound.
const fn is_text(tag: &NbtTag) -> bool {
    matches!(
        tag,
        NbtTag::String(_) | NbtTag::List(_) | NbtTag::Compound(_)
    )
}

fn is_button(tag: &NbtTag) -> bool {
    let NbtTag::Compound(c) = tag else {
        return false;
    };
    c.get("label").is_some_and(is_text)
        && c.get("width")
            .is_none_or(|w| num(w).is_some_and(|w| (1..=1024).contains(&w)))
}

fn known_dialog_id(tag: &NbtTag) -> bool {
    matches!(tag, NbtTag::String(s) if BUILTIN_DIALOGS.contains(&if s.contains(':') { s.to_string() } else { format!("minecraft:{s}") }.as_str()))
}

/// Shallow check of an inline dialog definition against vanilla's dialog codec: required fields, field
/// types and the numeric bounds of the five dialog types. Deeper nested content (body elements, inputs,
/// click actions) is only checked for its container shape.
fn valid_dialog(tag: &NbtTag) -> bool {
    let NbtTag::Compound(c) = tag else {
        return false;
    };
    let Some(NbtTag::String(ty)) = c.get("type") else {
        return false;
    };
    if !c.get("title").is_some_and(is_text) {
        return false;
    }
    if c.get("external_title").is_some_and(|t| !is_text(t)) {
        return false;
    }
    for key in ["can_close_with_escape", "pause"] {
        if c.get(key).is_some_and(|t| num(t).is_none()) {
            return false;
        }
    }
    if let Some(a) = c.get("after_action") {
        let paused = c.get("pause").and_then(num).is_none_or(|p| p != 0);
        match a {
            NbtTag::String(s) if matches!(&**s, "close" | "wait_for_response") => {}
            NbtTag::String(s) if &**s == "none" && !paused => {}
            _ => return false,
        }
    }
    if c.get("body")
        .is_some_and(|b| !matches!(b, NbtTag::List(_) | NbtTag::Compound(_)))
    {
        return false;
    }
    if c.get("inputs")
        .is_some_and(|b| !matches!(b, NbtTag::List(_)))
    {
        return false;
    }
    let columns_ok = c
        .get("columns")
        .is_none_or(|n| num(n).is_some_and(|n| n >= 1));
    let ty = ty.strip_prefix("minecraft:").unwrap_or(ty);
    match ty {
        "notice" => c.get("action").is_none_or(is_button),
        "confirmation" => c.get("yes").is_some_and(is_button) && c.get("no").is_some_and(is_button),
        "multi_action" => {
            columns_ok
                && c.get("exit_action").is_none_or(is_button)
                && matches!(c.get("actions"), Some(NbtTag::List(a)) if !a.is_empty() && a.iter().all(is_button))
        }
        "server_links" => columns_ok && c.get("exit_action").is_none_or(is_button),
        "dialog_list" => {
            columns_ok
                && c.get("exit_action").is_none_or(is_button)
                && match c.get("dialogs") {
                    Some(t @ NbtTag::String(_)) => known_dialog_id(t),
                    Some(NbtTag::List(l)) => {
                        l.iter().all(|d| known_dialog_id(d) || valid_dialog(d))
                    }
                    Some(t @ NbtTag::Compound(_)) => valid_dialog(t),
                    _ => false,
                }
        }
        _ => false,
    }
}

pub struct DialogArgumentType;

impl<S: crate::source::CommandSource> ArgumentType<S> for DialogArgumentType {
    type Item = DialogArg;

    fn parse(&self, reader: &mut StringReader) -> Result<Self::Item, CommandSyntaxError> {
        if reader.peek() == Some('{') {
            let compound = ArgumentType::<S>::parse(&NbtCompoundArgumentType, reader)?;
            if !valid_dialog(&NbtTag::Compound(compound.clone())) {
                return Err(ERROR_FAILED_TO_PARSE
                    .create(reader, pumpkin_util::text::TextComponent::text("dialog")));
            }
            Ok(DialogArg::Nbt(compound))
        } else if reader.peek().is_some_and(|c| !Identifier::is_valid_char(c)) {
            // Not an id and not a compound: vanilla hands the text to the SNBT parser.
            crate::snbt::SnbtParser::parse_for_commands(reader)?;
            Err(ERROR_FAILED_TO_PARSE
                .create(reader, pumpkin_util::text::TextComponent::text("dialog")))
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

    fn list_suggestions(
        &self,
        _context: &CommandContext<S>,
        builder: SuggestionsBuilder,
    ) -> Suggestions {
        // vanilla `ResourceOrIdArgument.listSuggestions`: the dialog registry (the built-in dialogs here)
        builder
            .filter_and_suggest_iter(BUILTIN_DIALOGS.iter().map(|d| (*d).to_owned()))
            .build()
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
