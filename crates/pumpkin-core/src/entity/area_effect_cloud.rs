use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::{
    entity::{Entity, EntityBase},
    server::Server,
};
use pumpkin_data::effect::StatusEffect;
use pumpkin_util::math::boundingbox::BoundingBox;
use pumpkin_util::math::vector3::Vector3;

type EffectEntry = (&'static StatusEffect, i32, u8, bool, bool, bool);
use pumpkin_data::item_stack::ItemStack;

#[derive(Clone)]
struct ParticleMeta {
    particle_id: pumpkin_protocol::codec::var_int::VarInt,
    data: Box<[u8]>,
}

impl pumpkin_protocol::java::client::play::MetadataSerializer for ParticleMeta {
    fn write_metadata(
        &self,
        writer: &mut impl std::io::Write,
        _version: &pumpkin_util::version::JavaMinecraftVersion,
    ) -> Result<(), pumpkin_protocol::ser::WritingError> {
        use pumpkin_protocol::ser::NetworkWriteExt;
        writer.write_var_int(&self.particle_id)?;
        writer.write_slice(&self.data)
    }
}

/// Vanilla `AreaEffectCloud.setRadius`.
const fn clamp_radius(radius: f32) -> f32 {
    radius.clamp(0.0, 32.0)
}

/// The effect cloud entity that is spawned where a lingering potion lands.
pub struct AreaEffectCloudEntity {
    pub entity: Entity,
    /// Stored potion item stack (may be empty) to read effects from.
    pub item_stack: Mutex<ItemStack>,
    /// Active potion effects as tuples: (`StatusEffect`, `duration_ticks`, `amplifier`, `ambient`, `show_particles`, `show_icon`)
    pub effects: Mutex<Vec<EffectEntry>>,
    pub radius: Mutex<f32>,
    pub duration: Mutex<i32>,
    pub age: Mutex<i32>,
    /// ticks between reapplications to the same entity
    pub reapplication_delay: Mutex<i32>,
    /// map of `entity_id` -> ticks remaining until that entity can be affected again
    pub reapplication_map: Mutex<HashMap<i32, i32>>,
    /// linear radius change per tick
    pub radius_on_tick: Mutex<f32>,
    /// radius change when an entity is affected
    pub radius_on_use: Mutex<f32>,
    /// duration change (ticks) when an entity is affected
    pub duration_on_use: Mutex<i32>,
    /// ticks to wait before the cloud becomes active and applies effects (grace period)
    pub wait_time: Mutex<i32>,
}

impl AreaEffectCloudEntity {
    #[allow(clippy::new_ret_no_self)]
    pub fn new(entity: Entity) -> Arc<dyn EntityBase> {
        entity
            .no_physics
            .store(true, std::sync::atomic::Ordering::Relaxed);
        let cloud = Self {
            entity,
            item_stack: Mutex::new(ItemStack::new(0, &pumpkin_data::item::Item::GLASS_BOTTLE)),
            effects: Mutex::new(Vec::new()),
            radius: Mutex::new(3.0),
            duration: Mutex::new(600), // default for lingering potions
            age: Mutex::new(0),
            reapplication_delay: Mutex::new(20),
            reapplication_map: Mutex::new(HashMap::new()),
            radius_on_tick: Mutex::new(-3.0 / 600.0), // default for lingering potions
            radius_on_use: Mutex::new(0.0),
            duration_on_use: Mutex::new(0),
            wait_time: Mutex::new(20),
        };

        Arc::new(cloud)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create(
        entity: Entity,
        item_stack: ItemStack,
        effects_in: Vec<EffectEntry>,
        duration_in: i32,
        radius_in: f32,
        reapplication_delay_in: i32,
        wait_time_in: i32,
        radius_on_use_in: f32,
        duration_on_use_in: i32,
    ) -> Arc<dyn EntityBase> {
        entity
            .no_physics
            .store(true, std::sync::atomic::Ordering::Relaxed);
        let cloud = Self {
            entity,
            item_stack: Mutex::new(item_stack),
            effects: Mutex::new(effects_in),
            radius: Mutex::new(clamp_radius(radius_in)),
            duration: Mutex::new(duration_in),
            age: Mutex::new(0),
            reapplication_delay: Mutex::new(reapplication_delay_in),
            reapplication_map: Mutex::new(HashMap::new()),
            radius_on_tick: Mutex::new(-radius_in / (duration_in as f32).max(1.0)),
            radius_on_use: Mutex::new(radius_on_use_in),
            duration_on_use: Mutex::new(duration_on_use_in),
            wait_time: Mutex::new(wait_time_in),
        };

        Arc::new(cloud)
    }
}

impl EntityBase for AreaEffectCloudEntity {
    fn do_water_splash_effect(&self, _caller: &dyn EntityBase) {}

    fn init_data_tracker(&self) {
        // Send initial radius and particle (color) so clients render correctly
        let radius = *self
            .radius
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        // Compute particle color
        let stack = self
            .item_stack
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let effects = self
            .effects
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();

        // Use ARGB format
        let mut color: i32 = (0xFFi32 << 24) | 0x385dc6; // default water-like color

        if let Some(pc) =
            stack.get_data_component::<pumpkin_data::data_component_impl::PotionContentsImpl>()
        {
            if let Some(c) = pc.custom_color {
                color = c | (0xFFi32 << 24);
            } else if !effects.is_empty() {
                let mut r_sum = 0.0f32;
                let mut g_sum = 0.0f32;
                let mut b_sum = 0.0f32;
                let count = effects.len() as f32;
                for (eff, _, _, _, _, _) in &effects {
                    let c = eff.color;
                    r_sum += ((c >> 16) & 0xFF) as f32;
                    g_sum += ((c >> 8) & 0xFF) as f32;
                    b_sum += (c & 0xFF) as f32;
                }
                let r = (r_sum / count) as i32;
                let g = (g_sum / count) as i32;
                let b = (b_sum / count) as i32;
                color = (0xFFi32 << 24) | (r << 16) | (g << 8) | b;
            }
        } else if !effects.is_empty() {
            let mut r_sum = 0.0f32;
            let mut g_sum = 0.0f32;
            let mut b_sum = 0.0f32;
            let count = effects.len() as f32;
            for (eff, _, _, _, _, _) in &effects {
                let c = eff.color;
                r_sum += ((c >> 16) & 0xFF) as f32;
                g_sum += ((c >> 8) & 0xFF) as f32;
                b_sum += (c & 0xFF) as f32;
            }
            let r = (r_sum / count) as i32;
            let g = (g_sum / count) as i32;
            let b = (b_sum / count) as i32;
            color = (0xFFi32 << 24) | (r << 16) | (g << 8) | b;
        }

        // Build raw particle option bytes for ENTITY_EFFECT
        let data_bytes = color.to_be_bytes();

        let meta = ParticleMeta {
            particle_id: pumpkin_protocol::codec::var_int::VarInt(
                pumpkin_data::particle::Particle::EntityEffect as i32,
            ),
            data: Box::new(data_bytes),
        };

        self.entity.set_synced_data(
            pumpkin_data::tracked_data::area_effect_cloud::PARTICLE,
            meta,
        );

        self.entity.set_synced_data(
            pumpkin_data::tracked_data::area_effect_cloud::RADIUS,
            radius,
        );

        // Initial waiting flag
        let wait_time = *self
            .wait_time
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let is_waiting = 0 < wait_time;
        self.entity.set_synced_data(
            pumpkin_data::tracked_data::area_effect_cloud::WAITING,
            is_waiting,
        );
    }

    /// Vanilla `AreaEffectCloud.serverTick`: expiry `tickCount - waitTime >= duration`, nothing while waiting,
    /// `radiusPerTick` shrink (gone below 0.5), and every 5th tick the victims map expires and living entities
    /// inside the (horizontal) radius get the effects, then the victim is blocked for `reapplicationDelay` ticks.
    #[allow(clippy::too_many_lines)]
    fn tick(&self, _caller: &dyn EntityBase, _server: &Server) {
        fn get<T: Copy>(slot: &Mutex<T>) -> T {
            *slot
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
        }
        let age = {
            let mut age = self
                .age
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            *age += 1;
            *age
        };
        let wait_time = get(&self.wait_time);
        let duration = get(&self.duration);
        if duration != -1 && age - wait_time >= duration {
            self.entity.remove();
            return;
        }

        let waiting = age < wait_time;
        if age == 1 || age == wait_time {
            self.entity.set_synced_data(
                pumpkin_data::tracked_data::area_effect_cloud::WAITING,
                waiting,
            );
        }
        if waiting {
            return;
        }

        let mut radius = get(&self.radius);
        let per_tick = get(&self.radius_on_tick);
        if per_tick != 0.0 {
            radius = clamp_radius(radius + per_tick);
            if radius < 0.5 {
                self.entity.remove();
                return;
            }
            *self
                .radius
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = radius;
            self.entity.set_synced_data(
                pumpkin_data::tracked_data::area_effect_cloud::RADIUS,
                radius,
            );
        }

        if age % 5 != 0 {
            return;
        }

        // victims whose reapplication time passed
        self.reapplication_map
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .retain(|_, until| *until > age);

        let effects = self
            .effects
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        if effects.is_empty() {
            self.reapplication_map
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clear();
            return;
        }
        // `potionDurationScale` (0.25 for a lingering potion's contents, 1 otherwise), min duration 1
        let duration_scale = self
            .item_stack
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get_data_component::<pumpkin_data::data_component_impl::PotionDurationScaleImpl>()
            .map_or(1.0, |c| c.scale);
        let scaled: Vec<EffectEntry> = effects
            .into_iter()
            .map(|(eff, dur, amp, ambient, particles, icon)| {
                let dur = if dur == -1 {
                    -1
                } else {
                    ((dur as f32 * duration_scale) as i32).max(1)
                };
                (eff, dur, amp, ambient, particles, icon)
            })
            .collect();

        let pos = self.entity.pos.load();
        let r = f64::from(radius);
        // the cloud's bounding box: 2r wide, 0.5 tall
        let aabb = BoundingBox::new(
            Vector3::new(pos.x - r, pos.y, pos.z - r),
            Vector3::new(pos.x + r, pos.y + 0.5, pos.z + r),
        );
        let world = self.entity.world.load();
        let mut candidates = world.get_entities_at_box(&aabb);
        for p in world.get_players_at_box(&aabb) {
            candidates.push(p as Arc<dyn EntityBase>);
        }

        let reapplication_delay = get(&self.reapplication_delay);
        let radius_on_use = get(&self.radius_on_use);
        let duration_on_use = get(&self.duration_on_use);
        let mut duration = duration;
        for cand in candidates {
            let ent_id = cand.get_entity().entity_id;
            if ent_id == self.entity.entity_id {
                continue;
            }
            let Some(living) = cand.get_living_entity() else {
                continue;
            };
            if self
                .reapplication_map
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .contains_key(&ent_id)
            {
                continue;
            }
            // vanilla `noneMatch(canBeAffected)`
            if !scaled
                .iter()
                .any(|(eff, dur, amp, ambient, particles, icon)| {
                    living.can_be_affected(&pumpkin_data::potion::Effect {
                        effect_type: eff,
                        duration: *dur,
                        amplifier: *amp,
                        ambient: *ambient,
                        show_particles: *particles,
                        show_icon: *icon,
                        blend: false,
                    })
                })
            {
                continue;
            }
            let pe = cand.get_entity().pos.load();
            let dx = pe.x - pos.x;
            let dz = pe.z - pos.z;
            if dx * dx + dz * dz > f64::from(radius * radius) {
                continue;
            }
            self.reapplication_map
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .insert(ent_id, age + reapplication_delay);

            for (eff, dur, amp, ambient, particles, icon) in &scaled {
                // vanilla: instant effects at scale 0.5, the others are added as a copy
                if !living.apply_instant_effect(
                    eff,
                    *amp,
                    Some(0.5),
                    Some(crate::entity::living::EffectSource {
                        direct: self,
                        owner: None,
                    }),
                ) {
                    living.add_effect(pumpkin_data::potion::Effect {
                        effect_type: eff,
                        duration: *dur,
                        amplifier: *amp,
                        ambient: *ambient,
                        show_particles: *particles,
                        show_icon: *icon,
                        blend: false,
                    });
                }
            }

            if radius_on_use != 0.0 {
                radius = clamp_radius(radius + radius_on_use);
                if radius < 0.5 {
                    self.entity.remove();
                    return;
                }
                *self
                    .radius
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = radius;
                self.entity.set_synced_data(
                    pumpkin_data::tracked_data::area_effect_cloud::RADIUS,
                    radius,
                );
            }
            if duration_on_use != 0 && duration != -1 {
                duration += duration_on_use;
                *self
                    .duration
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = duration;
                if duration <= 0 {
                    self.entity.remove();
                    return;
                }
            }
        }
    }

    /// Vanilla `AreaEffectCloud.readAdditionalSaveData`: `Age`, `Duration`, `WaitTime`, `ReapplicationDelay`,
    /// `DurationOnUse`, `RadiusOnUse`, `RadiusPerTick`, `Radius` and the `potion_contents` compound.
    fn read_custom_nbt(&self, nbt: &pumpkin_nbt::compound::NbtCompound) {
        fn set<T>(slot: &Mutex<T>, value: T) {
            *slot
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = value;
        }
        if let Some(v) = nbt.get_int("Age") {
            set(&self.age, v);
        }
        if let Some(v) = nbt.get_int("Duration") {
            set(&self.duration, v);
        }
        if let Some(v) = nbt.get_int("WaitTime") {
            set(&self.wait_time, v);
        }
        if let Some(v) = nbt.get_int("ReapplicationDelay") {
            set(&self.reapplication_delay, v);
        }
        if let Some(v) = nbt.get_int("DurationOnUse") {
            set(&self.duration_on_use, v);
        }
        if let Some(v) = nbt.get_float("RadiusOnUse") {
            set(&self.radius_on_use, v);
        }
        if let Some(v) = nbt.get_float("RadiusPerTick") {
            set(&self.radius_on_tick, v);
        }
        if let Some(v) = nbt.get_float("Radius").map(clamp_radius) {
            set(&self.radius, v);
            self.entity
                .set_synced_data(pumpkin_data::tracked_data::area_effect_cloud::RADIUS, v);
        }
        if let Some(tag) = nbt.get("potion_contents")
            && let Some(contents) =
                pumpkin_data::data_component_impl::PotionContentsImpl::read_data(tag)
        {
            let mut stack = ItemStack::new(1, &pumpkin_data::item::Item::POTION);
            stack.set_data_component(contents);
            set(
                &self.effects,
                crate::item::potion::PotionContents::read_potion_effects(&stack),
            );
            set(&self.item_stack, stack);
        }
    }

    fn write_custom_nbt(&self, nbt: &mut pumpkin_nbt::compound::NbtCompound) {
        fn get<T: Copy>(slot: &Mutex<T>) -> T {
            *slot
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
        }
        nbt.put_int("Age", get(&self.age));
        nbt.put_int("Duration", get(&self.duration));
        nbt.put_int("WaitTime", get(&self.wait_time));
        nbt.put_int("ReapplicationDelay", get(&self.reapplication_delay));
        nbt.put_int("DurationOnUse", get(&self.duration_on_use));
        nbt.put_float("RadiusOnUse", get(&self.radius_on_use));
        nbt.put_float("RadiusPerTick", get(&self.radius_on_tick));
        nbt.put_float("Radius", get(&self.radius));
        let effects = self
            .effects
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !effects.is_empty() {
            let list = effects
                .iter()
                .map(|(effect, duration, amplifier, ambient, particles, icon)| {
                    let mut tag = pumpkin_nbt::compound::NbtCompound::new();
                    tag.put_string("id", effect.minecraft_name.to_string());
                    tag.put_int("amplifier", i32::from(*amplifier));
                    tag.put_int("duration", *duration);
                    tag.put_bool("ambient", *ambient);
                    tag.put_bool("show_particles", *particles);
                    tag.put_bool("show_icon", *icon);
                    pumpkin_nbt::tag::NbtTag::Compound(tag)
                })
                .collect();
            let mut contents = pumpkin_nbt::compound::NbtCompound::new();
            contents.put_list("custom_effects", list);
            nbt.put_compound("potion_contents", contents);
        }
    }

    fn get_entity(&self) -> &Entity {
        &self.entity
    }

    fn get_living_entity(&self) -> Option<&crate::entity::living::LivingEntity> {
        None
    }

    fn cast_any(&self) -> &dyn std::any::Any {
        self
    }
}
