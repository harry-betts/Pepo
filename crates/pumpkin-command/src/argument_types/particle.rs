use crate::argument_types::FromStringReader;
use crate::argument_types::argument_type::{ArgumentType, JavaClientArgumentType};
use crate::context::command_context::CommandContext;
use crate::errors::command_syntax_error::CommandSyntaxError;
use crate::errors::error_types::CommandErrorType;
use crate::string_reader::StringReader;
use crate::suggestion::suggestions::{Suggestions, SuggestionsBuilder};
use pumpkin_data::Block;
use pumpkin_data::item::Item;
use pumpkin_data::particle::Particle;
use pumpkin_data::translation;
use pumpkin_nbt::tag::NbtTag;
use pumpkin_util::identifier::Identifier;
use pumpkin_util::text::TextComponent;

pub const ERROR_UNKNOWN_PARTICLE: CommandErrorType<1> = CommandErrorType::new(
    translation::java::PARTICLE_NOTFOUND,
    translation::bedrock::COMMANDS_PARTICLE_NOTFOUND,
);

pub const ERROR_INVALID_OPTIONS: CommandErrorType<1> =
    CommandErrorType::new("particle.invalidOptions", "particle.invalidOptions");

fn num(tag: &NbtTag) -> Option<f64> {
    Some(match tag {
        NbtTag::Byte(v) => f64::from(*v),
        NbtTag::Short(v) => f64::from(*v),
        NbtTag::Int(v) => f64::from(*v),
        NbtTag::Long(v) => *v as f64,
        NbtTag::Float(v) => f64::from(*v),
        NbtTag::Double(v) => *v,
        _ => return None,
    })
}

const fn is_int(tag: &NbtTag) -> bool {
    matches!(
        tag,
        NbtTag::Byte(_) | NbtTag::Short(_) | NbtTag::Int(_) | NbtTag::Long(_)
    )
}

/// ARGB int or a list of numbers of one of the given lengths.
fn color(tag: &NbtTag, lens: &[usize]) -> bool {
    is_int(tag)
        || matches!(tag, NbtTag::List(l) if lens.contains(&l.len()) && l.iter().all(|e| num(e).is_some()))
}

fn block_state(tag: &NbtTag) -> bool {
    matches!(tag, NbtTag::String(s) if {
        let name = s.split('[').next().unwrap_or(s);
        Block::from_name(name).is_some()
    })
}

/// Shape check of the SNBT options against the particle type's codec (required fields, field types,
/// the `dust` scale range). Types without options accept any compound.
fn options_valid(path: &str, tag: &NbtTag) -> bool {
    let NbtTag::Compound(c) = tag else {
        return false;
    };
    match path {
        "block" | "block_marker" | "falling_dust" | "dust_pillar" => {
            c.get("block_state").is_some_and(block_state)
        }
        "dust" => {
            c.get("color").is_some_and(|t| color(t, &[3]))
                && c.get("scale")
                    .and_then(num)
                    .is_some_and(|s| (0.01..=4.0).contains(&s))
        }
        "dust_color_transition" => {
            c.get("from_color").is_some_and(|t| color(t, &[3]))
                && c.get("to_color").is_some_and(|t| color(t, &[3]))
                && c.get("scale")
                    .and_then(num)
                    .is_some_and(|s| (0.01..=4.0).contains(&s))
        }
        "item" => match c.get("item") {
            Some(NbtTag::String(s)) => Item::from_registry_key(s).is_some(),
            Some(NbtTag::Compound(i)) => {
                matches!(i.get("id"), Some(NbtTag::String(s)) if Item::from_registry_key(s).is_some())
            }
            _ => false,
        },
        "entity_effect" | "tinted_leaves" | "flash" => {
            c.get("color").is_some_and(|t| color(t, &[3, 4]))
        }
        "sculk_charge" => c.get("roll").and_then(num).is_some(),
        "shriek" => c.get("delay").is_some_and(is_int),
        "vibration" => {
            matches!(c.get("destination"), Some(NbtTag::Compound(_)))
                && c.get("arrival_in_ticks").is_some_and(is_int)
        }
        "trail" => {
            c.get("target")
                .is_some_and(|t| matches!(t, NbtTag::List(_) | NbtTag::Compound(_)))
                && c.get("color").is_some_and(|t| color(t, &[3, 4]))
                && c.get("duration").is_some_and(is_int)
        }
        _ => true,
    }
}

/// Colour as an ARGB int: an int is taken as is, a list of 3 (or 4) floats is `ARGB.colorFromFloat` (alpha 1 when absent).
fn argb(tag: &NbtTag) -> i32 {
    if let NbtTag::List(l) = tag {
        let ch = |i: usize, d: f64| {
            let v = l.get(i).and_then(num).unwrap_or(d) as f32;
            ((v * 255.0).floor() as i32) & 0xFF
        };
        (ch(3, 1.0) << 24) | (ch(0, 0.0) << 16) | (ch(1, 0.0) << 8) | ch(2, 0.0)
    } else {
        num(tag).unwrap_or(0.0) as i64 as i32
    }
}

