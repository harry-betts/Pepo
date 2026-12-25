use wasmtime::component::{Access, HasSelf, Resource};

use crate::{
    commands::executor::{WasmCommandExecutor, WasmCommandSuggestionProvider},
    pumpkin::{
        self,
        plugin::{
            command::{
                Arg, ArgumentType, Command, CommandNode, CommandSender, CommandSenderType,
                ConsumedArgs, PermissionLevel, StringType,
            },
            common::{BlockPos as WitBlockPos, Locale, Position},
            player::Player,
            server::Server,
            text::TextComponent,
            world::World,
        },
    },
};
use pepo_core::command::{
    argument_builder::{argument, literal},
    argument_types::{
        block::BlockArgumentType,
        block_predicate::BlockPredicateArgumentType,
        component::ComponentArgumentType,
        coordinates::{
            block_pos::BlockPosArgumentType, rotation::RotationArgumentType,
            vec2::Vec2ArgumentType, vec3::Vec3ArgumentType,
        },
        core::{
            bool::BoolArgumentType, double::DoubleArgumentType, float::FloatArgumentType,
            integer::IntegerArgumentType, long::LongArgumentType, string::StringArgumentType,
        },
        entity::EntityArgumentType,
        entity_anchor::EntityAnchorArgumentType,
        game_profile::GameProfileArgumentType,
        gamemode::GameModeArgumentType,
        identifier::IdentifierArgumentType,
        item::ItemStackArgumentType,
        item_predicate::ItemPredicateArgumentType,
        time::TimeArgumentType,
    },
};
use pepo_wasm_host_common::state::{PluginHostState, WasmCommand, WasmCommandNode};

pub mod executor;

impl pumpkin::plugin::command::Host for PluginHostState {}

