use pumpkin_data::packet::clientbound::play::EXPLODE;
use pumpkin_macros::java_packet;
use pumpkin_util::{math::vector3::Vector3, version::JavaMinecraftVersion};

use crate::ser::NetworkWriteExt;
use crate::{ClientPacket, IdOr, SoundEvent, codec::var_int::VarInt};

/// Notifies the client that an explosion has occurred.
///
/// This is a high-level packet that handles the visual, auditory, and physical
/// effects of an explosion in a single call. It triggers the explosion particles,
/// plays the sound at the source, and applies knockback to the player.
#[java_packet(EXPLODE)]
#[derive(Clone, PartialEq)]
pub struct CExplosion {
    /// The center coordinates of the explosion.
    pub center: Vector3<f64>,
    /// The strength/radius of the explosion.
    /// Higher values increase the visual size of the particle effect.
    pub radius: f32,
    /// The number of blocks affected/destroyed.
    pub block_count: i32,
    /// The impulse/knockback applied to the player receiving this packet.
    /// If None, no velocity change is applied.
    pub knockback: Option<Vector3<f64>>,
    /// The ID of the particle to use for the explosion (e.g., `minecraft:explosion_emitter`).
    pub particle: VarInt,
    /// The sound to play (e.g., `minecraft:entity.generic.explode`).
    pub sound: IdOr<SoundEvent>,
    /// The size of the block particles pool, used for debris visuals in 1.21.9+.
    pub block_particles_pool_size: VarInt,
    /// Send vanilla's `Level.DEFAULT_EXPLOSION_BLOCK_PARTICLES` pool (poof 0.5/1.0 and smoke 1.0/1.0, weight 1 each) on 26.3.
    pub default_block_particles: bool,
    /// Vanilla `playSound` (false for a silent source entity), 26.3 only.
    pub play_sound: bool,
}

impl CExplosion {
    #[must_use]
    pub const fn new(
        center: Vector3<f64>,
        radius: f32,
        block_count: i32,
        knockback: Option<Vector3<f64>>,
        particle: VarInt,
        sound: IdOr<SoundEvent>,
    ) -> Self {
        Self {
            center,
            radius,
            block_count,
            knockback,
            particle,
            sound,
            block_particles_pool_size: VarInt(0),
            default_block_particles: false,
            play_sound: true,
        }
    }
}

/// A current particle type id as the client's version numbers it.
fn particle_for(
    version: JavaMinecraftVersion,
    id: i32,
) -> Result<VarInt, crate::ser::WritingError> {
    let mapped = crate::java::multiversion::registry(version, "particle_type", id);
    if mapped < 0 {
        return Err(crate::ser::WritingError::UnsupportedVersion(version));
    }
    Ok(VarInt(mapped))
}

