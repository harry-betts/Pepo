//! Hand-constructed clientbound packets, written with Pumpkin's encoders. Output lines
//! "clientbound <state> <hex incl. varint id> <label>"; the vanilla oracle (PacketSamplesOracle check mode)
//! decodes them with the real StreamCodec and re-encodes, so any layout/length mismatch shows up.
use pumpkin_data::dimension::Dimension;
use pumpkin_data::sound::SoundCategory;
use pumpkin_protocol::codec::var_long::VarLong;
use pumpkin_protocol::java::client::config::{
    CConfigDisconnect, CFeatureFlags, CKnownPacks, CPluginMessage, CTransfer as CConfigTransfer,
};
use pumpkin_protocol::java::client::login::{CLoginDisconnect, CLoginSuccess};
use pumpkin_protocol::java::client::play::CPingResponse as CPlayPongX;
use pumpkin_protocol::java::client::play::{
    Animation, CActionBar, CCombatDeath, CCustomPayload, CEntityAnimation, CEntitySoundEffect,
    CExplosion, CInitializeWorldBorder, CLogin, COpenScreen, CPlayDisconnect, CRemovePlayerInfo,
    CRespawn, CServerData, CSoundEffect, CStopSound, CSubtitle, CSystemChatMessage, CTabList,
    CTitleText, CUpdateObjectives, CUpdateScore, PlayerSpawnData,
};
use pumpkin_protocol::java::client::play::{
    CAcknowledgeBlockChange, CBlockEvent, CBlockUpdate, CChangeDifficulty, CChunkBatchEnd,
    CChunkBatchStart, CClearTitle, CCloseContainer, CDamageEvent, CEntityPositionSync,
    CEntityStatus, CEntityVelocity, CGameEvent, CHeadRot, CHurtAnimation, CItemCooldown,
    CKeepAlive, CLevelEvent, CMoveVehicle, COpenBook, COpenMountScreen, COpenSignEditor, CPlayPing,
    CPlayerAbilities, CPlayerPosition, CPlayerRotation, CPlayerSpawnPosition, CProjectilePower,
    CRemoveEntities, CRemoveMobEffect, CResetScore, CSelectAdvancementsTab, CSetBlockDestroyStage,
    CSetBorderCenter, CSetBorderLerpSize, CSetBorderSize, CSetBorderWarningDelay,
    CSetBorderWarningDistance, CSetCamera, CSetChunkCacheRadius, CSetContainerProperty,
    CSetEntityLink, CSetExperience, CSetHealth, CSetPassengers, CSetSelectedSlot,
    CSetSimulationDistance, CTakeItemEntity, CTickingState, CTickingStep, CTitleAnimation,
    CUnloadChunk, CUpdateEntityPos, CUpdateEntityPosRot, CUpdateEntityRot, CUpdateMobEffect,
    CUpdateTime, GameEvent,
};
use pumpkin_protocol::java::client::play::{Mode, RenderType};
use pumpkin_protocol::java::client::status::CPingResponse as CStatusPong;
use pumpkin_protocol::java::client::{config::*, login::*};
use pumpkin_protocol::{ClientPacket, VarInt};
use pumpkin_protocol::{IdOr, KnownPack, NumberFormat, Property, SoundEvent};
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector3::Vector3;
use pumpkin_util::text::TextComponent;
use pumpkin_util::version::JavaMinecraftVersion;
use std::io::Write;

/// Version the samples are written in: 26.4.1, or the protocol in `PARITY_MV_PROTOCOL` (multi-version check).
fn version() -> JavaMinecraftVersion {
    std::env::var("PARITY_MV_PROTOCOL")
        .ok()
        .and_then(|p| p.parse().ok())
        .map_or(
            JavaMinecraftVersion::V_26_4_1,
            JavaMinecraftVersion::from_protocol,
        )
}

fn emit<P: ClientPacket>(out: &mut impl Write, state: &str, label: &str, p: P) {
    let mut payload = Vec::new();
    let v = version();
    if P::to_id(v) < 0 || p.write_packet_data(&mut payload, &v).is_err() {
        writeln!(out, "clientbound {state} - {label} unsupported").unwrap();
        return;
    }
    let id = P::to_id(v);
    let mut bytes = Vec::new();
    // varint id
    let mut v = id as u32;
    loop {
        let b = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            bytes.push(b);
            break;
        }
        bytes.push(b | 0x80);
    }
    bytes.extend(payload);
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    writeln!(out, "clientbound {state} {hex} {label}").unwrap();
}

/// X.509 `SubjectPublicKeyInfo` of an X25519 key (the base point): 26.4 decodes the key of the hello packet.
const X25519_KEY: [u8; 44] = [
    0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x6e, 0x03, 0x21, 0x00, 9, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
];

fn vi(v: i32) -> VarInt {
    VarInt(v)
}