impl pumpkin::plugin::command::HostConsumedArgs for PluginHostState {
    #[expect(clippy::too_many_lines)]
    fn get_value(
        &mut self,
        consumed_args: Resource<ConsumedArgs>,
        key: String,
    ) -> wasmtime::Result<Arg> {
        use pepo_wasm_host_common::args::OwnedArg;

        let resource = self.get(&consumed_args)?;

        let Some(owned_arg) = resource.get(&key).cloned() else {
            return Ok(Arg::Simple(String::new()));
        };

        Ok(match owned_arg {
            OwnedArg::Simple(s) => Arg::Simple(s),
            OwnedArg::Msg(s) => Arg::Msg(s),
            OwnedArg::Bool(b) => Arg::Bool(b),
            OwnedArg::Item(s) => Arg::Item(s),
            OwnedArg::ItemPredicate(s) => Arg::ItemPredicate(s),
            OwnedArg::ResourceLocation(s) => Arg::ResourceLocation(s),
            OwnedArg::Block(s) => Arg::Block(s),
            OwnedArg::BlockPredicate(s) => Arg::BlockPredicate(s),
            OwnedArg::Time(t) => Arg::Time(t),
            OwnedArg::Num(n) => {
                use pepo_wasm_host_common::args::{NotInBounds, Number};
                let convert_num = |n: Number| match n {
                    Number::F64(v) => pumpkin::plugin::command::Number::Float64(v),
                    Number::F32(v) => pumpkin::plugin::command::Number::Float32(v),
                    Number::I32(v) => pumpkin::plugin::command::Number::Int32(v),
                    Number::I64(v) => pumpkin::plugin::command::Number::Int64(v),
                };
                Arg::Num(n.map(convert_num).map_err(|e| match e {
                    NotInBounds::LowerBound(a, b) => {
                        pumpkin::plugin::command::NotInBounds::LowerBound((
                            convert_num(a),
                            convert_num(b),
                        ))
                    }
                    NotInBounds::UpperBound(a, b) => {
                        pumpkin::plugin::command::NotInBounds::UpperBound((
                            convert_num(a),
                            convert_num(b),
                        ))
                    }
                }))
            }
            OwnedArg::BlockPos(p) => Arg::BlockPos(WitBlockPos {
                x: p.0.x,
                y: p.0.y,
                z: p.0.z,
            }),
            OwnedArg::Pos3D(v) => Arg::Pos3d((v.x, v.y, v.z)),
            OwnedArg::Pos2D(v) => Arg::Pos2d((v.x, v.y)),
            OwnedArg::Rotation(a, b, c, d) => Arg::Rotation((a, b, c, d)),
            OwnedArg::GameMode(g) => Arg::Gamemode(match g {
                pepo_util::GameMode::Survival => pumpkin::plugin::common::GameMode::Survival,
                pepo_util::GameMode::Creative => pumpkin::plugin::common::GameMode::Creative,
                pepo_util::GameMode::Adventure => pumpkin::plugin::common::GameMode::Adventure,
                pepo_util::GameMode::Spectator => pumpkin::plugin::common::GameMode::Spectator,
            }),
            OwnedArg::Difficulty(d) => Arg::Difficulty(match d {
                pepo_util::Difficulty::Peaceful => pumpkin::plugin::server::Difficulty::Peaceful,
                pepo_util::Difficulty::Easy => pumpkin::plugin::server::Difficulty::Easy,
                pepo_util::Difficulty::Normal => pumpkin::plugin::server::Difficulty::Normal,
                pepo_util::Difficulty::Hard => pumpkin::plugin::server::Difficulty::Hard,
            }),
            OwnedArg::Players(players) => {
                let mut resources = Vec::new();
                for p in players {
                    if let Ok(r) = self.add(p) {
                        resources.push(r);
                    }
                }
                Arg::Players(resources)
            }
            OwnedArg::Particle(p) => Arg::Particle(format!("{p:?}")),
            OwnedArg::TextComponent(t) => Arg::TextComponent(self.add(t)?),
            OwnedArg::BossbarColor(c) => Arg::BossbarColor(match c {
                pepo_core::world::bossbar::BossbarColor::Pink => {
                    pumpkin::plugin::command::BossbarColor::Pink
                }
                pepo_core::world::bossbar::BossbarColor::Blue => {
                    pumpkin::plugin::command::BossbarColor::Blue
                }
                pepo_core::world::bossbar::BossbarColor::Red => {
                    pumpkin::plugin::command::BossbarColor::Red
                }
                pepo_core::world::bossbar::BossbarColor::Green => {
                    pumpkin::plugin::command::BossbarColor::Green
                }
                pepo_core::world::bossbar::BossbarColor::Yellow => {
                    pumpkin::plugin::command::BossbarColor::Yellow
                }
                pepo_core::world::bossbar::BossbarColor::Purple => {
                    pumpkin::plugin::command::BossbarColor::Purple
                }
                pepo_core::world::bossbar::BossbarColor::White => {
                    pumpkin::plugin::command::BossbarColor::White
                }
            }),
            OwnedArg::BossbarStyle(s) => Arg::BossbarStyle(match s {
                pepo_core::world::bossbar::BossbarDivisions::NoDivision => {
                    pumpkin::plugin::command::BossbarStyle::NoDivision
                }
                pepo_core::world::bossbar::BossbarDivisions::Notches6 => {
                    pumpkin::plugin::command::BossbarStyle::Notches6
                }
                pepo_core::world::bossbar::BossbarDivisions::Notches10 => {
                    pumpkin::plugin::command::BossbarStyle::Notches10
                }
                pepo_core::world::bossbar::BossbarDivisions::Notches12 => {
                    pumpkin::plugin::command::BossbarStyle::Notches12
                }
                pepo_core::world::bossbar::BossbarDivisions::Notches20 => {
                    pumpkin::plugin::command::BossbarStyle::Notches20
                }
            }),
            OwnedArg::SoundCategory(s) => Arg::SoundCategory(match s {
                pepo_data::sound::SoundCategory::Master | pepo_data::sound::SoundCategory::Ui => {
                    pumpkin::plugin::command::SoundCategory::Master
                }
                pepo_data::sound::SoundCategory::Music => {
                    pumpkin::plugin::command::SoundCategory::Music
                }
                pepo_data::sound::SoundCategory::Records => {
                    pumpkin::plugin::command::SoundCategory::Records
                }
                pepo_data::sound::SoundCategory::Weather => {
                    pumpkin::plugin::command::SoundCategory::Weather
                }
                pepo_data::sound::SoundCategory::Blocks => {
                    pumpkin::plugin::command::SoundCategory::Blocks
                }
                pepo_data::sound::SoundCategory::Hostile => {
                    pumpkin::plugin::command::SoundCategory::Hostile
                }
                pepo_data::sound::SoundCategory::Neutral => {
                    pumpkin::plugin::command::SoundCategory::Neutral
                }
                pepo_data::sound::SoundCategory::Players => {
                    pumpkin::plugin::command::SoundCategory::Players
                }
                pepo_data::sound::SoundCategory::Ambient => {
                    pumpkin::plugin::command::SoundCategory::Ambient
                }
                pepo_data::sound::SoundCategory::Voice => {
                    pumpkin::plugin::command::SoundCategory::Voice
                }
            }),
            OwnedArg::DamageType(d) => Arg::DamageType(d.message_id.to_string()),
            OwnedArg::Effect(e) => Arg::Effect(e.minecraft_name.to_string()),
            OwnedArg::Enchantment(e) => Arg::Enchantment(e.name.to_string()),
            OwnedArg::Advancement(a) => Arg::Advancement(a.to_string()),
            OwnedArg::EntityAnchor(a) => Arg::EntityAnchor(match a {
                pepo_core::command::argument_types::entity_anchor::EntityAnchor::Eyes => {
                    pumpkin::plugin::command::EntityAnchor::Eyes
                }
                pepo_core::command::argument_types::entity_anchor::EntityAnchor::Feet => {
                    pumpkin::plugin::command::EntityAnchor::Feet
                }
            }),
            // These types don't have direct WIT resource mappings yet
            OwnedArg::Entities(_) | OwnedArg::Entity(_) | OwnedArg::GameProfiles(_) => {
                Arg::Simple(String::new())
            }
        })
    }

