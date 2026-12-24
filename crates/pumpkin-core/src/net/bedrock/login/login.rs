use pumpkin_data::translation;
use pumpkin_protocol::bedrock::client::PackIdVersion;
use pumpkin_util::text::TextComponent;

#[allow(clippy::wildcard_imports)]
use super::*;

/// Builds the name a Bedrock player is known by on the server.
///
/// Bedrock gamertags may contain spaces, which cannot be typed as a command argument,
/// and may collide with a Java account name on a cross-play server. `prefix` is
/// prepended as-is (empty means no prefix) and, when `replace_spaces` is set, spaces
/// become underscores.
fn build_username(display_name: &str, prefix: &str, replace_spaces: bool) -> String {
    let mut name = String::with_capacity(prefix.len() + display_name.len());
    name.push_str(prefix);
    if replace_spaces {
        name.extend(display_name.chars().map(|c| if c == ' ' { '_' } else { c }));
    } else {
        name.push_str(display_name);
    }
    name
}

/// Longest gamertag in characters, the length the Java login allows a name.
const MAX_GAMERTAG_LENGTH: usize = 16;

/// The name a login is known by, or an error when the client offers none the server accepts.
///
/// `token_name` comes from the login token, `client_name` from the client's own description
/// of itself, which nothing vouches for: it only stands in when logins are not `authenticated`.
/// Like the Java login, a name has at most 16 characters and no control characters. A gamertag
/// may hold spaces, which `replace_spaces` turns into underscores; the prefix is the
/// operator's and does not count against the length.
fn checked_username(
    token_name: &str,
    client_name: &str,
    authenticated: bool,
    prefix: &str,
    replace_spaces: bool,
) -> Result<String, LoginError> {
    let display_name = if !token_name.is_empty() {
        token_name
    } else if authenticated {
        return Err(LoginError::InvalidUsername);
    } else {
        // Can happen in self-signed / logged out clients
        client_name
    };
    if display_name.is_empty()
        || display_name.chars().count() > MAX_GAMERTAG_LENGTH
        || display_name
            .chars()
            .any(|c| c.is_control() || c == '\u{a7}')
    {
        return Err(LoginError::InvalidUsername);
    }
    Ok(build_username(display_name, prefix, replace_spaces))
}

impl BedrockClient {
    pub async fn handle_login(
        self: &Arc<Self>,
        packet: SLogin,
        server: &Arc<Server>,
    ) -> Result<PacketHandlerResult, LoginError> {
        self.try_handle_login(packet, server).await
    }

    #[expect(clippy::too_many_lines)]
    pub async fn try_handle_login(
        self: &Arc<Self>,
        packet: SLogin,
        server: &Arc<Server>,
    ) -> Result<PacketHandlerResult, LoginError> {
        let auth_payload: AuthPayload = serde_json::from_slice(&packet.jwt)?;
        let player_data = if server.advanced_config.networking.bedrock.online_mode {
            match auth_payload.authentication_type {
                AuthenticationType::Full => {
                    verify_oidc_token_path(server, &auth_payload.token, false).await?
                }
                AuthenticationType::SelfSigned => {
                    if server
                        .advanced_config
                        .networking
                        .bedrock
                        .authentication
                        .enabled
                    {
                        return Err(LoginError::SelfSignedNotAllowed);
                    }

                    verify_oidc_token_path(server, &auth_payload.token, true).await?
                }
                AuthenticationType::Guest => {
                    return Err(LoginError::GuestUnimplemented);
                }
            }
        } else {
            pumpkin_auth::jwt::extract_oidc_token_player_claims(&auth_payload.token)?
        };

        let raw_token_str = std::str::from_utf8(&packet.raw_token).map_err(|_| {
            LoginError::InvalidTokenFormat(serde_json::Error::custom(
                "raw_token is not valid UTF-8",
            ))
        })?; // You'll need to add a string conversion error to LoginError, or handle it cleanly.

        let mut parts = raw_token_str.split('.');
        let _header = parts.next().ok_or(AuthError::InvalidTokenFormat)?;
        let payload_b64 = parts.next().ok_or(AuthError::InvalidTokenFormat)?;

        let payload_bytes = pumpkin_auth::jwt::decode_b64_url_nopad(payload_b64)
            .map_err(|_| LoginError::DecodeExtraError)?;
        let client_data: ClientData = serde_json::from_slice(&payload_bytes)?;

        let bedrock_config = &server.advanced_config.networking.bedrock;
        let name = checked_username(
            &player_data.display_name,
            &client_data.third_party_name,
            bedrock_config.online_mode && bedrock_config.authentication.enabled,
            &bedrock_config.username_prefix,
            bedrock_config.replace_username_spaces,
        )?;

        let profile = GameProfile {
            id: Uuid::parse_str(&player_data.uuid).map_err(|_| LoginError::InvalidUuid)?,
            name,
            properties: ArcSwap::new(Arc::new(Vec::new())),
            profile_actions: None,
        };

        let login_public_key = pumpkin_auth::jwt::extract_cpk_from_token(&auth_payload.token)
            .map_err(LoginError::ChainValidationFailed)?;
        if self
            .nethernet_public_key()
            .is_some_and(|public_key| public_key != &login_public_key)
        {
            return Err(LoginError::ChainValidationFailed(
                AuthError::PublicKeyBuild(
                    "NetherNet and Bedrock login identities do not match".into(),
                ),
            ));
        }

        if !self.can_complete_login(&profile, server).await {
            return Ok(PacketHandlerResult::Stop);
        }

        self.enqueue_client_packet(&CPlayStatus::LoginSuccess).await;
        let br_config = &server.advanced_config.resource_pack.bedrock;

        let mut entries = Vec::new();
        if br_config.enabled {
            for pack in &br_config.packs {
                entries.push(PackInfoData {
                    pack_id_version: PackIdVersion::new(pack.uuid, pack.version.clone()),
                    pack_size: pack.size,
                    cdn_url: pack.download_url.clone(),
                    content_key: pack.content_key.clone(),
                    subpack_name: pack.sub_pack_name.clone(),
                    content_identity: pack.content_id.clone(),
                    has_scripts: pack.has_scripts,
                    is_addon_pack: pack.addon_pack,
                    is_ray_tracing_capable: pack.rtx_enabled,
                });
            }
        }

        let packs_info = CResourcePacksInfo {
            resource_pack_required: br_config.force,
            has_addon_packs: false,
            has_scripts: false,
            force_disable_vibrant_visuals: false,
            world_template_id_and_version: PackIdVersion::new(uuid::Uuid::nil(), String::new()),
            resource_packs: entries,
        };
        self.enqueue_client_packet(&packs_info).await;

        let new_config = PlayerConfig {
            locale: client_data.language_code.clone(),
            ..Default::default()
        };

        self.client_data
            .store(std::sync::Arc::new(Some(std::sync::Arc::new(client_data))));
        let _ = self.xuid.set(player_data.xuid);

        Ok(PacketHandlerResult::ReadyToPlay(profile, new_config))
    }

