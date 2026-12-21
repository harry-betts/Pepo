use super::item::{ERROR_MALFORMED_COMPONENT, ERROR_UNKNOWN_COMPONENT};
use crate::argument_types::INVALID_IDENTIFIER_ERROR_TYPE;
use crate::errors::error_types::LITERAL_INCORRECT;
use crate::snbt::SnbtParser;
use pumpkin_data::data_component::DataComponent;
use pumpkin_data::data_component_impl::DataComponentImpl;
use pumpkin_data::data_component_impl::{DamageImpl, MaxDamageImpl, read_data};
use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::tag::{RegistryKey, get_tag_ids};
use pumpkin_data::translation;
use pumpkin_nbt::tag::NbtTag;
use pumpkin_util::identifier::Identifier;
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

pub const ERROR_MALFORMED_PREDICATE: CommandErrorType<2> = CommandErrorType::new(
    translation::java::ARGUMENTS_ITEM_PREDICATE_MALFORMED,
    translation::java::ARGUMENTS_ITEM_PREDICATE_MALFORMED,
);

pub const ERROR_UNKNOWN_TAG: CommandErrorType<1> = CommandErrorType::new(
    translation::java::ARGUMENTS_ITEM_TAG_UNKNOWN,
    translation::java::ARGUMENTS_ITEM_TAG_UNKNOWN,
);

/// One term of an item predicate component list (`[a=1,!b,c~{..}|d]`).
#[derive(Clone)]
pub enum ComponentTerm {
    /// `id` : the component is present.
    Exists(DataComponent),
    /// `!id` : the component is absent.
    Absent(DataComponent),
    /// `id=value` : the component equals the value.
    Equals(DataComponent, std::sync::Arc<dyn DataComponentImpl>),
    /// `id~{..}` : the component predicate matches (modelled for `damage`, otherwise presence).
    Predicate(DataComponent, NbtTag),
    /// `count`, `!count`, `count=n`, `count~range` (pseudo component).
    Count(CountTerm),
}

#[derive(Clone)]
pub enum CountTerm {
    Exists,
    Absent,
    Equals(i64),
    Range(Option<f64>, Option<f64>),
}

/// An item predicate: item/tag/any plus a conjunction of alternations of component terms.
#[derive(Clone)]
pub struct ItemPredicate {
    pub item: PredicateItem,
    pub components: Vec<Vec<ComponentTerm>>,
}

#[derive(Clone)]
pub enum PredicateItem {
    Item(&'static Item),
    /// Tag id (normalised with namespace); resolved when tested, as vanilla does not validate it at parse.
    Tag(String),
    Any,
}

fn numeric(tag: &NbtTag) -> Option<f64> {
    match tag {
        NbtTag::Byte(v) => Some(f64::from(*v)),
        NbtTag::Short(v) => Some(f64::from(*v)),
        NbtTag::Int(v) => Some(f64::from(*v)),
        NbtTag::Long(v) => Some(*v as f64),
        NbtTag::Float(v) => Some(f64::from(*v)),
        NbtTag::Double(v) => Some(*v),
        _ => None,
    }
}

/// A number, or `{min:n,max:n}` with numeric bounds.
fn range_of(tag: &NbtTag) -> Option<(Option<f64>, Option<f64>)> {
    if let Some(n) = numeric(tag) {
        return Some((Some(n), Some(n)));
    }
    if let NbtTag::Compound(c) = tag {
        let bound = |k: &str| c.get(k).map_or(Some(None), |t| numeric(t).map(Some));
        return Some((bound("min")?, bound("max")?));
    }
    None
}

fn in_range(range: (Option<f64>, Option<f64>), v: f64) -> bool {
    range.0.is_none_or(|m| v >= m) && range.1.is_none_or(|m| v <= m)
}

fn enchantment_ref_ok(tag: &NbtTag) -> bool {
    matches!(tag, NbtTag::String(s) if s.starts_with('#')
        || pumpkin_data::dynamic_enchantments::lookup(s).is_some())
}

fn enchantment_set_ok(tag: &NbtTag) -> bool {
    match tag {
        NbtTag::List(l) => l.iter().all(enchantment_ref_ok),
        t => enchantment_ref_ok(t),
    }
}

/// Whether `tag` has the shape vanilla's predicate codec for `name` accepts (one level deep).
fn predicate_shape_ok(name: &str, tag: &NbtTag) -> bool {
    match name {
        "minecraft:count" => range_of(tag).is_some(),
        "minecraft:enchantments"
        | "minecraft:stored_enchantments"
        | "minecraft:villager/variant" => match tag {
            NbtTag::List(items) => items.iter().all(|i| match i {
                NbtTag::Compound(c) => c.get("enchantments").is_none_or(enchantment_set_ok),
                _ => false,
            }),
            _ => false,
        },
        "minecraft:damage" => match tag {
            NbtTag::Compound(c) => ["damage", "durability"]
                .iter()
                .all(|k| c.get(k).is_none_or(|t| range_of(t).is_some())),
            _ => false,
        },
        _ => matches!(tag, NbtTag::Compound(_)),
    }
}

/// Components without a persistent codec cannot be used as `id`, `!id` or `id=value` in predicates.
fn is_transient(name: &str) -> bool {
    matches!(
        name,
        "minecraft:additional_trade_cost"
            | "minecraft:creative_slot_lock"
            | "minecraft:map_post_processing"
    )
}

impl ItemPredicate {
    /// Matches every stack (`*`).
    #[must_use]
    pub const fn any() -> Self {
        Self {
            item: PredicateItem::Any,
            components: Vec::new(),
        }
    }