    fn drop(&mut self, rep: Resource<ConsumedArgs>) -> wasmtime::Result<()> {
        self.drop(rep)
    }
}

impl pumpkin::plugin::command::HostCommand for PluginHostState {
    fn new(
        &mut self,
        names: Vec<String>,
        description: String,
    ) -> wasmtime::Result<Resource<Command>> {
        self.add(WasmCommand::new(names, description))
            .map_err(|_| wasmtime::Error::msg("Failed to add command resource"))
    }

    fn then(
        &mut self,
        command: Resource<Command>,
        node: Resource<CommandNode>,
    ) -> wasmtime::Result<()> {
        let node_data = self.take(node)?;
        let command_res = self.get_mut(&command)?;
        let cmd = std::mem::replace(command_res, WasmCommand::new(Vec::new(), String::new()));
        *command_res = cmd.then(node_data);
        Ok(())
    }

    fn execute_with_handler_id(
        &mut self,
        command: Resource<Command>,
        handler_id: u32,
    ) -> wasmtime::Result<()> {
        let plugin = self
            .plugin
            .as_ref()
            .and_then(std::sync::Weak::upgrade)
            .ok_or_else(|| wasmtime::Error::msg("Plugin dropped"))?;
        let server = self
            .server
            .clone()
            .ok_or_else(|| wasmtime::Error::msg("Server not initialized"))?;

        let executor = WasmCommandExecutor {
            handler_id,
            plugin,
            server,
        };
        let command_res = self.get_mut(&command)?;
        let cmd = std::mem::replace(command_res, WasmCommand::new(Vec::new(), String::new()));
        *command_res = cmd.executes(executor);
        Ok(())
    }

    fn drop(&mut self, rep: Resource<Command>) -> wasmtime::Result<()> {
        self.drop(rep)
    }
}

impl pumpkin::plugin::command::HostCommandSender for PluginHostState {
    fn get_command_sender_type(
        &mut self,
        res: Resource<CommandSender>,
    ) -> wasmtime::Result<CommandSenderType> {
        let sender = self.get(&res)?.clone();
        match sender {
            pepo_core::command::CommandSender::Rcon(_) => Ok(CommandSenderType::Rcon),
            pepo_core::command::CommandSender::Console => Ok(CommandSenderType::Console),
            pepo_core::command::CommandSender::Player(player) => {
                Ok(CommandSenderType::Player(self.add(player)?))
            }
            pepo_core::command::CommandSender::CommandBlock(block_entity, world) => Ok(
                CommandSenderType::CommandBlock((self.add(block_entity)?, self.add(world)?)),
            ),
            pepo_core::command::CommandSender::Dummy => Ok(CommandSenderType::Dummy),
        }
    }

    fn get_name(&mut self, sender: Resource<CommandSender>) -> wasmtime::Result<String> {
        Ok(self.get(&sender)?.to_string())
    }

    fn send_message(
        &mut self,
        sender: Resource<CommandSender>,
        text: Resource<TextComponent>,
    ) -> wasmtime::Result<()> {
        let component = self.take(text)?;
        self.get(&sender)?.send_message(component);
        Ok(())
    }

