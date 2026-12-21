use std::io::Write;

use pumpkin_data::packet::clientbound::play::LEVEL_PARTICLES;
use pumpkin_macros::java_packet;
use pumpkin_util::{math::vector3::Vector3, version::JavaMinecraftVersion};

use crate::{
    ClientPacket, ServerPacket, VarInt,
    ser::{NetworkReadExt, NetworkReadSliceExt, NetworkWriteExt, ReadingError, WritingError},
};

/// Spawns a cluster of particles at a specific location.
///
/// This is the most versatile visual packet in the protocol. It allows for
/// precise control over particle density, spread, and speed. It can also
/// carry extra data for complex particles like redstone dust (color) or
/// block/item breaking (textures).
#[java_packet(LEVEL_PARTICLES)]
#[derive(Clone, Debug, PartialEq)]
pub struct CParticle<'a> {
    /// If true, the particle renders even if the client's "Particles"
    /// setting is set to "Minimal".
    pub force_spawn: bool,
    /// If true, the distance at which particles are visible is significantly
    /// increased (from 256 to 65536 blocks). Often used for massive events.
    pub important: bool,
    /// The absolute center position of the particle cluster.
    pub position: Vector3<f64>,
    /// The maximum distance from the center that particles can spawn.
    pub offset: Vector3<f32>,
    /// The velocity or "spread" speed of the particles.
    pub max_speed: f32,
    /// The total number of particles to spawn in this cluster.
    pub particle_count: i32,
    /// The ID of the particle type (e.g., `minecraft:flame`).
    pub particle_id: VarInt,
    /// Extra data required by specific particles (e.g., block states for
    /// `block` particles or RGB values for `dust`).
    pub data: &'a [u8],
}

impl<'a> CParticle<'a> {
    #[expect(clippy::too_many_arguments)]
    #[must_use]
    pub const fn new(
        force_spawn: bool,
        important: bool,
        position: Vector3<f64>,
        offset: Vector3<f32>,
        max_speed: f32,
        particle_count: i32,
        particle_id: VarInt,
        data: &'a [u8],
    ) -> Self {
        Self {
            force_spawn,
            important,
            position,
            offset,
            max_speed,
            particle_count,
            particle_id,
            data,
        }
    }
}

#[must_use]
pub const fn particle_name_for_v1_7(particle: pumpkin_data::particle::Particle) -> &'static str {
    use pumpkin_data::particle::Particle::{
        AngryVillager, Block, BlockCrumble, BlockMarker, Bubble, BubbleColumnUp, BubblePop,
        CampfireSignalSmoke, Cloud, Composter, Crit, DamageIndicator, DragonBreath,
        DrippingDripstoneLava, DrippingDripstoneWater, DrippingLava, DrippingWater, Dust,
        DustColorTransition, DustPillar, DustPlume, Effect, Enchant, EnchantedHit, EntityEffect,
        Explosion, ExplosionEmitter, FallingDust, Firework, Fishing, Flame, HappyVillager, Heart,
        InstantEffect, Item, ItemSlime, LargeSmoke, Lava, Mycelium, Note, Poof, Portal, Rain,
        ReversePortal, SmallFlame, Snowflake, SoulFireFlame, Splash, SweepAttack, TotemOfUndying,
        Underwater, Witch,
    };
    match particle {
        ExplosionEmitter => "hugeexplosion",
        Explosion => "largeexplode",
        Poof => "explode",
        Firework => "fireworksSpark",
        Bubble | BubblePop | BubbleColumnUp => "bubble",
        Splash => "splash",
        Fishing => "wake",
        Underwater => "suspended",
        Crit | DamageIndicator | SweepAttack => "crit",
        EnchantedHit => "magicCrit",
        LargeSmoke | CampfireSignalSmoke => "largesmoke",
        InstantEffect => "spell",
        EntityEffect => "mobSpell",
        Effect => "mobSpellAmbient",
        Witch | TotemOfUndying | DragonBreath => "witchMagic",
        DrippingWater | DrippingDripstoneWater => "dripWater",
        DrippingLava | DrippingDripstoneLava => "dripLava",
        AngryVillager => "angryVillager",
        HappyVillager | Composter => "happyVillager",
        Mycelium => "townaura",
        Note => "note",
        Portal | ReversePortal => "portal",
        Enchant => "enchantmenttable",
        Flame | SmallFlame | SoulFireFlame => "flame",
        Lava => "lava",
        Cloud => "cloud",
        Dust | DustColorTransition | DustPillar | DustPlume => "reddust",
        Snowflake => "snowballpoof",
        ItemSlime => "slime",
        Heart => "heart",
        BlockMarker => "barrier",
        Rain => "droplet",
        Item => "iconcrack_",
        Block | BlockCrumble => "blockcrack_",
        FallingDust => "blockdust_",
        _ => "smoke",
    }
}

