use pumpkin_data::effect::StatusEffect;
use pumpkin_data::structures::StructureKeys;
use pumpkin_data::tag::{self, RegistryKey};
use pumpkin_data::translation;
use pumpkin_util::identifier::Identifier;
use pumpkin_util::text::TextComponent;

use crate::argument_types::FromStringReader;
use crate::argument_types::argument_type::{ArgumentType, JavaClientArgumentType};
use crate::context::command_context::CommandContext;
use crate::errors::command_syntax_error::CommandSyntaxError;
use crate::errors::error_types::CommandErrorType;
use crate::string_reader::StringReader;
use crate::suggestion::suggestions::{Suggestions, SuggestionsBuilder};

pub static BIOME_REGISTRY: Identifier = Identifier::vanilla_static("worldgen/biome");
pub static STRUCTURE_REGISTRY: Identifier = Identifier::vanilla_static("worldgen/structure");
pub static POI_REGISTRY: Identifier = Identifier::vanilla_static("point_of_interest_type");
pub static MOB_EFFECT_REGISTRY: Identifier = Identifier::vanilla_static("mob_effect");

/// Vanilla point of interest types (`minecraft:point_of_interest_type`).
pub const POI_TYPES: [&str; 21] = [
    "minecraft:armorer",
    "minecraft:butcher",
    "minecraft:cartographer",
    "minecraft:cleric",
    "minecraft:farmer",
    "minecraft:fisherman",
    "minecraft:fletcher",
    "minecraft:leatherworker",
    "minecraft:librarian",
    "minecraft:mason",
    "minecraft:shepherd",
    "minecraft:toolsmith",
    "minecraft:weaponsmith",
    "minecraft:home",
    "minecraft:meeting",
    "minecraft:beehive",
    "minecraft:bee_nest",
    "minecraft:nether_portal",
    "minecraft:lodestone",
    "minecraft:lightning_rod",
    "minecraft:test_instance",
];

pub static ERROR_UNKNOWN_RESOURCE: CommandErrorType<2> = CommandErrorType::new(
    translation::java::ARGUMENT_RESOURCE_NOT_FOUND,
    translation::java::ARGUMENT_RESOURCE_NOT_FOUND,
);

pub static ERROR_UNKNOWN_TAG: CommandErrorType<2> = CommandErrorType::new(
    translation::java::ARGUMENT_RESOURCE_TAG_NOT_FOUND,
    translation::java::ARGUMENT_RESOURCE_TAG_NOT_FOUND,
);

/// A parsed reference to either a single registry entry or a `#`-prefixed tag
/// of entries, as produced by [`ResourceOrTagKeyArgument`] and
/// [`ResourceOrTagArgument`].
#[derive(Debug, Clone)]
pub enum ResourceOrTag {
    Resource(Identifier),
    Tag(Identifier),
}

impl ResourceOrTag {
    /// The user-facing form of this reference (vanilla's `asPrintable`):
    /// `namespace:path` for entries, `#namespace:path` for tags.
    #[must_use]
    pub fn printable(&self) -> String {
        match self {
            Self::Resource(id) => id.to_string(),
            Self::Tag(id) => format!("#{id}"),
        }
    }

    /// The ids of the biomes this names: the entry itself or the tag's members.
    #[must_use]
    pub fn biome_ids(&self) -> Vec<u8> {
        use pumpkin_data::biome::Biome;
        match self {
            Self::Resource(id) => Biome::from_name(id.path())
                .map(|b| b.id)
                .into_iter()
                .collect(),
            Self::Tag(id) => tag::get_tag_values(RegistryKey::WorldgenBiome, &id.to_string())
                .into_iter()
                .flatten()
                .filter_map(|name| Biome::from_name(name))
                .map(|b| b.id)
                .collect(),
        }
    }

