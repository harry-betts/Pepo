use std::sync::{
    Arc, Weak,
    atomic::{AtomicI32, Ordering},
};

use pumpkin_data::BlockState;
use pumpkin_data::entity::{EntityStatus, EntityType};
use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::sound::{Sound, SoundCategory};
use pumpkin_data::tag::{self, Taggable};
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_protocol::bedrock::server::ActorEventID;
use pumpkin_protocol::codec::var_int::VarInt;
use pumpkin_util::math::boundingbox::EntityDimensions;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector3::Vector3;
use rand::RngExt;

use crate::entity::{
    Entity, EntityBase,
    ageable::{AgeableData, AgeableMob},
    ai::goal::{
        escape_danger::EscapeDangerGoal,
        Controls, Goal,
        breed::BreedGoal, follow_parent::FollowParentGoal, look_around::RandomLookAroundGoal,
        look_at_entity::LookAtEntityGoal, swim::SwimGoal, tempt::TemptGoal,
        wander_around::WanderAroundGoal,
    },
    ai::pathfinder::NavigatorGoal,
    ai::util::land_random_pos,
    item::ItemEntity,
    mob::{Mob, MobEntity, drop_from_gift_loot_table},
    passive::animal::Animal,
    player::Player,
};

const SNIFFER_DIGGING_LOOT_TABLE: &str = "minecraft:gameplay/sniffer_digging";
pub const SNIFFER_BABY_START_AGE: i32 = -48000;
pub const DIGGING_DROP_SEED_OFFSET_TICKS: i32 = 120;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(i32)]
pub enum SnifferState {
    #[default]
    Idling = 0,
    FeelingHappy = 1,
    Scenting = 2,
    Sniffing = 3,
    Searching = 4,
    Digging = 5,
    Rising = 6,
}

impl SnifferState {
    #[must_use]
    pub const fn from_id(id: i32) -> Self {
        match id {
            1 => Self::FeelingHappy,
            2 => Self::Scenting,
            3 => Self::Sniffing,
            4 => Self::Searching,
            5 => Self::Digging,
            6 => Self::Rising,
            _ => Self::Idling,
        }
    }

    #[must_use]
    pub const fn id(self) -> i32 {
        self as i32
    }
}

/// Represents a Sniffer, a large passive mob that digs up ancient seeds.
///
/// Wiki: <https://minecraft.wiki/w/Sniffer>
pub struct SnifferEntity {
    pub mob_entity: MobEntity,
    pub ageable_data: AgeableData,
    pub state: AtomicI32,
    pub drop_seed_at_tick: AtomicI32,
    pub explored_positions: std::sync::Mutex<Vec<BlockPos>>,
}

impl SnifferEntity {
    pub fn new(entity: Entity) -> Arc<Self> {
        let mob_entity = MobEntity::new(entity);
        let sniffer = Self {
            mob_entity,
            ageable_data: AgeableData::default(),
            state: AtomicI32::new(SnifferState::Idling.id()),
            drop_seed_at_tick: AtomicI32::new(0),
            explored_positions: std::sync::Mutex::new(Vec::new()),
        };
        let mob_arc = Arc::new(sniffer);
        let mob_weak: Weak<dyn Mob> = {
            let mob_arc: Arc<dyn Mob> = mob_arc.clone();
            Arc::downgrade(&mob_arc)
        };

        {
            let goal_selector = &mob_arc.mob_entity.goals_selector;

            goal_selector.add_goal(0, Box::new(SwimGoal::default()));
            // Vanilla `SnifferAi` panic (`AnimalPanic`, speed 2.0).
            goal_selector.add_goal(0, EscapeDangerGoal::new(2.0));
            // Vanilla `SnifferAi` sniff / search / dig / rise / happy chain.
            goal_selector.add_goal(1, Box::new(SnifferDigGoal::default()));
            goal_selector.add_goal(1, BreedGoal::new(1.0));
            goal_selector.add_goal(
                2,
                Box::new(TemptGoal::with_tag(
                    1.2,
                    &tag::Item::MINECRAFT_SNIFFER_FOOD,
                    false,
                )),
            );
            goal_selector.add_goal(3, Box::new(FollowParentGoal::new(1.1)));
            goal_selector.add_goal(4, Box::new(WanderAroundGoal::new(1.0)));
            goal_selector.add_goal(
                5,
                LookAtEntityGoal::with_default(mob_weak, &EntityType::PLAYER, 6.0),
            );
            goal_selector.add_goal(6, Box::new(RandomLookAroundGoal::default()));
        };

        mob_arc
    }