#[must_use]
pub fn particle_id_from_1_7_name(name: &str) -> i32 {
    match name {
        "explode" => pumpkin_data::particle::Particle::Poof as i32,
        "largeexplode" => pumpkin_data::particle::Particle::Explosion as i32,
        "hugeexplosion" => pumpkin_data::particle::Particle::ExplosionEmitter as i32,
        "fireworksSpark" => pumpkin_data::particle::Particle::Firework as i32,
        "bubble" => pumpkin_data::particle::Particle::Bubble as i32,
        "splash" => pumpkin_data::particle::Particle::Splash as i32,
        "wake" => pumpkin_data::particle::Particle::Fishing as i32,
        "suspended" | "depthsuspend" => pumpkin_data::particle::Particle::Underwater as i32,
        "crit" => pumpkin_data::particle::Particle::Crit as i32,
        "magicCrit" => pumpkin_data::particle::Particle::EnchantedHit as i32,
        "smoke" => pumpkin_data::particle::Particle::Smoke as i32,
        "largesmoke" => pumpkin_data::particle::Particle::LargeSmoke as i32,
        "spell" | "instantSpell" => pumpkin_data::particle::Particle::InstantEffect as i32,
        "mobSpell" => pumpkin_data::particle::Particle::EntityEffect as i32,
        "mobSpellAmbient" => pumpkin_data::particle::Particle::Effect as i32,
        "witchMagic" => pumpkin_data::particle::Particle::Witch as i32,
        "dripWater" => pumpkin_data::particle::Particle::DrippingWater as i32,
        "dripLava" => pumpkin_data::particle::Particle::DrippingLava as i32,
        "angryVillager" => pumpkin_data::particle::Particle::AngryVillager as i32,
        "happyVillager" => pumpkin_data::particle::Particle::HappyVillager as i32,
        "townaura" => pumpkin_data::particle::Particle::Mycelium as i32,
        "note" => pumpkin_data::particle::Particle::Note as i32,
        "portal" => pumpkin_data::particle::Particle::Portal as i32,
        "enchantmenttable" => pumpkin_data::particle::Particle::Enchant as i32,
        "flame" => pumpkin_data::particle::Particle::Flame as i32,
        "lava" => pumpkin_data::particle::Particle::Lava as i32,
        "cloud" => pumpkin_data::particle::Particle::Cloud as i32,
        "reddust" => pumpkin_data::particle::Particle::Dust as i32,
        "snowballpoof" | "snowshovel" => pumpkin_data::particle::Particle::Snowflake as i32,
        "slime" => pumpkin_data::particle::Particle::ItemSlime as i32,
        "heart" => pumpkin_data::particle::Particle::Heart as i32,
        "barrier" => pumpkin_data::particle::Particle::BlockMarker as i32,
        "droplet" => pumpkin_data::particle::Particle::Rain as i32,
        _ => pumpkin_data::particle::Particle::from_name(name).map_or(0, |p| p as i32),
    }
}

/// Reads one var int off the front of `data`: (value, bytes used).
fn split_var_int(data: &[u8]) -> Option<(i32, usize)> {
    let mut slice = data;
    let v = VarInt::decode(&mut slice).ok()?;
    Some((v.0, data.len() - slice.len()))
}