    fn term_matches(stack: &ItemStack, term: &ComponentTerm) -> bool {
        match term {
            ComponentTerm::Exists(id) => stack.get_data_component_by_id(*id).is_some(),
            ComponentTerm::Absent(id) => stack.get_data_component_by_id(*id).is_none(),
            ComponentTerm::Equals(id, expected) => stack
                .get_data_component_by_id(*id)
                .is_some_and(|actual| expected.equal(actual)),
            ComponentTerm::Predicate(id, tag) => {
                let Some(actual) = stack.get_data_component_by_id(*id) else {
                    return false;
                };
                if *id == DataComponent::Damage
                    && let NbtTag::Compound(c) = tag
                {
                    let damage = stack
                        .get_data_component::<DamageImpl>()
                        .map_or(0, |d| d.damage);
                    let max = stack
                        .get_data_component::<MaxDamageImpl>()
                        .map_or(0, |d| d.max_damage);
                    let d_ok = c
                        .get("damage")
                        .and_then(range_of)
                        .is_none_or(|r| in_range(r, f64::from(damage)));
                    let u_ok = c
                        .get("durability")
                        .and_then(range_of)
                        .is_none_or(|r| in_range(r, f64::from(max - damage)));
                    let _ = actual;
                    return d_ok && u_ok;
                }
                true
            }
            ComponentTerm::Count(c) => match c {
                CountTerm::Exists => true,
                CountTerm::Absent => false,
                CountTerm::Equals(n) => i64::from(stack.item_count) == *n,
                CountTerm::Range(min, max) => in_range((*min, *max), f64::from(stack.item_count)),
            },
        }
    }

