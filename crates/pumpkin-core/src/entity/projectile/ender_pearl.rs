use crate::entity::mob::spawn::{EntitySpawnReason, finalize_spawn};
use crate::entity::projectile::owner::ProjectileOwner;
use pumpkin_util::math::vector2::Vector2;
use pumpkin_world::chunk_system::ChunkLoading;
use pumpkin_world::level::Level;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use crate::entity::projectile::ProjectileHit;
use crate::{
    entity::{
        Entity, EntityBase, EntityType, mob::endermite::EndermiteEntity,
        projectile::ThrownItemEntity,
    },
    server::Server,
    world::World,
};
use pumpkin_data::damage::DamageType;
use pumpkin_data::entity::EntityPose;
use pumpkin_data::particle::Particle;
use pumpkin_data::sound::{Sound, SoundCategory};
use pumpkin_util::math::vector3::Vector3;

const GRAVITY: f64 = 0.03;
const PARTICLE_COUNT: i32 = 32;
const ENDERMITE_SPAWN_CHANCE: f32 = 0.05;
/// Vanilla `TicketType.ENDER_PEARL` timeout (ticks); `ServerPlayer.registerAndUpdateEnderPearlTicket` returns `timeout - 1`.
const PEARL_TICKET_TIMEOUT: i64 = 40;
/// Vanilla `placeEnderPearlTicket`: `addTicketWithRadius(ENDER_PEARL, chunk, 2)`.
const PEARL_TICKET_RADIUS: u8 = 2;

/// A radius 2 chunk ticket of a flying pearl (vanilla `ENDER_PEARL` ticket, 40 ticks). Released with the pearl.
struct PearlTicket {
    world: Arc<World>,
    level: Arc<Level>,
    pos: Vector2<i32>,
    level_value: i8,
    placed_at: i64,
}

impl Drop for PearlTicket {
    fn drop(&mut self) {
        let mut loading = self
            .level
            .chunk_loading
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        loading.remove_ticket(self.pos, self.level_value);
        loading.send_change();
        drop(loading);
        self.world
            .remove_entity_ticket_area(self.pos, i32::from(PEARL_TICKET_RADIUS));
    }
}

pub struct EnderPearlEntity {
    pub thrown: ThrownItemEntity,
    /// Vanilla `ThrownEnderpearl.ticketTimer`.
    ticket_timer: AtomicI64,
    /// Ticks this pearl has run, the clock of the ticket timeouts.
    ticks: AtomicI64,
    tickets: Mutex<Vec<PearlTicket>>,
    /// Set once the owning player tracks this pearl: it is then saved in the player data
    /// (vanilla `ServerPlayer.saveEnderPearls`), not in the entity chunk.
    saved_with_player: AtomicBool,
}

impl EnderPearlEntity {
    pub const fn new(entity: Entity) -> Self {
        // vanilla constructs the entity with zero motion (a summoned one only falls)

        let thrown = ThrownItemEntity {
            entity,
            owner: ProjectileOwner::none(),
            collides_with_projectiles: false,
            has_hit: AtomicBool::new(false),
            gravity: GRAVITY,
        };

        Self::with_thrown(thrown)
    }

    const fn with_thrown(thrown: ThrownItemEntity) -> Self {
        Self {
            thrown,
            ticket_timer: AtomicI64::new(0),
            ticks: AtomicI64::new(0),
            tickets: Mutex::new(Vec::new()),
            saved_with_player: AtomicBool::new(false),
        }
    }

    #[must_use]
    pub fn is_saved_with_player(&self) -> bool {
        self.saved_with_player.load(Ordering::Relaxed)
    }