/// The particle options of `particle` with the ids inside them (a block state, an item) in the client's
/// numbering. Borrowed as is for the current version and for every particle type without ids.
fn particle_data_for(
    version: JavaMinecraftVersion,
    particle: i32,
    data: &[u8],
) -> std::borrow::Cow<'_, [u8]> {
    use pumpkin_data::particle::Particle;
    use std::borrow::Cow;
    if pumpkin_data::multiversion::tables(version).is_none() {
        return Cow::Borrowed(data);
    }
    let Ok(id) = u16::try_from(particle) else {
        return Cow::Borrowed(data);
    };
    match Particle::from_id(id) {
        // BlockParticleOption: the block state.
        Some(
            Particle::Block
            | Particle::BlockMarker
            | Particle::FallingDust
            | Particle::DustPillar
            | Particle::BlockCrumble,
        ) => {
            let Some((state, n)) = split_var_int(data) else {
                return Cow::Borrowed(data);
            };
            let state = u16::try_from(state).unwrap_or(0);
            let mapped = crate::java::multiversion::block_state(version, state);
            let mut out = Vec::with_capacity(data.len());
            let _ = VarInt(i32::from(mapped)).encode(&mut out);
            out.extend_from_slice(&data[n..]);
            Cow::Owned(out)
        }
        // ItemParticleOption: an `ItemStackTemplate` (item, count, component patch; what the server writes, as 26.3
        // does). The item id is remapped; before 26.1 the option is an `ItemStack` (count first). A non-empty component
        // patch is dropped: its component type ids are not the client's.
        Some(Particle::Item) => {
            let Some((item, n)) = split_var_int(data) else {
                return Cow::Borrowed(data);
            };
            let Some((count, m)) = split_var_int(&data[n..]) else {
                return Cow::Borrowed(data);
            };
            let mapped = crate::java::multiversion::item(version, u16::try_from(item).unwrap_or(0));
            let rest = &data[n + m..];
            let mut out = Vec::with_capacity(data.len());
            if version < JavaMinecraftVersion::V_26_1 {
                let _ = VarInt(count).encode(&mut out);
                let _ = VarInt(i32::from(mapped)).encode(&mut out);
            } else {
                let _ = VarInt(i32::from(mapped)).encode(&mut out);
                let _ = VarInt(count).encode(&mut out);
            }
            out.extend_from_slice(if rest == [0, 0] { rest } else { &[0, 0] });
            Cow::Owned(out)
        }
        _ => Cow::Borrowed(data),
    }
}

impl ClientPacket for CParticle<'_> {
    fn write_packet_data(
        &self,
        write: impl Write,
        version: &JavaMinecraftVersion,
    ) -> Result<(), WritingError> {
        let mut write = write;
        let particle_id =
            crate::java::multiversion::registry(*version, "particle_type", self.particle_id.0);
        if particle_id < 0 {
            return Err(WritingError::UnsupportedVersion(*version));
        }
        let particle_id = VarInt(particle_id);
        let data = particle_data_for(*version, self.particle_id.0, self.data);
        let data: &[u8] = &data;

        if *version <= JavaMinecraftVersion::V_1_7_6 {
            let name = pumpkin_data::particle::Particle::from_id(self.particle_id.0 as u16)
                .map_or("smoke", particle_name_for_v1_7);
            write.write_string_bounded(name, 64)?;
        } else if *version < JavaMinecraftVersion::V_1_20_5 {
            if *version >= JavaMinecraftVersion::V_1_19 {
                write.write_var_int(&particle_id)?;
            } else {
                write.write_i32_be(self.particle_id.0)?;
            }
        } else if *version >= JavaMinecraftVersion::V_26_3 {
            // The particle moved back to the front of the packet in 26.3
            write.write_var_int(&particle_id)?;
            write.write_slice(data)?;
        }

        if *version >= JavaMinecraftVersion::V_1_8 {
            write.write_bool(self.important)?;
        }
        if *version >= JavaMinecraftVersion::V_1_21_4 {
            write.write_bool(self.force_spawn)?;
        }

        if *version >= JavaMinecraftVersion::V_1_15 {
            write.write_f64_be(self.position.x)?;
            write.write_f64_be(self.position.y)?;
            write.write_f64_be(self.position.z)?;
        } else {
            write.write_f32_be(self.position.x as f32)?;
            write.write_f32_be(self.position.y as f32)?;
            write.write_f32_be(self.position.z as f32)?;
        }

        write.write_f32_be(self.offset.x)?;
        write.write_f32_be(self.offset.y)?;
        write.write_f32_be(self.offset.z)?;

        write.write_f32_be(self.max_speed)?;
        if *version >= JavaMinecraftVersion::V_26_3 {
            // Since 26.3 the speed is set per axis and the count is a var int, followed by the
            // randomization type, 0 being the default one.
            write.write_f32_be(self.max_speed)?;
            write.write_f32_be(self.max_speed)?;
            write.write_var_int(&VarInt(self.particle_count))?;
            write.write_var_int(&VarInt(0))?;
            return Ok(());
        }
        write.write_i32_be(self.particle_count)?;

        if *version >= JavaMinecraftVersion::V_1_20_5 {
            write.write_var_int(&particle_id)?;
        }
        write.write_slice(data)?;

        Ok(())
    }
}

