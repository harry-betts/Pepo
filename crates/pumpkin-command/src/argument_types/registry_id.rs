use pumpkin_protocol::java::client::play::SuggestionProviders;
use pumpkin_util::identifier::Identifier;

use crate::argument_types::FromStringReader;
use crate::argument_types::argument_type::{ArgumentType, JavaClientArgumentType};
use crate::context::command_context::CommandContext;
use crate::errors::command_syntax_error::CommandSyntaxError;
use crate::errors::error_types::CommandErrorType;
use crate::string_reader::StringReader;
use crate::suggestion::suggestions::{Suggestions, SuggestionsBuilder};

static ERROR_UNKNOWN_RESOURCE: CommandErrorType<2> = CommandErrorType::new(
    pumpkin_data::translation::java::ARGUMENT_RESOURCE_NOT_FOUND,
    pumpkin_data::translation::java::ARGUMENT_RESOURCE_NOT_FOUND,
);

/// An [`Identifier`] out of a registry, shown to the client as `client`.
///
/// Commands whose ids come from a registry the client can't list (structures,
/// template pools, placed features) give `names` and have the client ask the
/// server for them; the rest leave suggestions to the node.
pub struct RegistryIdArgumentType {
    client: JavaClientArgumentType,
    names: Option<fn() -> Vec<String>>,
    examples: &'static [&'static str],
    /// `(registry name, known ids)`: when set, unknown ids fail at parse time with
    /// vanilla's `argument.resource.not_found` (cursor after the id).
    known: Option<(&'static str, &'static [&'static str])>,
    /// Validate against `names()` with `argument.resource_or_id.no_such_element` (vanilla `ResourceOrIdArgument`).
    strict_names: Option<&'static str>,
    /// Registry checked through the server's installed lookup (see [`crate::resource_lookup`]) and the error to raise.
    lookup: Option<(&'static str, bool)>,
}

static ERROR_NO_SUCH_ELEMENT: CommandErrorType<2> = CommandErrorType::new(
    pumpkin_data::translation::java::ARGUMENT_RESOURCE_OR_ID_NO_SUCH_ELEMENT,
    pumpkin_data::translation::java::ARGUMENT_RESOURCE_OR_ID_NO_SUCH_ELEMENT,
);

impl RegistryIdArgumentType {
    #[must_use]
    pub const fn new(client: JavaClientArgumentType) -> Self {
        Self {
            client,
            names: None,
            examples: &["foo", "foo:bar"],
            known: None,
            strict_names: None,
            lookup: None,
        }
    }

    /// Validate parsed ids against `ids` (a vanilla `ResourceArgument` over `registry`).
    #[must_use]
    pub const fn known_ids(mut self, registry: &'static str, ids: &'static [&'static str]) -> Self {
        self.known = Some((registry, ids));
        self
    }

    /// Reject ids the server's registry lookup does not know at parse time: `argument.resource.not_found`
    /// (`ResourceArgument`), or `argument.resource_or_id.no_such_element` when `or_id`.
    #[must_use]
    pub const fn checked(mut self, registry: &'static str, or_id: bool) -> Self {
        self.lookup = Some((registry, or_id));
        self
    }

    /// Reject ids missing from `names()` at parse time (`ResourceOrIdArgument` over `registry`).
    #[must_use]
    pub const fn strict(mut self, registry: &'static str) -> Self {
        self.strict_names = Some(registry);
        self
    }

    /// The ids come from `names`, which the client asks the server for.
    #[must_use]
    pub const fn with_names(
        client: JavaClientArgumentType,
        names: fn() -> Vec<String>,
        examples: &'static [&'static str],
    ) -> Self {
        Self {
            client,
            names: Some(names),
            examples,
            known: None,
            strict_names: None,
            lookup: None,
        }
    }

    /// `ResourceKeyArgument`: `<registry>/<id>` resolved by the client.
    #[must_use]
    pub const fn resource_key(registry: Identifier) -> Self {
        Self::new(JavaClientArgumentType::ResourceKey {
            identifier: registry,
        })
    }

    /// `ResourceArgument`: an entry of `registry` (without tags).
    #[must_use]
    pub const fn resource(registry: Identifier) -> Self {
        Self::new(JavaClientArgumentType::Resource {
            identifier: registry,
        })
    }

    /// Structures, as `/place structure` takes them.
    #[must_use]
    pub const fn structure() -> Self {
        Self::with_names(
            JavaClientArgumentType::ResourceKey {
                identifier: Identifier::vanilla_static("worldgen/structure"),
            },
            || {
                pumpkin_data::structures::StructureKeys::all_names()
                    .iter()
                    .map(|name| (*name).to_owned())
                    .collect()
            },
            &["minecraft:village_plains", "minecraft:ancient_city"],
        )
        .checked("worldgen/structure", false)
    }

    /// Configured features, as `/place feature` takes them.
    #[must_use]
    pub const fn placed_feature() -> Self {
        Self::with_names(
            JavaClientArgumentType::Feature,
            || {
                pumpkin_data::configured_feature::ConfiguredFeature::all_names()
                    .iter()
                    .map(|name| (*name).to_owned())
                    .collect()
            },
            &["minecraft:acacia", "minecraft:amethyst_geode"],
        )
        .strict("minecraft:worldgen/feature")
    }
}

impl<S: crate::source::CommandSource> ArgumentType<S> for RegistryIdArgumentType {
    type Item = Identifier;

    fn parse(&self, reader: &mut StringReader) -> Result<Self::Item, CommandSyntaxError> {
        let id = Identifier::from_reader(reader)?;
        if let Some((registry, ids)) = self.known
            && !ids.contains(&id.to_string().as_str())
        {
            return Err(ERROR_UNKNOWN_RESOURCE.create(
                reader,
                pumpkin_util::text::TextComponent::text(id.to_string()),
                pumpkin_util::text::TextComponent::text(registry),
            ));
        }
        if let Some((registry, or_id)) = self.lookup
            && !crate::resource_lookup::resource_known(registry, &id.to_string())
        {
            let error = if or_id {
                &ERROR_NO_SUCH_ELEMENT
            } else {
                &ERROR_UNKNOWN_RESOURCE
            };
            return Err(error.create(
                reader,
                pumpkin_util::text::TextComponent::text(id.to_string()),
                pumpkin_util::text::TextComponent::text(format!("minecraft:{registry}")),
            ));
        }
        if let (Some(registry), Some(names)) = (self.strict_names, self.names)
            && !names().contains(&id.to_string())
        {
            return Err(ERROR_NO_SUCH_ELEMENT.create(
                reader,
                pumpkin_util::text::TextComponent::text(id.to_string()),
                pumpkin_util::text::TextComponent::text(registry),
            ));
        }
        Ok(id)
    }

    fn list_suggestions(
        &self,
        _context: &CommandContext<S>,
        builder: SuggestionsBuilder,
    ) -> Suggestions {
        if let Some(names) = self.names {
            return builder.filter_and_suggest_iter(names()).build();
        }
        // a `ResourceArgument` over a small known registry (world clocks, timelines, ...) offers its entries
        if let Some((_, ids)) = self.known {
            return builder
                .filter_and_suggest_iter(ids.iter().map(|id| (*id).to_owned()))
                .build();
        }
        Suggestions::empty()
    }

    fn client_side_parser(&'_ self) -> JavaClientArgumentType {
        self.client.clone()
    }

    fn override_suggestion_providers(&self) -> Option<SuggestionProviders> {
        self.names.map(|_| SuggestionProviders::AskServer)
    }

    fn examples(&self) -> Vec<String> {
        self.examples.iter().map(|e| (*e).to_owned()).collect()
    }
}

impl RegistryIdArgumentType {
    pub fn get<S: crate::source::CommandSource>(
        context: &CommandContext<S>,
        name: &str,
    ) -> Result<Identifier, CommandSyntaxError> {
        Ok(context.get_argument::<Identifier>(name)?.clone())
    }
}