    fn send_system_message(
        &mut self,
        sender: Resource<CommandSender>,
        text: Resource<TextComponent>,
    ) -> wasmtime::Result<()> {
        let component = self.take(text)?;
        self.get(&sender)?.send_message(component);
        Ok(())
    }

    fn send_error(
        &mut self,
        sender: Resource<CommandSender>,
        text: Resource<TextComponent>,
    ) -> wasmtime::Result<()> {
        let component = self.take(text)?;
        self.get(&sender)?
            .send_message(component.color(pepo_util::text::color::Color::Named(
                pepo_util::text::color::NamedColor::Red,
            )));
        Ok(())
    }

    fn set_success_count(
        &mut self,
        sender: Resource<CommandSender>,
        count: i32,
    ) -> wasmtime::Result<()> {
        self.get_mut(&sender)?.set_success_count(count as u32);
        Ok(())
    }

    fn is_player(&mut self, sender: Resource<CommandSender>) -> wasmtime::Result<bool> {
        Ok(matches!(
            self.get(&sender)?,
            pepo_core::command::CommandSender::Player(_)
        ))
    }

    fn is_console(&mut self, sender: Resource<CommandSender>) -> wasmtime::Result<bool> {
        Ok(matches!(
            self.get(&sender)?,
            pepo_core::command::CommandSender::Console | pepo_core::command::CommandSender::Rcon(_)
        ))
    }

    fn as_player(
        &mut self,
        sender: Resource<CommandSender>,
    ) -> wasmtime::Result<Option<Resource<Player>>> {
        if let pepo_core::command::CommandSender::Player(player) = &self.get(&sender)? {
            Ok(Some(self.add(player.clone()).map_err(|_| {
                wasmtime::Error::msg("Failed to add player resource")
            })?))
        } else {
            Ok(None)
        }
    }

    fn permission_level(
        &mut self,
        sender: Resource<CommandSender>,
    ) -> wasmtime::Result<PermissionLevel> {
        Ok(match self.get(&sender)?.permission_lvl() {
            pepo_util::PermissionLvl::Zero => PermissionLevel::Zero,
            pepo_util::PermissionLvl::One => PermissionLevel::One,
            pepo_util::PermissionLvl::Two => PermissionLevel::Two,
            pepo_util::PermissionLvl::Three => PermissionLevel::Three,
            pepo_util::PermissionLvl::Four => PermissionLevel::Four,
        })
    }

    fn has_permission_level(
        &mut self,
        sender: Resource<CommandSender>,
        level: PermissionLevel,
    ) -> wasmtime::Result<bool> {
        let required = match level {
            PermissionLevel::Zero => pepo_util::PermissionLvl::Zero,
            PermissionLevel::One => pepo_util::PermissionLvl::One,
            PermissionLevel::Two => pepo_util::PermissionLvl::Two,
            PermissionLevel::Three => pepo_util::PermissionLvl::Three,
            PermissionLevel::Four => pepo_util::PermissionLvl::Four,
        };
        Ok(self.get(&sender)?.permission_lvl() >= required)
    }

    fn position(&mut self, sender: Resource<CommandSender>) -> wasmtime::Result<Option<Position>> {
        Ok(self.get(&sender)?.position().map(|p| (p.x, p.y, p.z)))
    }

    fn world(
        &mut self,
        sender: Resource<CommandSender>,
    ) -> wasmtime::Result<Option<Resource<World>>> {
        if let Some(world) = self.get(&sender)?.world() {
            Ok(Some(self.add(world).map_err(|_| {
                wasmtime::Error::msg("Failed to add world resource")
            })?))
        } else {
            Ok(None)
        }
    }

    fn get_locale(&mut self, sender: Resource<CommandSender>) -> wasmtime::Result<Locale> {
        Ok(map_util_locale_to_wit(self.get(&sender)?.get_locale()))
    }

    fn should_receive_feedback(
        &mut self,
        sender: Resource<CommandSender>,
    ) -> wasmtime::Result<bool> {
        Ok(self.get(&sender)?.should_receive_feedback())
    }

    fn should_broadcast_console_to_ops(
        &mut self,
        sender: Resource<CommandSender>,
    ) -> wasmtime::Result<bool> {
        Ok(self.get(&sender)?.should_broadcast_console_to_ops())
    }

