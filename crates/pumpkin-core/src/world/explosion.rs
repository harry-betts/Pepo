use std::sync::Arc;

use pumpkin_data::{
    Block, BlockState, BlockStateId,
    damage::DamageType,
    entity::EntityType,
    game_event::GameEvent,
    item_stack::ItemStack,
    particle::Particle,
    sound::Sound,
    tag::{Tag, Taggable},
};
use pumpkin_protocol::java::client::play::CAddEntityMotion;
use pumpkin_util::math::{boundingbox::BoundingBox, position::BlockPos, vector3::Vector3};
use pumpkin_util::random::RandomImpl;
use pumpkin_util::version::JavaMinecraftVersion;
use pumpkin_world::chunk::ChunkData;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::{
    block::{ExplodeArgs, block_loot_stacks},
    entity::{Entity, EntityBase},
    world::loot::LootContextParameters,
};

use super::{BlockFlags, World, world_random};

/// Defines the type of explosion interaction with the world.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExplosionInteraction {
    None,
    Block,
    Mob,
    Tnt,
    Trigger,
}

/// Defines how an explosion interacts with blocks in the world.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockInteraction {
    /// Keeps blocks intact (no block damage, no drops).
    Keep,
    /// Destroys blocks and drops 100% of items without decay.
    Destroy,
    /// Destroys blocks and applies loot decay based on explosion radius.
    DestroyWithDecay,
    /// Triggers block effects without destroying them.
    TriggerBlock,
}

/// Defines how damage and block destruction are calculated for an explosion.
pub trait ExplosionDamageCalculator: Send + Sync {
    /// Returns the block's explosion resistance. If None, the block is treated as air/empty.
    fn get_block_explosion_resistance(
        &self,
        _explosion: &Explosion,
        _world: &World,
        _pos: &BlockPos,
        block: &Block,
        fluid: &pumpkin_data::fluid::FluidState,
    ) -> Option<f32> {
        if block.default_state.is_air() && fluid.is_empty {
            None
        } else {
            Some(fluid.blast_resistance.max(block.blast_resistance))
        }
    }

    /// Returns whether this block should be destroyed / affected by the explosion.
    fn should_block_explode(
        &self,
        _explosion: &Explosion,
        _world: &World,
        _pos: &BlockPos,
        _block: &Block,
        _power: f32,
    ) -> bool {
        true
    }

    /// Returns whether the entity should take damage from the explosion.
    fn should_damage_entity(&self, _explosion: &Explosion, _entity: &dyn EntityBase) -> bool {
        true
    }

    /// Returns knockback multiplier for the given entity (default 1.0).
    fn get_knockback_multiplier(&self, _entity: &dyn EntityBase) -> f32 {
        1.0
    }

    /// Calculates the damage amount to deal to the entity given the exposure.
    #[expect(clippy::manual_midpoint, reason = "the rounding must match vanilla's")]
    fn get_entity_damage_amount(
        &self,
        explosion: &Explosion,
        entity: &dyn EntityBase,
        exposure: f32,
    ) -> f32 {
        // vanilla `ExplosionDamageCalculator.getEntityDamageAmount`
        let diameter = explosion.power * 2.0;
        let distance = (entity
            .get_entity()
            .pos
            .load()
            .squared_distance_to_vec(&explosion.pos))
        .sqrt()
            / f64::from(diameter);
        let impact = (1.0 - distance) * f64::from(exposure);
        ((impact * impact + impact) / 2.0 * 7.0 * f64::from(diameter) + 1.0) as f32
    }
}

/// Default explosion damage calculator implementing vanilla standard explosion rules.
pub struct DefaultExplosionDamageCalculator;

impl ExplosionDamageCalculator for DefaultExplosionDamageCalculator {}

/// A configurable explosion damage calculator (e.g. for wind charges, mace wind bursts).
pub struct SimpleExplosionDamageCalculator {
    pub explodes_blocks: bool,
    pub damages_entities: bool,
    pub knockback_multiplier: Option<f32>,
    pub immune_blocks: Option<&'static Tag>,
}

impl SimpleExplosionDamageCalculator {
    #[must_use]
    pub const fn new(
        explodes_blocks: bool,
        damages_entities: bool,
        knockback_multiplier: Option<f32>,
        immune_blocks: Option<&'static Tag>,
    ) -> Self {
        Self {
            explodes_blocks,
            damages_entities,
            knockback_multiplier,
            immune_blocks,
        }
    }
}

impl ExplosionDamageCalculator for SimpleExplosionDamageCalculator {
    fn get_block_explosion_resistance(
        &self,
        _explosion: &Explosion,
        _world: &World,
        _pos: &BlockPos,
        block: &Block,
        fluid: &pumpkin_data::fluid::FluidState,
    ) -> Option<f32> {
        if let Some(immune_tag) = self.immune_blocks {
            return block.has_tag(immune_tag).then_some(3_600_000.0);
        }
        if block.default_state.is_air() && fluid.is_empty {
            None
        } else {
            Some(fluid.blast_resistance.max(block.blast_resistance))
        }
    }

    fn should_block_explode(
        &self,
        _explosion: &Explosion,
        _world: &World,
        _pos: &BlockPos,
        _block: &Block,
        _power: f32,
    ) -> bool {
        self.explodes_blocks
    }

    fn should_damage_entity(&self, _explosion: &Explosion, _entity: &dyn EntityBase) -> bool {
        self.damages_entities
    }

    fn get_knockback_multiplier(&self, _entity: &dyn EntityBase) -> f32 {
        self.knockback_multiplier.unwrap_or(1.0)
    }
}

pub struct Explosion {
    power: f32,
    pos: Vector3<f64>,
    block_interaction: BlockInteraction,
    damage_calculator: Option<Arc<dyn ExplosionDamageCalculator>>,
    preserve_rails: bool,
    source_entity_id: Option<i32>,
    /// The exploding entity itself, kept because it may already be removed from the world (primed TNT).
    direct_source: Option<Arc<dyn EntityBase>>,
    /// Vanilla `getIndirectSourceEntity` when it is not the source itself (a primed TNT's owner).
    owner: Option<Arc<dyn EntityBase>>,
    damage_type: DamageType,
    small_particle: Particle,
    large_particle: Particle,
    sound: Sound,
    from_wind_charge: bool,
    /// The source is a breeze's wind charge.
    from_breeze_charge: bool,
    /// Vanilla `fire`: ghast/fire charge style explosions that set air above solid blocks alight.
    fire: bool,
    /// The (indirect) source is a mob (vehicles ignore mob explosions without mob griefing).
    mob_source: bool,
    /// The direct source entity is in water (block attached entities ignore it).
    source_in_water: bool,
}

impl Explosion {
    #[must_use]
    pub const fn new(power: f32, pos: Vector3<f64>, block_interaction: BlockInteraction) -> Self {
        Self {
            power,
            pos,
            block_interaction,
            damage_calculator: None,
            preserve_rails: false,
            source_entity_id: None,
            direct_source: None,
            owner: None,
            damage_type: DamageType::EXPLOSION,
            small_particle: Particle::Explosion,
            large_particle: Particle::ExplosionEmitter,
            sound: Sound::EntityGenericExplode,
            from_wind_charge: false,
            from_breeze_charge: false,
            fire: false,
            mob_source: false,
            source_in_water: false,
        }
    }