    /// The status effect this names.
    #[must_use]
    pub fn mob_effect(&self) -> Option<&'static StatusEffect> {
        match self {
            Self::Resource(id) => find_mob_effect(id),
            Self::Tag(_) => None,
        }
    }

    fn from_string_reader(reader: &mut StringReader) -> Result<Self, CommandSyntaxError> {
        if reader.peek() == Some('#') {
            reader.skip();
            Ok(Self::Tag(Identifier::from_reader(reader)?))
        } else {
            Ok(Self::Resource(Identifier::from_reader(reader)?))
        }
    }
}

fn find_mob_effect(id: &Identifier) -> Option<&'static StatusEffect> {
    if id.is_vanilla() {
        StatusEffect::from_name(id.path())
    } else {
        None
    }
}

/// Registry-aware suggestions shared by both argument types: the known entry
/// ids plus, when tag data exists for the registry, its `#`-prefixed tags.
fn suggest_for_registry(registry: &Identifier, builder: SuggestionsBuilder) -> Suggestions {
    // only the vanilla (`minecraft:`) tags exist in vanilla; the `c:` convention tags of the generated data do not
    let tag_names = |key: RegistryKey| -> Vec<String> {
        tag::get_latest_map(key)
            .keys()
            .filter(|tag| tag.starts_with("minecraft:"))
            .map(|tag| (*tag).to_owned())
            .collect()
    };
    let suggest = |builder: SuggestionsBuilder, ids: Vec<String>, tags: Vec<String>| {
        crate::argument_types::registry_suggest::suggest_ids_or_tags(builder, ids, tags)
    };

    if *registry == STRUCTURE_REGISTRY {
        let structures = StructureKeys::all_names()
            .iter()
            .map(|&name| name.to_string())
            .collect();
        suggest(
            builder,
            structures,
            tag_names(RegistryKey::WorldgenStructure),
        )
    } else if *registry == BIOME_REGISTRY {
        let biomes = pumpkin_data::biome::Biome::ALL
            .iter()
            .map(|biome| format!("minecraft:{}", biome.registry_id))
            .collect();
        suggest(builder, biomes, tag_names(RegistryKey::WorldgenBiome))
    } else if *registry == MOB_EFFECT_REGISTRY {
        let effects = StatusEffect::ALL
            .iter()
            .map(|effect| effect.minecraft_name.to_string())
            .collect();
        suggest(builder, effects, Vec::new())
    } else if *registry == POI_REGISTRY {
        // There is no generated POI type registry (yet), so offer the types
        // known from tag data plus the ones the server actually creates.
        let poi_types = [
            "minecraft:armorer",
            "minecraft:butcher",
            "minecraft:cartographer",
            "minecraft:cleric",
            "minecraft:farmer",
            "minecraft:fisherman",
            "minecraft:fletcher",
            "minecraft:leatherworker",
            "minecraft:librarian",
            "minecraft:mason",
            "minecraft:shepherd",
            "minecraft:toolsmith",
            "minecraft:weaponsmith",
            "minecraft:home",
            "minecraft:meeting",
            "minecraft:beehive",
            "minecraft:bee_nest",
            "minecraft:nether_portal",
            "minecraft:lodestone",
            "minecraft:lightning_rod",
            "minecraft:test_instance",
        ]
        .iter()
        .map(|&s| s.to_string())
        .collect();
        suggest(
            builder,
            poi_types,
            tag_names(RegistryKey::PointOfInterestType),
        )
    } else {
        builder.build()
    }
}

/// An argument type that parses an entry id or `#`-tag of a registry.
///
/// The value is not validated against the registry, like vanilla's
/// `ResourceOrTagKeyArgument`; resolution (and the matching error) is left to
/// the command.
pub struct ResourceOrTagKeyArgument(pub Identifier);

impl<S: crate::source::CommandSource> ArgumentType<S> for ResourceOrTagKeyArgument {
    type Item = ResourceOrTag;

