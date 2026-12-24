use crate::{
    codec::var_uint::VarUInt,
    serial::{PacketRead, PacketReadSlice, PacketWrite, read_str_slice},
};
use pumpkin_macros::packet;
use std::borrow::Cow;
use std::io::{Error, ErrorKind, Read, Write};

/// Most substitution arguments one text packet may carry.
pub const MAX_TEXT_PARAMETERS: u32 = 16;
/// Longest message, argument or filtered message in bytes: the 512 characters of the chat box.
pub const MAX_TEXT_LENGTH: usize = 512 * 4;
/// Longest sender name, XUID or platform chat id in bytes.
pub const MAX_TEXT_ID_LENGTH: usize = 256;

fn limited<T: AsRef<str>>(value: T, max: usize) -> Result<T, Error> {
    if value.as_ref().len() > max {
        return Err(Error::new(
            ErrorKind::InvalidData,
            format!("text field of {} bytes exceeds {max}", value.as_ref().len()),
        ));
    }
    Ok(value)
}

fn parameter_count(count: u32) -> Result<u32, Error> {
    if count > MAX_TEXT_PARAMETERS {
        return Err(Error::new(
            ErrorKind::InvalidData,
            format!("{count} text parameters exceed {MAX_TEXT_PARAMETERS}"),
        ));
    }
    Ok(count)
}

/// Transmits in-game chat messages, system alerts, popups, and raw JSON text between client and server.
#[derive(Debug)]
#[packet(9)]
pub struct SText<'a> {
    /// Whether translation is requested for localization strings in the message.
    pub needs_translation: bool,
    /// Formatting category and presentation target of the text.
    pub r#type: TextPacketType,
    /// Sender username (included in chat, whisper, and announcement packets).
    pub source_name: Cow<'a, str>,
    /// Primary text content or translation key.
    pub message: Cow<'a, str>,
    /// Localization substitution arguments for translation or popup texts.
    pub parameters: Vec<Cow<'a, str>>,
    /// Sender Xbox Live User ID (XUID).
    pub xuid: Cow<'a, str>,
    /// Platform-specific chat identifier (e.g. Nintendo Switch chat isolation).
    pub platform_chat_id: Cow<'a, str>,
    /// Optional profanity-filtered message for clients with filtering enabled.
    pub filtered_message: Option<Cow<'a, str>>,
}

impl SText<'_> {
    const fn get_category(&self) -> u8 {
        match self.r#type {
            TextPacketType::Raw
            | TextPacketType::Tip
            | TextPacketType::System
            | TextPacketType::JsonWhisper
            | TextPacketType::JsonAnnouncement
            | TextPacketType::Json => 0,

            TextPacketType::Chat | TextPacketType::Whisper | TextPacketType::Announcement => 1,

            TextPacketType::Translation | TextPacketType::Popup | TextPacketType::JukeboxPopup => 2,
        }
    }
}

impl SText<'static> {
    #[must_use]
    pub fn new(message: String, source_name: String) -> Self {
        Self::chat_with_xuid(message, source_name, String::new(), None)
    }

    #[must_use]
    pub fn chat_with_xuid(
        message: String,
        source_name: String,
        xuid: String,
        filtered_message: Option<String>,
    ) -> Self {
        Self {
            needs_translation: false,
            r#type: TextPacketType::Chat,
            source_name: Cow::Owned(source_name),
            message: Cow::Owned(if message.is_empty() {
                " ".to_string()
            } else {
                message
            }),
            parameters: Vec::new(),
            xuid: Cow::Owned(xuid),
            platform_chat_id: Cow::Borrowed(""),
            filtered_message: filtered_message.map(Cow::Owned),
        }
    }

    #[must_use]
    pub fn translation(message: String, parameters: Vec<String>) -> Self {
        Self {
            needs_translation: true,
            r#type: TextPacketType::Translation,
            source_name: Cow::Borrowed(""),
            message: Cow::Owned(message),
            parameters: parameters.into_iter().map(Cow::Owned).collect(),
            xuid: Cow::Borrowed(""),
            platform_chat_id: Cow::Borrowed(""),
            filtered_message: None,
        }
    }

    #[must_use]
    pub fn system_message(message: String) -> Self {
        Self {
            needs_translation: false,
            r#type: TextPacketType::System,
            source_name: Cow::Borrowed(""),
            message: Cow::Owned(if message.is_empty() {
                " ".to_string()
            } else {
                message
            }),
            parameters: Vec::new(),
            xuid: Cow::Borrowed(""),
            platform_chat_id: Cow::Borrowed(""),
            filtered_message: None,
        }
    }

    #[must_use]
    pub const fn json(message: String) -> Self {
        Self {
            needs_translation: false,
            r#type: TextPacketType::Json,
            source_name: Cow::Borrowed(""),
            message: Cow::Owned(message),
            parameters: Vec::new(),
            xuid: Cow::Borrowed(""),
            platform_chat_id: Cow::Borrowed(""),
            filtered_message: None,
        }
    }
}