    async fn can_complete_login(
        self: &Arc<Self>,
        profile: &GameProfile,
        server: &Arc<Server>,
    ) -> bool {
        let max_players = server.advanced_config.networking.bedrock.max_players;
        if max_players > 0 && server.get_player_count() >= max_players as usize {
            self.kick(
                DisconnectReason::ServerFull,
                TextComponent::translate_cross(
                    translation::java::MULTIPLAYER_DISCONNECT_SERVER_FULL,
                    translation::bedrock::DISCONNECTIONSCREEN_SERVERFULL,
                    [],
                )
                .get_text(),
            )
            .await;
            return false;
        }

        if let Some(reason) = crate::net::can_not_join(profile, &self.address, server).await {
            self.kick(DisconnectReason::NotAllowed, reason.get_text())
                .await;
            return false;
        }

        if server.get_player_by_uuid(profile.id).is_some()
            || server.get_player_by_name(&profile.name).is_some()
        {
            self.kick(
                DisconnectReason::LoggedInOtherLocation,
                TextComponent::translate_cross(
                    translation::java::MULTIPLAYER_DISCONNECT_DUPLICATE_LOGIN,
                    translation::bedrock::DISCONNECTIONSCREEN_LOGGEDINOTHERLOCATION,
                    [],
                )
                .get_text(),
            )
            .await;
            return false;
        }

        let mut pre_login_event =
            crate::plugin::api::events::player::async_player_pre_login::AsyncPlayerPreLoginEvent {
                player_name: profile.name.clone(),
                player_uuid: profile.id,
                ip_address: self.address,
                kick_message: TextComponent::text("Disconnected"),
                cancelled: false,
            };
        server
            .plugin_manager
            .fire(server, &mut pre_login_event)
            .await;
        if pre_login_event.cancelled {
            self.kick(
                DisconnectReason::Kicked,
                pre_login_event.kick_message.get_text(),
            )
            .await;
            return false;
        }

        true
    }
}

#[cfg(test)]
mod tests {
    use super::{build_username, checked_username};

    #[test]
    fn gamertags_are_accepted_with_and_without_prefix() {
        assert_eq!(
            checked_username("Some Player", "", true, "", true).unwrap(),
            "Some_Player"
        );
        assert_eq!(
            checked_username("Some Player", "", true, "", false).unwrap(),
            "Some Player"
        );
        // The prefix does not count against the length of the gamertag
        assert_eq!(
            checked_username("SixteenCharsName", "", true, "bedrock_", true).unwrap(),
            "bedrock_SixteenCharsName"
        );
        assert_eq!(
            checked_username("", "Offline", false, ".", true).unwrap(),
            ".Offline"
        );
    }

    #[test]
    fn overlong_and_unprintable_names_are_refused() {
        for name in [
            "",
            "SeventeenCharName",
            "line\nbreak",
            "tab\there",
            "\u{7f}",
            "\u{a7}cRed",
        ] {
            assert!(
                checked_username(name, "", true, "", true).is_err(),
                "{name:?}"
            );
            assert!(
                checked_username("", name, false, ".", false).is_err(),
                "{name:?}"
            );
        }
        let huge = "a".repeat(4096);
        assert!(checked_username(&huge, "", true, "", true).is_err());
    }

    #[test]
    fn client_chosen_name_does_not_stand_in_for_a_verified_one() {
        assert!(checked_username("", "Anyone", true, "", true).is_err());
        assert!(checked_username("", "Anyone", false, "", true).is_ok());
    }

    #[test]
    fn spaces_become_underscores_by_default() {
        assert_eq!(build_username("Some Player", "", true), "Some_Player");
    }

    #[test]
    fn spaces_are_kept_when_replacement_is_disabled() {
        assert_eq!(build_username("Some Player", "", false), "Some Player");
    }

    #[test]
    fn prefix_is_prepended() {
        assert_eq!(build_username("Some Player", ".", true), ".Some_Player");
    }

    #[test]
    fn empty_prefix_leaves_the_name_unchanged() {
        assert_eq!(build_username("Steve", "", true), "Steve");
    }
}