pub fn run(out: &mut impl Write) {
    let bp = BlockPos::new(-12345, 70, 9876);
    let o = out;
    run_more(o);
    emit(o, "login", "set_compression", CSetCompression::new(vi(256)));
    emit(
        o,
        "status",
        "pong_response",
        CStatusPong::new(0x0102030405060708),
    );
    emit(o, "configuration", "ping", CConfigPing::new(-77));
    emit(o, "configuration", "finish_configuration", CFinishConfig);
    emit(
        o,
        "play",
        "acknowledge_block",
        CAcknowledgeBlockChange::new(vi(300)),
    );
    emit(
        o,
        "play",
        "block_destruction",
        CSetBlockDestroyStage::new(vi(5), bp, 4),
    );
    emit(o, "play", "block_event", CBlockEvent::new(bp, 1, 2, vi(77)));
    emit(o, "play", "block_update", CBlockUpdate::new(bp, vi(1234)));
    emit(
        o,
        "play",
        "change_difficulty",
        CChangeDifficulty::new(2, true),
    );
    emit(o, "play", "chunk_batch_finished", CChunkBatchEnd::new(25));
    emit(o, "play", "chunk_batch_start", CChunkBatchStart);
    emit(o, "play", "clear_titles", CClearTitle::new(true));
    emit(o, "play", "container_close", CCloseContainer::new(vi(3)));
    emit(
        o,
        "play",
        "damage_event",
        CDamageEvent::new(
            vi(9),
            vi(4),
            Some(vi(10)),
            None,
            Some(Vector3::new(1.5, 2.5, -3.5)),
        ),
    );
    emit(
        o,
        "play",
        "damage_event2",
        CDamageEvent::new(vi(9), vi(4), None, None, None),
    );
    emit(
        o,
        "play",
        "hurt_animation",
        CHurtAnimation::new(vi(8), 90.5),
    );
    emit(
        o,
        "play",
        "cooldown",
        CItemCooldown::new("minecraft:stone".to_string(), vi(20)),
    );
    emit(
        o,
        "play",
        "level_event",
        CLevelEvent::new(1010, bp, 5, true),
    );
    emit(
        o,
        "play",
        "move_vehicle",
        CMoveVehicle::new(1.0, 2.0, 3.0, 4.0, 5.0),
    );
    emit(o, "play", "open_book", COpenBook::new(vi(1)));
    emit(
        o,
        "play",
        "open_sign_editor",
        COpenSignEditor::new(bp, true),
    );
    emit(o, "play", "ping", CPlayPing::new(12345));
    emit(o, "play", "pong_response", CPlayPongX::new(98765432101));
    emit(
        o,
        "play",
        "player_abilities",
        CPlayerAbilities::new(0x0f, 0.05, 0.1),
    );
    emit(
        o,
        "play",
        "player_rotation",
        CPlayerRotation::new(10.0, -20.0),
    );
    emit(
        o,
        "play",
        "projectile_power",
        CProjectilePower::new(vi(3), 0.1, 0.2, 0.3),
    );
    emit(
        o,
        "play",
        "remove_mob_effect",
        CRemoveMobEffect::new(vi(3), vi(9)),
    );
    emit(
        o,
        "play",
        "select_advancements_tab",
        CSelectAdvancementsTab::new(None),
    );
    emit(
        o,
        "play",
        "set_border_lerp_size",
        CSetBorderLerpSize::new(10.0, 20.0, VarLong(5000)),
    );
    emit(o, "play", "set_border_size", CSetBorderSize::new(100.0));
    emit(
        o,
        "play",
        "set_border_center",
        CSetBorderCenter::new(1.5, -2.5),
    );
    emit(
        o,
        "play",
        "set_border_warning_delay",
        CSetBorderWarningDelay::new(vi(15)),
    );
    emit(
        o,
        "play",
        "set_border_warning_distance",
        CSetBorderWarningDistance::new(vi(5)),
    );
    emit(o, "play", "set_camera", CSetCamera::new(vi(42)));
    emit(
        o,
        "play",
        "set_chunk_cache_radius",
        CSetChunkCacheRadius::new(vi(12)),
    );
    emit(
        o,
        "play",
        "container_set_data",
        CSetContainerProperty::new(vi(2), 1, 200),
    );
    emit(
        o,
        "play",
        "set_simulation_distance",
        CSetSimulationDistance::new(vi(10)),
    );
    emit(
        o,
        "play",
        "take_item_entity",
        CTakeItemEntity::new(vi(5), vi(6), vi(3)),
    );
    emit(o, "play", "forget_level_chunk", CUnloadChunk::new(-5, 7));
    emit(
        o,
        "play",
        "update_mob_effect",
        CUpdateMobEffect::new(vi(3), vi(9), vi(1), vi(600), 3),
    );
    emit(o, "play", "ticking_state", CTickingState::new(20.0, false));
    emit(o, "play", "ticking_step", CTickingStep::new(vi(5)));
    emit(o, "play", "keep_alive", CKeepAlive::new(-5));
    emit(o, "play", "set_health", CSetHealth::new(20.0, vi(18), 3.5));
    emit(
        o,
        "play",
        "set_experience",
        CSetExperience::new(0.5, vi(7), vi(300)),
    );
    emit(o, "play", "set_time", CUpdateTime::new(12345, 6000, true));
    emit(o, "play", "entity_event", CEntityStatus::new(77, 9));
    emit(
        o,
        "play",
        "set_entity_motion",
        CEntityVelocity::new(vi(5), Vector3::new(0.1, -0.2, 0.3)),
    );
    emit(o, "play", "rotate_head", CHeadRot::new(vi(5), 128));
    emit(
        o,
        "play",
        "move_entity_pos",
        CUpdateEntityPos::new(vi(5), Vector3::new(100i16, -200, 300), true),
    );
    emit(
        o,
        "play",
        "move_entity_pos_rot",
        CUpdateEntityPosRot::new(vi(5), Vector3::new(100i16, -200, 300), 10, 20, false),
    );
    emit(
        o,
        "play",
        "move_entity_rot",
        CUpdateEntityRot::new(vi(5), 10, 20, true),
    );
    emit(
        o,
        "play",
        "entity_position_sync",
        CEntityPositionSync::new(
            vi(5),
            Vector3::new(1.0, 2.0, 3.0),
            Vector3::new(0.1, 0.2, 0.3),
            45.0,
            10.0,
            45.0,
            true,
        ),
    );
    emit(
        o,
        "play",
        "add_entity",
        pumpkin_protocol::java::client::play::CSpawnEntity::new(
            vi(300),
            uuid::Uuid::from_u128(0x11112222333344445555666677778888),
            vi(123),
            Vector3::new(-1.5, 64.25, 0.125),
            90.0,
            -180.0,
            45.0,
            vi(7),
            Vector3::new(0.5, -0.5, 0.25),
        ),
    );
    emit(
        o,
        "play",
        "teleport_entity",
        pumpkin_protocol::java::client::play::CTeleportEntity::new(
            vi(300),
            Vector3::new(-1.5, 64.25, 0.125),
            Vector3::new(0.5, -0.5, 0.25),
            90.0,
            -180.0,
            &[
                pumpkin_protocol::PositionFlag::X,
                pumpkin_protocol::PositionFlag::RotateDelta,
            ],
            true,
        ),
    );
    emit(
        o,
        "play",
        "set_equipment_multi_slot",
        pumpkin_protocol::java::client::play::CSetEquipment::new(
            vi(300),
            vec![
                (
                    0,
                    pumpkin_protocol::codec::item_stack_seralizer::ItemStackSerializer(
                        std::borrow::Cow::Owned(pumpkin_data::item_stack::ItemStack::new(
                            1,
                            &pumpkin_data::item::Item::DIAMOND_SWORD,
                        )),
                    ),
                ),
                (
                    1,
                    pumpkin_protocol::codec::item_stack_seralizer::ItemStackSerializer(
                        std::borrow::Cow::Owned(pumpkin_data::item_stack::ItemStack::new(
                            1,
                            &pumpkin_data::item::Item::SHIELD,
                        )),
                    ),
                ),
                (
                    5,
                    pumpkin_protocol::codec::item_stack_seralizer::ItemStackSerializer(
                        std::borrow::Cow::Owned(pumpkin_data::item_stack::ItemStack::new(
                            1,
                            &pumpkin_data::item::Item::DIAMOND_HELMET,
                        )),
                    ),
                ),
            ],
        ),
    );
    emit(
        o,
        "play",
        "set_entity_metadata_boolean",
        pumpkin_protocol::java::client::play::CSetEntityMetadata::new(
            vi(300),
            vec![0x00, 0x08, 0x01, 0xff].into_boxed_slice(),
        ),
    );
    let mut int_metadata = Vec::new();
    pumpkin_protocol::java::client::play::Metadata::new_raw(
        pumpkin_data::tracked_data::TrackedId(9),
        pumpkin_data::meta_data_type::MetaDataType::INT,
        300i32,
    )
    .write(&mut int_metadata, &version())
    .expect("write integer metadata");
    int_metadata.push(0xff);
    emit(
        o,
        "play",
        "set_entity_metadata_integer",
        pumpkin_protocol::java::client::play::CSetEntityMetadata::new(
            vi(300),
            int_metadata.into_boxed_slice(),
        ),
    );
    emit(
        o,
        "play",
        "update_attributes",
        pumpkin_protocol::java::client::play::CUpdateAttributes::new(
            vi(300),
            vec![pumpkin_protocol::java::client::play::Property::new(
                vi(i32::from(
                    pumpkin_data::attributes::Attributes::MAX_HEALTH.id,
                )),
                20.0,
                vec![
                    pumpkin_protocol::java::client::play::AttributeModifier::new(
                        "minecraft:parity_fixture/add_value".to_string(),
                        2.5,
                        0,
                    ),
                    pumpkin_protocol::java::client::play::AttributeModifier::new(
                        "minecraft:parity_fixture/multiply_base".to_string(),
                        0.1,
                        1,
                    ),
                    pumpkin_protocol::java::client::play::AttributeModifier::new(
                        "minecraft:parity_fixture/multiply_total".to_string(),
                        0.2,
                        2,
                    ),
                ],
            )],
        ),
    );
    let boss_uuid = uuid::Uuid::from_u128(0x99998888777766665555444433332222);
    emit(
        o,
        "play",
        "boss_bar_add",
        pumpkin_protocol::java::client::play::CBossEvent::new(
            &boss_uuid,
            pumpkin_protocol::java::client::play::BosseventAction::Add {
                title: TextComponent::text("Parity boss"),
                health: 0.75,
                color: vi(5),
                division: vi(3),
                flags: 0b101,
            },
        ),
    );
    emit(
        o,
        "play",
        "boss_bar_remove",
        pumpkin_protocol::java::client::play::CBossEvent::new(
            &boss_uuid,
            pumpkin_protocol::java::client::play::BosseventAction::Remove,
        ),
    );
    emit(
        o,
        "play",
        "boss_bar_health",
        pumpkin_protocol::java::client::play::CBossEvent::new(
            &boss_uuid,
            pumpkin_protocol::java::client::play::BosseventAction::UpdateHealth(0.25),
        ),
    );
    emit(
        o,
        "play",
        "boss_bar_title",
        pumpkin_protocol::java::client::play::CBossEvent::new(
            &boss_uuid,
            pumpkin_protocol::java::client::play::BosseventAction::UpdateTile(TextComponent::text(
                "Updated boss",
            )),
        ),
    );
    emit(
        o,
        "play",
        "boss_bar_style",
        pumpkin_protocol::java::client::play::CBossEvent::new(
            &boss_uuid,
            pumpkin_protocol::java::client::play::BosseventAction::UpdateStyle {
                color: vi(2),
                dividers: vi(4),
            },
        ),
    );
    emit(
        o,
        "play",
        "boss_bar_flags",
        pumpkin_protocol::java::client::play::CBossEvent::new(
            &boss_uuid,
            pumpkin_protocol::java::client::play::BosseventAction::UpdateFlags(0b010),
        ),
    );
    let map_icons = [pumpkin_protocol::java::client::play::MapIcon::new(
        vi(2),
        -10,
        20,
        4,
        Some(TextComponent::text("Map marker")),
    )];
    let map_pixels = [0, 1, 2, 3, 4, 5];
    emit(
        o,
        "play",
        "map_item_data_with_icon_and_patch",
        pumpkin_protocol::java::client::play::CMapItemData::new(
            vi(123),
            2,
            true,
            true,
            Some(&map_icons),
            Some(pumpkin_protocol::java::client::play::MapPatch::new(
                3,
                2,
                -4,
                5,
                &map_pixels,
            )),
        ),
    );
    let mut chunk_block_entity = pumpkin_nbt::compound::NbtCompound::new();
    chunk_block_entity.put(
        "CustomName",
        pumpkin_nbt::tag::NbtTag::String("Chunk fixture".into()),
    );
    let chunk_section_payload = [0x01, 0x02, 0x80, 0xff];
    emit(
        o,
        "play",
        "chunk_data_with_block_entity_and_empty_light",
        pumpkin_protocol::java::client::play::CChunkData::new(
            -3,
            8,
            pumpkin_protocol::java::client::play::ChunkHeightmaps::default(),
            &chunk_section_payload,
            vec![pumpkin_protocol::java::client::play::ChunkBlockEntity::new(
                0xba,
                64,
                vi(1),
                chunk_block_entity,
            )],
            pumpkin_protocol::java::client::play::LightData::default(),
        ),
    );
    let biome_data = [0x00, 0x7f, 0x80, 0xff];
    let biome_chunks = [pumpkin_protocol::java::client::play::ChunkBiomeEntry {
        chunk_x: -3,
        chunk_z: 8,
        data: &biome_data,
    }];
    emit(
        o,
        "play",
        "chunks_biomes_packed_position_and_payload_length",
        pumpkin_protocol::java::client::play::CChunksBiomes::new(&biome_chunks),
    );
    emit(
        o,
        "play",
        "set_title_animation",
        CTitleAnimation::new(10, 70, 20),
    );
    emit(
        o,
        "play",
        "set_entity_link",
        CSetEntityLink::new(5, 6, true),
    );
    emit(
        o,
        "play",
        "set_passengers",
        CSetPassengers::new(vi(5), &[vi(6), vi(7)]),
    );
    emit(
        o,
        "play",
        "remove_entities",
        CRemoveEntities::new(&[vi(6), vi(7), vi(300)]),
    );
    emit(o, "play", "set_held_slot", CSetSelectedSlot::new(4));
    emit(
        o,
        "play",
        "mount_screen_open",
        COpenMountScreen::new(3, vi(5), 77),
    );
    emit(
        o,
        "play",
        "game_event",
        CGameEvent::new(GameEvent::ChangeGameMode, 1.0),
    );
    emit(
        o,
        "play",
        "set_default_spawn_position",
        CPlayerSpawnPosition::new(bp, 90.0, 0.0, "minecraft:overworld".to_string()),
    );
    emit(
        o,
        "play",
        "player_position",
        CPlayerPosition::new(
            vi(3),
            Vector3::new(1.0, 2.0, 3.0),
            Vector3::new(0.1, 0.0, 0.2),
            10.0,
            20.0,
            vec![],
        ),
    );
    emit(
        o,
        "play",
        "reset_score",
        CResetScore::new("player".to_string(), Some("obj".to_string())),
    );
    emit(
        o,
        "play",
        "reset_score2",
        CResetScore::new("player".to_string(), None),
    );

    // ---- batch 2: text, login/respawn, sounds, scoreboard, config ----
    let t = TextComponent::text("hello \u{e9} world");
    #[expect(deprecated, reason = "a test tool without the translation macros")]
    let t2 = TextComponent::translate(
        "chat.type.text",
        [TextComponent::text("a"), TextComponent::text("b")],
    );
    emit(o, "play", "system_chat", CSystemChatMessage::new(&t, false));
    emit(
        o,
        "play",
        "system_chat2",
        CSystemChatMessage::new(&t2, true),
    );
    emit(o, "play", "set_action_bar_text", CActionBar::new(&t));
    emit(o, "play", "set_title_text", CTitleText::new(&t));
    emit(o, "play", "set_subtitle_text", CSubtitle::new(&t));
    emit(o, "play", "disconnect", CPlayDisconnect::new(&t));
    emit(
        o,
        "play",
        "player_combat_kill",
        CCombatDeath::new(vi(7), &t),
    );
    emit(o, "play", "server_data", CServerData::new(&t, None));
    emit(o, "play", "tab_list", CTabList::new(&t, &t2));
    emit(o, "play", "open_screen", COpenScreen::new(vi(2), vi(5), &t));
    emit(
        o,
        "play",
        "custom_payload",
        CCustomPayload::new("minecraft:brand", b"\x07pumpkin"),
    );
    emit(
        o,
        "configuration",
        "custom_payload",
        CPluginMessage::new("minecraft:brand", b"\x07pumpkin"),
    );
    emit(
        o,
        "configuration",
        "disconnect",
        CConfigDisconnect::new("bye"),
    );
    emit(
        o,
        "configuration",
        "update_enabled_features",
        CFeatureFlags::new(&["minecraft:vanilla"]),
    );
    emit(
        o,
        "configuration",
        "select_known_packs",
        CKnownPacks::new(&[KnownPack {
            namespace: "minecraft",
            id: "core",
            version: "26.3",
        }]),
    );
    emit(
        o,
        "configuration",
        "transfer",
        CConfigTransfer::new("localhost", &vi(25565)),
    );
    emit(
        o,
        "login",
        "login_disconnect",
        CLoginDisconnect::new("{\"text\":\"bye\"}".to_string()),
    );
    let uuid = uuid::Uuid::from_u128(0x0123456789abcdef0011223344556677);
    emit(
        o,
        "login",
        "login_finished",
        CLoginSuccess::new(&uuid, "Steve", &[], false, uuid, 0),
    );
    for (i, dim) in [
        Dimension::OVERWORLD,
        Dimension::OVERWORLD_CAVES,
        Dimension::THE_END,
        Dimension::THE_NETHER,
    ]
    .into_iter()
    .enumerate()
    {
        let spawn = || {
            PlayerSpawnData::new(
                dim.clone(),
                123456789,
                1,
                -1,
                false,
                true,
                Some(("minecraft:overworld".to_string(), bp)),
                vi(0),
                vi(63),
            )
        };
        emit(
            o,
            "play",
            &format!("login_dim{i}"),
            CLogin::new(
                77,
                false,
                &[
                    "minecraft:overworld".to_string(),
                    "minecraft:the_nether".to_string(),
                ],
                vi(20),
                vi(10),
                vi(8),
                false,
                true,
                false,
                spawn(),
                true,
                false,
            ),
        );
        emit(
            o,
            "play",
            &format!("respawn_dim{i}"),
            CRespawn::new(spawn(), 3),
        );
    }
    emit(
        o,
        "play",
        "sound",
        CSoundEffect::new(
            IdOr::Id(5),
            SoundCategory::Players,
            &Vector3::new(1.0, 64.0, -3.5),
            1.0,
            0.5,
            99,
        ),
    );
    emit(
        o,
        "play",
        "sound_inline",
        CSoundEffect::new(
            IdOr::Value(SoundEvent {
                sound_name: "minecraft:custom".to_string(),
                range: Some(16.0),
            }),
            SoundCategory::Master,
            &Vector3::new(1.0, 64.0, -3.5),
            1.0,
            0.5,
            99,
        ),
    );
    emit(
        o,
        "play",
        "sound_entity",
        CEntitySoundEffect::new(IdOr::Id(5), SoundCategory::Hostile, vi(9), 1.0, 1.0, -1),
    );
    emit(
        o,
        "play",
        "stop_sound",
        CStopSound::new(
            Some("minecraft:entity.pig.ambient".to_string()),
            Some(SoundCategory::Master),
        ),
    );
    emit(o, "play", "stop_sound2", CStopSound::new(None, None));
    emit(
        o,
        "play",
        "explode",
        CExplosion::new(
            Vector3::new(1.0, 2.0, 3.0),
            4.0,
            12,
            Some(Vector3::new(0.1, 0.2, 0.3)),
            vi(3),
            IdOr::Id(7),
        ),
    );
    emit(
        o,
        "play",
        "explode2",
        CExplosion::new(
            Vector3::new(1.0, 2.0, 3.0),
            4.0,
            0,
            None,
            vi(3),
            IdOr::Id(7),
        ),
    );
    // A TNT-style explosion: explosion_emitter, entity.generic.explode, the default poof/smoke block particle pool and
    // no sound (ids remapped per version).
    let mut tnt = CExplosion::new(
        Vector3::new(1.0, 2.0, 3.0),
        4.0,
        9,
        None,
        vi(pumpkin_data::particle::Particle::ExplosionEmitter as i32),
        IdOr::Id(pumpkin_data::sound::Sound::EntityGenericExplode as u16),
    );
    tnt.default_block_particles = true;
    tnt.play_sound = false;
    emit(o, "play", "explode_tnt", tnt);
    emit(
        o,
        "play",
        "player_info_remove",
        CRemovePlayerInfo::new(&[uuid, uuid]),
    );
    let player_properties = [Property {
        name: "textures".into(),
        value: "signed-texture-payload".into(),
        signature: Some("texture-signature".into()),
    }];
    let player_actions = [
        pumpkin_protocol::java::client::play::PlayerAction::AddPlayer {
            name: "Alex",
            properties: &player_properties,
        },
        pumpkin_protocol::java::client::play::PlayerAction::InitializeChat(Some(
            pumpkin_protocol::java::client::play::InitChat {
                session_id: uuid,
                expires_at: 1_800_000_000,
                public_key: vec![
                    0x30, 0x81, 0x9f, 0x30, 0x0d, 0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d,
                    0x01, 0x01, 0x01, 0x05, 0x00, 0x03, 0x81, 0x8d, 0x00, 0x30, 0x81, 0x89, 0x02,
                    0x81, 0x81, 0x00, 0xc6, 0x00, 0x05, 0xba, 0x65, 0x57, 0xcd, 0x60, 0x84, 0x1e,
                    0x69, 0x2c, 0xb9, 0x79, 0xaa, 0x3e, 0x25, 0x5d, 0xf8, 0xc5, 0xb2, 0x42, 0xd5,
                    0x38, 0x79, 0x50, 0xb7, 0x0d, 0x55, 0xc6, 0x94, 0x75, 0x40, 0x8e, 0xf6, 0xdb,
                    0x76, 0x8d, 0x70, 0xe0, 0x50, 0x0c, 0x9c, 0x21, 0x59, 0xeb, 0xaa, 0xb0, 0x94,
                    0x35, 0x64, 0xd5, 0x4a, 0x17, 0x80, 0xff, 0xbe, 0xc7, 0x53, 0x55, 0xa9, 0x86,
                    0xb3, 0xa8, 0x9e, 0x12, 0x0f, 0xdc, 0x66, 0x69, 0x4e, 0xc2, 0xcf, 0xb7, 0xe3,
                    0x3b, 0x7c, 0x12, 0x9d, 0x14, 0x5e, 0x8d, 0xde, 0x49, 0x45, 0xe6, 0x08, 0x8c,
                    0x17, 0x15, 0x16, 0x00, 0x39, 0xe8, 0x06, 0xa4, 0x99, 0x1b, 0x2b, 0x6f, 0xad,
                    0xeb, 0xc2, 0xcc, 0xc4, 0xe1, 0x3e, 0xae, 0x18, 0x3f, 0x61, 0x15, 0x69, 0x80,
                    0x52, 0xd5, 0xb4, 0xba, 0x7b, 0x20, 0x84, 0xf5, 0x92, 0x02, 0x51, 0x61, 0xff,
                    0x2b, 0x02, 0x03, 0x01, 0x00, 0x01,
                ]
                .into_boxed_slice(),
                signature: vec![9, 8, 7].into_boxed_slice(),
            },
        )),
        pumpkin_protocol::java::client::play::PlayerAction::UpdateGameMode(vi(1)),
        pumpkin_protocol::java::client::play::PlayerAction::UpdateListed(true),
        pumpkin_protocol::java::client::play::PlayerAction::UpdateLatency(vi(127)),
        pumpkin_protocol::java::client::play::PlayerAction::UpdateDisplayName(Some(&t)),
        pumpkin_protocol::java::client::play::PlayerAction::UpdateListOrder(vi(300)),
        pumpkin_protocol::java::client::play::PlayerAction::UpdateHat(false),
    ];
    let player = [pumpkin_protocol::java::client::play::Player {
        uuid,
        actions: &player_actions,
    }];
    emit(
        o,
        "play",
        "player_info_update_all_actions",
        pumpkin_protocol::java::client::play::CPlayerInfoUpdate::new(0xff, &player),
    );
    let player_actions_minimal = [
        pumpkin_protocol::java::client::play::PlayerAction::InitializeChat(None),
        pumpkin_protocol::java::client::play::PlayerAction::UpdateListed(false),
        pumpkin_protocol::java::client::play::PlayerAction::UpdateHat(true),
    ];
    let players_minimal = [
        pumpkin_protocol::java::client::play::Player {
            uuid,
            actions: &player_actions_minimal,
        },
        pumpkin_protocol::java::client::play::Player {
            uuid: uuid::Uuid::from_u128(0xfedcba98765432100011223344556677),
            actions: &player_actions_minimal,
        },
    ];
    emit(
        o,
        "play",
        "player_info_update_null_chat_multi_player",
        pumpkin_protocol::java::client::play::CPlayerInfoUpdate::new(0x8a, &players_minimal),
    );
    emit(
        o,
        "play",
        "initialize_border",
        CInitializeWorldBorder::new(
            0.0,
            0.0,
            60000000.0,
            59999968.0,
            VarLong(0),
            vi(29999984),
            vi(5),
            vi(15),
        ),
    );
    emit(
        o,
        "play",
        "set_score",
        CUpdateScore::new(
            "player".to_string(),
            "obj".to_string(),
            vi(5),
            Some(t.clone()),
            None,
        ),
    );
    emit(
        o,
        "play",
        "set_score2",
        CUpdateScore::new(
            "player".to_string(),
            "obj".to_string(),
            vi(5),
            None,
            Some(NumberFormat::Blank),
        ),
    );
    emit(
        o,
        "play",
        "set_objective",
        CUpdateObjectives::new(
            "obj".to_string(),
            Mode::Add,
            t.clone(),
            RenderType::Hearts,
            Some(NumberFormat::Fixed(t.clone())),
        ),
    );
    emit(
        o,
        "play",
        "animate",
        CEntityAnimation::new(vi(4), Animation::LeaveBed),
    );
    // ---- previously missing packets ----
    emit(
        o,
        "play",
        "add_transient_block",
        pumpkin_protocol::java::client::play::CAddTransientBlock::new(bp, vi(1234)),
    );
    emit(
        o,
        "configuration",
        "keep_alive",
        pumpkin_protocol::java::client::config::CConfigKeepAlive::new(-9),
    );
    // ---- item stacks with components ----
    {
        use pumpkin_data::Enchantment;
        use pumpkin_data::data_component::DataComponent;
        use pumpkin_data::data_component_impl::{
            DataComponentImpl, PotionContentsImpl, StoredEnchantmentsImpl, UnbreakableImpl,
        };
        use pumpkin_data::item::Item;
        use pumpkin_data::item_stack::ItemStack;
        use pumpkin_protocol::codec::item_stack_seralizer::ItemStackSerializer;
        use pumpkin_protocol::java::client::play::{
            CSetContainerContent, CSetContainerSlot, CSetCursorItem,
        };

        let mut stacks: Vec<(&str, ItemStack)> = Vec::new();
        stacks.push(("plain", ItemStack::new(5, &Item::DIAMOND)));
        stacks.push(("empty", ItemStack::EMPTY.clone()));

        let mut sword = ItemStack::new(1, &Item::DIAMOND_SWORD);
        sword.enchant(&Enchantment::SHARPNESS, 5);
        sword.enchant(&Enchantment::UNBREAKING, 3);
        stacks.push(("enchanted_sword", sword));

        let mut pick = ItemStack::new(1, &Item::IRON_PICKAXE);
        pick.set_damage(42);
        pick.set_custom_name("Fancy".to_string());
        pick.set_lore(vec![
            TextComponent::text("line one"),
            TextComponent::text("line two"),
        ]);
        stacks.push(("damaged_named_lore", pick));

        let mut arrow = ItemStack::new(8, &Item::TIPPED_ARROW);
        arrow.patch.push((
            DataComponent::PotionContents,
            Some(
                PotionContentsImpl {
                    potion_id: Some(5),
                    custom_color: None,
                    custom_effects: vec![],
                    custom_name: None,
                }
                .to_dyn(),
            ),
        ));
        stacks.push(("tipped_arrow", arrow));

        let mut book = ItemStack::new(1, &Item::ENCHANTED_BOOK);
        book.patch.push((
            DataComponent::StoredEnchantments,
            Some(
                StoredEnchantmentsImpl {
                    enchantment: std::borrow::Cow::Owned(vec![(&Enchantment::MENDING, 1)]),
                }
                .to_dyn(),
            ),
        ));
        stacks.push(("enchanted_book", book));

        let mut unbreakable = ItemStack::new(1, &Item::STONE_SHOVEL);
        unbreakable
            .patch
            .push((DataComponent::Unbreakable, Some(UnbreakableImpl.to_dyn())));
        stacks.push(("unbreakable", unbreakable));

        // 26.4 made the sounds of these two optional; clients before it read them as required
        {
            use pumpkin_data::data_component_impl::{
                ConsumableImpl, ConsumeAnimation, EquipmentSlot, EquippableImpl, IdOr,
            };
            let eat = pumpkin_data::sound::Sound::from_name("entity.generic.eat").map(IdOr::Id);
            let mut apple = ItemStack::new(1, &Item::APPLE);
            apple.patch.push((
                DataComponent::Consumable,
                Some(
                    ConsumableImpl::new(
                        1.6,
                        ConsumeAnimation::Eat,
                        eat.clone(),
                        true,
                        std::borrow::Cow::Borrowed(&[]),
                    )
                    .to_dyn(),
                ),
            ));
            stacks.push(("consumable_sound", apple));
            let mut silent = ItemStack::new(1, &Item::APPLE);
            silent.patch.push((
                DataComponent::Consumable,
                Some(
                    ConsumableImpl::new(
                        1.6,
                        ConsumeAnimation::Eat,
                        None,
                        false,
                        std::borrow::Cow::Borrowed(&[]),
                    )
                    .to_dyn(),
                ),
            ));
            stacks.push(("consumable_silent", silent));
            let mut helmet = ItemStack::new(1, &Item::IRON_HELMET);
            helmet.patch.push((
                DataComponent::Equippable,
                Some(
                    EquippableImpl {
                        slot: &EquipmentSlot::HEAD,
                        equip_sound: eat.clone(),
                        asset_id: None,
                        camera_overlay: None,
                        allowed_entities: None,
                        dispensable: true,
                        swappable: true,
                        damage_on_hurt: true,
                        equip_on_interact: false,
                        can_be_sheared: false,
                        shearing_sound: None,
                    }
                    .to_dyn(),
                ),
            ));
            stacks.push(("equippable_sound", helmet));
        }

        for (label, stack) in &stacks {
            let serializer = ItemStackSerializer(std::borrow::Cow::Owned(stack.clone()));
            emit(
                o,
                "play",
                &format!("set_slot_{label}"),
                CSetContainerSlot::new(0, 1, 3, &serializer),
            );
            emit(
                o,
                "play",
                &format!("set_cursor_{label}"),
                CSetCursorItem::new(&serializer),
            );
        }

        let serializers: Vec<ItemStackSerializer> = stacks
            .iter()
            .map(|(_, stack)| ItemStackSerializer(std::borrow::Cow::Owned(stack.clone())))
            .collect();
        let carried = ItemStackSerializer(std::borrow::Cow::Owned(ItemStack::new(3, &Item::STONE)));
        emit(
            o,
            "play",
            "container_content",
            CSetContainerContent::new(vi(0), vi(7), &serializers, &carried),
        );
    }
}