impl<'a> PacketReadSlice<'a> for SText<'a> {
    fn read_slice(buf: &mut &'a [u8]) -> Result<Self, Error> {
        let needs_translation = bool::read_slice(buf)?;
        let _category = u8::read_slice(buf)?;
        let r#type = TextPacketType::read_slice(buf)?;

        let mut source_name = "";
        let message;
        let mut parameters: Vec<Cow<'a, str>> = Vec::new();

        match r#type {
            TextPacketType::Chat | TextPacketType::Whisper | TextPacketType::Announcement => {
                source_name = limited(read_str_slice(buf)?, MAX_TEXT_ID_LENGTH)?;
                message = limited(read_str_slice(buf)?, MAX_TEXT_LENGTH)?;
            }
            TextPacketType::Raw
            | TextPacketType::Tip
            | TextPacketType::System
            | TextPacketType::JsonWhisper
            | TextPacketType::Json
            | TextPacketType::JsonAnnouncement => {
                message = limited(read_str_slice(buf)?, MAX_TEXT_LENGTH)?;
            }
            TextPacketType::Translation | TextPacketType::Popup | TextPacketType::JukeboxPopup => {
                message = limited(read_str_slice(buf)?, MAX_TEXT_LENGTH)?;
                let count = parameter_count(VarUInt::read_slice(buf)?.0)?;
                for _ in 0..count {
                    parameters.push(Cow::Borrowed(limited(
                        read_str_slice(buf)?,
                        MAX_TEXT_LENGTH,
                    )?));
                }
            }
        }

        let xuid = limited(read_str_slice(buf)?, MAX_TEXT_ID_LENGTH)?;
        let platform_chat_id = limited(read_str_slice(buf)?, MAX_TEXT_ID_LENGTH)?;

        let filtered_message = bool::read_slice(buf)?
            .then(|| limited(read_str_slice(buf)?, MAX_TEXT_LENGTH).map(Cow::Borrowed))
            .transpose()?;

        Ok(Self {
            needs_translation,
            r#type,
            source_name: Cow::Borrowed(source_name),
            message: Cow::Borrowed(message),
            parameters,
            xuid: Cow::Borrowed(xuid),
            platform_chat_id: Cow::Borrowed(platform_chat_id),
            filtered_message,
        })
    }
}

impl PacketRead for SText<'static> {
    fn read<R: Read>(reader: &mut R) -> Result<Self, Error> {
        let needs_translation = bool::read(reader)?;
        let _category = u8::read(reader)?;
        let r#type = TextPacketType::read(reader)?;

        let mut source_name = String::new();
        #[expect(unused)]
        let mut message = String::new();
        let mut parameters = Vec::new();

        match r#type {
            TextPacketType::Chat | TextPacketType::Whisper | TextPacketType::Announcement => {
                source_name = limited(String::read(reader)?, MAX_TEXT_ID_LENGTH)?;
                message = limited(String::read(reader)?, MAX_TEXT_LENGTH)?;
            }
            TextPacketType::Raw
            | TextPacketType::Tip
            | TextPacketType::System
            | TextPacketType::JsonWhisper
            | TextPacketType::Json
            | TextPacketType::JsonAnnouncement => {
                message = limited(String::read(reader)?, MAX_TEXT_LENGTH)?;
            }
            TextPacketType::Translation | TextPacketType::Popup | TextPacketType::JukeboxPopup => {
                message = limited(String::read(reader)?, MAX_TEXT_LENGTH)?;
                let count = parameter_count(VarUInt::read(reader)?.0)?;
                for _ in 0..count {
                    parameters.push(Cow::Owned(limited(String::read(reader)?, MAX_TEXT_LENGTH)?));
                }
            }
        }

        let xuid = limited(String::read(reader)?, MAX_TEXT_ID_LENGTH)?;
        let platform_chat_id = limited(String::read(reader)?, MAX_TEXT_ID_LENGTH)?;

        let filtered_message = bool::read(reader)?
            .then(|| limited(String::read(reader)?, MAX_TEXT_LENGTH).map(Cow::Owned))
            .transpose()?;

        Ok(Self {
            needs_translation,
            r#type,
            source_name: Cow::Owned(source_name),
            message: Cow::Owned(message),
            parameters,
            xuid: Cow::Owned(xuid),
            platform_chat_id: Cow::Owned(platform_chat_id),
            filtered_message,
        })
    }
}