    #[must_use]
    pub const fn with_fire(mut self, fire: bool) -> Self {
        self.fire = fire;
        self
    }

    #[must_use]
    pub const fn from_mob(mut self) -> Self {
        self.mob_source = true;
        self
    }

    #[must_use]
    pub const fn with_source_in_water(mut self, in_water: bool) -> Self {
        self.source_in_water = in_water;
        self
    }

    #[must_use]
    pub fn with_damage_calculator(
        mut self,
        calculator: Arc<dyn ExplosionDamageCalculator>,
    ) -> Self {
        self.damage_calculator = Some(calculator);
        self
    }

    #[must_use]
    pub const fn preserving_rails(mut self) -> Self {
        self.preserve_rails = true;
        self
    }

    /// Vanilla sends `playSound = !(source != null && source.isSilent())` in the explode packet.
    #[must_use]
    pub fn plays_sound(&self) -> bool {
        self.direct_source
            .as_ref()
            .is_none_or(|source| !source.get_entity().is_silent())
    }

    #[must_use]
    pub fn with_direct_source(mut self, source: Arc<dyn EntityBase>) -> Self {
        self.source_entity_id = Some(source.get_entity().entity_id);
        self.direct_source = Some(source);
        self
    }

    #[must_use]
    pub fn with_owner(mut self, owner: Arc<dyn EntityBase>) -> Self {
        self.mob_source = owner.get_mob().is_some();
        self.owner = Some(owner);
        self
    }

    /// Vanilla `Explosion.getIndirectSourceEntity`.
    fn indirect_source(&self) -> Option<&Arc<dyn EntityBase>> {
        self.owner
            .as_ref()
            .or_else(|| self.direct_source.as_ref().filter(|_| self.mob_source))
    }

    #[must_use]
    pub const fn with_source_entity_id(mut self, source_entity_id: i32) -> Self {
        self.source_entity_id = Some(source_entity_id);
        self
    }

    #[must_use]
    pub const fn with_damage_type(mut self, damage_type: DamageType) -> Self {
        self.damage_type = damage_type;
        self
    }

    #[must_use]
    pub const fn with_particles_and_sound(
        mut self,
        small_particle: Particle,
        large_particle: Particle,
        sound: Sound,
    ) -> Self {
        self.small_particle = small_particle;
        self.large_particle = large_particle;
        self.sound = sound;
        self
    }

    #[must_use]
    pub const fn from_wind_charge(mut self) -> Self {
        self.from_wind_charge = true;
        self
    }

    #[must_use]
    pub const fn from_breeze_charge(mut self) -> Self {
        self.from_breeze_charge = true;
        self
    }

    /// Mirrors `ServerExplosion.isSmall`.
    #[must_use]
    pub const fn is_small(&self) -> bool {
        self.power < 2.0 || matches!(self.block_interaction, BlockInteraction::Keep)
    }

    #[must_use]
    pub const fn particle(&self) -> Particle {
        if self.is_small() {
            self.small_particle
        } else {
            self.large_particle
        }
    }

    #[must_use]
    pub const fn sound(&self) -> Sound {
        self.sound
    }

    fn protects_rail(&self, world: &World, pos: &BlockPos, block: &Block) -> bool {
        self.preserve_rails && (Self::is_rail(block) || Self::is_rail(world.get_block(&pos.up())))
    }

    fn is_rail(block: &Block) -> bool {
        block.id == Block::RAIL.id
            || block.id == Block::POWERED_RAIL.id
            || block.id == Block::DETECTOR_RAIL.id
            || block.id == Block::ACTIVATOR_RAIL.id
    }

    /// Vanilla `ServerExplosion.interactsWithBlocks`.
    #[must_use]
    pub const fn interacts_with_blocks(&self) -> bool {
        !matches!(self.block_interaction, BlockInteraction::Keep)
    }

    /// Vanilla `ServerExplosion.shouldAffectBlocklikeEntities`: items, armor stands, frames, paintings and vehicles only
    /// take part when mob griefing allows it (or, without it, when the interaction destroys blocks).
    #[must_use]
    pub fn should_affect_blocklike_entities(&self, world: &World) -> bool {
        let mob_griefing = world.level_info.load().game_rules.mob_griefing;
        let not_wind_charge = !self.from_wind_charge && !self.from_breeze_charge;
        if mob_griefing {
            return not_wind_charge;
        }
        matches!(
            self.block_interaction,
            BlockInteraction::Destroy | BlockInteraction::DestroyWithDecay
        ) && not_wind_charge
    }

    /// Vanilla `Entity.ignoreExplosion` and its overrides (item, armor stand, block attached entities, vehicles).
    fn ignores_explosion(&self, world: &World, entity_base: &dyn EntityBase) -> bool {
        if entity_base.is_immune_to_explosion() {
            return true;
        }
        let entity = entity_base.get_entity();
        let name = entity.entity_type.resource_name;
        // vanilla `AbstractWindCharge.push` is a no-op: an explosion cannot move a flying wind charge
        if entity.entity_type == &EntityType::WIND_CHARGE
            || entity.entity_type == &EntityType::BREEZE_WIND_CHARGE
        {
            return true;
        }
        if entity.entity_type == &EntityType::ITEM {
            return !self.should_affect_blocklike_entities(world);
        }
        if entity.entity_type == &EntityType::ARMOR_STAND {
            return if self.should_affect_blocklike_entities(world) {
                entity.invisible.load(std::sync::atomic::Ordering::Relaxed)
            } else {
                true
            };
        }
        if entity.entity_type == &EntityType::ITEM_FRAME
            || entity.entity_type == &EntityType::GLOW_ITEM_FRAME
            || entity.entity_type == &EntityType::PAINTING
            || entity.entity_type == &EntityType::LEASH_KNOT
        {
            return self.source_in_water || !self.should_affect_blocklike_entities(world);
        }
        if name.ends_with("minecart") || name.ends_with("boat") || name.ends_with("raft") {
            return self.mob_source && !world.level_info.load().game_rules.mob_griefing;
        }
        false
    }