impl<'a> ServerPacket<'a> for CParticle<'a> {
    fn read(bytebuf: &mut &'a [u8], version: &JavaMinecraftVersion) -> Result<Self, ReadingError> {
        let (particle_id, important, force_spawn) = if *version <= JavaMinecraftVersion::V_1_7_6 {
            let name = bytebuf.get_str_bounded_borrowed(64)?;
            let id = particle_id_from_1_7_name(name);
            (VarInt(id), false, false)
        } else if *version < JavaMinecraftVersion::V_1_20_5 {
            let id = if *version >= JavaMinecraftVersion::V_1_19 {
                bytebuf.get_var_int()?
            } else {
                VarInt(bytebuf.get_i32_be()?)
            };
            let important = bytebuf.get_bool()?;
            (id, important, false)
        } else {
            let important = bytebuf.get_bool()?;
            let force_spawn = if *version >= JavaMinecraftVersion::V_1_21_4 {
                bytebuf.get_bool()?
            } else {
                false
            };
            (VarInt(0), important, force_spawn)
        };

        let position = if *version >= JavaMinecraftVersion::V_1_15 {
            Vector3::new(
                bytebuf.get_f64_be()?,
                bytebuf.get_f64_be()?,
                bytebuf.get_f64_be()?,
            )
        } else {
            Vector3::new(
                f64::from(bytebuf.get_f32_be()?),
                f64::from(bytebuf.get_f32_be()?),
                f64::from(bytebuf.get_f32_be()?),
            )
        };

        let offset = Vector3::new(
            bytebuf.get_f32_be()?,
            bytebuf.get_f32_be()?,
            bytebuf.get_f32_be()?,
        );
        let max_speed = bytebuf.get_f32_be()?;
        let particle_count = bytebuf.get_i32_be()?;

        let (particle_id, data) = if *version >= JavaMinecraftVersion::V_1_20_5 {
            let id = bytebuf.get_var_int()?;
            let remaining = bytebuf.read_remaining_slice_borrowed(usize::MAX)?;
            (id, remaining)
        } else {
            let remaining = bytebuf.read_remaining_slice_borrowed(usize::MAX)?;
            (particle_id, remaining)
        };

        Ok(Self {
            force_spawn,
            important,
            position,
            offset,
            max_speed,
            particle_count,
            particle_id,
            data,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use pumpkin_data::particle::Particle;
    use pumpkin_util::{math::vector3::Vector3, version::JavaMinecraftVersion};

    use crate::{ClientPacket, VarInt};

    use super::CParticle;

    #[test]
    fn particle_encoding_legacy_1_7_string() {
        use crate::ser::NetworkReadSliceExt;

        let packet = CParticle::new(
            false,
            false,
            Vector3::new(1.0, 2.0, 3.0),
            Vector3::new(0.1, 0.2, 0.3),
            0.5,
            10,
            VarInt(Particle::ExplosionEmitter as i32),
            &[],
        );
        let mut bytes = Vec::new();
        packet
            .write_packet_data(&mut bytes, &JavaMinecraftVersion::V_1_7_6)
            .unwrap();

        let mut slice = bytes.as_slice();
        let name = slice.get_str_borrowed().unwrap();
        assert_eq!(name, "hugeexplosion");
    }

    #[test]
    fn particle_encoding_1_8_int_id() {
        use crate::ser::NetworkReadExt;

        let packet = CParticle::new(
            false,
            false,
            Vector3::new(1.0, 2.0, 3.0),
            Vector3::new(0.1, 0.2, 0.3),
            0.5,
            10,
            VarInt(Particle::ExplosionEmitter as i32),
            &[],
        );
        let mut bytes = Vec::new();
        packet
            .write_packet_data(&mut bytes, &JavaMinecraftVersion::V_1_8)
            .unwrap();

        let mut slice = bytes.as_slice();
        let id = slice.get_i32_be().unwrap();
        assert_eq!(id, Particle::ExplosionEmitter as i32);
    }

    #[test]
    fn particle_encoding_1_19_varint_id() {
        let packet = CParticle::new(
            false,
            false,
            Vector3::new(1.0, 2.0, 3.0),
            Vector3::new(0.1, 0.2, 0.3),
            0.5,
            10,
            VarInt(Particle::ExplosionEmitter as i32),
            &[],
        );
        let mut bytes = Vec::new();
        packet
            .write_packet_data(&mut bytes, &JavaMinecraftVersion::V_1_19)
            .unwrap();

        let mut cursor = Cursor::new(bytes);
        let id = VarInt::decode(&mut cursor).unwrap();
        assert_eq!(id, VarInt(Particle::ExplosionEmitter as i32));
    }

    #[test]
    fn particle_options_carry_the_clients_ids() {
        use super::particle_data_for;
        use crate::java::multiversion::{block_state, item};
        let enc = |v: i32| {
            let mut b = Vec::new();
            VarInt(v).encode(&mut b).unwrap();
            b
        };
        // Ids late in the registries, past content added after 26.1.
        let state: u16 = 29_000;
        let last_item: u16 = 1_400;
        assert_ne!(block_state(JavaMinecraftVersion::V_26_1, state), state);
        for v in [
            JavaMinecraftVersion::V_26_3,
            JavaMinecraftVersion::V_26_2,
            JavaMinecraftVersion::V_26_1,
        ] {
            let block = enc(i32::from(state));
            let got = particle_data_for(v, Particle::Block as i32, &block);
            assert_eq!(&*got, enc(i32::from(block_state(v, state))).as_slice());

            // Template encoding: item, count, patch.
            let mut stack = enc(i32::from(last_item));
            stack.extend(enc(3));
            stack.extend([0, 0]);
            let got = particle_data_for(v, Particle::Item as i32, &stack);
            let mut want = enc(i32::from(item(v, last_item)));
            want.extend(enc(3));
            want.extend([0, 0]);
            assert_eq!(&*got, want.as_slice());
        }
        // Before 26.1 the option is an item stack: count first.
        let mut stack = enc(i32::from(last_item));
        stack.extend(enc(3));
        stack.extend([0, 0]);
        let got = particle_data_for(
            JavaMinecraftVersion::V_1_21_11,
            Particle::Item as i32,
            &stack,
        );
        let mut want = enc(3);
        want.extend(enc(i32::from(item(
            JavaMinecraftVersion::V_1_21_11,
            last_item,
        ))));
        want.extend([0, 0]);
        assert_eq!(&*got, want.as_slice());
        // The current version and particles without ids keep the bytes.
        let block = enc(i32::from(state));
        assert_eq!(
            &*particle_data_for(JavaMinecraftVersion::V_26_4, Particle::Block as i32, &block),
            block.as_slice()
        );
        assert_eq!(
            &*particle_data_for(JavaMinecraftVersion::V_26_2, Particle::Dust as i32, &block),
            block.as_slice()
        );
    }
}
