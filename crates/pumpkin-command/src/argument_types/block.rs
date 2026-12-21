use crate::{
    argument_types::argument_type::{ArgumentType, JavaClientArgumentType},
    context::command_context::CommandContext,
    errors::command_syntax_error::CommandSyntaxError,
    errors::error_types::CommandErrorType,
    string_reader::StringReader,
    suggestion::suggestions::{Suggestions, SuggestionsBuilder},
};
use pumpkin_data::{Block, BlockStateId, translation};
use pumpkin_util::text::TextComponent;

pub const INVALID_BLOCK_ERROR_TYPE: CommandErrorType<1> = CommandErrorType::new(
    translation::java::ARGUMENT_BLOCK_ID_INVALID,
    translation::java::ARGUMENT_BLOCK_ID_INVALID,
);

pub const ERROR_TAG_DISALLOWED: CommandErrorType<0> = CommandErrorType::new(
    translation::java::ARGUMENT_BLOCK_TAG_DISALLOWED,
    translation::java::ARGUMENT_BLOCK_TAG_DISALLOWED,
);

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub struct BlockArgumentType;

impl<S: crate::source::CommandSource> ArgumentType<S> for BlockArgumentType {
    type Item = &'static Block;

    fn parse(&self, reader: &mut StringReader) -> Result<Self::Item, CommandSyntaxError> {
        let start = reader.cursor();
        while let Some(c) = reader.peek() {
            if c.is_alphanumeric() || c == '_' || c == ':' || c == '/' || c == '.' || c == '-' {
                reader.skip();
            } else {
                break;
            }
        }
        let block_name = &reader.string()[start..reader.cursor()];
        let normalized = if block_name.contains(':') {
            block_name.to_string()
        } else {
            format!("minecraft:{block_name}")
        };

        let Some(block) = Block::from_name(&normalized) else {
            reader.set_cursor(start);
            return Err(INVALID_BLOCK_ERROR_TYPE.create(reader, TextComponent::text(normalized)));
        };
        Ok(block)
    }

    fn client_side_parser(&'_ self) -> JavaClientArgumentType {
        JavaClientArgumentType::BlockState
    }

    fn list_suggestions(
        &self,
        _context: &CommandContext<S>,
        builder: SuggestionsBuilder,
    ) -> Suggestions {
        crate::argument_types::registry_suggest::suggest_block_state(builder, false)
    }
}

impl BlockArgumentType {
    pub fn get<S: crate::source::CommandSource>(
        context: &CommandContext<S>,
        name: &str,
    ) -> Result<&'static Block, CommandSyntaxError> {
        context.get_argument::<&'static Block>(name).copied()
    }
}

/// A block with optional `[property=value,...]` state, as used by `setblock` / `fill` (`block_state` argument).
#[derive(Debug, Clone, PartialEq)]
pub struct BlockInput {
    pub block: &'static Block,
    pub state_id: BlockStateId,
    /// Bit `i` set: property slot `i` (index in `block.properties(..).to_props()`) was written explicitly in the
    /// command; vanilla `BlockInput.overwriteWithDefinedProperties` re-applies these after the shape updates.
    pub defined_mask: u64,
    /// Optional block entity NBT (`setblock x y z furnace{Items:[...]}`), applied by `setblock` after placing.
    pub nbt: Option<pumpkin_nbt::compound::NbtCompound>,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub struct BlockStateArgumentType;

impl<S: crate::source::CommandSource> ArgumentType<S> for BlockStateArgumentType {
    type Item = BlockInput;

    #[expect(
        clippy::useless_let_if_seq,
        reason = "the branches follow vanilla's statements"
    )]
    fn parse(&self, reader: &mut StringReader) -> Result<Self::Item, CommandSyntaxError> {
        if reader.peek() == Some('#') {
            return Err(ERROR_TAG_DISALLOWED.create(reader));
        }
        let block = <BlockArgumentType as ArgumentType<S>>::parse(&BlockArgumentType, reader)?;
        let properties = super::block_predicate::parse_properties(reader, Some(block))?;
        let mut state_id = block.default_state.id;
        let mut defined_mask = 0u64;
        if !properties.is_empty() {
            let Some(default_props) = block.properties(state_id) else {
                return Err(INVALID_BLOCK_ERROR_TYPE
                    .create(reader, TextComponent::text(format!("{}[...]", block.name))));
            };
            let mut props = default_props.to_props();
            for (key, value) in &properties {
                let slot = props.iter().position(|p| p.key().to_str() == key);
                let parsed = pumpkin_data::Property::from_str_pair(key, value);
                match (slot, parsed) {
                    (Some(i), Some(p)) => {
                        props[i] = p;
                        defined_mask |= 1u64 << i;
                    }
                    _ => {
                        return Err(INVALID_BLOCK_ERROR_TYPE.create(
                            reader,
                            TextComponent::text(format!("{}[{key}={value}]", block.name)),
                        ));
                    }
                }
            }
            state_id = block.from_properties(&props).to_state_id(block);
        }
        let mut nbt = None;
        if reader.peek() == Some('{') {
            nbt = Some(ArgumentType::<crate::source::DummySource>::parse(
                &crate::argument_types::nbt::NbtCompoundArgumentType,
                reader,
            )?);
        }
        Ok(BlockInput {
            block,
            state_id,
            defined_mask,
            nbt,
        })
    }

    fn client_side_parser(&'_ self) -> JavaClientArgumentType {
        JavaClientArgumentType::BlockState
    }

    fn list_suggestions(
        &self,
        _context: &CommandContext<S>,
        builder: SuggestionsBuilder,
    ) -> Suggestions {
        crate::argument_types::registry_suggest::suggest_block_state(builder, false)
    }
}

impl BlockStateArgumentType {
    pub fn get<S: crate::source::CommandSource>(
        context: &CommandContext<S>,
        name: &str,
    ) -> Result<BlockInput, CommandSyntaxError> {
        context.get_argument::<BlockInput>(name).cloned()
    }
}
