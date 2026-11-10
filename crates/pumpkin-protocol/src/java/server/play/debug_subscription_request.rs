use crate::{
    ServerPacket, VarInt,
    ser::{NetworkReadExt, ReadingError},
};
use pumpkin_data::packet::serverbound::play::DEBUG_SUBSCRIPTION_REQUEST;
use pumpkin_macros::java_packet;
use pumpkin_util::version::JavaMinecraftVersion;

#[java_packet(DEBUG_SUBSCRIPTION_REQUEST)]
pub struct SDebugSubscriptionRequest {
    /// Registry ids (`debug_subscription` registry) the client subscribes to (at most 32).
    pub subscriptions: Vec<VarInt>,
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
        let mut subscriptions = Vec::with_capacity(len as usize);
        for _ in 0..len {
            subscriptions.push(bytebuf.get_var_int()?);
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
        write.write_var_int(&VarInt(self.subscriptions.len() as i32))?;
        for s in &self.subscriptions {
            write.write_var_int(s)?;
        }
        Ok(())
    }
}