fn varint(out: &mut Vec<u8>, value: i32) {
    let mut v = value as u32;
    loop {
        if v & !0x7F == 0 {
            out.push(v as u8);
            return;
        }
        out.push((v & 0x7F) as u8 | 0x80);
        v >>= 7;
    }
}

/// Wire bytes of the particle options (the `data` of `level_particles`), as the type's stream codec writes them.
fn options_bytes(path: &str, tag: &NbtTag) -> Vec<u8> {
    let NbtTag::Compound(c) = tag else {
        return Vec::new();
    };
    let mut out = Vec::new();
    match path {
        "block" | "block_marker" | "falling_dust" | "dust_pillar" => {
            if let Some(NbtTag::String(s)) = c.get("block_state") {
                let name = s.split('[').next().unwrap_or(s);
                if let Some(block) = Block::from_name(name) {
                    varint(&mut out, i32::from(block.default_state.id.as_u16()));
                }
            }
        }
        "dust" => {
            out.extend(c.get("color").map_or(0, argb).to_be_bytes());
            out.extend((c.get("scale").and_then(num).unwrap_or(1.0) as f32).to_be_bytes());
        }
        "dust_color_transition" => {
            out.extend(c.get("from_color").map_or(0, argb).to_be_bytes());
            out.extend(c.get("to_color").map_or(0, argb).to_be_bytes());
            out.extend((c.get("scale").and_then(num).unwrap_or(1.0) as f32).to_be_bytes());
        }
        "entity_effect" | "tinted_leaves" | "flash" => {
            out.extend(c.get("color").map_or(0, argb).to_be_bytes());
        }
        // `ItemStackTemplate.STREAM_CODEC`: item holder id, count, then the component patch (added / removed counts; the
        // components of the option are not encoded).
        "item" => {
            let (key, count) = match c.get("item") {
                Some(NbtTag::String(s)) => (Some(&**s), 1),
                Some(NbtTag::Compound(i)) => (
                    match i.get("id") {
                        Some(NbtTag::String(s)) => Some(&**s),
                        _ => None,
                    },
                    i.get("count").and_then(num).map_or(1, |n| n as i32).max(1),
                ),
                _ => (None, 1),
            };
            if let Some(item) = key.and_then(Item::from_registry_key) {
                varint(&mut out, i32::from(item.id));
                varint(&mut out, count);
                varint(&mut out, 0);
                varint(&mut out, 0);
            }
        }
        _ => {}
    }
    out
}

/// A parsed particle with its encoded options.
#[derive(Clone, Debug)]
pub struct ParticleWithOptions {
    pub particle: Particle,
    pub data: Vec<u8>,
}

pub struct ParticleArgumentType;

impl<S: crate::source::CommandSource> ArgumentType<S> for ParticleArgumentType {
    type Item = ParticleWithOptions;

    fn parse(&self, reader: &mut StringReader) -> Result<Self::Item, CommandSyntaxError> {
        let mut data = Vec::new();
        let identifier = Identifier::from_reader(reader)?;
        let particle = Particle::from_name(identifier.path())
            .or_else(|| Particle::from_name(&identifier.to_string()))
            .ok_or_else(|| {
                ERROR_UNKNOWN_PARTICLE.create(reader, TextComponent::text(identifier.to_string()))
            })?;
        // Vanilla: optional SNBT options decoded with the particle type's codec. Only the
        // presence of the options for types with required fields is validated here.
        if reader.peek() == Some('{') {
            let tag = crate::snbt::SnbtParser::parse_for_commands(reader)?;
            if !options_valid(identifier.path(), &tag) {
                return Err(ERROR_INVALID_OPTIONS
                    .create_without_context(TextComponent::text("Invalid particle options")));
            }
            data = options_bytes(identifier.path(), &tag);
        } else if matches!(
            identifier.path(),
            "dust"
                | "dust_color_transition"
                | "block"
                | "block_marker"
                | "falling_dust"
                | "dust_pillar"
                | "item"
                | "entity_effect"
                | "effect"
                | "instant_effect"
                | "sculk_charge"
                | "shriek"
                | "vibration"
                | "trail"
                | "tinted_leaves"
                | "flash"
        ) {
            return Err(ERROR_INVALID_OPTIONS
                .create_without_context(TextComponent::text("Missing required options")));
        }
        Ok(ParticleWithOptions { particle, data })
    }

    fn client_side_parser(&self) -> JavaClientArgumentType {
        JavaClientArgumentType::Particle
    }

    fn examples(&self) -> Vec<String> {
        vec![
            "foo".to_string(),
            "foo:bar".to_string(),
            "particle".to_string(),
        ]
    }

    fn list_suggestions(
        &self,
        _context: &CommandContext<S>,
        builder: SuggestionsBuilder,
    ) -> Suggestions {
        let particles: Vec<String> = (0..1024u16)
            .map_while(Particle::from_id)
            .map(|p| format!("minecraft:{}", p.to_name()))
            .collect();
        builder.filter_and_suggest_iter(particles).build()
    }
}

impl ParticleArgumentType {
    pub fn get<S: crate::source::CommandSource>(
        context: &CommandContext<S>,
        name: &str,
    ) -> Result<ParticleWithOptions, CommandSyntaxError> {
        Ok(context.get_argument::<ParticleWithOptions>(name)?.clone())
    }
}