    /// Vanilla `ServerExplosion.calculateExplodedPositions`: one ray per edge cell of a 16x16x16 grid, each with its own
    /// `Level.random.nextFloat()` (in x, y, z loop order). Returns the positions in `java.util.HashSet` iteration order,
    /// which is what vanilla's `new ObjectArrayList(set)` (and the later shuffle) starts from.
    #[allow(clippy::too_many_lines)]
    fn calculate_exploded_positions(&self, world: &World) -> Vec<BlockPos> {
        // Each cell of the ray grid is (i / 15 * 2 - 1) in f32, widened to double (vanilla keeps them in float).
        const GRID: f32 = 15.0;
        // `0.3f` widened to double, as the step multiplier in vanilla.
        const STEP: f64 = 0.300_000_011_920_928_96;
        const ATTENUATION: f32 = 0.225_000_01;

        let mut seen: FxHashSet<BlockPos> = FxHashSet::default();
        let mut order: Vec<BlockPos> = Vec::new();

        let default_calc = DefaultExplosionDamageCalculator;
        let calc: &dyn ExplosionDamageCalculator = match &self.damage_calculator {
            Some(c) => c.as_ref(),
            None => &default_calc,
        };

        // One cached chunk (consecutive steps of a ray stay in the same chunk most of the time) plus a small map.
        let mut chunk_cache: FxHashMap<
            pumpkin_util::math::vector2::Vector2<i32>,
            Option<Arc<ChunkData>>,
        > = FxHashMap::default();

        // The ray stream is the world's `Level.random`; hold the lock for the whole scan (no other draws happen in it).
        let mut random = world.world_random();
        for x in 0..16 {
            for y in 0..16 {
                for z in 0..16 {
                    if x > 0 && x < 15 && y > 0 && y < 15 && z > 0 && z < 15 {
                        continue;
                    }

                    let mut dir_x = f64::from((x as f32) / GRID * 2.0 - 1.0);
                    let mut dir_y = f64::from((y as f32) / GRID * 2.0 - 1.0);
                    let mut dir_z = f64::from((z as f32) / GRID * 2.0 - 1.0);
                    let length = (dir_x * dir_x + dir_y * dir_y + dir_z * dir_z).sqrt();
                    dir_x /= length;
                    dir_y /= length;
                    dir_z /= length;

                    let mut h = self.power * (0.7 + random.random.next_f32() * 0.6);
                    let mut pos_x = self.pos.x;
                    let mut pos_y = self.pos.y;
                    let mut pos_z = self.pos.z;

                    while h > 0.0 {
                        let block_pos = BlockPos::floored(pos_x, pos_y, pos_z);
                        if !world.is_in_build_limit(block_pos) {
                            break;
                        }

                        let (chunk_pos, relative) = block_pos.chunk_and_chunk_relative_position();
                        let chunk_opt = chunk_cache.entry(chunk_pos).or_insert_with(|| {
                            world
                                .level
                                .read_chunk_sync(&chunk_pos, std::clone::Clone::clone)
                        });
                        let state_id = if let Some(chunk) = chunk_opt {
                            chunk
                                .section
                                .get_block_absolute_y(
                                    relative.x as usize,
                                    block_pos.0.y,
                                    relative.z as usize,
                                )
                                .unwrap_or(Block::AIR.default_state.id)
                        } else {
                            Block::AIR.default_state.id
                        };

                        let (block, _state) = BlockState::from_id_with_block(state_id);
                        // includes kelp, seagrass and bubble columns, which hold water without a `waterlogged` property
                        let fluid_state = &World::get_fluid_from_state_id(state_id).states[0];

                        // Air positions are collected too (vanilla only skips the resistance step for them): they
                        // count towards the shuffle, the HashSet layout and the packet's block count.
                        let protects_rail =
                            self.preserve_rails && self.protects_rail(world, &block_pos, block);
                        let resistance = if protects_rail {
                            Some(0.0)
                        } else {
                            calc.get_block_explosion_resistance(
                                self,
                                world,
                                &block_pos,
                                block,
                                fluid_state,
                            )
                        };
                        if let Some(resistance) = resistance {
                            h -= (resistance + 0.3) * 0.3;
                        }
                        if h > 0.0
                            && !protects_rail
                            && calc.should_block_explode(self, world, &block_pos, block, h)
                            && seen.insert(block_pos)
                        {
                            order.push(block_pos);
                        }

                        pos_x += dir_x * STEP;
                        pos_y += dir_y * STEP;
                        pos_z += dir_z * STEP;
                        h -= ATTENUATION;
                    }
                }
            }
        }
        drop(random);
        java_hash_set_order(order)
    }

    /// Vanilla `ServerExplosion.hurtEntities`.
    #[allow(clippy::too_many_lines)]
    fn hurt_entities(&self, world: &Arc<World>) -> Vec<(i32, Vector3<f64>)> {
        let mut hit_players = Vec::new();
        // Explosion is too small
        if self.power < 1.0e-5 {
            return hit_players;
        }

        let diameter = self.power * 2.0;
        let radius = f64::from(diameter);
        let min_x = (self.pos.x - radius - 1.0).floor() as i32;
        let max_x = (self.pos.x + radius + 1.0).floor() as i32;
        let min_y = (self.pos.y - radius - 1.0).floor() as i32;
        let max_y = (self.pos.y + radius + 1.0).floor() as i32;
        let min_z = (self.pos.z - radius - 1.0).floor() as i32;
        let max_z = (self.pos.z + radius + 1.0).floor() as i32;

        let search_box = BoundingBox::new(
            Vector3::new(f64::from(min_x), f64::from(min_y), f64::from(min_z)),
            Vector3::new(f64::from(max_x), f64::from(max_y), f64::from(max_z)),
        );
        let entities = world.get_all_at_box(&search_box);

        let default_calc = DefaultExplosionDamageCalculator;
        let calc: &dyn ExplosionDamageCalculator = match &self.damage_calculator {
            Some(c) => c.as_ref(),
            None => &default_calc,
        };

        for entity_base in entities {
            // `Level.getEntities(source, box)` skips spectators and the source itself.
            if entity_base.is_spectator() {
                continue;
            }
            let entity = entity_base.get_entity();
            if self.source_entity_id == Some(entity.entity_id) {
                continue;
            }
            if self.ignores_explosion(world, entity_base.as_ref()) {
                continue;
            }

            let distance = entity.pos.load().squared_distance_to_vec(&self.pos).sqrt() / radius;
            if distance > 1.0 {
                continue;
            }

            let dir_pos = if entity.entity_type == &EntityType::TNT {
                entity.pos.load()
            } else {
                entity.get_eye_pos()
            };
            let direction = vanilla_normalize(dir_pos - self.pos);

            let should_damage = calc.should_damage_entity(self, entity_base.as_ref());
            let knockback_multiplier = calc.get_knockback_multiplier(entity_base.as_ref());
            let exposure = if !should_damage && knockback_multiplier == 0.0 {
                0.0
            } else {
                Self::calculate_exposure(&self.pos, entity, world)
            };

            // vanilla `source.doTeamsAllowDamage(entity)`
            if should_damage
                && self
                    .direct_source
                    .as_ref()
                    .is_none_or(|source| source.do_teams_allow_damage(entity_base.as_ref()))
            {
                let damage = calc.get_entity_damage_amount(self, entity_base.as_ref(), exposure);
                // Vanilla `DamageSources.explosion(direct, causing)`: direct = the exploding entity, position = the centre
                // when there is none; a mob is also its own cause, and a direct plus causing entity is `player_explosion`.
                let direct = self.direct_source.clone();
                let cause = self.indirect_source();
                let damage_type = if direct.is_some() && cause.is_some() {
                    DamageType::PLAYER_EXPLOSION
                } else {
                    self.damage_type
                };
                entity_base.damage_with_context(
                    entity_base.as_ref(),
                    damage,
                    damage_type,
                    direct.is_none().then_some(self.pos),
                    direct.as_deref(),
                    cause.map(|cause| &**cause),
                );
            }

            let mut sent_knockback = None;
            let knockback_resistance = entity_base.get_living_entity().map_or(0.0, |living| {
                living.get_attribute_value(
                    &pumpkin_data::attributes::Attributes::EXPLOSION_KNOCKBACK_RESISTANCE,
                )
            });
            let knockback_power = (1.0 - distance)
                * f64::from(exposure)
                * f64::from(knockback_multiplier)
                * (1.0 - knockback_resistance);
            let knockback = direction * knockback_power;

            // Vanilla `isPushedByExplosions`: passengers and creative flyers get no knockback.
            let pushed = !entity.has_vehicle()
                && !entity_base
                    .get_player()
                    .is_some_and(|player| player.is_creative() && player.is_flying());
            if pushed {
                // A living entity's goes through `EntityKnockbackEvent`
                let knockback = if entity_base.get_living_entity().is_some() {
                    entity.fire_knockback_events(knockback_power, knockback, None)
                } else {
                    Some(knockback)
                };
                if let Some(knockback) = knockback {
                    if let Some(player) = entity_base
                        .get_player()
                        .filter(|p| p.client.java().is_some())
                    {
                        entity.velocity.store(entity.velocity.load() + knockback);
                        if player.client.java_version() >= JavaMinecraftVersion::V_26_4 {
                            // 26.4 dropped the knockback field from the explosion packet.
                            player.try_send_client_packet(&CAddEntityMotion::new(
                                entity.entity_id.into(),
                                knockback,
                            ));
                        } else {
                            // The explosion packet carries a player's knockback; a separate motion packet would double it.
                            sent_knockback = Some(knockback);
                        }
                    } else {
                        entity.add_velocity(knockback);
                    }
                }
            }

            if let Some(player) = entity_base.get_player() {
                player
                    .living_entity
                    .set_ignore_fall_damage_from_current_impulse(
                        self.from_wind_charge,
                        player.position(),
                    );
                *player
                    .explosion_impact
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = Some((
                    player.position(),
                    self.direct_source
                        .as_ref()
                        .map_or("", |source| source.get_entity().entity_type.resource_name),
                ));
                // Only set for a pushed entity, so creative flyers stay out of the packet map.
                if let Some(knockback) = sent_knockback {
                    hit_players.push((entity.entity_id, knockback));
                }
            }
        }
        hit_players
    }

