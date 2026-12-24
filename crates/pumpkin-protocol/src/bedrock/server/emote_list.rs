// Last verified for v2169

use uuid::Uuid;

use std::io::{Error, ErrorKind, Read};

use crate::{
    codec::{var_uint::VarUInt, var_ulong::VarULong},
    serial::{PacketRead, PacketWrite},
};
use pumpkin_macros::packet;

/// Emotes one list may name.
pub const MAX_EMOTE_PIECES: u32 = 1024;

/// Sent by the client to provide the server with a list of all emotes unlocked and equipped by the player.
#[derive(Debug, PacketWrite)]
#[packet(152)]
pub struct SEmoteList {
    /// Runtime entity ID of the player sending their emote inventory.
    pub runtime_id: VarULong,
    /// List of emote piece UUIDs unlocked by the player.
    pub emote_piece_ids: Vec<Uuid>,
}

impl PacketRead for SEmoteList {
    fn read<R: Read>(reader: &mut R) -> Result<Self, Error> {
        let runtime_id = VarULong::read(reader)?;
        let count = VarUInt::read(reader)?.0;
        if count > MAX_EMOTE_PIECES {
            return Err(Error::new(
                ErrorKind::InvalidData,
                format!("{count} emote pieces exceed {MAX_EMOTE_PIECES}"),
            ));
        }
        let mut emote_piece_ids = Vec::with_capacity(count as usize);
        for _ in 0..count {
            emote_piece_ids.push(Uuid::read(reader)?);
        }
        Ok(Self {
            runtime_id,
            emote_piece_ids,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn emote_list_serialization() {
        let packet = SEmoteList {
            runtime_id: VarULong(123),
            emote_piece_ids: vec![Uuid::new_v4(), Uuid::new_v4()],
        };

        let mut buf = Vec::new();
        packet.write(&mut buf).unwrap();

        let mut reader = Cursor::new(buf);
        let decoded = SEmoteList::read(&mut reader).unwrap();

        assert_eq!(packet.runtime_id.0, decoded.runtime_id.0);
        assert_eq!(packet.emote_piece_ids, decoded.emote_piece_ids);
    }

    #[test]
    fn emote_list_length_is_limited() {
        let mut buf = Vec::new();
        VarULong(123).write(&mut buf).unwrap();
        VarUInt(MAX_EMOTE_PIECES + 1).write(&mut buf).unwrap();
        buf.resize(buf.len() + (MAX_EMOTE_PIECES as usize + 1) * 16, 0);

        assert!(SEmoteList::read(&mut Cursor::new(buf)).is_err());
    }
}