impl PacketWrite for SText<'_> {
    fn write<W: Write>(&self, writer: &mut W) -> Result<(), Error> {
        self.needs_translation.write(writer)?;

        let category = self.get_category();
        category.write(writer)?;

        self.r#type.write(writer)?;

        match self.r#type {
            TextPacketType::Chat | TextPacketType::Whisper | TextPacketType::Announcement => {
                self.source_name.as_ref().write(writer)?;
                self.message.as_ref().write(writer)?;
            }
            TextPacketType::Raw
            | TextPacketType::Tip
            | TextPacketType::System
            | TextPacketType::JsonWhisper
            | TextPacketType::Json
            | TextPacketType::JsonAnnouncement => {
                self.message.as_ref().write(writer)?;
            }
            TextPacketType::Translation | TextPacketType::Popup | TextPacketType::JukeboxPopup => {
                self.message.as_ref().write(writer)?;
                VarUInt(self.parameters.len() as u32).write(writer)?;
                for param in &self.parameters {
                    param.as_ref().write(writer)?;
                }
            }
        }

        self.xuid.as_ref().write(writer)?;
        self.platform_chat_id.as_ref().write(writer)?;

        if let Some(msg) = &self.filtered_message {
            true.write(writer)?;
            msg.as_ref().write(writer)?;
        } else {
            false.write(writer)?;
        }

        Ok(())
    }
}

/// Formatting type and destination UI layer for Bedrock text packets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PacketRead, PacketReadSlice, PacketWrite)]
#[repr(u8)]
pub enum TextPacketType {
    /// Unformatted raw text message.
    Raw = 0,
    /// Standard player chat message.
    Chat = 1,
    /// Translatable localization key with arguments.
    Translation = 2,
    /// Brief popup message displayed above the action bar.
    Popup = 3,
    /// Jukebox disc track notification popup.
    JukeboxPopup = 4,
    /// Small tip text displayed above the hotbar.
    Tip = 5,
    /// Server system notification message.
    System = 6,
    /// Private whisper message directed to a specific player.
    Whisper = 7,
    /// Global server announcement message.
    Announcement = 8,
    /// Formatted JSON whisper message.
    JsonWhisper = 9,
    /// Formatted raw JSON message.
    Json = 10,
    /// Formatted JSON announcement.
    JsonAnnouncement = 11,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A translation packet whose parameter list holds `count` empty strings.
    fn translation_with_parameters(count: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        false.write(&mut bytes).unwrap();
        2u8.write(&mut bytes).unwrap();
        TextPacketType::Translation.write(&mut bytes).unwrap();
        "key".write(&mut bytes).unwrap();
        VarUInt(count).write(&mut bytes).unwrap();
        bytes.resize(bytes.len() + count as usize, 0);
        // xuid, platform chat id, no filtered message
        bytes.extend_from_slice(&[0, 0, 0]);
        bytes
    }

    #[test]
    fn message_longer_than_the_chat_box_is_refused() {
        let chat = |message: String| {
            let mut bytes = Vec::new();
            SText::new(message, "Steve".to_string())
                .write(&mut bytes)
                .unwrap();
            bytes
        };
        let longest = chat("a".repeat(MAX_TEXT_LENGTH));
        assert!(SText::read(&mut longest.as_slice()).is_ok());
        assert!(SText::read_slice(&mut longest.as_slice()).is_ok());

        let too_long = chat("a".repeat(MAX_TEXT_LENGTH + 1));
        assert!(SText::read(&mut too_long.as_slice()).is_err());
        assert!(SText::read_slice(&mut too_long.as_slice()).is_err());
    }

    #[test]
    fn parameter_list_within_the_limit_is_read() {
        let bytes = translation_with_parameters(MAX_TEXT_PARAMETERS);
        let owned = SText::read(&mut bytes.as_slice()).unwrap();
        assert_eq!(owned.parameters.len(), MAX_TEXT_PARAMETERS as usize);
        let borrowed = SText::read_slice(&mut bytes.as_slice()).unwrap();
        assert_eq!(borrowed.parameters.len(), MAX_TEXT_PARAMETERS as usize);
    }

    #[test]
    fn parameter_list_over_the_limit_is_refused() {
        let bytes = translation_with_parameters(MAX_TEXT_PARAMETERS + 1);
        assert!(SText::read(&mut bytes.as_slice()).is_err());
        assert!(SText::read_slice(&mut bytes.as_slice()).is_err());

        let bytes = translation_with_parameters(100_000);
        assert!(SText::read(&mut bytes.as_slice()).is_err());
        assert!(SText::read_slice(&mut bytes.as_slice()).is_err());
    }
}