    /// Vanilla `ServerExplosion.getSeenPercent`.
    fn calculate_exposure(
        explosion_pos: &Vector3<f64>,
        entity: &Entity,
        world: &Arc<World>,
    ) -> f32 {
        let bbox = entity.bounding_box.load();

        let step_x = 1.0 / ((bbox.max.x - bbox.min.x) * 2.0 + 1.0);
        let step_y = 1.0 / ((bbox.max.y - bbox.min.y) * 2.0 + 1.0);
        let step_z = 1.0 / ((bbox.max.z - bbox.min.z) * 2.0 + 1.0);

        if step_x < 0.0 || step_y < 0.0 || step_z < 0.0 {
            return 0.0;
        }

        let offset_x = (1.0 - (1.0 / step_x).floor() * step_x) / 2.0;
        let offset_z = (1.0 - (1.0 / step_z).floor() * step_z) / 2.0;

        let mut visible_points = 0;
        let mut total_points = 0;

        let mut k = 0.0;
        while k <= 1.0 {
            let mut l = 0.0;
            while l <= 1.0 {
                let mut m = 0.0;
                while m <= 1.0 {
                    let n = bbox.min.x + (bbox.max.x - bbox.min.x) * k;
                    let o = bbox.min.y + (bbox.max.y - bbox.min.y) * l;
                    let p = bbox.min.z + (bbox.max.z - bbox.min.z) * m;

                    let vec3d = Vector3::new(n + offset_x, o, p + offset_z);

                    if world
                        .clip(&pumpkin_world::clip::ClipContext::new(
                            vec3d,
                            *explosion_pos,
                            pumpkin_world::clip::ClipBlock::Collider,
                            pumpkin_world::clip::ClipFluid::None,
                        ))
                        .is_miss
                    {
                        visible_points += 1;
                    }

                    total_points += 1;
                    m += step_z;
                }
                l += step_y;
            }
            k += step_x;
        }

        visible_points as f32 / total_points as f32
    }

    /// Vanilla `BlockBehaviour.onExplosionHit` (the default one): collects the block's loot (merged into `drops`), removes the
    /// block and runs `wasExploded`.
    fn on_explosion_hit(
        &self,
        world: &Arc<World>,
        pos: &BlockPos,
        drops: &mut Vec<StackCollector>,
    ) {
        let state_id = world.get_block_state_id(pos);
        let (block, state) = BlockState::from_id_with_block(state_id);
        if state.is_air() || matches!(self.block_interaction, BlockInteraction::TriggerBlock) {
            return;
        }
        let pumpkin_block = world.block_registry.get_pumpkin_block(block.id);

        if pumpkin_block.is_none_or(|s| s.should_drop_items_on_explosion()) {
            let params = LootContextParameters {
                block_state: Some(state),
                explosion_radius: (self.block_interaction == BlockInteraction::DestroyWithDecay)
                    .then_some(self.power),
                // `Vec3.atCenterOf(pos)`
                position: Some(Vector3::new(
                    f64::from(pos.0.x) + 0.5,
                    f64::from(pos.0.y) + 0.5,
                    f64::from(pos.0.z) + 0.5,
                )),
                world_time: world.level_info.load().day_time as u64,
                is_raining: Some(world.is_raining()),
                is_thundering: Some(world.is_thundering()),
                // vanilla `ServerExplosion.getDrops...`: `LootContextParams.THIS_ENTITY` is the explosion's source entity
                // (the snow loot table's `entity_properties` pool condition needs it)
                this_entity: self.direct_source.as_deref(),
                ..Default::default()
            };
            let items = block_loot_stacks(world, block, pos, &params);
            if !items.is_empty() {
                let mut event = crate::plugin::block::block_drop_item::BlockDropItemEvent {
                    block_pos: *pos,
                    world: world.clone(),
                    player: None,
                    items,
                    cancelled: false,
                };
                if let Some(server) = world.server.upgrade() {
                    server.plugin_manager.fire_blocking(&server, &mut event);
                }
                if !event.cancelled {
                    for stack in event.items {
                        StackCollector::add_or_append(drops, stack, *pos);
                    }
                }
            }
        }

        if let Some(pumpkin_block) = pumpkin_block {
            pumpkin_block.before_exploded(
                ExplodeArgs {
                    cause: self.direct_source.as_ref(),
                    world,
                    block,
                    position: pos,
                },
                self.indirect_source(),
            );
        }
        world.set_block_state(pos, BlockStateId::AIR, BlockFlags::NOTIFY_ALL);
        world.close_container_screens_at(pos);

        if let Some(pumpkin_block) = pumpkin_block {
            pumpkin_block.explode(ExplodeArgs {
                cause: self.indirect_source(),
                world,
                block,
                position: pos,
            });
        }
    }