    /// Vanilla `ThrownEnderpearl.tick` (end): a pearl owned by a player keeps the chunks around it loaded. A ticket is
    /// (re)placed when the timer ran out or the pearl entered another chunk, so a pearl flying through unloaded
    /// chunks, or whose owner went away, keeps flying (`ServerPlayer.registerAndUpdateEnderPearlTicket`).
    fn update_chunk_tickets(&self, chunk_before: Vector2<i32>) {
        let entity = self.get_entity();
        let now = self.ticks.fetch_add(1, Ordering::Relaxed) + 1;
        // expired tickets (vanilla purges them after the 40 tick timeout)
        self.tickets
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|t| now - t.placed_at < PEARL_TICKET_TIMEOUT);
        if entity.is_removed() {
            return;
        }
        let timer = self.ticket_timer.fetch_sub(1, Ordering::Relaxed) - 1;
        let chunk_now = entity.chunk_pos.load();
        if timer > 0 && chunk_now == chunk_before {
            return;
        }
        let Some(owner) = self.get_owner_entity() else {
            return;
        };
        let Some(player) = owner.get_player() else {
            return;
        };
        if let Some(pearl) = entity.world.load().get_entity_by_id(entity.entity_id) {
            player.register_ender_pearl(&pearl);
            self.saved_with_player.store(true, Ordering::Relaxed);
        }
        self.place_ticket(chunk_now, now);
    }

    /// A pearl restored at login: tracked by its owner again and its chunks ticketed at once
    /// (vanilla `ServerPlayer.loadAndSpawnEnderPearl`).
    pub fn restore_for(&self, player: &crate::entity::player::Player, pearl: &Arc<dyn EntityBase>) {
        player.register_ender_pearl(pearl);
        self.saved_with_player.store(true, Ordering::Relaxed);
        self.place_ticket(
            self.get_entity().chunk_pos.load(),
            self.ticks.load(Ordering::Relaxed),
        );
    }

    fn place_ticket(&self, chunk_now: Vector2<i32>, now: i64) {
        let world = self.get_entity().world.load_full();
        let level = world.level.clone();
        let level_value = ChunkLoading::get_level_from_simulation_distance(PEARL_TICKET_RADIUS);
        {
            let mut loading = level
                .chunk_loading
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            loading.add_ticket(chunk_now, level_value);
            loading.send_change();
        };
        // the ring of radius 2 around the pearl keeps ticking entities (vanilla ticket level 31 - 2)
        world.add_entity_ticket_area(chunk_now, i32::from(PEARL_TICKET_RADIUS));
        self.tickets
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(PearlTicket {
                world,
                level,
                pos: chunk_now,
                level_value,
                placed_at: now,
            });
        self.ticket_timer
            .store(PEARL_TICKET_TIMEOUT - 1, Ordering::Relaxed);
    }

    pub fn new_shot(entity: Entity, shooter: &Entity) -> Self {
        let thrown = ThrownItemEntity::new(entity, shooter, GRAVITY);
        thrown.entity.set_velocity(Vector3::new(0.0, 0.1, 0.0));
        Self::with_thrown(thrown)
    }
}

impl EntityBase for EnderPearlEntity {
    fn get_projectile_owner(&self) -> Option<&ProjectileOwner> {
        Some(&self.thrown.owner)
    }

    fn write_custom_nbt(&self, nbt: &mut pumpkin_nbt::compound::NbtCompound) {
        crate::entity::projectile::write_item_key(
            nbt,
            &pumpkin_data::item_stack::ItemStack::new(1, &pumpkin_data::item::Item::ENDER_PEARL),
        );
    }

    fn tick(&self, caller: &dyn EntityBase, _server: &Server) {
        // vanilla `Entity.baseTick` counts the portal cooldown down for every entity
        self.get_entity().tick_portal_cooldown();
        // Vanilla `ThrownEnderpearl.tick`: the pearls of a dead player vanish (`ender_pearls_vanish_on_death`).
        let world = self.get_entity().world.load();
        if self
            .thrown
            .owner
            .get_player(&world)
            .is_some_and(|player| player.living_entity.health.load() <= 0.0)
            && world
                .level_info
                .load()
                .game_rules
                .ender_pearls_vanish_on_death
        {
            self.get_entity().remove();
            return;
        }
        let chunk_before = self.get_entity().chunk_pos.load();
        self.thrown.process_tick(caller);
        self.update_chunk_tickets(chunk_before);
    }