    fn should_track_output(&mut self, sender: Resource<CommandSender>) -> wasmtime::Result<bool> {
        Ok(self.get(&sender)?.should_track_output())
    }

    fn drop(&mut self, rep: Resource<CommandSender>) -> wasmtime::Result<()> {
        self.drop(rep)
    }
}

impl pumpkin::plugin::command::HostCommandSenderWithStore<PluginHostState>
    for HasSelf<PluginHostState>
{
    async fn has_permission(
        mut host: Access<'_, PluginHostState, Self>,
        sender: Resource<CommandSender>,
        server: /* borrow */ Resource<Server>,
        node: String,
    ) -> wasmtime::Result<bool> {
        let (sender, server, plugin) = {
            let state = host.get();
            let sender = state.get(&sender)?.clone();
            let server = state.get(&server)?.clone();
            let plugin = state
                .plugin
                .as_ref()
                .and_then(std::sync::Weak::upgrade)
                .ok_or_else(|| wasmtime::Error::msg("Plugin instance not available"))?;
            (sender, server, plugin)
        };

        plugin
            .store
            .pump_blocking(&mut host, move || sender.has_permission(&server, &node))
            .await
    }
}

impl pumpkin::plugin::command::HostCommandNode for PluginHostState {
    fn literal(&mut self, name: String) -> wasmtime::Result<Resource<CommandNode>> {
        self.add(WasmCommandNode::Literal(literal(name)))
            .map_err(|_| wasmtime::Error::msg("Failed to add literal node"))
    }

    fn argument(
        &mut self,
        name: String,
        arg_type: ArgumentType,
    ) -> wasmtime::Result<Resource<CommandNode>> {
        let node = match arg_type {
            ArgumentType::Bool => WasmCommandNode::Argument(argument(name, BoolArgumentType)),
            ArgumentType::Float((min, max)) => WasmCommandNode::Argument(argument(
                name,
                FloatArgumentType::new(min.unwrap_or(f32::MIN), max.unwrap_or(f32::MAX)),
            )),
            ArgumentType::Double((min, max)) => WasmCommandNode::Argument(argument(
                name,
                DoubleArgumentType::new(min.unwrap_or(f64::MIN), max.unwrap_or(f64::MAX)),
            )),
            ArgumentType::Integer((min, max)) => WasmCommandNode::Argument(argument(
                name,
                IntegerArgumentType::new(min.unwrap_or(i32::MIN), max.unwrap_or(i32::MAX)),
            )),
            ArgumentType::Long((min, max)) => WasmCommandNode::Argument(argument(
                name,
                LongArgumentType::new(min.unwrap_or(i64::MIN), max.unwrap_or(i64::MAX)),
            )),
            ArgumentType::String(st) => match st {
                StringType::SingleWord => {
                    WasmCommandNode::Argument(argument(name, StringArgumentType::SingleWord))
                }
                StringType::Quotable => {
                    WasmCommandNode::Argument(argument(name, StringArgumentType::QuotablePhrase))
                }
                StringType::Greedy => {
                    WasmCommandNode::Argument(argument(name, StringArgumentType::GreedyPhrase))
                }
            },
            ArgumentType::Entities => {
                WasmCommandNode::Argument(argument(name, EntityArgumentType::Entities))
            }
            ArgumentType::Entity => {
                WasmCommandNode::Argument(argument(name, EntityArgumentType::Entity))
            }
            ArgumentType::Players => {
                WasmCommandNode::Argument(argument(name, EntityArgumentType::Players))
            }
            ArgumentType::GameProfile => {
                WasmCommandNode::Argument(argument(name, GameProfileArgumentType))
            }
            ArgumentType::BlockPos => {
                WasmCommandNode::Argument(argument(name, BlockPosArgumentType))
            }
            ArgumentType::Position3d => {
                WasmCommandNode::Argument(argument(name, Vec3ArgumentType::Default))
            }
            ArgumentType::Position2d => {
                WasmCommandNode::Argument(argument(name, Vec2ArgumentType::Default))
            }
            ArgumentType::BlockState => {
                WasmCommandNode::Argument(argument(name, BlockArgumentType))
            }
            ArgumentType::BlockPredicate => {
                WasmCommandNode::Argument(argument(name, BlockPredicateArgumentType))
            }
            ArgumentType::Item => WasmCommandNode::Argument(argument(name, ItemStackArgumentType)),
            ArgumentType::ItemPredicate => {
                WasmCommandNode::Argument(argument(name, ItemPredicateArgumentType))
            }
            ArgumentType::Component => {
                WasmCommandNode::Argument(argument(name, ComponentArgumentType))
            }
            ArgumentType::Rotation => {
                WasmCommandNode::Argument(argument(name, RotationArgumentType))
            }
            ArgumentType::ResourceLocation | ArgumentType::Resource(_) => {
                WasmCommandNode::Argument(argument(name, IdentifierArgumentType))
            }
            ArgumentType::EntityAnchor => {
                WasmCommandNode::Argument(argument(name, EntityAnchorArgumentType))
            }
            ArgumentType::Gamemode => {
                WasmCommandNode::Argument(argument(name, GameModeArgumentType))
            }
            ArgumentType::Difficulty => {
                WasmCommandNode::Argument(argument(name, StringArgumentType::SingleWord))
            }
            ArgumentType::Time(min) => {
                WasmCommandNode::Argument(argument(name, TimeArgumentType::new(min.unwrap_or(0))))
            }
            _ => {
                return Err(wasmtime::Error::msg(format!(
                    "Unimplemented argument type: {arg_type:?}"
                )));
            }
        };
        self.add(node)
            .map_err(|_| wasmtime::Error::msg("Failed to add argument node"))
    }