/// Not sampled on purpose (never sent by the server; wasm plugin-API stubs with a pre-26.3 layout): game_test_highlight_pos, debug/* (4), place_ghost_recipe (string form;
/// the in-use form is `CPlaceGhostRecipeDisplay`). See DEVIATIONS.md D150.
/// L3 (NET-03) batch: the clientbound packet types that had no layout sample (cookies, transfer, bundle, dialogs, stats, scoreboard
/// display, combat events, recipe book settings, debug sample, ghost recipe, minecart steps, resource packs, links, login/status).
fn run_more(o: &mut impl Write) {
    use pumpkin_protocol::java::client::play as pl;
    use pumpkin_protocol::java::client::{config as cf, login as lg, status as st};
    let bp = BlockPos::new(-12345, 70, 9876);
    let key = "minecraft:cookie_key".to_string();
    let uuid = uuid::Uuid::from_u128(0x0123456789abcdef0123456789abcdef);
    emit(o, "play", "bundle_delimiter", pl::CBundleDelimiter);
    // place_ghost_recipe as the recipe book sends it: one shaped, one shapeless and one cooking recipe display (item ids
    // remapped per version).
    {
        use pumpkin_data::recipes::{CraftingRecipeTypes, RECIPES_COOKING, RECIPES_CRAFTING};
        if let Some(r) = RECIPES_CRAFTING
            .iter()
            .find(|r| matches!(r, CraftingRecipeTypes::CraftingShaped { .. }))
        {
            emit(
                o,
                "play",
                "place_ghost_recipe_shaped",
                pl::CPlaceGhostRecipeDisplay {
                    window_id: 3,
                    display: pl::GhostRecipeDisplay::Crafting(r),
                },
            );
        }
        if let Some(r) = RECIPES_CRAFTING
            .iter()
            .find(|r| matches!(r, CraftingRecipeTypes::CraftingShapeless { .. }))
        {
            emit(
                o,
                "play",
                "place_ghost_recipe_shapeless",
                pl::CPlaceGhostRecipeDisplay {
                    window_id: 3,
                    display: pl::GhostRecipeDisplay::Crafting(r),
                },
            );
        }
        if let Some(r) = RECIPES_COOKING.first() {
            emit(
                o,
                "play",
                "place_ghost_recipe_cooking",
                pl::CPlaceGhostRecipeDisplay {
                    window_id: 4,
                    display: pl::GhostRecipeDisplay::Cooking(r),
                },
            );
        }
    }
    emit(
        o,
        "play",
        "award_stats",
        pl::CAwardStats {
            stats: &[
                pl::Statistic {
                    category_id: vi(8),
                    statistic_id: vi(3),
                    value: vi(123456),
                },
                pl::Statistic {
                    category_id: vi(0),
                    statistic_id: vi(1),
                    value: vi(1),
                },
            ],
        },
    );
    emit(
        o,
        "play",
        "block_entity_data",
        pl::CBlockEntityData::new(bp, vi(7), vec![0x0a, 0x00].into_boxed_slice()),
    );
    emit(
        o,
        "play",
        "set_chunk_cache_center",
        pl::CCenterChunk {
            chunk_x: vi(-3),
            chunk_z: vi(1000),
        },
    );
    emit(
        o,
        "play",
        "cookie_request",
        pl::CPlayCookieRequest::new(&key),
    );
    emit(o, "play", "delete_chat_id", pl::CDeleteChat::from_id(vi(5)));
    emit(
        o,
        "play",
        "delete_chat_signature",
        pl::CDeleteChat::from_signature(&[7u8; 256]),
    );
    emit(
        o,
        "play",
        "low_disk_space_warning",
        pl::CLowDiskSpaceWarning::new(),
    );
    emit(
        o,
        "play",
        "set_display_objective",
        pl::CDisplayObjective::new(
            pumpkin_data::scoreboard::ScoreboardDisplaySlot::Sidebar,
            "obj".to_string(),
        ),
    );
    emit(o, "play", "start_configuration", pl::CStartConfiguration);
    emit(
        o,
        "play",
        "store_cookie",
        pl::CStoreCookie::new(&key, &[1, 2, 3, 250]),
    );
    emit(
        o,
        "play",
        "tag_query",
        pl::CTagQueryResponse::new(vi(9), &[0x0a, 0x00]),
    );
    emit(
        o,
        "play",
        "transfer",
        pl::CTransfer::new("example.org", vi(25566)),
    );
    emit(o, "play", "player_combat_enter", pl::CCombatEnter);
    emit(o, "play", "player_combat_end", pl::CCombatEnd::new(vi(40)));
    emit(
        o,
        "play",
        "recipe_book_settings",
        pl::CRecipeBookSettings {
            crafting_open: true,
            crafting_filtering: false,
            furnace_open: false,
            furnace_filtering: true,
            blast_furnace_open: true,
            blast_furnace_filtering: true,
            smoker_open: false,
            smoker_filtering: false,
        },
    );
    emit(
        o,
        "play",
        "recipe_book_remove",
        pl::CRecipeBookRemove::new(&[vi(1), vi(300), vi(20000)]),
    );
    emit(
        o,
        "play",
        "debug_sample",
        pl::CDebugSample::new(&[1, -2, 3_000_000_000], vi(0)),
    );
    emit(
        o,
        "play",
        "resource_pack_push",
        pl::CAddResourcePack::new(
            &uuid,
            "http://127.0.0.1:9/p.zip",
            "0123456789abcdef0123456789abcdef01234567",
            true,
            Some(TextComponent::text("prompt")),
        ),
    );
    emit(
        o,
        "play",
        "resource_pack_push_no_prompt",
        pl::CAddResourcePack::new(&uuid, "http://127.0.0.1:9/p.zip", "", false, None),
    );
    emit(
        o,
        "play",
        "resource_pack_pop",
        pl::CRemoveResourcePack::new(Some(&uuid)),
    );
    emit(
        o,
        "play",
        "resource_pack_pop_all",
        pl::CRemoveResourcePack::new(None),
    );
    emit(
        o,
        "play",
        "custom_report_details",
        pl::CPlayCustomReportDetails::new(&[("a", "b"), ("key", "value")]),
    );
    emit(o, "play", "clear_dialog", pl::CPlayClearDialog::new());
    emit(
        o,
        "play",
        "game_rule_values",
        pl::CGameRuleValues::new(&[
            ("minecraft:keep_inventory", "true"),
            ("minecraft:random_tick_speed", "3"),
        ]),
    );
    emit(
        o,
        "play",
        "custom_chat_completions",
        pl::CCustomChatCompletions::new(vi(0), &["alpha", "beta"]),
    );
    emit(
        o,
        "play",
        "move_minecart_along_track",
        pl::CMoveMinecartAlongTrack::new(
            vi(77),
            &[
                pl::MinecartStep {
                    position: Vector3::new(1.0, 2.0, 3.0),
                    movement: Vector3::new(0.1, 0.0, -0.1),
                    yaw: 90.0,
                    pitch: 5.0,
                    weight: 0.5,
                },
                pl::MinecartStep {
                    position: Vector3::new(2.0, 2.0, 3.0),
                    movement: Vector3::new(0.2, 0.0, -0.2),
                    yaw: 91.0,
                    pitch: 6.0,
                    weight: 1.0,
                },
            ],
        ),
    );
    emit(
        o,
        "play",
        "level_particles",
        pl::CParticle::new(
            true,
            false,
            Vector3::new(1.5, 64.0, -2.5),
            Vector3::new(0.1, 0.2, 0.3),
            0.05,
            7,
            vi(0),
            &[],
        ),
    );
    // Particle options with ids inside (a block state, an item stack) and a block entity type that moved between
    // versions (barrel): remapped per version.
    {
        let enc = |v: i32| {
            let mut b = Vec::new();
            VarInt(v).encode(&mut b).unwrap();
            b
        };
        let barrel_state = enc(i32::from(
            pumpkin_data::Block::BARREL.default_state.id.as_u16(),
        ));
        emit(
            o,
            "play",
            "level_particles_block",
            pl::CParticle::new(
                false,
                false,
                Vector3::new(1.5, 64.0, -2.5),
                Vector3::new(0.1, 0.2, 0.3),
                0.05,
                3,
                vi(pumpkin_data::particle::Particle::Block as i32),
                &barrel_state,
            ),
        );
        // ItemStackTemplate: item, count, component patch.
        let mut stack = enc(i32::from(pumpkin_data::item::Item::SPYGLASS.id));
        stack.extend(enc(1));
        stack.extend([0, 0]);
        emit(
            o,
            "play",
            "level_particles_item",
            pl::CParticle::new(
                false,
                false,
                Vector3::new(1.5, 64.0, -2.5),
                Vector3::new(0.1, 0.2, 0.3),
                0.05,
                3,
                vi(pumpkin_data::particle::Particle::Item as i32),
                &stack,
            ),
        );
        // 26: barrel in 26.3 (27 in 26.1).
        emit(
            o,
            "play",
            "block_entity_data_barrel",
            pl::CBlockEntityData::new(bp, vi(26), vec![0x0a, 0x00].into_boxed_slice()),
        );
    }
    emit(
        o,
        "play",
        "player_look_at",
        pl::CPlayerLookAt::at_position(vi(1), 1.5, 64.0, -2.5),
    );
    emit(
        o,
        "play",
        "player_look_at_entity",
        pl::CPlayerLookAt::at_entity(vi(0), 1.5, 64.0, -2.5, vi(77), vi(1)),
    );
    {
        let dn = TextComponent::text("Team A");
        let pre = TextComponent::text("[A] ");
        let suf = TextComponent::text(" (a)");
        let params = || pl::TeamParameters {
            display_name: &dn,
            options: 3,
            nametag_visibility: "hideForOtherTeams",
            collision_rule: "pushOwnTeam",
            color: 12,
            player_prefix: &pre,
            player_suffix: &suf,
        };
        emit(
            o,
            "play",
            "set_player_team_create",
            pl::CSetPlayerTeam {
                team_name: "red".to_string(),
                method: pl::TeamMethod::Create,
                parameters: Some(params()),
                players: vec!["Alice".to_string(), "Bob".to_string()].into_boxed_slice(),
            },
        );
        emit(
            o,
            "play",
            "set_player_team_update",
            pl::CSetPlayerTeam {
                team_name: "red".to_string(),
                method: pl::TeamMethod::Update,
                parameters: Some(params()),
                players: Vec::new().into_boxed_slice(),
            },
        );
        emit(
            o,
            "play",
            "set_player_team_add",
            pl::CSetPlayerTeam {
                team_name: "red".to_string(),
                method: pl::TeamMethod::AddPlayers,
                parameters: None,
                players: vec!["Carol".to_string()].into_boxed_slice(),
            },
        );
        emit(
            o,
            "play",
            "set_player_team_remove_players",
            pl::CSetPlayerTeam {
                team_name: "red".to_string(),
                method: pl::TeamMethod::RemovePlayers,
                parameters: None,
                players: vec!["Carol".to_string()].into_boxed_slice(),
            },
        );
        emit(
            o,
            "play",
            "set_player_team_remove",
            pl::CSetPlayerTeam {
                team_name: "red".to_string(),
                method: pl::TeamMethod::Remove,
                parameters: None,
                players: Vec::new().into_boxed_slice(),
            },
        );
    }
    emit(
        o,
        "play",
        "section_blocks_update",
        pl::CMultiBlockUpdate::new_with_section(
            Vector3::new(-3, 4, 7),
            false,
            vec![
                (
                    BlockPos::new(-48, 64, 112),
                    pumpkin_data::BlockStateId::new(1).unwrap(),
                ),
                (
                    BlockPos::new(-47, 65, 113),
                    pumpkin_data::BlockStateId::new(2000).unwrap(),
                ),
                (
                    BlockPos::new(-33, 79, 127),
                    pumpkin_data::BlockStateId::new(15).unwrap(),
                ),
            ],
        ),
    );
    {
        let msg = TextComponent::text("hi");
        let sender = TextComponent::text("Alice");
        let target = TextComponent::text("Bob");
        emit(
            o,
            "play",
            "disguised_chat",
            pl::CDisguisedChatMessage::new(&msg, vi(1), &sender, Some(&target)),
        );
        emit(
            o,
            "play",
            "disguised_chat_no_target",
            pl::CDisguisedChatMessage::new(&msg, vi(2), &sender, None),
        );
    }
    let fx = vec![
        "minecraft:creeper".to_string(),
        "minecraft:spider".to_string(),
    ];
    emit(o, "play", "post_effects", pl::CPostEffects::new(&fx));
    emit(
        o,
        "configuration",
        "post_effects",
        cf::CConfigPostEffects::new(&fx),
    );
    emit(
        o,
        "play",
        "test_instance_block_status",
        pl::CTestInstanceBlockStatus::new(TextComponent::text("ok"), Some([vi(1), vi(2), vi(3)])),
    );
    emit(
        o,
        "play",
        "test_instance_block_status_nosize",
        pl::CTestInstanceBlockStatus::new(TextComponent::text("ok"), None),
    );
    emit(
        o,
        "play",
        "command_suggestions",
        pl::CCommandSuggestions::new(
            vi(3),
            vi(1),
            vi(4),
            vec![
                pl::CommandSuggestion::new("give".to_string(), None),
                pl::CommandSuggestion::new(
                    "gamemode".to_string(),
                    Some(TextComponent::text("tip")),
                ),
            ]
            .into_boxed_slice(),
        ),
    );
    emit(
        o,
        "play",
        "swing_animation",
        pl::CSwingArm::new(vi(11), true),
    );
    emit(
        o,
        "play",
        "swing_animation_stab",
        pl::CSwingArm::with_animation(vi(300), false, 2, 12),
    );
    emit(o, "configuration", "reset_chat", cf::CConfigResetChat);
    emit(
        o,
        "configuration",
        "code_of_conduct",
        cf::CCodeOfConduct::new("be nice"),
    );
    emit(
        o,
        "configuration",
        "cookie_request",
        cf::CCookieRequest::new(&key),
    );
    emit(
        o,
        "configuration",
        "store_cookie",
        cf::CStoreCookie::new(&key, &[9, 8, 7]),
    );
    emit(
        o,
        "configuration",
        "custom_report_details",
        cf::CConfigCustomReportDetails::new(&[("k", "v")]),
    );
    emit(
        o,
        "configuration",
        "clear_dialog",
        cf::CConfigClearDialog::new(),
    );
    emit(
        o,
        "configuration",
        "resource_pack_pop",
        cf::CConfigRemoveResourcePack::new(Some(&uuid)),
    );
    emit(
        o,
        "configuration",
        "resource_pack_push",
        cf::CConfigAddResourcePack::new(
            &uuid,
            "http://127.0.0.1:9/p.zip",
            "0123456789abcdef0123456789abcdef01234567",
            true,
            Some(TextComponent::text("prompt")),
        ),
    );
    let url = "https://example.org/bugs".to_string();
    let url2 = "https://example.org/x".to_string();
    let links = [
        pumpkin_protocol::Link::new(
            pumpkin_protocol::Label::BuiltIn(pumpkin_protocol::LinkType::BugReport),
            &url,
        ),
        pumpkin_protocol::Link::new(
            pumpkin_protocol::Label::TextComponent(Box::new(TextComponent::text("Custom"))),
            &url2,
        ),
    ];
    emit(
        o,
        "configuration",
        "server_links",
        cf::CConfigServerLinks::new(&links),
    );
    emit(o, "play", "server_links", pl::CPlayServerLinks::new(&links));
    emit(
        o,
        "login",
        "cookie_request",
        lg::CLoginCookieRequest::new(&key),
    );
    emit(
        o,
        "login",
        "custom_query",
        lg::CLoginPluginRequest::new(vi(4), "minecraft:test", &[1, 2, 3]),
    );
    emit(
        o,
        "login",
        "hello",
        lg::CEncryptionRequest::new(0, "", &X25519_KEY, &[9, 8, 7, 6], true),
    );
    emit(o, "status", "status_response", st::CStatusResponse::new("{\"version\":{\"name\":\"26.3\",\"protocol\":1},\"players\":{\"max\":2,\"online\":0},\"description\":{\"text\":\"x\"}}".to_string()));
}