    #[must_use]
    pub fn test(&self, stack: &ItemStack) -> bool {
        let item_ok = match &self.item {
            PredicateItem::Any => true,
            PredicateItem::Item(item) => stack.get_item().id == item.id,
            PredicateItem::Tag(tag) => get_tag_ids(RegistryKey::Item, tag)
                .is_some_and(|ids| ids.contains(&stack.get_item().id)),
        };
        item_ok
            && self
                .components
                .iter()
                .all(|alts| alts.iter().any(|t| Self::term_matches(stack, t)))
    }
}

/// Vanilla `Identifier.read`: valid characters only; nothing readable or an invalid identifier is
/// `argument.id.invalid` with the cursor back at the start.
fn read_id(reader: &mut StringReader) -> Result<String, CommandSyntaxError> {
    let start = reader.cursor();
    while let Some(c) = reader.peek()
        && Identifier::is_valid_char(c)
    {
        reader.skip();
    }
    let raw = reader.string()[start..reader.cursor()].to_string();
    if raw.is_empty() || Identifier::parse(&raw).is_err() {
        reader.set_cursor(start);
        return Err(INVALID_IDENTIFIER_ERROR_TYPE.create(reader));
    }
    Ok(if raw.contains(':') {
        raw
    } else {
        format!("minecraft:{raw}")
    })
}

fn parse_term(reader: &mut StringReader) -> Result<ComponentTerm, CommandSyntaxError> {
    let negated = reader.peek() == Some('!');
    if negated {
        reader.skip();
        reader.skip_whitespace();
    }
    let name = read_id(reader)?;
    let is_count = name == "minecraft:count";
    let component = if is_count {
        None
    } else {
        match DataComponent::try_from_name(&name) {
            Some(c) => Some(c),
            None => return Err(ERROR_UNKNOWN_COMPONENT.create(reader, TextComponent::text(name))),
        }
    };
    let end_of_id = reader.cursor();
    reader.skip_whitespace();
    let op = reader.peek().filter(|c| *c == '=' || *c == '~');
    if negated || op.is_none() {
        if is_transient(&name) {
            reader.set_cursor(end_of_id);
            return Err(LITERAL_INCORRECT.create(reader, TextComponent::text("]")));
        }
        reader.set_cursor(end_of_id);
        return Ok(match (component, negated) {
            (Some(c), false) => ComponentTerm::Exists(c),
            (Some(c), true) => ComponentTerm::Absent(c),
            (None, false) => ComponentTerm::Count(CountTerm::Exists),
            (None, true) => ComponentTerm::Count(CountTerm::Absent),
        });
    }
    let op = op.unwrap_or('=');
    if op == '=' && is_transient(&name) {
        reader.set_cursor(end_of_id);
        return Err(LITERAL_INCORRECT.create(reader, TextComponent::text("]")));
    }
    reader.skip();
    reader.skip_whitespace();
    let value_start = reader.cursor();
    let tag = SnbtParser::parse_for_commands(reader)?;
    let value_end = reader.cursor();
    if op == '~' {
        if !predicate_shape_ok(&name, &tag) {
            return Err(ERROR_MALFORMED_PREDICATE.create(
                reader,
                TextComponent::text(name),
                TextComponent::text(reader.string()[value_start..value_end].to_string()),
            ));
        }
        return Ok(if let Some(c) = component {
            ComponentTerm::Predicate(c, tag)
        } else {
            let (min, max) = range_of(&tag).unwrap_or((None, None));
            ComponentTerm::Count(CountTerm::Range(min, max))
        });
    }
    if let Some(c) = component {
        read_data(c, &tag).map_or_else(
            || {
                Err(ERROR_MALFORMED_COMPONENT.create(
                    reader,
                    TextComponent::text(name),
                    TextComponent::text(reader.string()[value_start..value_end].to_string()),
                ))
            },
            |v| Ok(ComponentTerm::Equals(c, std::sync::Arc::from(v))),
        )
    } else {
        match numeric(&tag) {
            Some(n) => Ok(ComponentTerm::Count(CountTerm::Equals(n as i64))),
            None if matches!(tag, NbtTag::Compound(_)) => {
                let (min, max) = range_of(&tag).unwrap_or((None, None));
                Ok(ComponentTerm::Count(CountTerm::Range(min, max)))
            }
            None => Err(ERROR_MALFORMED_COMPONENT.create(
                reader,
                TextComponent::text(name),
                TextComponent::text(reader.string()[value_start..value_end].to_string()),
            )),
        }
    }
}

fn parse_components(
    reader: &mut StringReader,
) -> Result<Vec<Vec<ComponentTerm>>, CommandSyntaxError> {
    let mut out = Vec::new();
    let before_ws = reader.cursor();
    reader.skip_whitespace();
    if reader.peek() != Some('[') {
        reader.set_cursor(before_ws);
        return Ok(out);
    }
    reader.skip();
    reader.skip_whitespace();
    if reader.peek() == Some(']') {
        reader.skip();
        return Ok(out);
    }
    loop {
        let mut alts = vec![parse_term(reader)?];
        reader.skip_whitespace();
        while reader.peek() == Some('|') {
            reader.skip();
            reader.skip_whitespace();
            alts.push(parse_term(reader)?);
            reader.skip_whitespace();
        }
        out.push(alts);
        match reader.peek() {
            Some(',') => {
                reader.skip();
                reader.skip_whitespace();
            }
            Some(']') => {
                reader.skip();
                return Ok(out);
            }
            _ => return Err(LITERAL_INCORRECT.create(reader, TextComponent::text("]"))),
        }
    }
}

pub struct ItemPredicateArgumentType;

impl<S: crate::source::CommandSource> ArgumentType<S> for ItemPredicateArgumentType {
    type Item = ItemPredicate;

    fn parse(&self, reader: &mut StringReader) -> Result<Self::Item, CommandSyntaxError> {
        reader.skip_whitespace();
        let item = if reader.peek() == Some('#') {
            reader.skip();
            PredicateItem::Tag(read_id(reader)?)
        } else if reader.peek() == Some('*') {
            reader.skip();
            PredicateItem::Any
        } else {
            let name = read_id(reader)?;
            let item = Item::from_registry_key(&name)
                .or_else(|| {
                    Item::from_registry_key(name.strip_prefix("minecraft:").unwrap_or(&name))
                })
                .ok_or_else(|| ERROR_UNKNOWN_ITEM.create(reader, TextComponent::text(name)))?;
            PredicateItem::Item(item)
        };
        let components = parse_components(reader)?;
        Ok(ItemPredicate { item, components })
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
        crate::argument_types::registry_suggest::suggest_item(builder, true)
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