    #[must_use]
    pub fn get_state(&self) -> SnifferState {
        SnifferState::from_id(self.state.load(Ordering::Relaxed))
    }

    pub fn set_state(&self, state: SnifferState) {
        self.state.store(state.id(), Ordering::Relaxed);
        let entity = self.get_entity();
        entity.set_synced_data(
            pumpkin_data::tracked_data::sniffer::STATE,
            VarInt(state.id()),
        );
        self.update_dimensions();
    }

    /// Vanilla `Sniffer.getDefaultDimensions`: 0.4 lower while digging, by age otherwise.
    fn update_dimensions(&self) {
        let entity = self.get_entity();
        let baby = entity.age.load(Ordering::Relaxed) < 0;
        let dimensions = if self.get_state() == SnifferState::Digging {
            let size = Entity::type_dimensions(&EntityType::SNIFFER);
            let digging = EntityDimensions::new(size.width, size.height - 0.4, 0.81);
            if baby { digging.scale(0.5) } else { digging }
        } else {
            Entity::age_dimensions(&EntityType::SNIFFER, baby)
        };
        entity.set_default_dimensions(dimensions);
    }

    pub fn transition_to(&self, state: SnifferState) {
        let entity = self.get_entity();
        let world = entity.world.load();
        let pos = entity.pos.load();

        match state {
            SnifferState::Idling => {
                self.set_state(SnifferState::Idling);
            }
            SnifferState::FeelingHappy => {
                world.play_sound(Sound::EntitySnifferHappy, SoundCategory::Neutral, &pos);
                self.set_state(SnifferState::FeelingHappy);
            }
            SnifferState::Scenting => {
                self.set_state(SnifferState::Scenting);
                self.on_scenting_start();
            }
            SnifferState::Sniffing => {
                world.play_sound(Sound::EntitySnifferSniffing, SoundCategory::Neutral, &pos);
                self.set_state(SnifferState::Sniffing);
            }
            SnifferState::Searching => {
                self.set_state(SnifferState::Searching);
            }
            SnifferState::Digging => {
                self.set_state(SnifferState::Digging);
                self.on_digging_start();
            }
            SnifferState::Rising => {
                world.play_sound(
                    Sound::EntitySnifferDiggingStop,
                    SoundCategory::Neutral,
                    &pos,
                );
                self.set_state(SnifferState::Rising);
            }
        }
    }

    fn on_scenting_start(&self) {
        let entity = self.get_entity();
        let world = entity.world.load();
        let pos = entity.pos.load();
        let pitch = if self.is_baby() { 1.3 } else { 1.0 };
        world.play_sound_fine(
            Sound::EntitySnifferScenting,
            SoundCategory::Neutral,
            &pos,
            1.0,
            pitch,
        );
    }

    fn on_digging_start(&self) {
        let entity = self.get_entity();
        let world = entity.world.load();
        let current_ticks = world.level_time.try_lock().map_or(0, |t| t.world_age);
        let drop_tick = current_ticks as i32 + DIGGING_DROP_SEED_OFFSET_TICKS;
        self.drop_seed_at_tick.store(drop_tick, Ordering::Relaxed);
        entity.set_synced_data(
            pumpkin_data::tracked_data::sniffer::DROP_SEED_AT_TICK,
            VarInt(drop_tick),
        );
        world.send_entity_status(
            entity,
            EntityStatus::SnifferDiggingSound,
            ActorEventID::None,
        );
    }