/// `pumpkin-parity mv_content <block state count>`: one packet per current block state (`block_update`), item
/// (`container_set_slot`), entity type (`add_entity`) and sound event (`sound`), written in the version of
/// `PARITY_MV_PROTOCOL` with Pumpkin's own writers, labelled `<kind>:<current id>`. Content the client's version lacks goes
/// through the same fallbacks a real session uses (CONN-12h, `tools/parity/harnesses/l3_mv_content.py`).
pub fn content(o: &mut impl Write, block_states: u16) {
    use pumpkin_data::entity::EntityType;
    use pumpkin_data::item::Item;
    use pumpkin_data::item_stack::ItemStack;
    use pumpkin_protocol::codec::item_stack_seralizer::ItemStackSerializer;
    use pumpkin_protocol::java::client::play::{CSetContainerSlot, CSpawnEntity};
    let bp = BlockPos::new(1, 64, 1);
    for id in 0..block_states {
        emit(
            o,
            "play",
            &format!("block:{id}"),
            CBlockUpdate::new(bp, vi(i32::from(id))),
        );
    }
    let mut id = 0u16;
    while let Some(item) = Item::from_id(id) {
        let stack = ItemStack::new(1, item);
        let serializer = ItemStackSerializer(std::borrow::Cow::Owned(stack));
        emit(
            o,
            "play",
            &format!("item:{id}"),
            CSetContainerSlot::new(0, 1, 3, &serializer),
        );
        id += 1;
    }
    let mut id = 0u16;
    while let Some(ty) = EntityType::from_raw(id) {
        emit(
            o,
            "play",
            &format!("entity:{id}"),
            CSpawnEntity::new(
                vi(1000),
                uuid::Uuid::from_u128(0x1234),
                vi(i32::from(ty.id)),
                Vector3::new(0.5, 64.0, 0.5),
                0.0,
                0.0,
                0.0,
                vi(0),
                Vector3::new(0.0, 0.0, 0.0),
            ),
        );
        id += 1;
    }
    for id in 0..pumpkin_data::sound::Sound::NAMES.len() {
        emit(
            o,
            "play",
            &format!("sound:{id}"),
            CSoundEffect::new(
                IdOr::Id(id as u16),
                SoundCategory::Blocks,
                &Vector3::new(0.5, 64.0, 0.5),
                1.0,
                1.0,
                1,
            ),
        );
    }
}
