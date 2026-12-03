use crate::{
    ServerPacket,
    ser::{NetworkReadExt, NetworkReadSliceExt, ReadingError},
};
use pumpkin_data::packet::serverbound::config::CUSTOM_CLICK_ACTION;
use pumpkin_macros::java_packet;
use pumpkin_util::version::JavaMinecraftVersion;

#[java_packet(CUSTOM_CLICK_ACTION)]
pub struct SCustomClickAction<'a> {
    pub action_id: &'a str,
    pub payload: Option<&'a [u8]>,
}

impl<'a> ServerPacket<'a> for SCustomClickAction<'a> {
    fn read(bytebuf: &mut &'a [u8], _version: &JavaMinecraftVersion) -> Result<Self, ReadingError> {
        // Vanilla `ServerboundCustomClickActionPacket`: id, then a length prefixed (at most 65536 bytes)
        // optional network tag, where a lone `TAG_End` means "no payload".
        let action_id = bytebuf.get_str_borrowed()?;
        let len = bytebuf.get_var_int()?.0;
        let len = usize::try_from(len)
            .ok()
            .filter(|len| (1..=65536).contains(len))
            .ok_or_else(|| ReadingError::TooLarge("custom click action payload".to_string()))?;
        let tag = bytebuf.read_slice_borrowed(len)?;
        Ok(Self {
            action_id,
            payload: (tag != [0]).then_some(tag),
        })
    }
}

impl crate::ClientPacket for SCustomClickAction<'_> {
    fn write_packet_data(
        &self,
        mut write: impl std::io::Write,
        _version: &JavaMinecraftVersion,
    ) -> Result<(), crate::ser::WritingError> {
        use crate::ser::NetworkWriteExt;
        write.write_string(self.action_id)?;
        let tag = self.payload.unwrap_or(&[0]);
        write.write_var_int(&crate::codec::var_int::VarInt(tag.len() as i32))?;
        write.write_slice(tag)?;
        Ok(())
    }
}