    pub fn on_digging_complete(&self, success: bool) {
        if success {
            let head_block = self.get_head_block().down();
            self.store_explored_position(head_block);
        }
    }

    #[must_use]
    pub fn get_head_position(&self) -> Vector3<f64> {
        let entity = self.get_entity();
        let pos = entity.pos.load();
        let yaw = f64::from(entity.yaw.load());
        let yaw_rad = yaw.to_radians();
        let forward = Vector3::new(-yaw_rad.sin(), 0.0, yaw_rad.cos());
        pos + forward * 2.25
    }

    #[must_use]
    pub fn get_head_block(&self) -> BlockPos {
        let head_pos = self.get_head_position();
        let entity = self.get_entity();
        let pos = entity.pos.load();
        BlockPos::floored(head_pos.x, pos.y + 0.2, head_pos.z)
    }

    #[must_use]
    pub fn can_dig(&self) -> bool {
        let entity = self.get_entity();
        !self.is_panicking()
            && !self.is_baby()
            && !self.mob_entity.living_entity.is_in_water()
            && entity.on_ground.load(Ordering::Relaxed)
            && self.can_dig_at(self.get_head_block().down())
    }

    fn can_dig_at(&self, pos: BlockPos) -> bool {
        let entity = self.get_entity();
        let world = entity.world.load();
        let block_state = world.get_block_state(&pos);
        let block = pumpkin_data::Block::from_state_id(block_state.id);

        if !block.has_tag(&tag::Block::MINECRAFT_SNIFFER_DIGGABLE_BLOCK) {
            return false;
        }

        let explored = self
            .explored_positions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        !explored.contains(&pos)
    }

    fn store_explored_position(&self, pos: BlockPos) {
        let mut explored = self
            .explored_positions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if explored.len() >= 20 {
            explored.pop();
        }
        explored.insert(0, pos);
    }

    pub fn drop_seed(&self) {
        let entity = self.get_entity();
        let world = entity.world.load();
        let current_tick = world.get_world_age() as i32;

        if self.drop_seed_at_tick.load(Ordering::Relaxed) == current_tick {
            let head_pos = self.get_head_position();
            drop_from_gift_loot_table(self, SNIFFER_DIGGING_LOOT_TABLE, |item_stack| {
                let item_entity = Entity::new(world.clone(), head_pos, &EntityType::ITEM);
                let item_arc = Arc::new(ItemEntity::new(item_entity, item_stack));
                world.spawn_entity_non_save(item_arc as Arc<dyn EntityBase>);
            });

            world.play_sound(
                Sound::EntitySnifferDropSeed,
                SoundCategory::Neutral,
                &head_pos,
            );
        }
    }

    /// Vanilla `Sniffer.spawnChildFromBreeding`: the parents drop a sniffer egg item (no baby); the cooldowns and the
    /// experience are the breed goal's.
    fn drop_egg_after_breeding(&self) {
        let entity = self.get_entity();
        let world = entity.world.load();
        let pos = entity.pos.load();

        let item_stack = ItemStack::new(1, &Item::SNIFFER_EGG);
        let egg_entity = Entity::new(world.clone(), pos, &EntityType::ITEM);
        let egg_arc = Arc::new(ItemEntity::new(egg_entity, item_stack));
        world.spawn_entity_non_save(egg_arc as Arc<dyn EntityBase>);

        world.play_sound(Sound::BlockSnifferEggPlop, SoundCategory::Neutral, &pos);
    }
}

impl AgeableMob for SnifferEntity {
    fn get_ageable_data(&self) -> &AgeableData {
        &self.ageable_data
    }