    /// Vanilla `ServerExplosion.interactWithBlocks`.
    fn interact_with_blocks(&self, world: &Arc<World>, list: &mut [BlockPos]) {
        // `Util.shuffle(list, level.random)`
        {
            let mut random = world.world_random();
            if world_random::parity_trace() {
                let mut h: i64 = 0;
                for p in list.iter() {
                    h = h.wrapping_mul(31).wrapping_add(
                        i64::from(p.0.x).wrapping_mul(73_856_093)
                            ^ i64::from(p.0.y).wrapping_mul(19_349_663)
                            ^ i64::from(p.0.z).wrapping_mul(83_492_791),
                    );
                }
                if let Some(f) = list.first() {
                    crate::trace_line(format_args!(
                        "[parity-shuf] n={} hash={:x} first={},{},{} random={:x}",
                        list.len(),
                        h,
                        f.0.x,
                        f.0.y,
                        f.0.z,
                        random.random.state()
                    ));
                }
            }
            let mut i = list.len();
            while i > 1 {
                let j = random.random.next_bounded_i32(i as i32) as usize;
                list.swap(i - 1, j);
                i -= 1;
            }
        }

        if matches!(self.block_interaction, BlockInteraction::TriggerBlock) {
            // `ServerExplosion.canTriggerBlocks`: a breeze needs mob griefing to flip levers, doors, ...
            if self.from_breeze_charge && !world.level_info.load().game_rules.mob_griefing {
                return;
            }
            for pos in list.iter() {
                let state_id = world.get_block_state_id(pos);
                let block = Block::from_state_id(state_id);
                if let Some(pumpkin_block) = world.block_registry.get_pumpkin_block(block.id) {
                    pumpkin_block.on_trigger_explosion_hit(ExplodeArgs {
                        cause: None,
                        world,
                        block,
                        position: pos,
                    });
                }
            }
            return;
        }

        let mut drops: Vec<StackCollector> = Vec::new();
        for pos in list.iter() {
            self.on_explosion_hit(world, pos, &mut drops);
        }
        for collector in drops {
            world.drop_stack(&collector.pos, collector.stack);
        }
    }

    /// Vanilla `ServerExplosion.createFire`: `nextInt(3) == 0` per position (in the shuffled order), then fire on air above
    /// a solid block.
    #[expect(clippy::unused_self, reason = "the signature matches its siblings")]
    fn create_fire(&self, world: &Arc<World>, list: &[BlockPos]) {
        for pos in list {
            if world.random_int(3) != 0 {
                continue;
            }
            if world.get_block_state(pos).is_air()
                && world.get_block_state(&pos.down()).is_solid_render()
            {
                let fire = if world
                    .get_block(&pos.down())
                    .has_tag(&pumpkin_data::tag::Block::MINECRAFT_SOUL_FIRE_BASE_BLOCKS)
                {
                    &Block::SOUL_FIRE
                } else {
                    &Block::FIRE
                };
                world.set_block_state(pos, fire.default_state.id, BlockFlags::NOTIFY_ALL);
            }
        }
    }

    /// Vanilla `ServerExplosion.explode`: returns the number of affected blocks and the knockback applied to each hit player.
    #[expect(
        clippy::useless_let_if_seq,
        reason = "the branches follow vanilla's statements"
    )]
    pub fn explode(&self, world: &Arc<World>) -> ExplosionOutcome {
        // Parity harness only: projectile hits can run on several threads, and two explosions drawing from the one world stream at once
        // cannot be compared with single-threaded vanilla. Serialise them (nested explosions on the same thread pass).
        let _parity_guard = world_random::parity_explosion_reseed().then(parity_explosion_guard);
        world.emit_game_event(GameEvent::Explode.name(), self.pos);
        if world_random::parity_explosion_reseed() {
            world
                .world_random()
                .reseed_for_explosion(self.pos.x, self.pos.y, self.pos.z);
        }
        if world_random::parity_trace() {
            crate::trace_line(format_args!(
                "[parity-expl] {:x} {:x} {:x} r={:x} random={:x}",
                world_random::quantize_explosion_coord(self.pos.x),
                world_random::quantize_explosion_coord(self.pos.y),
                world_random::quantize_explosion_coord(self.pos.z),
                self.power.to_bits(),
                world.world_random().random.state()
            ));
        }

        let mut list = self.calculate_exploded_positions(world);
        let hit_players = self.hurt_entities(world);

        if self.interacts_with_blocks() {
            let mut cancelled = false;
            if !matches!(self.block_interaction, BlockInteraction::TriggerBlock) {
                let center_pos = BlockPos::floored(self.pos.x, self.pos.y, self.pos.z);
                let mut event =
                    crate::plugin::api::events::block::block_explode::BlockExplodeEvent::new(
                        center_pos,
                        if self.power > 0.0 {
                            1.0 / self.power
                        } else {
                            1.0
                        },
                    );
                if let Some(server) = world.server.upgrade() {
                    server.plugin_manager.fire_blocking(&server, &mut event);
                }
                cancelled = event.cancelled;
            }
            if !cancelled {
                self.interact_with_blocks(world, &mut list);
            }
        }

        if self.fire {
            self.create_fire(world, &list);
        }

        ExplosionOutcome {
            block_count: list.len() as u32,
            hit_players,
        }
    }
}

thread_local! {
    static PARITY_EXPLOSION_DEPTH: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

static PARITY_EXPLOSION_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Holds `PARITY_EXPLOSION_LOCK` (outermost explosion only) until dropped.
struct ParityExplosionGuard {
    _lock: Option<std::sync::MutexGuard<'static, ()>>,
}

impl Drop for ParityExplosionGuard {
    fn drop(&mut self) {
        PARITY_EXPLOSION_DEPTH.with(|d| d.set(d.get() - 1));
    }
}

fn parity_explosion_guard() -> ParityExplosionGuard {
    let nested = PARITY_EXPLOSION_DEPTH.with(|d| {
        let nested = d.get() > 0;
        d.set(d.get() + 1);
        nested
    });
    ParityExplosionGuard {
        _lock: if nested {
            None
        } else {
            Some(
                PARITY_EXPLOSION_LOCK
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner),
            )
        },
    }
}

/// Vanilla `Vec3.normalize`: divides by the length (`Vector3::normalize` multiplies by the reciprocal, which differs in the last bit)
/// and returns zero below `1.0E-5f`.
fn vanilla_normalize(v: Vector3<f64>) -> Vector3<f64> {
    let d = (v.x * v.x + v.y * v.y + v.z * v.z).sqrt();
    if d < f64::from(1.0E-5f32) {
        Vector3::new(0.0, 0.0, 0.0)
    } else {
        Vector3::new(v.x / d, v.y / d, v.z / d)
    }
}