impl ClientPacket for CExplosion {
    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    fn write_packet_data(
        &self,
        mut write: impl std::io::Write,
        version: &JavaMinecraftVersion,
    ) -> Result<(), crate::ser::WritingError> {
        if *version >= JavaMinecraftVersion::V_1_19_3 {
            write.write_f64_be(self.center.x)?;
            write.write_f64_be(self.center.y)?;
            write.write_f64_be(self.center.z)?;
        } else {
            write.write_f32_be(self.center.x as f32)?;
            write.write_f32_be(self.center.y as f32)?;
            write.write_f32_be(self.center.z as f32)?;
        }

        if *version >= JavaMinecraftVersion::V_1_21_2 {
            if *version >= JavaMinecraftVersion::V_1_21_9 {
                write.write_f32_be(self.radius)?;
                write.write_i32_be(self.block_count)?;
            }

            if *version < JavaMinecraftVersion::V_26_4 {
                write.write_option(&self.knockback, |w, k| {
                    w.write_f64_be(k.x)?;
                    w.write_f64_be(k.y)?;
                    w.write_f64_be(k.z)?;
                    Ok(())
                })?;
            }

            // Particle and sound ids are the client's own (they moved between 26.1, 26.2 and 26.3).
            // 26.4 makes both effects optional.
            let optional_effects = *version >= JavaMinecraftVersion::V_26_4;
            if optional_effects {
                write.write_bool(true)?;
            }
            write.write_var_int(&particle_for(*version, self.particle.0)?)?;

            let sound = crate::java::multiversion::sound_event(*version, &self.sound);
            if optional_effects {
                write.write_bool(self.play_sound)?;
            }
            if !optional_effects || self.play_sound {
                crate::IdOr::<crate::SoundEvent>::write(&sound, &mut write, |w, e| {
                    w.write_string(&e.sound_name)?;
                    w.write_option(&e.range, |w2, r| w2.write_f32_be(*r))
                })?;
            }

            // The block particle pool (`WeightedList<ExplosionParticleInfo>`) has the same layout since 1.21.9.
            if *version >= JavaMinecraftVersion::V_1_21_9 && self.default_block_particles {
                write.write_var_int(&VarInt(2))?;
                write.write_var_int(&particle_for(
                    *version,
                    pumpkin_data::particle::Particle::Poof as i32,
                )?)?;
                write.write_f32_be(0.5)?;
                write.write_f32_be(1.0)?;
                write.write_var_int(&VarInt(1))?;
                write.write_var_int(&particle_for(
                    *version,
                    pumpkin_data::particle::Particle::Smoke as i32,
                )?)?;
                write.write_f32_be(1.0)?;
                write.write_f32_be(1.0)?;
                write.write_var_int(&VarInt(1))?;
            } else if *version >= JavaMinecraftVersion::V_1_21_9 {
                write.write_var_int(&self.block_particles_pool_size)?;
            }

            // Whether the explosion sound is played, added in 26.3
            if *version == JavaMinecraftVersion::V_26_3 {
                write.write_bool(self.play_sound)?;
            }
        } else {
            write.write_f32_be(self.radius)?;

            if *version >= JavaMinecraftVersion::V_1_17 {
                write.write_var_int(&VarInt(0))?;
            } else {
                write.write_i32_be(0)?;
            }

            if let Some(knockback) = self.knockback {
                write.write_f32_be(knockback.x as f32)?;
                write.write_f32_be(knockback.y as f32)?;
                write.write_f32_be(knockback.z as f32)?;
            } else {
                write.write_f32_be(0.0)?;
                write.write_f32_be(0.0)?;
                write.write_f32_be(0.0)?;
            }

            if *version >= JavaMinecraftVersion::V_1_20_3 {
                // Block interaction: 1 = DESTROY_BLOCKS
                write.write_var_int(&VarInt(1))?;

                let small_particle = VarInt(pumpkin_data::particle::Particle::Explosion as i32);
                write.write_var_int(&small_particle)?;

                write.write_var_int(&self.particle)?;

                if *version >= JavaMinecraftVersion::V_1_20_5 {
                    crate::IdOr::<crate::SoundEvent>::write(&self.sound, &mut write, |w, e| {
                        w.write_string(&e.sound_name)?;
                        w.write_option(&e.range, |w2, r| w2.write_f32_be(*r))
                    })?;
                } else {
                    let (sound_name, range) = match &self.sound {
                        IdOr::Id(id) => {
                            let name = pumpkin_data::sound::Sound::NAMES
                                .get(*id as usize)
                                .copied()
                                .unwrap_or("minecraft:entity.generic.explode");
                            (name, None)
                        }
                        IdOr::Value(event) => (event.sound_name.as_str(), event.range),
                    };
                    write.write_string(sound_name)?;
                    write.write_option(&range, |w, r| w.write_f32_be(*r))?;
                }
            }

            // Block count: 0
            write.write_var_int(&VarInt(0))?;
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Seek, SeekFrom};

    use pumpkin_data::particle::Particle;
    use pumpkin_util::{math::vector3::Vector3, version::JavaMinecraftVersion};

    use crate::{ClientPacket, IdOr, VarInt};

    use super::CExplosion;

    fn encoded_particle_id(version: JavaMinecraftVersion) -> VarInt {
        let packet = CExplosion::new(
            Vector3::new(0.0, 0.0, 0.0),
            4.0,
            0,
            None,
            VarInt(Particle::ExplosionEmitter as i32),
            IdOr::Id(0),
        );
        let mut bytes = Vec::new();
        packet.write_packet_data(&mut bytes, &version).unwrap();

        let mut cursor = Cursor::new(bytes);
        cursor.seek(SeekFrom::Start(33)).unwrap();
        VarInt::decode(&mut cursor).unwrap()
    }

    #[test]
    fn explosion_particle_id_follows_the_clients_version() {
        // explosion_emitter: 29 in 26.3 and 26.2, 22 in 26.1 (26.1 lacks 7 particle types before it).
        assert_eq!(
            encoded_particle_id(JavaMinecraftVersion::V_26_2),
            VarInt(29)
        );
        assert_eq!(
            encoded_particle_id(JavaMinecraftVersion::V_26_1),
            VarInt(22)
        );
    }

    #[test]
    fn explosion_particle_id_stays_latest_for_26_4() {
        assert_eq!(
            encoded_particle_id(JavaMinecraftVersion::V_26_4),
            VarInt(29)
        );
    }
}