    fn get_baby_start_age(&self) -> i32 {
        SNIFFER_BABY_START_AGE
    }

    fn age_boundary_reached(&self) {
        self.update_dimensions();
    }
}

impl Animal for SnifferEntity {
    fn spawns_offspring(&self) -> bool {
        false
    }

    fn on_bred_without_offspring(&self, _brain: Option<&mut crate::entity::ai::brain::BrainState>) {
        self.drop_egg_after_breeding();
    }

    fn play_eating_sound(&self) {
        let pitch = 0.8 + self.get_random().random::<f32>() * 0.4;
        self.play_entity_sound(Sound::EntitySnifferEat, 1.0, pitch);
    }

    fn is_food(&self, item_stack: &ItemStack) -> bool {
        item_stack.item.has_tag(&tag::Item::MINECRAFT_SNIFFER_FOOD)
    }

    /// Vanilla `Sniffer.canMate`: both idle, scenting or happy.
    fn can_mate(&self, partner: &dyn EntityBase) -> bool {
        fn calm(sniffer: &SnifferEntity) -> bool {
            matches!(
                sniffer.get_state(),
                SnifferState::Idling | SnifferState::Scenting | SnifferState::FeelingHappy
            )
        }
        calm(self) && partner.cast_any().downcast_ref::<Self>().is_some_and(calm)
    }
}

impl Mob for SnifferEntity {
    fn mob_support_quad_leash(&self) -> bool {
        true
    }

    fn mob_play_step_sound(&self, _pos: &BlockPos, _state: &BlockState) {
        self.play_entity_sound(Sound::EntitySnifferStep, 0.15, 1.0);
    }

    fn as_ageable(&self) -> Option<&dyn AgeableMob> {
        Some(self)
    }

    fn as_animal(&self) -> Option<&dyn Animal> {
        Some(self)
    }

    fn mob_write_nbt(&self, nbt: &mut NbtCompound) {
        nbt.put_int("State", self.get_state().id());
        nbt.put_int(
            "DropSeedAtTick",
            self.drop_seed_at_tick.load(Ordering::Relaxed),
        );
    }

    fn mob_read_nbt(&self, nbt: &NbtCompound) {
        if let Some(state_id) = nbt.get_int("State") {
            self.set_state(SnifferState::from_id(state_id));
        }
        if let Some(drop_tick) = nbt.get_int("DropSeedAtTick") {
            self.drop_seed_at_tick.store(drop_tick, Ordering::Relaxed);
        }
    }

    fn get_ambient_sound(&self) -> Option<pumpkin_data::sound::Sound> {
        (!matches!(
            self.get_state(),
            SnifferState::Digging | SnifferState::Searching
        ))
        .then_some(pumpkin_data::sound::Sound::EntitySnifferIdle)
    }

    fn get_mob_entity(&self) -> &MobEntity {
        &self.mob_entity
    }

    fn mob_tick(&self, _caller: &dyn EntityBase) {
        let state = self.get_state();
        match state {
            SnifferState::Searching => {
                let entity = self.get_entity();
                let world = entity.world.load();
                let ticks = world.get_world_age();
                if ticks % 20 == 0 {
                    world.play_sound(
                        Sound::EntitySnifferSearching,
                        SoundCategory::Neutral,
                        &entity.pos.load(),
                    );
                }
            }
            SnifferState::Digging => {
                self.drop_seed();
            }
            _ => {}
        }
    }

    fn mob_init_data_tracker(&self) {
        let entity = self.get_entity();
        let is_baby = entity.age.load(Ordering::Relaxed) < 0;
        if is_baby {
            entity.set_synced_data(pumpkin_data::tracked_data::sniffer::BABY_ID, true);
        }
        entity.set_synced_data(
            pumpkin_data::tracked_data::sniffer::STATE,
            VarInt(self.get_state().id()),
        );
        entity.set_synced_data(
            pumpkin_data::tracked_data::sniffer::DROP_SEED_AT_TICK,
            VarInt(self.drop_seed_at_tick.load(Ordering::Relaxed)),
        );
    }