    fn then(
        &mut self,
        self_node: Resource<CommandNode>,
        node: Resource<CommandNode>,
    ) -> wasmtime::Result<()> {
        let child = self.take(node)?;
        let parent = self.get_mut(&self_node)?;
        let builder = std::mem::replace(parent, WasmCommandNode::Literal(literal("")));
        *parent = builder.then(child);
        Ok(())
    }

    fn execute_with_handler_id(
        &mut self,
        node: Resource<CommandNode>,
        handler_id: u32,
    ) -> wasmtime::Result<()> {
        let plugin = self
            .plugin
            .as_ref()
            .and_then(std::sync::Weak::upgrade)
            .ok_or_else(|| wasmtime::Error::msg("Plugin dropped"))?;
        let server = self
            .server
            .clone()
            .ok_or_else(|| wasmtime::Error::msg("Server not initialized"))?;

        let executor = WasmCommandExecutor {
            handler_id,
            plugin,
            server,
        };
        let resource = self.get_mut(&node)?;
        let builder = std::mem::replace(resource, WasmCommandNode::Literal(literal("")));
        *resource = builder.executes(executor);
        Ok(())
    }

    fn suggest_with_handler_id(
        &mut self,
        node: Resource<CommandNode>,
        handler_id: u32,
    ) -> wasmtime::Result<()> {
        let plugin = self
            .plugin
            .as_ref()
            .and_then(std::sync::Weak::upgrade)
            .ok_or_else(|| wasmtime::Error::msg("Plugin dropped"))?;
        let server = self
            .server
            .clone()
            .ok_or_else(|| wasmtime::Error::msg("Server not initialized"))?;

        let provider = WasmCommandSuggestionProvider {
            handler_id,
            plugin,
            server,
        };
        let resource = self.get_mut(&node)?;
        let builder = std::mem::replace(resource, WasmCommandNode::Literal(literal("")));
        *resource = builder.suggests(provider);
        Ok(())
    }

    fn require_with_handler_id(
        &mut self,
        _node: Resource<CommandNode>,
        _handler_id: u32,
    ) -> wasmtime::Result<()> {
        Err(wasmtime::Error::msg(
            "require_with_handler_id not implemented",
        ))
    }

    fn drop(&mut self, rep: Resource<CommandNode>) -> wasmtime::Result<()> {
        self.drop(rep)
    }
}

