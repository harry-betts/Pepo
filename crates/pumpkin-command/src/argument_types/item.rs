use pumpkin_data::data_component::DataComponent;
use pumpkin_data::data_component_impl::{DataComponentImpl, read_data};
use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::translation;
use pumpkin_util::identifier::Identifier;
use pumpkin_util::text::TextComponent;

use crate::argument_types::FromStringReader;
use crate::argument_types::argument_type::{ArgumentType, JavaClientArgumentType};
use crate::context::command_context::CommandContext;
use crate::errors::command_syntax_error::CommandSyntaxError;
use crate::errors::error_types::CommandErrorType;
use crate::snbt::SnbtParser;
use crate::string_reader::StringReader;
use crate::suggestion::suggestions::{Suggestions, SuggestionsBuilder};

pub const ERROR_UNKNOWN_ITEM: CommandErrorType<1> = CommandErrorType::new(
    translation::java::ARGUMENT_ITEM_ID_INVALID,
    translation::java::ARGUMENT_ITEM_ID_INVALID,
);
pub const ERROR_UNKNOWN_COMPONENT: CommandErrorType<1> = CommandErrorType::new(
    translation::java::ARGUMENTS_ITEM_COMPONENT_UNKNOWN,
    translation::java::ARGUMENTS_ITEM_COMPONENT_UNKNOWN,
);
pub const ERROR_MALFORMED_COMPONENT: CommandErrorType<2> = CommandErrorType::new(
    translation::java::ARGUMENTS_ITEM_COMPONENT_MALFORMED,
    translation::java::ARGUMENTS_ITEM_COMPONENT_MALFORMED,
);
pub const ERROR_EXPECTED_COMPONENT: CommandErrorType<0> = CommandErrorType::new(
    translation::java::ARGUMENTS_ITEM_COMPONENT_EXPECTED,
    translation::java::ARGUMENTS_ITEM_COMPONENT_EXPECTED,
);
pub const ERROR_REPEATED_COMPONENT: CommandErrorType<1> = CommandErrorType::new(
    translation::java::ARGUMENTS_ITEM_COMPONENT_REPEATED,
    translation::java::ARGUMENTS_ITEM_COMPONENT_REPEATED,
);

pub(super) type ComponentPatch = Vec<(DataComponent, Option<Box<dyn DataComponentImpl>>)>;

pub(super) fn read_components(
    reader: &mut StringReader,
) -> Result<ComponentPatch, CommandSyntaxError> {
    reader.expect('[')?;
    let mut patch: ComponentPatch = Vec::new();
    while reader.can_read_char() && reader.peek() != Some(']') {
        reader.skip_whitespace();
        let removal = reader.peek() == Some('!');
        if removal {
            reader.skip();
        }
        let component = read_component_type(reader)?;
        if patch.iter().any(|(visited, _)| *visited == component) {
            return Err(ERROR_REPEATED_COMPONENT
                .create_without_context(TextComponent::text(component.to_name())));
        }
        if removal {
            patch.push((component, None));
        } else {
            reader.skip_whitespace();
            reader.expect('=')?;
            reader.skip_whitespace();
            let start = reader.cursor();
            let tag = SnbtParser::parse_for_commands(reader)?;
            let end = reader.cursor();
            let value = read_data(component, &tag).ok_or_else(|| {
                reader.set_cursor(start);
                ERROR_MALFORMED_COMPONENT.create(
                    reader,
                    TextComponent::text(component.to_name()),
                    TextComponent::text(reader.string()[start..end].to_string()),
                )
            })?;
            patch.push((component, Some(value)));
        }
        reader.skip_whitespace();
        if reader.peek() != Some(',') {
            break;
        }
        reader.skip();
        reader.skip_whitespace();
        if !reader.can_read_char() {
            return Err(ERROR_EXPECTED_COMPONENT.create(reader));
        }
    }
    reader.expect(']')?;
    Ok(patch)
}

fn read_component_type(reader: &mut StringReader) -> Result<DataComponent, CommandSyntaxError> {
    if !reader.can_read_char() {
        return Err(ERROR_EXPECTED_COMPONENT.create(reader));
    }
    let start = reader.cursor();
    let id = Identifier::from_reader(reader)?;
    DataComponent::try_from_name(&id.to_string())
        .filter(|c| {
            !matches!(
                c.to_name(),
                "minecraft:additional_trade_cost"
                    | "minecraft:creative_slot_lock"
                    | "minecraft:map_post_processing"
            )
        })
        .ok_or_else(|| {
            reader.set_cursor(start);
            ERROR_UNKNOWN_COMPONENT.create(reader, TextComponent::text(id.to_string()))
        })
}

#[derive(Clone, Copy)]
pub struct ItemStackArgumentType;

impl<S: crate::source::CommandSource> ArgumentType<S> for ItemStackArgumentType {
    type Item = ItemStack;