    fn mob_interact(&self, player: &Arc<Player>, item_stack: &mut ItemStack) -> bool {
        self.animal_interact(player, item_stack)
    }
}

const SNIFFING_COOLDOWN_TICKS: i32 = 9600;
const SEARCHING_MAX_TICKS: i32 = 600;
const SPEED_WHEN_SNIFFING: f64 = 1.25;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum DigPhase {
    #[default]
    Sniffing,
    Searching,
    Digging,
    Rising,
    Happy,
    /// Vanilla stops every `SnifferAi` behavior with a transition to `IDLING`, so one idle tick separates two behaviors that run one after the other.
    Gap,
    Scenting,
}

/// Port of the vanilla `SnifferAi` sniff -> search -> dig -> rise -> happy behaviour chain
/// (`Sniffing`, `Searching`, `Digging`, `FinishedDigging`, `FeelingHappy`) as one goal.
#[derive(Default)]
pub struct SnifferDigGoal {
    phase: DigPhase,
    ticks: i32,
    duration: i32,
    target: Option<BlockPos>,
    cooldown_until: i64,
    after_gap: DigPhase,
    after_gap_duration: i32,
    /// World age of the tick the goal last stopped: a vanilla behavior that ends leaves one `IDLING` tick before the next one starts.
    stopped_at: i64,
}

fn sniffer_of(mob: &dyn Mob) -> Option<&SnifferEntity> {
    mob.cast_any().downcast_ref::<SnifferEntity>()
}

fn world_age(mob: &dyn Mob) -> i64 {
    mob.get_entity().world.load().get_world_age() as i64
}

impl SnifferEntity {
    fn can_sniff(&self) -> bool {
        let entity = self.get_entity();
        !self.is_panicking()
            && !self.mob_entity.living_entity.is_in_water()
            && !self.is_in_love()
            && entity.on_ground.load(Ordering::Relaxed)
            && !entity.has_vehicle()
    }

    /// Vanilla `Sniffer.calculateDigPosition`: up to five random land positions, first diggable.
    fn calculate_dig_position(&self) -> Option<BlockPos> {
        (0..5).find_map(|_| {
            let pos = land_random_pos::get_pos(self, 10, 2)?;
            let ground = BlockPos::floored(pos.x, pos.y, pos.z).down();
            self.can_dig_at(ground).then_some(ground)
        })
    }
}

impl SnifferDigGoal {
    fn enter(&mut self, sniffer: &SnifferEntity, phase: DigPhase, duration: i32) {
        self.phase = phase;
        self.ticks = 0;
        self.duration = duration;
        sniffer.transition_to(match phase {
            DigPhase::Sniffing => SnifferState::Sniffing,
            DigPhase::Searching => SnifferState::Searching,
            DigPhase::Digging => SnifferState::Digging,
            DigPhase::Rising => SnifferState::Rising,
            DigPhase::Happy => SnifferState::FeelingHappy,
            DigPhase::Gap => SnifferState::Idling,
            DigPhase::Scenting => SnifferState::Scenting,
        });
    }
}