/// What `Explosion::explode` reports to the caller (the explode packet).
pub struct ExplosionOutcome {
    pub block_count: u32,
    pub hit_players: Vec<(i32, Vector3<f64>)>,
}

/// Vanilla `ServerExplosion.StackCollector`: drops of one explosion are merged (up to 16 per stack) before being popped.
struct StackCollector {
    pos: BlockPos,
    stack: ItemStack,
}

impl StackCollector {
    fn try_merge(&mut self, other: &mut ItemStack) {
        // `ItemEntity.areMergable` then `ItemEntity.merge(stack, other, 16)`
        if u16::from(other.item_count) + u16::from(self.stack.item_count)
            <= u16::from(other.get_max_stack_size())
            && self.stack.are_items_and_components_equal(other)
        {
            let space = 16u8
                .min(self.stack.get_max_stack_size())
                .saturating_sub(self.stack.item_count);
            let moved = space.min(other.item_count);
            self.stack.item_count += moved;
            other.item_count -= moved;
        }
    }

    fn add_or_append(list: &mut Vec<Self>, mut stack: ItemStack, pos: BlockPos) {
        for collector in list.iter_mut() {
            collector.try_merge(&mut stack);
            if stack.is_empty() {
                return;
            }
        }
        list.push(Self { pos, stack });
    }
}

/// Order of `java.util.HashSet<BlockPos>` iteration: a simulation of `java.util.HashMap` (`Vec3i.hashCode`, the table doubled at 75% load
/// from 16 buckets with order-preserving splits, a bin of 9 or more nodes turned into a red-black tree when the table has 64 or more buckets
/// and into a bigger table otherwise, tree bins listed root first). `BlockPos` is not `Comparable<BlockPos>` for the map, so equal hashes
/// are ordered by `System.identityHashCode`, which is random per run: those (positions 31 or more apart along a hash-colliding line) go left.
fn java_hash_set_order(order: Vec<BlockPos>) -> Vec<BlockPos> {
    if order.len() < 2 {
        return order;
    }
    let mut set = JavaHashSet::default();
    for pos in order {
        set.insert(pos);
    }
    set.iterate()
}

const TREEIFY_THRESHOLD: usize = 8;
const UNTREEIFY_THRESHOLD: usize = 6;
const MIN_TREEIFY_CAPACITY: usize = 64;

struct JavaNode {
    hash: u32,
    pos: BlockPos,
    next: Option<usize>,
    prev: Option<usize>,
    parent: Option<usize>,
    left: Option<usize>,
    right: Option<usize>,
    red: bool,
    is_tree: bool,
}

/// `java.util.HashMap` bins and tree bins, by node index (`Vec3i.hashCode` keys; nothing is ever removed).
#[derive(Default)]
struct JavaHashSet {
    nodes: Vec<JavaNode>,
    table: Vec<Option<usize>>,
    size: usize,
    threshold: usize,
}

impl JavaHashSet {
    const fn spread_hash(pos: &BlockPos) -> u32 {
        let h = (pos.0.y.wrapping_add(pos.0.z.wrapping_mul(31)))
            .wrapping_mul(31)
            .wrapping_add(pos.0.x) as u32;
        h ^ (h >> 16)
    }

    fn insert(&mut self, pos: BlockPos) {
        let hash = Self::spread_hash(&pos);
        if self.table.is_empty() {
            self.resize();
        }
        let index = (self.table.len() - 1) & hash as usize;
        let new = self.nodes.len();
        self.nodes.push(JavaNode {
            hash,
            pos,
            next: None,
            prev: None,
            parent: None,
            left: None,
            right: None,
            red: false,
            is_tree: false,
        });
        match self.table[index] {
            None => self.table[index] = Some(new),
            Some(first) if self.nodes[first].is_tree => self.put_tree_val(first, new),
            Some(first) => {
                let mut p = first;
                let mut bin_count = 0;
                while let Some(e) = self.nodes[p].next {
                    p = e;
                    bin_count += 1;
                }
                self.nodes[p].next = Some(new);
                if bin_count >= TREEIFY_THRESHOLD - 1 {
                    self.treeify_bin(hash);
                }
            }
        }
        self.size += 1;
        if self.size > self.threshold {
            self.resize();
        }
    }

    fn iterate(&self) -> Vec<BlockPos> {
        let mut out = Vec::with_capacity(self.size);
        for head in &self.table {
            let mut cursor = *head;
            while let Some(node) = cursor {
                out.push(self.nodes[node].pos);
                cursor = self.nodes[node].next;
            }
        }
        out
    }

    fn resize(&mut self) {
        let old_cap = self.table.len();
        let new_cap = if old_cap == 0 { 16 } else { old_cap * 2 };
        self.threshold = new_cap / 4 * 3;
        let old = std::mem::replace(&mut self.table, vec![None; new_cap]);
        for (j, head) in old.into_iter().enumerate() {
            let Some(head) = head else { continue };
            if self.nodes[head].next.is_none() {
                let slot = self.nodes[head].hash as usize & (new_cap - 1);
                self.table[slot] = Some(head);
            } else if self.nodes[head].is_tree {
                self.split_tree(head, j, old_cap);
            } else {
                let (mut lo, mut hi): (Vec<usize>, Vec<usize>) = (Vec::new(), Vec::new());
                let mut cursor = Some(head);
                while let Some(e) = cursor {
                    cursor = self.nodes[e].next;
                    if self.nodes[e].hash as usize & old_cap == 0 {
                        lo.push(e);
                    } else {
                        hi.push(e);
                    }
                }
                self.table[j] = self.link_list(&lo);
                self.table[j + old_cap] = self.link_list(&hi);
            }
        }
    }

    /// Links `members` through `next` in order; returns the head.
    fn link_list(&mut self, members: &[usize]) -> Option<usize> {
        for pair in members.windows(2) {
            self.nodes[pair[0]].next = Some(pair[1]);
        }
        if let Some(&last) = members.last() {
            self.nodes[last].next = None;
        }
        members.first().copied()
    }

    /// `TreeNode.split`: the bin splits in `next` order; a half of at most 6 nodes becomes a plain list again, a bigger half is
    /// re-treeified unless the other half is empty (then the tree stays as it is).
    fn split_tree(&mut self, head: usize, index: usize, bit: usize) {
        let (mut lo, mut hi): (Vec<usize>, Vec<usize>) = (Vec::new(), Vec::new());
        let mut cursor = Some(head);
        while let Some(e) = cursor {
            cursor = self.nodes[e].next;
            if self.nodes[e].hash as usize & bit == 0 {
                lo.push(e);
            } else {
                hi.push(e);
            }
        }
        for (members, slot, other_empty) in [
            (&lo, index, hi.is_empty()),
            (&hi, index + bit, lo.is_empty()),
        ] {
            let Some(list_head) = self.link_list(members) else {
                continue;
            };
            for (k, &member) in members.iter().enumerate() {
                self.nodes[member].prev = if k == 0 { None } else { Some(members[k - 1]) };
            }
            self.table[slot] = Some(list_head);
            if members.len() <= UNTREEIFY_THRESHOLD {
                for &member in members {
                    let node = &mut self.nodes[member];
                    node.is_tree = false;
                    node.prev = None;
                    node.parent = None;
                    node.left = None;
                    node.right = None;
                }
            } else if !other_empty {
                self.treeify(list_head);
            }
        }
    }