#[expect(clippy::too_many_lines)]
const fn map_util_locale_to_wit(locale: pepo_util::translation::Locale) -> Locale {
    match locale {
        pepo_util::translation::Locale::AfZa => Locale::AfZa,
        pepo_util::translation::Locale::ArSa => Locale::ArSa,
        pepo_util::translation::Locale::AstEs => Locale::AstEs,
        pepo_util::translation::Locale::AzAz => Locale::AzAz,
        pepo_util::translation::Locale::BaRu => Locale::BaRu,
        pepo_util::translation::Locale::Bar => Locale::Bar,
        pepo_util::translation::Locale::BeBy => Locale::BeBy,
        pepo_util::translation::Locale::BgBg => Locale::BgBg,
        pepo_util::translation::Locale::BrFr => Locale::BrFr,
        pepo_util::translation::Locale::Brb => Locale::Brb,
        pepo_util::translation::Locale::BsBa => Locale::BsBa,
        pepo_util::translation::Locale::CaEs => Locale::CaEs,
        pepo_util::translation::Locale::CsCz => Locale::CsCz,
        pepo_util::translation::Locale::CyGb => Locale::CyGb,
        pepo_util::translation::Locale::DaDk => Locale::DaDk,
        pepo_util::translation::Locale::DeAt => Locale::DeAt,
        pepo_util::translation::Locale::DeCh => Locale::DeCh,
        pepo_util::translation::Locale::DeDe => Locale::DeDe,
        pepo_util::translation::Locale::ElGr => Locale::ElGr,
        pepo_util::translation::Locale::EnAu => Locale::EnAu,
        pepo_util::translation::Locale::EnCa => Locale::EnCa,
        pepo_util::translation::Locale::EnGb => Locale::EnGb,
        pepo_util::translation::Locale::EnNz => Locale::EnNz,
        pepo_util::translation::Locale::EnPt => Locale::EnPt,
        pepo_util::translation::Locale::EnUd => Locale::EnUd,
        pepo_util::translation::Locale::EnUs => Locale::EnUs,
        pepo_util::translation::Locale::Enp => Locale::Enp,
        pepo_util::translation::Locale::Enws => Locale::Enws,
        pepo_util::translation::Locale::EoUy => Locale::EoUy,
        pepo_util::translation::Locale::EsAr => Locale::EsAr,
        pepo_util::translation::Locale::EsCl => Locale::EsCl,
        pepo_util::translation::Locale::EsEc => Locale::EsEc,
        pepo_util::translation::Locale::EsEs => Locale::EsEs,
        pepo_util::translation::Locale::EsMx => Locale::EsMx,
        pepo_util::translation::Locale::EsUy => Locale::EsUy,
        pepo_util::translation::Locale::EsVe => Locale::EsVe,
        pepo_util::translation::Locale::Esan => Locale::Esan,
        pepo_util::translation::Locale::EtEe => Locale::EtEe,
        pepo_util::translation::Locale::EuEs => Locale::EuEs,
        pepo_util::translation::Locale::FaIr => Locale::FaIr,
        pepo_util::translation::Locale::FiFi => Locale::FiFi,
        pepo_util::translation::Locale::FilPh => Locale::FilPh,
        pepo_util::translation::Locale::FoFo => Locale::FoFo,
        pepo_util::translation::Locale::FrCa => Locale::FrCa,
        pepo_util::translation::Locale::FrFr => Locale::FrFr,
        pepo_util::translation::Locale::FraDe => Locale::FraDe,
        pepo_util::translation::Locale::FurIt => Locale::FurIt,
        pepo_util::translation::Locale::FyNl => Locale::FyNl,
        pepo_util::translation::Locale::GaIe => Locale::GaIe,
        pepo_util::translation::Locale::GdGb => Locale::GdGb,
        pepo_util::translation::Locale::GlEs => Locale::GlEs,
        pepo_util::translation::Locale::HawUs => Locale::HawUs,
        pepo_util::translation::Locale::HeIl => Locale::HeIl,
        pepo_util::translation::Locale::HiIn => Locale::HiIn,
        pepo_util::translation::Locale::HrHr => Locale::HrHr,
        pepo_util::translation::Locale::HuHu => Locale::HuHu,
        pepo_util::translation::Locale::HyAm => Locale::HyAm,
        pepo_util::translation::Locale::IdId => Locale::IdId,
        pepo_util::translation::Locale::IgNg => Locale::IgNg,
        pepo_util::translation::Locale::IoEn => Locale::IoEn,
        pepo_util::translation::Locale::IsIs => Locale::IsIs,
        pepo_util::translation::Locale::Isv => Locale::Isv,
        pepo_util::translation::Locale::ItIt => Locale::ItIt,
        pepo_util::translation::Locale::JaJp => Locale::JaJp,
        pepo_util::translation::Locale::JboEn => Locale::JboEn,
        pepo_util::translation::Locale::KaGe => Locale::KaGe,
        pepo_util::translation::Locale::KkKz => Locale::KkKz,
        pepo_util::translation::Locale::KnIn => Locale::KnIn,
        pepo_util::translation::Locale::KoKr => Locale::KoKr,
        pepo_util::translation::Locale::Ksh => Locale::Ksh,
        pepo_util::translation::Locale::KwGb => Locale::KwGb,
        pepo_util::translation::Locale::LaLa => Locale::LaLa,
        pepo_util::translation::Locale::LbLu => Locale::LbLu,
        pepo_util::translation::Locale::LiLi => Locale::LiLi,
        pepo_util::translation::Locale::Lmo => Locale::Lmo,
        pepo_util::translation::Locale::LoLa => Locale::LoLa,
        pepo_util::translation::Locale::LolUs => Locale::LolUs,
        pepo_util::translation::Locale::LtLt => Locale::LtLt,
        pepo_util::translation::Locale::LvLv => Locale::LvLv,
        pepo_util::translation::Locale::Lzh => Locale::Lzh,
        pepo_util::translation::Locale::MkMk => Locale::MkMk,
        pepo_util::translation::Locale::MnMn => Locale::MnMn,
        pepo_util::translation::Locale::MsMy => Locale::MsMy,
        pepo_util::translation::Locale::MtMt => Locale::MtMt,
        pepo_util::translation::Locale::Nah => Locale::Nah,
        pepo_util::translation::Locale::NdsDe => Locale::NdsDe,
        pepo_util::translation::Locale::NlBe => Locale::NlBe,
        pepo_util::translation::Locale::NlNl => Locale::NlNl,
        pepo_util::translation::Locale::NnNo => Locale::NnNo,
        pepo_util::translation::Locale::NoNo => Locale::NoNo,
        pepo_util::translation::Locale::OcFr => Locale::OcFr,
        pepo_util::translation::Locale::Ovd => Locale::Ovd,
        pepo_util::translation::Locale::PlPl => Locale::PlPl,
        pepo_util::translation::Locale::PtBr => Locale::PtBr,
        pepo_util::translation::Locale::PtPt => Locale::PtPt,
        pepo_util::translation::Locale::QyaAa => Locale::QyaAa,
        pepo_util::translation::Locale::RoRo => Locale::RoRo,
        pepo_util::translation::Locale::Rpr => Locale::Rpr,
        pepo_util::translation::Locale::RuRu => Locale::RuRu,
        pepo_util::translation::Locale::RyUa => Locale::RyUa,
        pepo_util::translation::Locale::SahSah => Locale::SahSah,
        pepo_util::translation::Locale::SeNo => Locale::SeNo,
        pepo_util::translation::Locale::SkSk => Locale::SkSk,
        pepo_util::translation::Locale::SlSi => Locale::SlSi,
        pepo_util::translation::Locale::SoSo => Locale::SoSo,
        pepo_util::translation::Locale::SqAl => Locale::SqAl,
        pepo_util::translation::Locale::SrCs => Locale::SrCs,
        pepo_util::translation::Locale::SrSp => Locale::SrSp,
        pepo_util::translation::Locale::SvSe => Locale::SvSe,
        pepo_util::translation::Locale::Sxu => Locale::Sxu,
        pepo_util::translation::Locale::Szl => Locale::Szl,
        pepo_util::translation::Locale::TaIn => Locale::TaIn,
        pepo_util::translation::Locale::ThTh => Locale::ThTh,
        pepo_util::translation::Locale::TlPh => Locale::TlPh,
        pepo_util::translation::Locale::TlhAa => Locale::TlhAa,
        pepo_util::translation::Locale::Tok => Locale::Tok,
        pepo_util::translation::Locale::TrTr => Locale::TrTr,
        pepo_util::translation::Locale::TtRu => Locale::TtRu,
        pepo_util::translation::Locale::UkUa => Locale::UkUa,
        pepo_util::translation::Locale::ValEs => Locale::ValEs,
        pepo_util::translation::Locale::VecIt => Locale::VecIt,
        pepo_util::translation::Locale::ViVn => Locale::ViVn,
        pepo_util::translation::Locale::YiDe => Locale::YiDe,
        pepo_util::translation::Locale::YoNg => Locale::YoNg,
        pepo_util::translation::Locale::ZhCn => Locale::ZhCn,
        pepo_util::translation::Locale::ZhHk => Locale::ZhHk,
        pepo_util::translation::Locale::ZhTw => Locale::ZhTw,
        pepo_util::translation::Locale::ZlmArab => Locale::ZlmArab,
    }
}