    fn get_entity(&self) -> &Entity {
        self.thrown.get_entity()
    }

    fn get_living_entity(&self) -> Option<&crate::entity::living::LivingEntity> {
        None
    }
    fn cast_any(&self) -> &dyn std::any::Any {
        self
    }

    fn on_hit(&self, hit: ProjectileHit) {
        let entity = self.get_entity();
        let world = entity.world.load();

        let attacker = self.get_owner_entity();

        // Spawn portal particles at hit position
        let hit_pos = hit.hit_pos();
        for _ in 0..PARTICLE_COUNT {
            let offset = Vector3::new(
                rand::random::<f32>() as f64 - 0.5,
                rand::random::<f32>() as f64 * 2.0,
                rand::random::<f32>() as f64 - 0.5,
            );
            let speed = Vector3::new(
                rand::random::<f64>() - 0.5,
                0.0,
                rand::random::<f64>() - 0.5,
            );

            world.spawn_particle(
                hit_pos.add(&offset),
                Vector3::new(speed.x as f32, speed.y as f32, speed.z as f32),
                1.0,
                1,
                Particle::Portal,
            );
        }

        let teleport_pos = entity.last_pos.load();

        // Like vanilla, a zero hit from the pearl, credited to its thrower if any.
        if let ProjectileHit::Entity {
            entity: hit_entity,
            hit_pos,
            ..
        } = &hit
        {
            hit_entity.damage_with_context(
                &**hit_entity,
                0.0,
                DamageType::THROWN,
                Some(*hit_pos),
                Some(self),
                attacker.as_deref(),
            );
        }

        if let Some(owner) = attacker
            && owner.get_entity().is_alive()
            && owner.get_living_entity().is_none_or(|living| {
                living.health.load() > 0.0 && owner.get_entity().pose.load() != EntityPose::Sleeping
            })
        {
            let is_player = owner.get_player().is_some();
            if is_player {
                let should_spawn_endermite = rand::random::<f32>() < ENDERMITE_SPAWN_CHANCE;
                if world.should_spawn_monsters() && should_spawn_endermite {
                    let entity = Entity::new(
                        world.clone(),
                        owner.get_entity().pos.load(),
                        &EntityType::ENDERMITE,
                    );
                    entity.set_rotation(
                        owner.get_entity().yaw.load(),
                        owner.get_entity().pitch.load(),
                    );
                    let endermite = EndermiteEntity::new(entity);
                    finalize_spawn(
                        &(endermite.clone() as std::sync::Arc<dyn EntityBase>),
                        &world,
                        EntitySpawnReason::Triggered,
                        None,
                    );
                    world.spawn_entity(endermite);
                }
            }

            // Vanilla `ThrownEnderpearl.onHit`: the transition keeps the rotation (`Relative.ROTATION`), so the
            // position packet carries the YRot/XRot relative flags.
            if let Some(player) = owner.get_player() {
                *player
                    .pending_teleport_relatives
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(vec![
                    pumpkin_protocol::PositionFlag::YRot,
                    pumpkin_protocol::PositionFlag::XRot,
                ]);
            }
            // In vanilla, teleport handles everything including sound
            owner.teleport(
                teleport_pos,
                Some(owner.get_entity().yaw.load()),
                Some(owner.get_entity().pitch.load()),
                world.clone(),
            );

            // Play teleport sound at new position
            world.play_sound(
                Sound::EntityPlayerTeleport,
                SoundCategory::Players,
                &teleport_pos,
            );

            if let Some(living) = owner.get_living_entity() {
                living.fall_distance.store(0.0);
                living.reset_current_impulse_context();
            }
            if is_player {
                owner.damage(
                    owner.as_ref(),
                    5.0,
                    pumpkin_data::damage::DamageType::ENDER_PEARL,
                );
            }
        }

        // vanilla `ThrownEnderpearl.onHit` broadcasts no entity event
    }
}