    fn parse(&self, reader: &mut StringReader) -> Result<Self::Item, CommandSyntaxError> {
        let start = reader.cursor();
        while let Some(c) = reader.peek() {
            if c.is_alphanumeric() || c == '_' || c == ':' || c == '/' || c == '.' || c == '-' {
                reader.skip();
            } else {
                break;
            }
        }
        let raw_id = reader.string()[start..reader.cursor()].to_string();
        let item = Item::from_registry_key(&raw_id).ok_or_else(|| {
            let full_name = if raw_id.contains(':') {
                raw_id.clone()
            } else {
                format!("minecraft:{raw_id}")
            };
            reader.set_cursor(start);
            ERROR_UNKNOWN_ITEM.create(reader, TextComponent::text(full_name))
        })?;

        let mut stack = ItemStack::new(1, item);

        if reader.peek() == Some('[') {
            stack.patch = read_components(reader)?;
            // vanilla `applyComponents` goes through `set`/`remove`: a value equal to the prototype's default (or a
            // removal of an absent component) leaves no patch entry (`goat_horn[instrument=ponder_goat_horn]`)
            stack.patch.retain(|(id, value)| {
                let proto = item.components.iter().find(|(pid, _)| pid == id);
                match (value, proto) {
                    (Some(data), Some((_, default))) => !default.equal(data.as_ref()),
                    (None, None) => false,
                    _ => true,
                }
            });
        }

        Ok(stack)
    }

    fn client_side_parser(&'_ self) -> JavaClientArgumentType {
        JavaClientArgumentType::ItemStack
    }

    fn list_suggestions(
        &self,
        _context: &CommandContext<S>,
        builder: SuggestionsBuilder,
    ) -> Suggestions {
        crate::argument_types::registry_suggest::suggest_item(builder, false)
    }
}

impl ItemStackArgumentType {
    pub fn get<S: crate::source::CommandSource>(
        context: &CommandContext<S>,
        name: &str,
    ) -> Result<ItemStack, CommandSyntaxError> {
        context.get_argument::<ItemStack>(name).cloned()
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::source::DummySource;

    fn parse(input: &str) -> Result<ItemStack, CommandSyntaxError> {
        ArgumentType::<DummySource>::parse(&ItemStackArgumentType, &mut StringReader::new(input))
    }

    #[test]
    fn components_with_slashes_parse() {
        let stack = parse("salmon_spawn_egg[salmon/size=\"large\",!max_stack_size]").unwrap();
        assert_eq!(stack.patch.len(), 2);
        assert_eq!(stack.patch[0].0, DataComponent::SalmonSize);
        assert!(stack.patch[1].1.is_none());
    }

    #[test]
    fn bad_component_input_errors_instead_of_looping() {
        assert!(parse("salmon_spawn_egg[salmon/size]").is_err());
        assert!(parse("salmon_spawn_egg[not/a_component=1]").is_err());
        assert!(parse("salmon_spawn_egg[salmon/size=\"large\",").is_err());
        assert!(parse("salmon_spawn_egg[%]").is_err());
    }

    #[test]
    fn rejects_enchantment_levels_outside_vanilla_range() {
        assert!(parse("trident[minecraft:enchantments={riptide:0}]").is_err());
        assert!(parse("trident[minecraft:enchantments={riptide:2000}]").is_err());
        assert!(parse("enchanted_book[minecraft:stored_enchantments={mending:2000}]").is_err());
    }

    #[test]
    fn accepts_enchantment_levels_at_vanilla_limit() {
        assert!(parse("trident[minecraft:enchantments={riptide:255}]").is_ok());
        assert!(parse("enchanted_book[minecraft:stored_enchantments={mending:255}]").is_ok());
    }
    /// ITEM-01 (`live_l3_scn_items`): stacks that vanilla 26.3 `/give` accepts.
    #[test]
    fn item01_component_stacks_parse() {
        let mut bad = Vec::new();
        for input in [
            r#"diamond_sword[damage=5,repair_cost=3,custom_name="x",item_name="y",lore=["a","b"],enchantments={sharpness:2},unbreakable={}]"#,
            r#"potion[potion_contents={custom_color:255,custom_effects:[{id:"speed",duration:100}]},rarity="epic",custom_data={a:1,b:[I;1,2]}]"#,
            r#"leather_chestplate[dyed_color=65280,trim={material:"gold",pattern:"coast"},attribute_modifiers=[{type:"armor",amount:1,operation:"add_value",id:"p:a"}]]"#,
            r#"firework_rocket[fireworks={flight_duration:2,explosions:[{shape:"star",colors:[1],fade_colors:[2],has_trail:true,has_twinkle:true}]}]"#,
            r#"player_head[profile={name:"Notch"},note_block_sound="block.note_block.bell"]"#,
            r#"shulker_box[container=[{slot:0,item:{id:"stone",count:5}}],lock={items:"stick"}]"#,
            r#"compass[lodestone_tracker={target:{pos:[1,2,3],dimension:"overworld"},tracked:false}]"#,
            r#"suspicious_stew[suspicious_stew_effects=[{id:"poison",duration:60}],use_remainder={id:"bowl"},use_cooldown={seconds:2}]"#,
            r"stick[max_damage=10,damage=2,max_stack_size=1,food={nutrition:2,saturation:1},consumable={consume_seconds:0.5},tool={rules:[]},weapon={},enchantable={value:3}]",
            r#"decorated_pot[pot_decorations={back:{id:"brick"},left:{id:"angler_pottery_sherd"},right:{id:"brick"},front:{id:"brick"}},tooltip_display={hide_tooltip:true}]"#,
            r##"goat_horn[instrument="sing_goat_horn",damage_resistant={types:"#is_fire"},glider={},equippable={slot:"head"},item_model="stone"]"##,
        ] {
            if let Err(e) = parse(input) {
                bad.push(format!("{input}: {e:?}"));
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }
}