    fn treeify_bin(&mut self, hash: u32) {
        if self.table.len() < MIN_TREEIFY_CAPACITY {
            self.resize();
            return;
        }
        let index = (self.table.len() - 1) & hash as usize;
        let Some(head) = self.table[index] else {
            return;
        };
        let mut previous: Option<usize> = None;
        let mut cursor = Some(head);
        while let Some(node) = cursor {
            self.nodes[node].is_tree = true;
            self.nodes[node].prev = previous;
            previous = Some(node);
            cursor = self.nodes[node].next;
        }
        self.treeify(head);
    }

    /// `TreeNode.treeify`: builds the red-black tree from the bin in `next` order, then moves the root to the front of the bin.
    fn treeify(&mut self, head: usize) {
        let mut root: Option<usize> = None;
        let mut cursor = Some(head);
        while let Some(x) = cursor {
            cursor = self.nodes[x].next;
            self.nodes[x].left = None;
            self.nodes[x].right = None;
            let Some(mut p) = root else {
                self.nodes[x].parent = None;
                self.nodes[x].red = false;
                root = Some(x);
                continue;
            };
            let h = self.nodes[x].hash;
            loop {
                let dir = Self::direction(h, self.nodes[p].hash);
                let xp = p;
                let child = if dir <= 0 {
                    self.nodes[p].left
                } else {
                    self.nodes[p].right
                };
                if let Some(c) = child {
                    p = c;
                } else {
                    self.nodes[x].parent = Some(xp);
                    if dir <= 0 {
                        self.nodes[xp].left = Some(x);
                    } else {
                        self.nodes[xp].right = Some(x);
                    }
                    root = Some(self.balance_insertion(root.unwrap_or(x), x));
                    break;
                }
            }
        }
        if let Some(root) = root {
            self.move_root_to_front(root);
        }
    }

    /// The order of the hashes; equal hashes (`tieBreakOrder`: identity hash codes, random per run) go left.
    const fn direction(h: u32, other: u32) -> i32 {
        if other > h {
            -1
        } else if other < h {
            1
        } else {
            -1
        }
    }

    /// `TreeNode.putTreeVal` for a key that is not in the tree.
    fn put_tree_val(&mut self, root: usize, x: usize) {
        let h = self.nodes[x].hash;
        let mut p = root;
        loop {
            let dir = Self::direction(h, self.nodes[p].hash);
            let xp = p;
            let child = if dir <= 0 {
                self.nodes[p].left
            } else {
                self.nodes[p].right
            };
            if let Some(c) = child {
                p = c;
            } else {
                let xpn = self.nodes[xp].next;
                self.nodes[x].next = xpn;
                if dir <= 0 {
                    self.nodes[xp].left = Some(x);
                } else {
                    self.nodes[xp].right = Some(x);
                }
                self.nodes[xp].next = Some(x);
                self.nodes[x].parent = Some(xp);
                self.nodes[x].prev = Some(xp);
                self.nodes[x].is_tree = true;
                if let Some(xpn) = xpn {
                    self.nodes[xpn].prev = Some(x);
                }
                let new_root = self.balance_insertion(root, x);
                self.move_root_to_front(new_root);
                return;
            }
        }
    }

    fn move_root_to_front(&mut self, root: usize) {
        let index = (self.table.len() - 1) & self.nodes[root].hash as usize;
        let first = self.table[index];
        if first != Some(root) {
            self.table[index] = Some(root);
            let root_prev = self.nodes[root].prev;
            let root_next = self.nodes[root].next;
            if let Some(rn) = root_next {
                self.nodes[rn].prev = root_prev;
            }
            if let Some(rp) = root_prev {
                self.nodes[rp].next = root_next;
            }
            if let Some(first) = first {
                self.nodes[first].prev = Some(root);
            }
            self.nodes[root].next = first;
            self.nodes[root].prev = None;
        }
    }

    fn rotate_left(&mut self, mut root: usize, p: usize) -> usize {
        if let Some(r) = self.nodes[p].right {
            let rl = self.nodes[r].left;
            self.nodes[p].right = rl;
            if let Some(rl) = rl {
                self.nodes[rl].parent = Some(p);
            }
            let pp = self.nodes[p].parent;
            self.nodes[r].parent = pp;
            match pp {
                None => {
                    root = r;
                    self.nodes[r].red = false;
                }
                Some(pp) if self.nodes[pp].left == Some(p) => self.nodes[pp].left = Some(r),
                Some(pp) => self.nodes[pp].right = Some(r),
            }
            self.nodes[r].left = Some(p);
            self.nodes[p].parent = Some(r);
        }
        root
    }

    fn rotate_right(&mut self, mut root: usize, p: usize) -> usize {
        if let Some(l) = self.nodes[p].left {
            let lr = self.nodes[l].right;
            self.nodes[p].left = lr;
            if let Some(lr) = lr {
                self.nodes[lr].parent = Some(p);
            }
            let pp = self.nodes[p].parent;
            self.nodes[l].parent = pp;
            match pp {
                None => {
                    root = l;
                    self.nodes[l].red = false;
                }
                Some(pp) if self.nodes[pp].right == Some(p) => self.nodes[pp].right = Some(l),
                Some(pp) => self.nodes[pp].left = Some(l),
            }
            self.nodes[l].right = Some(p);
            self.nodes[p].parent = Some(l);
        }
        root
    }

