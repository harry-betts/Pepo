use crate::{
    ServerPacket, VarInt,
    ser::{NetworkReadExt, ReadingError},
};
use pumpkin_data::packet::serverbound::play::DEBUG_SUBSCRIPTION_REQUEST;
use pumpkin_macros::java_packet;
use pumpkin_util::version::JavaMinecraftVersion;

#[java_packet(DEBUG_SUBSCRIPTION_REQUEST)]
pub struct SDebugSubscriptionRequest {
    /// Bit mask of the `debug_subscription` registry ids the client subscribes to (bit `n` = registry id `n`;
    /// the registry has far fewer than 32 entries, ids >= 31 are ignored).
    pub subscriptions: u32,
}

impl SDebugSubscriptionRequest {
    pub const TICK_TIME: i32 = 0;
}

impl<'a> ServerPacket<'a> for SDebugSubscriptionRequest {
    fn read(bytebuf: &mut &'a [u8], _version: &JavaMinecraftVersion) -> Result<Self, ReadingError> {
        let len = bytebuf.get_var_int()?.0;
        if !(0..=32).contains(&len) {
            return Err(ReadingError::Message(format!(
                "debug subscription count {len} out of range"
            )));
        }
        let mut subscriptions = 0u32;
        for _ in 0..len {
            let id = bytebuf.get_var_int()?.0;
            if (0..31).contains(&id) {
                subscriptions |= 1 << id;
            }
        }
        Ok(Self { subscriptions })
    }
}

impl crate::ClientPacket for SDebugSubscriptionRequest {
    fn write_packet_data(
        &self,
        mut write: impl std::io::Write,
        _version: &JavaMinecraftVersion,
    ) -> Result<(), crate::ser::WritingError> {
        use crate::ser::NetworkWriteExt;
        write.write_var_int(&VarInt(self.subscriptions.count_ones() as i32))?;
        for id in (0..31).filter(|id| self.subscriptions & (1 << id) != 0) {
            write.write_var_int(&VarInt(id))?;
        }
        Ok(())
    }
}