impl Goal for SnifferDigGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        let Some(sniffer) = sniffer_of(mob) else {
            return false;
        };
        sniffer.get_state() == SnifferState::Idling
            && sniffer.can_sniff()
            && world_age(mob) > self.stopped_at
            && mob.get_random().random_range(0..40) == 0
    }

    fn should_continue(&mut self, mob: &dyn Mob) -> bool {
        let Some(sniffer) = sniffer_of(mob) else {
            return false;
        };
        if self.duration < 0 {
            return false;
        }
        match self.phase {
            DigPhase::Sniffing | DigPhase::Searching => sniffer.can_sniff(),
            DigPhase::Digging => sniffer.can_dig() && !sniffer.is_in_love(),
            DigPhase::Rising | DigPhase::Happy | DigPhase::Gap | DigPhase::Scenting => true,
        }
    }

    fn start(&mut self, mob: &dyn Mob) {
        let Some(sniffer) = sniffer_of(mob) else {
            return;
        };
        self.target = None;
        let duration = mob.get_random().random_range(40..=80);
        // vanilla `RunOne` of the idle activity: `Scenting` (always possible) or `Sniffing` (adults, no `SNIFF_COOLDOWN`)
        let may_sniff = !sniffer.is_baby() && world_age(mob) >= self.cooldown_until;
        if may_sniff && mob.get_random().random_bool(0.5) {
            self.enter(sniffer, DigPhase::Sniffing, duration);
        } else {
            self.enter(sniffer, DigPhase::Scenting, duration);
        }
    }

    fn stop(&mut self, mob: &dyn Mob) {
        mob.get_mob_entity().steered().navigator().stop();
        self.target = None;
        self.stopped_at = world_age(mob);
        if let Some(sniffer) = sniffer_of(mob)
            && sniffer.get_state() != SnifferState::Idling
        {
            sniffer.transition_to(SnifferState::Idling);
        }
    }

    fn tick(&mut self, mob: &dyn Mob) {
        let Some(sniffer) = sniffer_of(mob) else {
            return;
        };
        self.ticks += 1;
        match self.phase {
            DigPhase::Sniffing => {
                if self.ticks < self.duration {
                    return;
                }
                if let Some(ground) = sniffer.calculate_dig_position() {
                    self.target = Some(ground);
                    let pos = mob.get_entity().pos.load();
                    let dest = Vector3::new(
                        f64::from(ground.0.x) + 0.5,
                        f64::from(ground.0.y) + 1.0,
                        f64::from(ground.0.z) + 0.5,
                    );
                    mob.get_mob_entity()
                        .steered()
                        .navigator()
                        .set_progress(NavigatorGoal::new(pos, dest, SPEED_WHEN_SNIFFING));
                    self.after_gap = DigPhase::Searching;
                    self.after_gap_duration = SEARCHING_MAX_TICKS;
                    self.enter(sniffer, DigPhase::Gap, 1);
                } else {
                    // Nothing to dig nearby: back to idling (the goal ends).
                    self.duration = -1;
                }
            }
            DigPhase::Searching => {
                if self.ticks >= self.duration || mob.is_navigator_idle() {
                    mob.get_mob_entity().steered().navigator().stop();
                    if sniffer.can_dig() && sniffer.can_sniff() {
                        let duration = mob.get_random().random_range(160..=180);
                        self.enter(sniffer, DigPhase::Digging, duration);
                    } else {
                        self.duration = -1;
                    }
                }
            }
            DigPhase::Digging => {
                if self.ticks >= self.duration {
                    self.cooldown_until = world_age(mob) + i64::from(SNIFFING_COOLDOWN_TICKS);
                    self.enter(sniffer, DigPhase::Rising, 40);
                }
            }
            DigPhase::Rising => {
                if self.ticks >= self.duration {
                    sniffer.on_digging_complete(true);
                    self.after_gap = DigPhase::Happy;
                    self.after_gap_duration = mob.get_random().random_range(40..=100);
                    self.enter(sniffer, DigPhase::Gap, 1);
                }
            }
            DigPhase::Happy | DigPhase::Scenting => {
                if self.ticks >= self.duration {
                    self.duration = -1;
                }
            }
            DigPhase::Gap => {
                if self.ticks >= self.duration {
                    let (next, duration) = (self.after_gap, self.after_gap_duration);
                    self.enter(sniffer, next, duration);
                }
            }
        }
    }

    fn should_run_every_tick(&self) -> bool {
        true
    }

    fn controls(&self) -> Controls {
        Controls::MOVE | Controls::LOOK | Controls::JUMP
    }
}
