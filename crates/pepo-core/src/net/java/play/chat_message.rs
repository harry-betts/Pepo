#[allow(clippy::wildcard_imports)]
use super::*;
use pepo_data::world::RAW;
use rsa::pkcs8::DecodePublicKey;

/// What `validate_chat_message` hands to the broadcast: the verified message index and the signatures the sender acknowledged (the signed `last seen` list).
pub struct DecodedChat {
    pub index: i32,
    pub last_seen: Vec<Box<[u8]>>,
}

impl JavaClient {
    pub async fn handle_chat_message(
        &self,
        server: &Arc<Server>,
        player: &Arc<Player>,
        chat_message: SChatMessage<'_>,
    ) {
        if let Some(command) = chat_message.message.strip_prefix('/') {
            let command_packet = SChatCommand { command };
            self.handle_chat_command(player, server, &command_packet)
                .await;
            return;
        }

        let illegal = chat_message
            .message
            .chars()
            .any(|c| c == '§' || c < ' ' || c == '\x7F');
        if !illegal {
            if self.refuses_hidden_chat(player) {
                return;
            }
            player.update_last_action_time();
        }

        let gameprofile = &player.gameprofile;

        let decoded = match self.validate_chat_message(server, player, &chat_message) {
            Ok(decoded) => decoded,
            Err(err) => {
                self.report_chat_error(player, &err).await;
                return;
            }
        };

        if player.check_chat_spam(server, crate::entity::player::SpamType::Chat) {
            return;
        }

        send_cancellable! {{
            server;
            PlayerChatEvent::new(
                player.clone(),
                chat_message.message.to_string(),
                vec![],
                chat_message.signature.map(<[u8]>::to_vec),
            );

            'after: {
                // vanilla `MinecraftServer.logChatMessage`: the tag marks a line whose signature was not checked
                let secure =
                    server.basic_config.allow_chat_reports && chat_message.signature.is_some();
                let tag = if secure { "" } else { "[Not Secure] " };
                info!("{tag}<{}> {}", gameprofile.name, event.message);

                let config = &server.advanced_config;

                let message = match seasonal_events::modify_chat_message(&event.message, config) {
                    Some(m) => m,
                    None => event.message.clone(),
                };

                let decorated_message = TextComponent::chat_decorated(
                    &config.chat.format,
                    &gameprofile.name,
                    &message,
                );

                let entity = &player.get_entity();
                let world = entity.world.load_full();
                if server.basic_config.allow_chat_reports {
                    world.broadcast_secure_player_chat(
                        player,
                        &chat_message,
                        &decorated_message,
                        decoded.index,
                        decoded.last_seen.clone(),
                        // the vanilla `minecraft:chat` decoration needs no unsigned content: same text as the default `chat.format`
                        config.chat.format == "<{DISPLAYNAME}> {MESSAGE}"
                            && message == chat_message.message,
                    );
                } else {
                    let outgoing = crate::net::chat::PlayerChatMessage::system(message).with_unsigned_content(decorated_message);
                    world.broadcast_chat_message(
                        &outgoing,
                        Player::is_text_filtering_enabled,
                        Some(player),
                        (RAW + 1).into(),
                        &TextComponent::empty(),
                        None,
                    );
                }
            }
        }}
    }

    /// Vanilla `handleMessageDecodeFailure` / the kicks of `handleChat`: a decode failure only tells the sender in red, other
    /// errors are logged and may kick.
    pub(super) async fn report_chat_error(&self, player: &Arc<Player>, err: &ChatError) {
        let gameprofile = &player.gameprofile;
        if let Some(key) = err.decode_failure_key() {
            // vanilla `ServerGamePacketListenerImpl.handleMessageDecodeFailure`: warn, tell the sender in red, drop the message
            let text = TextComponent::translate_cross(key, key, []);
            warn!(
                "Failed to update secure chat state for {}: '{}'",
                gameprofile.name,
                text.clone().get_text()
            );
            player.send_system_message(&text.color_named(pepo_util::text::color::NamedColor::Red));
            return;
        }
        log_at_level!(
            err.severity(),
            "{} (uuid {}) {}",
            gameprofile.name,
            gameprofile.id,
            err
        );
        if err.is_kick() {
            if let Some(component) = err.kick_component() {
                self.kick(component).await;
            } else if let Some(reason) = err.client_kick_reason() {
                self.kick(TextComponent::text(reason)).await;
            }
        }
    }

    /// Vanilla `tryHandleChat`: a client with chat hidden may not chat or run commands.
    pub(super) fn refuses_hidden_chat(&self, player: &Player) -> bool {
        if !matches!(player.config.load().chat_mode, ChatMode::Hidden) {
            return false;
        }
        self.try_send_packet(&pepo_protocol::java::client::play::CSystemChatMessage::new(
            &TextComponent::translate_cross(
                translation::java::CHAT_DISABLED_OPTIONS,
                translation::java::CHAT_DISABLED_OPTIONS,
                [],
            )
            .color_named(pepo_util::text::color::NamedColor::Red),
            false,
        ));
        true
    }

    /// Runs all vanilla checks for a valid chat message (`ServerGamePacketListenerImpl.handleChat`): the illegal character kick, the last
    /// seen update (kick), then the signed message chain (`SignedMessageChain.Decoder.unpack`; its failures only tell the sender).
    pub fn validate_chat_message(
        &self,
        server: &Server,
        player: &Arc<Player>,
        chat_message: &SChatMessage<'_>,
    ) -> Result<DecodedChat, ChatError> {
        // Check for oversized messages
        // If we're able to find the 257th UTF-16 character, the message is too big.
        if chat_message.message.encode_utf16().nth(256).is_some() {
            return Err(ChatError::OversizedMessage);
        }
        // Check for illegal characters
        if chat_message
            .message
            .chars()
            .any(|c| c == '§' || c < ' ' || c == '\x7F')
        {
            return Err(ChatError::IllegalCharacters);
        }
        let mut decoded = DecodedChat {
            index: 0,
            last_seen: Vec::new(),
        };
        // These checks are only run in secure chat mode
        if server.basic_config.allow_chat_reports {
            decoded.last_seen = Self::apply_last_seen(
                player,
                chat_message.message_count.0,
                chat_message.acknowledged,
                chat_message.checksum,
            )?;

            decoded.index = Self::decode_signed_chain(
                player,
                chat_message.message,
                chat_message.timestamp,
                chat_message.salt,
                chat_message.signature,
                &decoded.last_seen,
                server.basic_config.enforce_secure_profile,
            )?;
        }
        Ok(decoded)
    }

    /// The `lastSeenMessages` update of a chat or command packet (`ServerGamePacketListenerImpl.unpackAndApplyLastSeen`,
    /// the checksum is the 1.21.5 addition): returns the signatures the sender acknowledged.
    pub(super) fn apply_last_seen(
        player: &Arc<Player>,
        offset: i32,
        acknowledged: &[u8],
        checksum_in: u8,
    ) -> Result<Vec<Box<[u8]>>, ChatError> {
        let mut last_seen = Vec::new();
        if offset < 0 {
            return Err(ChatError::ChatValidationFailed);
        }
        {
            let mut cache = player
                .signature_cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if !acknowledged.is_empty() {
                match cache
                    .last_seen_validator
                    .apply_update(offset as usize, acknowledged)
                {
                    Ok(seen) => last_seen = seen,
                    Err(_) => return Err(ChatError::ChatValidationFailed),
                }
            } else if cache
                .last_seen_validator
                .apply_offset(offset as usize)
                .is_err()
            {
                return Err(ChatError::ChatValidationFailed);
            }

            if cache.last_seen_validator.tracked_messages_count() > 4096 {
                return Err(ChatError::TooManyPendingChats);
            }
        }

        // Validate previous signature checksum (new in 1.21.5)
        // The client can bypass this check by sending 0
        if checksum_in != 0 {
            let checksum = polynomial_rolling_hash(
                player
                    .signature_cache
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .last_seen
                    .as_ref(),
            );
            if checksum != checksum_in {
                return Err(ChatError::ChatValidationFailed);
            }
        }
        Ok(last_seen)
    }

    /// Vanilla `SignedMessageChain.Decoder.unpack` of a player's chat session: returns the message index of the verified message.
    pub(super) fn decode_signed_chain(
        player: &Arc<Player>,
        message: &str,
        timestamp: i64,
        salt: i64,
        signature: Option<&[u8]>,
        last_seen: &[Box<[u8]>],
        enforce_secure_profile: bool,
    ) -> Result<i32, ChatError> {
        let mut session = player
            .chat_session
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(key) = session.verifying_key.clone() else {
            // vanilla `SignedMessageChain.Decoder.unsigned`: without a session an unsigned message only fails when
            // secure profiles are enforced
            return if enforce_secure_profile {
                Err(ChatError::MissingProfileKey)
            } else {
                Ok(0)
            };
        };
        let Some(signature) = signature.and_then(|s| RsaPkcs1v15Signature::try_from(s).ok()) else {
            return Err(ChatError::MissingProfileKey);
        };
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as i64;
        if session.expires_at < now {
            return Err(ChatError::ExpiredProfileKey);
        }
        if session.chain_broken {
            return Err(ChatError::ChainBroken);
        }
        if timestamp < session.last_timestamp {
            session.chain_broken = true;
            return Err(ChatError::OutOfOrderChat);
        }
        session.last_timestamp = timestamp;

        // `PlayerChatMessage.updateSignature`: int 1, the message link (sender, session, index), the body (salt, seconds, content, last seen)
        let mut signable = Vec::with_capacity(96 + message.len() + last_seen.len() * 256);
        signable.extend_from_slice(&1i32.to_be_bytes());
        signable.extend_from_slice(player.gameprofile.id.as_bytes());
        signable.extend_from_slice(session.session_id.as_bytes());
        signable.extend_from_slice(&session.messages_sent.to_be_bytes());
        signable.extend_from_slice(&salt.to_be_bytes());
        signable.extend_from_slice(&(timestamp.div_euclid(1000)).to_be_bytes());
        signable.extend_from_slice(&(message.len() as i32).to_be_bytes());
        signable.extend_from_slice(message.as_bytes());
        signable.extend_from_slice(&(last_seen.len() as i32).to_be_bytes());
        for seen in last_seen {
            signable.extend_from_slice(seen);
        }
        if key.verify(&signable, &signature).is_err() {
            session.chain_broken = true;
            return Err(ChatError::InvalidSignature);
        }
        let index = session.messages_sent;
        session.messages_sent += 1;
        Ok(index)
    }

    pub async fn handle_chat_session_update(
        &self,
        player: &Arc<Player>,
        server: &Server,
        session: SPlayerSession,
    ) {
        // Keep the chat session default if we don't want reports
        if !server.basic_config.allow_chat_reports {
            return;
        }

        if let Err(err) = self.validate_chat_session(player, server, &session).await {
            log_at_level!(
                err.severity(),
                "{} (uuid {}) {}",
                player.gameprofile.name,
                player.gameprofile.id,
                err
            );
            if err.is_kick() {
                if let Some(component) = err.kick_component() {
                    self.kick(component).await;
                } else if let Some(reason) = err.client_kick_reason() {
                    self.kick(TextComponent::text(reason)).await;
                }
            }
            return;
        }

        // Update the chat session fields
        let mut new_session = ChatSession::new(
            session.session_id,
            session.expires_at,
            session.public_key.clone(),
            session.key_signature.clone(),
        );
        new_session.verifying_key = rsa::RsaPublicKey::from_public_key_der(&session.public_key)
            .ok()
            .map(rsa::pkcs1v15::VerifyingKey::<sha2::Sha256>::new);
        *player
            .chat_session
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = new_session;

        server.broadcast_packet_all(&CPlayerInfoUpdate::new(
            PlayerInfoFlags::INITIALIZE_CHAT.bits(),
            &[pepo_protocol::java::client::play::Player {
                uuid: player.gameprofile.id,
                actions: &[PlayerAction::InitializeChat(Some(InitChat {
                    session_id: session.session_id,
                    expires_at: session.expires_at,
                    public_key: session.public_key.clone(),
                    signature: session.key_signature.clone(),
                }))],
            }],
        ));
    }

    /// Runs vanilla checks for a valid player session
    pub async fn validate_chat_session(
        &self,
        player: &Player,
        server: &Server,
        session: &SPlayerSession,
    ) -> Result<(), ChatError> {
        // (an expired key is accepted here: vanilla checks the expiry per message, `chat.disabled.expiredProfileKey`)
        let key_signature = RsaPkcs1v15Signature::try_from(session.key_signature.as_ref())
            .map_err(|_| ChatError::InvalidPublicKey)?;

        // a key that is not a valid RSA SubjectPublicKeyInfo (vanilla `multiplayer.disconnect.invalid_public_key`)
        if rsa::RsaPublicKey::from_public_key_der(&session.public_key).is_err() {
            return Err(ChatError::InvalidPublicKey);
        }

        let mut signable = Vec::new();
        signable.extend_from_slice(player.gameprofile.id.as_bytes());
        signable.extend_from_slice(&session.expires_at.to_be_bytes());
        signable.extend_from_slice(&session.public_key);

        let public_keys = server.mojang_public_keys.load_full();

        let (tx, rx) = tokio::sync::oneshot::channel();
        server.compute_pool.spawn(move || {
            let is_valid = public_keys.iter().any(|key| {
                let verifying_key = VerifyingKey::<Sha1>::new(key.clone());
                verifying_key.verify(&signable, &key_signature).is_ok()
            });
            let _ = tx.send(is_valid);
        });
        let is_valid = rx.await.unwrap_or(false);

        // Verify that the signable is valid for any one of Mojang's public keys
        if !is_valid {
            return Err(ChatError::InvalidPublicKey);
        }

        Ok(())
    }
}