    fn parse(&self, reader: &mut StringReader) -> Result<Self::Item, CommandSyntaxError> {
        let value = ResourceOrTag::from_string_reader(reader)?;
        // 26.4 rejects an unknown structure id while parsing (the registry lookup knows the structures)
        if let ResourceOrTag::Resource(id) = &value
            && self.0.path() == "worldgen/structure"
            && !crate::resource_lookup::resource_known("worldgen/structure", &id.to_string())
        {
            return Err(ERROR_UNKNOWN_RESOURCE.create(
                reader,
                TextComponent::text(id.to_string()),
                TextComponent::text(self.0.to_string()),
            ));
        }
        Ok(value)
    }

    fn list_suggestions(
        &self,
        _context: &CommandContext<S>,
        builder: SuggestionsBuilder,
    ) -> Suggestions {
        suggest_for_registry(&self.0, builder)
    }

    fn client_side_parser(&self) -> JavaClientArgumentType {
        JavaClientArgumentType::ResourceOrTagKey {
            identifier: self.0.clone(),
        }
    }

    fn examples(&self) -> Vec<String> {
        examples!("foo", "foo:bar", "#foo")
    }
}

/// An argument type that parses and validates an entry id or `#`-tag of a
/// registry.
///
/// Validation happens at parse time where registry data is available, like
/// vanilla's `ResourceOrTagArgument`: it covers structure, biome, effect and
/// POI ids and the structure and biome tags.
pub struct ResourceOrTagArgument(pub Identifier);

impl<S: crate::source::CommandSource> ArgumentType<S> for ResourceOrTagArgument {
    type Item = ResourceOrTag;

    fn parse(&self, reader: &mut StringReader) -> Result<Self::Item, CommandSyntaxError> {
        let value = ResourceOrTag::from_string_reader(reader)?;

        match &value {
            ResourceOrTag::Resource(id) => {
                if self.0 == POI_REGISTRY && !POI_TYPES.contains(&id.to_string().as_str()) {
                    return Err(ERROR_UNKNOWN_RESOURCE.create(
                        reader,
                        TextComponent::text(id.to_string()),
                        TextComponent::text(self.0.to_string()),
                    ));
                }
                let known = if self.0 == STRUCTURE_REGISTRY {
                    StructureKeys::all_names().contains(&id.to_string().as_str())
                } else if self.0 == BIOME_REGISTRY {
                    id.is_vanilla() && pumpkin_data::biome::Biome::from_name(id.path()).is_some()
                } else if self.0 == MOB_EFFECT_REGISTRY {
                    find_mob_effect(id).is_some()
                } else {
                    true
                };
                if !known {
                    return Err(ERROR_UNKNOWN_RESOURCE.create(
                        reader,
                        TextComponent::text(id.to_string()),
                        TextComponent::text(self.0.to_string()),
                    ));
                }
            }
            ResourceOrTag::Tag(id) => {
                if self.0 == MOB_EFFECT_REGISTRY {
                    return Err(ERROR_UNKNOWN_TAG.create(
                        reader,
                        TextComponent::text(id.to_string()),
                        TextComponent::text(self.0.to_string()),
                    ));
                }

                let registry_key = if self.0 == BIOME_REGISTRY {
                    Some(RegistryKey::WorldgenBiome)
                } else if self.0 == STRUCTURE_REGISTRY {
                    Some(RegistryKey::WorldgenStructure)
                } else {
                    None
                };

                if let Some(key) = registry_key
                    && tag::get_tag_values(key, &id.to_string()).is_none()
                {
                    return Err(ERROR_UNKNOWN_TAG.create(
                        reader,
                        TextComponent::text(id.to_string()),
                        TextComponent::text(self.0.to_string()),
                    ));
                }
            }
        }

        Ok(value)
    }

    fn list_suggestions(
        &self,
        _context: &CommandContext<S>,
        builder: SuggestionsBuilder,
    ) -> Suggestions {
        suggest_for_registry(&self.0, builder)
    }

    fn client_side_parser(&'_ self) -> JavaClientArgumentType {
        JavaClientArgumentType::ResourceOrTag {
            identifier: self.0.clone(),
        }
    }

    fn examples(&self) -> Vec<String> {
        examples!("foo", "foo:bar", "#foo")
    }
}