    /// `TreeNode.balanceInsertion`.
    #[expect(
        clippy::useless_let_if_seq,
        reason = "the branches follow vanilla's statements"
    )]
    fn balance_insertion(&mut self, mut root: usize, mut x: usize) -> usize {
        self.nodes[x].red = true;
        loop {
            let Some(mut xp) = self.nodes[x].parent else {
                self.nodes[x].red = false;
                return x;
            };
            if !self.nodes[xp].red {
                return root;
            }
            let Some(mut xpp) = self.nodes[xp].parent else {
                return root;
            };
            let xppl = self.nodes[xpp].left;
            if Some(xp) == xppl {
                let xppr = self.nodes[xpp].right;
                if let Some(xppr) = xppr.filter(|&n| self.nodes[n].red) {
                    self.nodes[xppr].red = false;
                    self.nodes[xp].red = false;
                    self.nodes[xpp].red = true;
                    x = xpp;
                } else {
                    let mut xp_opt = Some(xp);
                    let mut xpp_opt = Some(xpp);
                    if Some(x) == self.nodes[xp].right {
                        x = xp;
                        root = self.rotate_left(root, x);
                        xp_opt = self.nodes[x].parent;
                        xpp_opt = xp_opt.and_then(|n| self.nodes[n].parent);
                    }
                    if let Some(xp_node) = xp_opt {
                        xp = xp_node;
                        self.nodes[xp].red = false;
                        if let Some(xpp_node) = xpp_opt {
                            xpp = xpp_node;
                            self.nodes[xpp].red = true;
                            root = self.rotate_right(root, xpp);
                        }
                    }
                }
            } else if let Some(xppl) = xppl.filter(|&n| self.nodes[n].red) {
                self.nodes[xppl].red = false;
                self.nodes[xp].red = false;
                self.nodes[xpp].red = true;
                x = xpp;
            } else {
                let mut xp_opt = Some(xp);
                let mut xpp_opt = Some(xpp);
                if Some(x) == self.nodes[xp].left {
                    x = xp;
                    root = self.rotate_right(root, x);
                    xp_opt = self.nodes[x].parent;
                    xpp_opt = xp_opt.and_then(|n| self.nodes[n].parent);
                }
                if let Some(xp_node) = xp_opt {
                    xp = xp_node;
                    self.nodes[xp].red = false;
                    if let Some(xpp_node) = xpp_opt {
                        xpp = xpp_node;
                        self.nodes[xpp].red = true;
                        root = self.rotate_left(root, xpp);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        BlockInteraction, Explosion, ExplosionDamageCalculator, SimpleExplosionDamageCalculator,
    };
    use pumpkin_data::{Block, fluid::Fluid, particle::Particle, sound::Sound, tag};
    use pumpkin_util::math::{position::BlockPos, vector3::Vector3};

    /// Reference values printed by a Java `HashSet` with `Vec3i.hashCode` (`(y + z * 31) * 31 + x`) for positions drawn from
    /// an LCG; the iteration order is what `new ObjectArrayList(set)` hands to `Util.shuffle`.
    #[test]
    fn java_hash_set_order_matches_java_iteration() {
        let cases: [(usize, i64); 5] = [
            (5, 8_856_480_842_018_729_713),
            (13, -3_763_052_398_957_241_935),
            (40, -7_335_174_414_367_319_717),
            (700, 1_368_794_070_203_537_923),
            (3000, 781_935_786_618_094_530),
        ];
        for (n, expected) in cases {
            let mut s: i64 = 12345;
            let mut seen = std::collections::HashSet::new();
            let mut order = Vec::new();
            while order.len() < n {
                s = s
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                let x = ((s as u64 >> 40) % 41) as i32 - 20;
                let y = ((s as u64 >> 20) % 41) as i32 - 20;
                let z = ((s as u64 >> 3) % 41) as i32 - 20;
                let pos = BlockPos::new(x + 100, y + 60, z - 40);
                if seen.insert((pos.0.x, pos.0.y, pos.0.z)) {
                    order.push(pos);
                }
            }
            let mut sum: i64 = 0;
            for p in super::java_hash_set_order(order) {
                let mix = i64::from(p.0.x).wrapping_mul(73_856_093)
                    ^ i64::from(p.0.y).wrapping_mul(19_349_663)
                    ^ i64::from(p.0.z).wrapping_mul(83_492_791);
                sum = sum.wrapping_mul(1_000_003).wrapping_add(mix);
            }
            assert_eq!(sum, expected, "n = {n}");
        }
    }

    /// Positions that all land in one bin of the 64 bucket table (they make `java.util.HashMap` tree the bin, split it when the table
    /// grows and list tree bins root first); reference checksums printed by a Java `HashSet` with `Vec3i.hashCode` keys.
    #[test]
    fn java_hash_set_order_matches_java_for_treeified_bins() {
        let cases: [(usize, u32, i64); 6] = [
            (20, 5, -7_677_045_104_038_060_956),
            (40, 5, 8_958_862_533_502_960_725),
            (70, 5, -6_375_874_552_612_241_567),
            (150, 5, -345_262_594_409_848_972),
            (300, 9, -8_857_159_625_255_142_954),
            (90, 63, -6_184_718_009_214_808_372),
        ];
        for (n, target, expected) in cases {
            let mut s: i64 = 12345;
            let mut seen = std::collections::HashSet::new();
            let mut order = Vec::new();
            while order.len() < n {
                s = s
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                let x = ((s as u64 >> 40) % 31) as i32;
                let y = ((s as u64 >> 20) % 31) as i32;
                let z = ((s as u64 >> 3) % 3000) as i32;
                let pos = BlockPos::new(x, y, z);
                if super::JavaHashSet::spread_hash(&pos) & 63 == target && seen.insert((x, y, z)) {
                    order.push(pos);
                }
            }
            let mut sum: i64 = 0;
            for p in super::java_hash_set_order(order) {
                let mix = i64::from(p.0.x).wrapping_mul(73_856_093)
                    ^ i64::from(p.0.y).wrapping_mul(19_349_663)
                    ^ i64::from(p.0.z).wrapping_mul(83_492_791);
                sum = sum.wrapping_mul(1_000_003).wrapping_add(mix);
            }
            assert_eq!(sum, expected, "n = {n}, bucket {target}");
        }
    }

    #[test]
    fn tnt_minecart_rail_protection_covers_every_rail_type() {
        for rail in [
            &Block::RAIL,
            &Block::POWERED_RAIL,
            &Block::DETECTOR_RAIL,
            &Block::ACTIVATOR_RAIL,
        ] {
            assert!(Explosion::is_rail(rail));
        }
        assert!(!Explosion::is_rail(&Block::STONE));
    }

    #[tokio::test]
    async fn wind_burst_explosion_uses_large_gust_particle_and_immune_block_resistance()
    -> Result<(), Box<dyn std::error::Error>> {
        let folder = tempfile::tempdir()?;
        let world = crate::entity::ai::test_support::world(&folder);
        let explosion = Explosion::new(
            3.5,
            Vector3::new(0.0, 64.0, 0.0),
            BlockInteraction::TriggerBlock,
        )
        .with_particles_and_sound(
            Particle::GustEmitterSmall,
            Particle::GustEmitterLarge,
            Sound::EntityWindChargeWindBurst,
        );
        assert!(!explosion.is_small());
        assert_eq!(explosion.particle(), Particle::GustEmitterLarge);
        assert_eq!(explosion.sound(), Sound::EntityWindChargeWindBurst);

        let calc = SimpleExplosionDamageCalculator::new(
            true,
            false,
            Some(1.2),
            Some(&tag::Block::MINECRAFT_BLOCKS_WIND_CHARGE_EXPLOSIONS),
        );
        let pos = BlockPos::new(0, 64, 0);
        let empty_fluid = &Fluid::EMPTY.states[0];
        assert_eq!(
            calc.get_block_explosion_resistance(
                &explosion,
                &world,
                &pos,
                &Block::BEDROCK,
                empty_fluid
            ),
            Some(3_600_000.0)
        );
        assert_eq!(
            calc.get_block_explosion_resistance(
                &explosion,
                &world,
                &pos,
                &Block::LEVER,
                empty_fluid
            ),
            None
        );
        assert!(calc.should_block_explode(&explosion, &world, &pos, &Block::LEVER, 1.0));

        world.level.shutdown().await;
        Ok(())
    }
}
