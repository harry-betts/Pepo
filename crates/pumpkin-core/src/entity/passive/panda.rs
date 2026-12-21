use std::sync::{
    Arc, Weak,
    atomic::{AtomicI32, AtomicU8, Ordering},
};

use pumpkin_data::damage::DamageType;
use pumpkin_data::data_component_impl::EquipmentSlot;
use pumpkin_data::entity::EntityType;
use pumpkin_data::game_event::GameEvent;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::sound::Sound;
use pumpkin_data::tag::{self, Taggable};
use pumpkin_data::{Block, BlockState};
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_protocol::codec::var_int::VarInt;
use pumpkin_util::math::{position::BlockPos, vector3::Vector3};
use rand::RngExt;

use crate::entity::{
    Entity, EntityBase,
    ageable::{AgeableData, AgeableMob},
    ai::control::move_control::GatedMoveControl,
    ai::goal::{
        Controls, Goal, GoalReach,
        avoid_entity::{AvoidEntityGoal, not_spectator},
        breed::BreedGoal,
        escape_danger::EscapeDangerGoal,
        follow_parent::FollowParentGoal,
        look_around::RandomLookAroundGoal,
        look_at_entity::LookAtEntityGoal,
        melee_attack::MeleeAttackGoal,
        revenge::RevengeGoal,
        swim::SwimGoal,
        tempt::TemptGoal,
        wander_around::WanderAroundGoal,
    },
    ai::target_match::TargetMatch,
    mob::{Mob, MobEntity, drop_from_gift_loot_table},
    passive::animal::Animal,
    player::Player,
};

pub const FLAG_SNEEZE: u8 = 2;
pub const FLAG_ROLL: u8 = 4;
pub const FLAG_SIT: u8 = 8;
pub const FLAG_ON_BACK: u8 = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum PandaGene {
    #[default]
    Normal = 0,
    Lazy = 1,
    Worried = 2,
    Playful = 3,
    Brown = 4,
    Weak = 5,
    Aggressive = 6,
}

impl PandaGene {
    #[must_use]
    pub const fn from_id(id: u8) -> Self {
        match id {
            1 => Self::Lazy,
            2 => Self::Worried,
            3 => Self::Playful,
            4 => Self::Brown,
            5 => Self::Weak,
            6 => Self::Aggressive,
            _ => Self::Normal,
        }
    }

    #[must_use]
    pub const fn id(self) -> u8 {
        self as u8
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Lazy => "lazy",
            Self::Worried => "worried",
            Self::Playful => "playful",
            Self::Brown => "brown",
            Self::Weak => "weak",
            Self::Aggressive => "aggressive",
        }
    }

    #[must_use]
    pub fn from_name(name: &str) -> Self {
        match name {
            "lazy" => Self::Lazy,
            "worried" => Self::Worried,
            "playful" => Self::Playful,
            "brown" => Self::Brown,
            "weak" => Self::Weak,
            "aggressive" => Self::Aggressive,
            _ => Self::Normal,
        }
    }

    /// Vanilla `Gene.getRandom`: one draw of `nextInt(16)` picks the gene.
    #[must_use]
    #[expect(
        clippy::match_overlapping_arm,
        reason = "the ranges follow vanilla's cases"
    )]
    pub fn random_gene() -> Self {
        match rand::rng().random_range(0..16) {
            0 => Self::Lazy,
            1 => Self::Worried,
            2 => Self::Playful,
            4 => Self::Aggressive,
            0..9 => Self::Weak,
            9..11 => Self::Brown,
            _ => Self::Normal,
        }
    }
}

const PANDA_SNEEZE_LOOT_TABLE: &str = "minecraft:gameplay/panda_sneeze";

/// Vanilla `PandaSneezeGoal`: only babies sneeze, a weak gene one in 500 goal checks, others one in 6000 (both with
/// `reducedTickDelay`, i.e. halved because the goal selector only evaluates every other tick).
struct PandaSneezeGoal;

impl Goal for PandaSneezeGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        let Some(panda) = mob.cast_any().downcast_ref::<PandaEntity>() else {
            return false;
        };
        if !panda.is_baby() || !panda.can_perform_action() {
            return false;
        }
        let mut rng = mob.get_random();
        if panda.is_weak() && rng.random_range(0..250) == 1 {
            return true;
        }
        rng.random_range(0..3000) == 1
    }

    fn should_continue(&mut self, _mob: &dyn Mob) -> bool {
        false
    }

    fn start(&mut self, mob: &dyn Mob) {
        if let Some(panda) = mob.cast_any().downcast_ref::<PandaEntity>() {
            panda.sneeze(true);
            // Vanilla runs the goals inside `super.tick()` and the sneeze counter right after it in the same `Panda.tick`;
            // `mob_tick` runs before the AI here, so the first counter step (and the pre-sneeze sound) happens on the start tick.
            panda.set_sneeze_counter(1);
            panda.play_entity_sound(Sound::EntityPandaPreSneeze, 1.0, 1.0);
        }
    }

    fn controls(&self) -> Controls {
        Controls::empty()
    }
}

fn is_aggressive_panda(mob: &dyn Mob) -> bool {
    panda_of(mob).is_some_and(PandaEntity::is_aggressive)
}

/// Vanilla `PandaHurtByTargetGoal.canContinueToUse`: a panda that was fed or (non aggressive) bit drops its target.
fn grudge_goes_on(mob: &dyn Mob) -> bool {
    panda_of(mob).is_none_or(|panda| {
        !panda.got_bamboo.load(Ordering::Relaxed) && !panda.did_bite.load(Ordering::Relaxed)
    })
}

fn panda_of(mob: &dyn Mob) -> Option<&PandaEntity> {
    mob.cast_any().downcast_ref::<PandaEntity>()
}

fn can_perform_action(mob: &dyn Mob) -> bool {
    panda_of(mob).is_some_and(PandaEntity::can_perform_action)
}

fn is_worried_and_can_perform_action(mob: &dyn Mob) -> bool {
    panda_of(mob).is_some_and(|panda| panda.is_worried() && panda.can_perform_action())
}

/// Vanilla `PandaPanicGoal`: a `PanicGoal` on environmental damage only that never runs while sitting.
struct PandaPanicGoal {
    inner: Box<EscapeDangerGoal>,
}

impl Goal for PandaPanicGoal {
    fn tick_reach(&self, mob: &dyn Mob, running: bool) -> Option<GoalReach> {
        self.inner.tick_reach(mob, running)
    }

    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        self.inner.can_start(mob)
    }

    fn should_continue(&mut self, mob: &dyn Mob) -> bool {
        if panda_of(mob).is_some_and(PandaEntity::is_sitting) {
            mob.get_mob_entity().steered().navigator().stop();
            return false;
        }
        self.inner.should_continue(mob)
    }

    fn start(&mut self, mob: &dyn Mob) {
        self.inner.start(mob);
    }

    fn stop(&mut self, mob: &dyn Mob) {
        self.inner.stop(mob);
    }

    fn tick(&mut self, mob: &dyn Mob) {
        self.inner.tick(mob);
    }

    fn controls(&self) -> Controls {
        self.inner.controls()
    }
}

/// Vanilla `PandaBreedGoal`: pandas only breed with bamboo around, otherwise the pair gets unhappy.
struct PandaBreedGoal {
    inner: Box<BreedGoal>,
    unhappy_cooldown: i32,
}

impl PandaBreedGoal {
    const BAMBOO_RADIUS: i32 = 7;
    const BAMBOO_HEIGHT: i32 = 3;

    fn can_find_bamboo(panda: &PandaEntity) -> bool {
        let entity = panda.get_entity();
        let world = entity.world.load();
        let origin = entity.block_pos.load();
        for dy in 0..Self::BAMBOO_HEIGHT {
            for dx in -Self::BAMBOO_RADIUS..=Self::BAMBOO_RADIUS {
                for dz in -Self::BAMBOO_RADIUS..=Self::BAMBOO_RADIUS {
                    let pos = BlockPos::new(origin.0.x + dx, origin.0.y + dy, origin.0.z + dz);
                    if world.get_block(&pos).id == Block::BAMBOO.id {
                        return true;
                    }
                }
            }
        }
        false
    }
}

impl Goal for PandaBreedGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        let Some(panda) = panda_of(mob) else {
            return false;
        };
        if !self.inner.can_start(mob) || panda.unhappy_counter.load(Ordering::Relaxed) != 0 {
            return false;
        }
        if Self::can_find_bamboo(panda) {
            return true;
        }
        let tick_count = panda.get_entity().tick_count.load(Ordering::Relaxed);
        if self.unhappy_cooldown <= tick_count {
            panda.set_unhappy_counter(32);
            self.unhappy_cooldown = tick_count + 600;
        }
        false
    }

    fn should_continue(&mut self, mob: &dyn Mob) -> bool {
        self.inner.should_continue(mob)
    }

    fn start(&mut self, mob: &dyn Mob) {
        self.inner.start(mob);
    }

    fn stop(&mut self, mob: &dyn Mob) {
        self.inner.stop(mob);
    }

    fn tick(&mut self, mob: &dyn Mob) {
        self.inner.tick(mob);
    }

    fn should_run_every_tick(&self) -> bool {
        self.inner.should_run_every_tick()
    }

    fn controls(&self) -> Controls {
        self.inner.controls()
    }

    fn tick_reach(&self, mob: &dyn Mob, running: bool) -> Option<GoalReach> {
        self.inner.tick_reach(mob, running)
    }
}

/// Vanilla `PandaLookAtPlayerGoal`: only while the panda can perform an action.
struct PandaLookAtPlayerGoal {
    inner: LookAtEntityGoal,
}

impl Goal for PandaLookAtPlayerGoal {
    fn tick_reach(&self, mob: &dyn Mob, running: bool) -> Option<GoalReach> {
        self.inner.tick_reach(mob, running)
    }

    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        self.inner.can_start(mob) && can_perform_action(mob)
    }

    fn should_continue(&mut self, mob: &dyn Mob) -> bool {
        self.inner.should_continue(mob)
    }

    fn start(&mut self, mob: &dyn Mob) {
        self.inner.start(mob);
    }

    fn stop(&mut self, mob: &dyn Mob) {
        self.inner.stop(mob);
    }

    fn tick(&mut self, mob: &dyn Mob) {
        self.inner.tick(mob);
    }

    fn should_run_every_tick(&self) -> bool {
        self.inner.should_run_every_tick()
    }

    fn controls(&self) -> Controls {
        self.inner.controls()
    }
}

/// Vanilla `PandaSitGoal`: sits down to eat a held item, goes for a dropped one nearby.
struct PandaSitGoal {
    cooldown: i32,
}

impl PandaSitGoal {
    fn items_around(panda: &PandaEntity, range: f64) -> Vec<std::sync::Arc<dyn EntityBase>> {
        let entity = panda.get_entity();
        let area = entity.bounding_box.load().expand(range, range, range);
        entity
            .world
            .load_full()
            .get_entities_at_box(&area)
            .into_iter()
            .filter(|candidate| candidate.get_item_entity().is_some_and(can_pick_up_and_eat))
            .collect()
    }
}

fn can_pick_up_and_eat(item: &crate::entity::item::ItemEntity) -> bool {
    !item.get_entity().is_removed()
        && item.get_pickup_delay() == 0
        && item
            .get_item_stack()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .item
            .has_tag(&tag::Item::MINECRAFT_PANDA_EATS_FROM_GROUND)
}

impl Goal for PandaSitGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        let Some(panda) = panda_of(mob) else {
            return false;
        };
        if self.cooldown > panda.get_entity().tick_count.load(Ordering::Relaxed)
            || panda.is_baby()
            || panda.get_entity().is_in_water()
            || !panda.can_perform_action()
            || panda.unhappy_counter.load(Ordering::Relaxed) > 0
        {
            return false;
        }
        !panda.main_hand_empty() || !Self::items_around(panda, 6.0).is_empty()
    }

    fn should_continue(&mut self, mob: &dyn Mob) -> bool {
        let Some(panda) = panda_of(mob) else {
            return false;
        };
        let mut rng = mob.get_random();
        !(panda.get_entity().is_in_water()
            || (!panda.is_lazy() && rng.random_range(0..300) == 1)
            || rng.random_range(0..1000) == 1)
    }

    fn start(&mut self, mob: &dyn Mob) {
        let Some(panda) = panda_of(mob) else {
            return;
        };
        if panda.main_hand_empty() {
            if let Some(item) = Self::items_around(panda, 8.0).first() {
                let pos = item.get_entity().pos.load();
                let speed = 1.2;
                mob.get_mob_entity().steered().navigator().set_progress(
                    crate::entity::ai::pathfinder::NavigatorGoal::new(
                        panda.get_entity().pos.load(),
                        pos,
                        speed,
                    ),
                );
            }
        } else {
            panda.try_to_sit();
        }
        self.cooldown = 0;
    }

    fn tick(&mut self, mob: &dyn Mob) {
        if let Some(panda) = panda_of(mob)
            && !panda.is_sitting()
            && !panda.main_hand_empty()
        {
            panda.try_to_sit();
        }
    }

    fn stop(&mut self, mob: &dyn Mob) {
        let Some(panda) = panda_of(mob) else {
            return;
        };
        if !panda.main_hand_empty() {
            let held = panda.take_main_hand();
            panda.get_entity().spawn_at_location(held);
            let mut rng = mob.get_random();
            let wait = if panda.is_lazy() {
                rng.random_range(0..50)
            } else {
                rng.random_range(0..150)
            } + 10;
            self.cooldown = wait * 20 + panda.get_entity().tick_count.load(Ordering::Relaxed);
        }
        panda.sit(false);
    }

    fn controls(&self) -> Controls {
        Controls::MOVE
    }
}

/// Vanilla `PandaLieOnBackGoal` (lazy pandas only).
struct PandaLieOnBackGoal {
    cooldown: i32,
}

impl Goal for PandaLieOnBackGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        let Some(panda) = panda_of(mob) else {
            return false;
        };
        self.cooldown < panda.get_entity().tick_count.load(Ordering::Relaxed)
            && panda.is_lazy()
            && panda.can_perform_action()
            && mob.get_random().random_range(0..200) == 1
    }

    fn should_continue(&mut self, mob: &dyn Mob) -> bool {
        let Some(panda) = panda_of(mob) else {
            return false;
        };
        let mut rng = mob.get_random();
        !(panda.get_entity().is_in_water()
            || (!panda.is_lazy() && rng.random_range(0..300) == 1)
            || rng.random_range(0..1000) == 1)
    }

    fn start(&mut self, mob: &dyn Mob) {
        if let Some(panda) = panda_of(mob) {
            panda.set_on_back(true);
        }
        self.cooldown = 0;
    }

    fn stop(&mut self, mob: &dyn Mob) {
        if let Some(panda) = panda_of(mob) {
            panda.set_on_back(false);
            self.cooldown = panda.get_entity().tick_count.load(Ordering::Relaxed) + 200;
        }
    }
}

/// Vanilla `PandaRollGoal`: babies and playful pandas roll over a ledge or at random.
struct PandaRollGoal;

impl Goal for PandaRollGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        let Some(panda) = panda_of(mob) else {
            return false;
        };
        let entity = panda.get_entity();
        if !(panda.is_baby() || panda.is_playful()) || !entity.on_ground.load(Ordering::Relaxed) {
            return false;
        }
        if !panda.can_perform_action() {
            return false;
        }
        let yaw = entity.yaw.load() * 0.017_453_292;
        let x = -f64::from(yaw).sin() as f32;
        let z = f64::from(yaw).cos() as f32;
        let step = |v: f32| if v.abs() > 0.5 { v.signum() as i32 } else { 0 };
        let pos = entity.block_pos.load();
        let below = BlockPos::new(pos.0.x + step(x), pos.0.y - 1, pos.0.z + step(z));
        if entity.world.load().get_block_state(&below).is_air() {
            return true;
        }
        let mut rng = mob.get_random();
        (panda.is_playful() && rng.random_range(0..30) == 1) || rng.random_range(0..250) == 1
    }

    fn should_continue(&mut self, _mob: &dyn Mob) -> bool {
        false
    }

    fn start(&mut self, mob: &dyn Mob) {
        if let Some(panda) = panda_of(mob) {
            panda.roll(true);
        }
    }

    fn can_stop(&self) -> bool {
        false
    }

    fn controls(&self) -> Controls {
        Controls::MOVE | Controls::LOOK | Controls::JUMP
    }
}

pub struct PandaEntity {
    pub mob_entity: MobEntity,
    pub ageable_data: AgeableData,
    pub main_gene: AtomicU8,
    pub hidden_gene: AtomicU8,
    pub flags: AtomicU8,
    pub eat_counter: AtomicI32,
    pub sneeze_counter: AtomicI32,
    pub unhappy_counter: AtomicI32,
    roll_counter: AtomicI32,
    /// Vanilla `gotBamboo`/`didBite`: end the grudge against the attacker.
    got_bamboo: std::sync::atomic::AtomicBool,
    did_bite: std::sync::atomic::AtomicBool,
    roll_delta: std::sync::Mutex<Vector3<f64>>,
}

impl PandaEntity {
    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    pub fn new(entity: Entity) -> Arc<Self> {
        let mob_entity = MobEntity::new(entity);
        let gene = PandaGene::random_gene();
        let hidden = PandaGene::random_gene();
        let panda = Self {
            mob_entity,
            ageable_data: AgeableData::default(),
            main_gene: AtomicU8::new(gene.id()),
            hidden_gene: AtomicU8::new(hidden.id()),
            flags: AtomicU8::new(0),
            eat_counter: AtomicI32::new(0),
            sneeze_counter: AtomicI32::new(0),
            unhappy_counter: AtomicI32::new(0),
            roll_counter: AtomicI32::new(0),
            got_bamboo: std::sync::atomic::AtomicBool::new(false),
            did_bite: std::sync::atomic::AtomicBool::new(false),
            roll_delta: std::sync::Mutex::new(Vector3::default()),
        };
        let mob_arc = Arc::new(panda);
        // vanilla `PandaMoveControl`: no moving while sitting, rolling, eating or on its back
        *mob_arc
            .mob_entity
            .move_control
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) =
            Box::new(GatedMoveControl::new(can_perform_action));
        mob_arc.mob_entity.set_can_pick_up_loot(true);
        let mob_weak: Weak<dyn Mob> = {
            let mob_arc: Arc<dyn Mob> = mob_arc.clone();
            Arc::downgrade(&mob_arc)
        };

        {
            let goal_selector = &mob_arc.mob_entity.goals_selector;

            goal_selector.add_goal(0, Box::new(SwimGoal::default()));
            goal_selector.add_goal(
                2,
                Box::new(PandaPanicGoal {
                    inner: EscapeDangerGoal::new(2.0)
                        .panicking_on(&tag::DamageType::MINECRAFT_PANIC_ENVIRONMENTAL_CAUSES),
                }),
            );
            goal_selector.add_goal(
                2,
                Box::new(PandaBreedGoal {
                    inner: BreedGoal::new(1.0),
                    unhappy_cooldown: 0,
                }),
            );
            goal_selector.add_goal(
                3,
                Box::new(MeleeAttackGoal::new(1.2, true).gated_by(can_perform_action)),
            );
            goal_selector.add_goal(
                4,
                Box::new(TemptGoal::with_tag(
                    1.0,
                    &tag::Item::MINECRAFT_PANDA_FOOD,
                    false,
                )),
            );
            goal_selector.add_goal(
                6,
                Box::new(
                    AvoidEntityGoal::new(TargetMatch::Type(&EntityType::PLAYER), 8.0, 2.0, 2.0)
                        .matching(not_spectator)
                        .when(is_worried_and_can_perform_action),
                ),
            );
            goal_selector.add_goal(
                6,
                Box::new(
                    AvoidEntityGoal::new(TargetMatch::Monster, 4.0, 2.0, 2.0)
                        .matching(not_spectator)
                        .when(is_worried_and_can_perform_action),
                ),
            );
            goal_selector.add_goal(7, Box::new(PandaSitGoal { cooldown: 0 }));
            goal_selector.add_goal(8, Box::new(PandaLieOnBackGoal { cooldown: 0 }));
            goal_selector.add_goal(8, Box::new(PandaSneezeGoal));
            goal_selector.add_goal(
                9,
                Box::new(PandaLookAtPlayerGoal {
                    inner: *LookAtEntityGoal::with_default(mob_weak, &EntityType::PLAYER, 6.0),
                }),
            );
            goal_selector.add_goal(10, Box::new(RandomLookAroundGoal::default()));
            goal_selector.add_goal(12, Box::new(PandaRollGoal));
            goal_selector.add_goal(13, Box::new(FollowParentGoal::new(1.25)));
            goal_selector.add_goal(14, Box::new(WanderAroundGoal::water_avoiding(1.0)));
        };

        {
            let target_selector = &mob_arc.mob_entity.target_selector;
            target_selector.add_goal(
                1,
                // Vanilla `PandaHurtByTargetGoal`: every panda retaliates; only aggressive ones are alerted.
                Box::new(
                    RevengeGoal::new(true)
                        .alerting_others()
                        .alerting_only(is_aggressive_panda)
                        .continuing_while(grudge_goes_on),
                ),
            );
        };

        mob_arc
    }

    /// Vanilla `Gene.getVariantFromGenes`: a recessive main gene only shows when the hidden gene matches.
    #[must_use]
    pub fn get_variant(&self) -> PandaGene {
        let main = self.get_main_gene();
        let recessive = matches!(
            main,
            PandaGene::Lazy
                | PandaGene::Worried
                | PandaGene::Playful
                | PandaGene::Brown
                | PandaGene::Weak
        );
        if recessive && main != self.get_hidden_gene() {
            PandaGene::Normal
        } else {
            main
        }
    }

    #[must_use]
    pub fn is_lazy(&self) -> bool {
        self.get_variant() == PandaGene::Lazy
    }

    #[must_use]
    pub fn is_worried(&self) -> bool {
        self.get_variant() == PandaGene::Worried
    }

    #[must_use]
    pub fn is_playful(&self) -> bool {
        self.get_variant() == PandaGene::Playful
    }

    #[must_use]
    pub fn is_weak(&self) -> bool {
        self.get_variant() == PandaGene::Weak
    }

    #[must_use]
    pub fn is_aggressive(&self) -> bool {
        self.get_variant() == PandaGene::Aggressive
    }

    fn main_hand(&self) -> ItemStack {
        self.mob_entity
            .living_entity
            .entity_equipment
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&EquipmentSlot::MAIN_HAND)
    }

    fn main_hand_empty(&self) -> bool {
        self.main_hand().is_empty()
    }

    fn take_main_hand(&self) -> ItemStack {
        self.mob_entity
            .set_item_slot(&EquipmentSlot::MAIN_HAND, ItemStack::EMPTY.clone())
    }

    pub fn set_unhappy_counter(&self, counter: i32) {
        self.unhappy_counter.store(counter, Ordering::Relaxed);
        self.get_entity().set_synced_data(
            pumpkin_data::tracked_data::panda::UNHAPPY_COUNTER,
            VarInt(counter),
        );
    }

    #[must_use]
    pub fn is_eating(&self) -> bool {
        self.eat_counter.load(Ordering::Relaxed) > 0
    }

    /// Vanilla `Panda.eat`: the synced eat counter is 1 while eating, 0 otherwise.
    pub fn eat(&self, eating: bool) {
        self.set_eat_counter(i32::from(eating));
    }

    fn set_eat_counter(&self, counter: i32) {
        self.eat_counter.store(counter, Ordering::Relaxed);
        self.get_entity().set_synced_data(
            pumpkin_data::tracked_data::panda::EAT_COUNTER,
            VarInt(counter),
        );
    }

    pub fn sit(&self, sitting: bool) {
        self.set_sitting(sitting);
    }

    pub fn roll(&self, rolling: bool) {
        self.set_rolling(rolling);
    }

    /// Vanilla `Panda.tryToSit`.
    fn try_to_sit(&self) {
        if !self.get_entity().is_in_water() {
            self.mob_entity.steered().navigator().stop();
            self.sit(true);
        }
    }

    /// Vanilla `Panda.handleRoll`: a hop forward at the start, small hops at 7, 15 and 23, 32 ticks in all.
    fn handle_roll(&self) {
        let counter = self.roll_counter.fetch_add(1, Ordering::Relaxed) + 1;
        if counter > 32 {
            self.roll(false);
            return;
        }
        let entity = self.get_entity();
        let delta = entity.velocity.load();
        let mut roll_delta = self
            .roll_delta
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if counter == 1 {
            let yaw = f64::from(entity.yaw.load() * 0.017_453_292);
            let speed = if self.is_baby() { 0.1 } else { 0.2 };
            *roll_delta = Vector3::new(
                delta.x + -yaw.sin() * speed,
                0.0,
                delta.z + yaw.cos() * speed,
            );
            entity.velocity.store(Vector3::new(
                roll_delta.x,
                roll_delta.y + 0.27,
                roll_delta.z,
            ));
        } else if counter == 7 || counter == 15 || counter == 23 {
            let y = if entity.on_ground.load(Ordering::Relaxed) {
                0.27
            } else {
                delta.y
            };
            entity.velocity.store(Vector3::new(0.0, y, 0.0));
        } else {
            entity
                .velocity
                .store(Vector3::new(roll_delta.x, delta.y, roll_delta.z));
        }
        entity.velocity_dirty.store(true, Ordering::Relaxed);
    }

    /// Vanilla `Panda.handleEating`: a sitting panda eats its held item; bamboo and cake are consumed.
    fn handle_eating(&self, rng: &mut impl rand::Rng) {
        if !self.is_eating()
            && self.is_sitting()
            && !self.is_scared()
            && !self.main_hand_empty()
            && rng.random_range(0..80) == 1
        {
            self.eat(true);
        } else if self.main_hand_empty() || !self.is_sitting() {
            self.eat(false);
        }
        if self.is_eating() {
            let counter = self.eat_counter.load(Ordering::Relaxed);
            if counter > 80 && rng.random_range(0..20) == 1 {
                if counter > 100
                    && self
                        .main_hand()
                        .item
                        .has_tag(&tag::Item::MINECRAFT_PANDA_EATS_FROM_GROUND)
                {
                    self.take_main_hand();
                    let entity = self.get_entity();
                    entity
                        .world
                        .load()
                        .emit_game_event(GameEvent::Eat.name(), entity.pos.load());
                    self.sit(false);
                }
                self.eat(false);
                return;
            }
            self.set_eat_counter(counter + 1);
        }
    }

    #[must_use]
    pub fn get_main_gene(&self) -> PandaGene {
        PandaGene::from_id(self.main_gene.load(Ordering::Relaxed))
    }

    pub fn set_main_gene(&self, gene: PandaGene) {
        self.main_gene.store(gene.id(), Ordering::Relaxed);
        let entity = self.get_entity();
        entity.set_synced_data(
            pumpkin_data::tracked_data::panda::MAIN_GENE_ID,
            gene.id() as i8,
        );
    }

    #[must_use]
    pub fn get_hidden_gene(&self) -> PandaGene {
        PandaGene::from_id(self.hidden_gene.load(Ordering::Relaxed))
    }

    pub fn set_hidden_gene(&self, gene: PandaGene) {
        self.hidden_gene.store(gene.id(), Ordering::Relaxed);
        let entity = self.get_entity();
        entity.set_synced_data(
            pumpkin_data::tracked_data::panda::HIDDEN_GENE_ID,
            gene.id() as i8,
        );
    }

    #[must_use]
    pub fn has_flag(&self, flag: u8) -> bool {
        (self.flags.load(Ordering::Relaxed) & flag) != 0
    }

    pub fn set_flag(&self, flag: u8, val: bool) {
        let current = self.flags.load(Ordering::Relaxed);
        let new_flags = if val { current | flag } else { current & !flag };
        self.flags.store(new_flags, Ordering::Relaxed);
        let entity = self.get_entity();
        entity.set_synced_data(
            pumpkin_data::tracked_data::panda::DATA_ID_FLAGS,
            new_flags as i8,
        );
    }

    #[must_use]
    pub fn is_sneezing(&self) -> bool {
        self.has_flag(FLAG_SNEEZE)
    }

    pub fn set_sneezing(&self, val: bool) {
        self.set_flag(FLAG_SNEEZE, val);
    }

    /// Vanilla `Panda.sneeze`: sets the sneeze flag; clearing it resets the counter.
    pub fn sneeze(&self, val: bool) {
        self.set_sneezing(val);
        if !val {
            self.set_sneeze_counter(0);
        }
    }

    pub fn set_sneeze_counter(&self, counter: i32) {
        self.sneeze_counter.store(counter, Ordering::Relaxed);
        self.get_entity().set_synced_data(
            pumpkin_data::tracked_data::panda::SNEEZE_COUNTER,
            VarInt(counter),
        );
    }

    /// Vanilla `Panda.isScared`: a worried panda during a thunderstorm.
    #[must_use]
    pub fn is_scared(&self) -> bool {
        self.is_worried() && self.get_entity().world.load().is_thundering()
    }

    /// Vanilla `Panda.canPerformAction`.
    #[must_use]
    pub fn can_perform_action(&self) -> bool {
        !self.is_on_back()
            && !self.is_scared()
            && self.eat_counter.load(Ordering::Relaxed) <= 0
            && !self.is_rolling()
            && !self.is_sitting()
    }

    /// Vanilla `Panda.afterSneeze`: sound, nearby adult pandas hop, and the panda may drop its sneeze loot.
    fn after_sneeze(&self) {
        let entity = self.get_entity();
        self.play_entity_sound(Sound::EntityPandaSneeze, 1.0, 1.0);
        let world = entity.world.load_full();
        let area = entity.bounding_box.load().expand(10.0, 10.0, 10.0);
        for other in world.get_entities_at_box(&area) {
            let Some(mob) = other.get_mob() else {
                continue;
            };
            let Some(panda) = mob.cast_any().downcast_ref::<Self>() else {
                continue;
            };
            let e = panda.get_entity();
            if !panda.is_baby()
                && e.on_ground.load(Ordering::Relaxed)
                && !e.is_in_water()
                && panda.can_perform_action()
            {
                panda.mob_entity.living_entity.jump_from_ground(1.0);
            }
        }
        if world.level_info.load().game_rules.mob_drops {
            drop_from_gift_loot_table(self, PANDA_SNEEZE_LOOT_TABLE, |stack| {
                entity.spawn_at_location(stack);
            });
        }
    }

    #[must_use]
    pub fn is_sitting(&self) -> bool {
        self.has_flag(FLAG_SIT)
    }

    pub fn set_sitting(&self, val: bool) {
        self.set_flag(FLAG_SIT, val);
    }

    #[must_use]
    pub fn is_on_back(&self) -> bool {
        self.has_flag(FLAG_ON_BACK)
    }

    pub fn set_on_back(&self, val: bool) {
        self.set_flag(FLAG_ON_BACK, val);
    }

    #[must_use]
    pub fn is_rolling(&self) -> bool {
        self.has_flag(FLAG_ROLL)
    }

    pub fn set_rolling(&self, val: bool) {
        self.set_flag(FLAG_ROLL, val);
    }
}

impl AgeableMob for PandaEntity {
    fn get_ageable_data(&self) -> &AgeableData {
        &self.ageable_data
    }

    fn default_baby_spawn_chance(&self) -> f32 {
        crate::entity::ageable::PANDA_BABY_SPAWN_CHANCE
    }
}

impl PandaEntity {
    /// Vanilla `getOneOfGenesRandomly`.
    fn one_of_genes(&self) -> PandaGene {
        if rand::rng().random_bool(0.5) {
            self.get_main_gene()
        } else {
            self.get_hidden_gene()
        }
    }

    /// Vanilla `setGeneFromParents(mother, father)`: called on the baby.
    fn set_gene_from_parents(&self, first: &Self, second: &Self) {
        if rand::rng().random_bool(0.5) {
            self.set_main_gene(first.one_of_genes());
            self.set_hidden_gene(second.one_of_genes());
        } else {
            self.set_main_gene(second.one_of_genes());
            self.set_hidden_gene(first.one_of_genes());
        }
        // Rare mutations.
        if rand::rng().random_range(0..32) == 0 {
            self.set_main_gene(PandaGene::random_gene());
        }
        if rand::rng().random_range(0..32) == 0 {
            self.set_hidden_gene(PandaGene::random_gene());
        }
    }

    /// Vanilla `setAttributes`: a weak panda has 10 max health, a lazy one is slower.
    pub fn set_attributes(&self) {
        let living = &self.mob_entity.living_entity;
        if self.is_weak() {
            living.set_attribute_base(&pumpkin_data::attributes::Attributes::MAX_HEALTH, 10.0);
        }
        if self.is_lazy() {
            living.set_attribute_base(&pumpkin_data::attributes::Attributes::MOVEMENT_SPEED, 0.07);
        }
    }
}

impl Animal for PandaEntity {
    fn get_breed_offspring(&self, partner: &dyn EntityBase) -> Arc<dyn EntityBase> {
        let entity = self.get_entity();
        let baby = Self::new(Entity::new(
            entity.world.load_full(),
            entity.pos.load(),
            &EntityType::PANDA,
        ));
        if let Some(partner) = partner.cast_any().downcast_ref::<Self>() {
            baby.set_gene_from_parents(self, partner);
        }
        baby.set_attributes();
        baby
    }

    fn is_food(&self, item_stack: &ItemStack) -> bool {
        item_stack.item.has_tag(&tag::Item::MINECRAFT_PANDA_FOOD)
    }
}

impl Mob for PandaEntity {
    fn can_dispenser_equip_into_slot(
        &self,
        slot: &pumpkin_data::data_component_impl::EquipmentSlot,
    ) -> bool {
        *slot == pumpkin_data::data_component_impl::EquipmentSlot::MAIN_HAND
            && self.mob_entity.can_pick_up_loot()
    }

    fn do_hurt_target(&self, target: &dyn EntityBase) -> bool {
        if !self.is_aggressive() {
            self.did_bite.store(true, Ordering::Relaxed);
        }
        let entity = self.get_entity();
        entity
            .world
            .load()
            .get_entity_by_id(entity.entity_id)
            .map_or_else(
                || self.get_mob_entity().try_attack(entity, target),
                |full| self.get_mob_entity().try_attack(full.as_ref(), target),
            )
    }

    fn mob_play_step_sound(&self, _pos: &BlockPos, _state: &BlockState) {
        self.play_entity_sound(Sound::EntityPandaStep, 0.15, 1.0);
    }

    /// The sneeze part of vanilla `Panda.tick`: pre-sneeze sound on the first tick, the sneeze itself after 20.
    fn mob_tick(&self, _caller: &dyn EntityBase) {
        if self.mob_entity.get_target().is_none() {
            self.got_bamboo.store(false, Ordering::Relaxed);
            self.did_bite.store(false, Ordering::Relaxed);
        }
        if self.is_worried() {
            if self.get_entity().world.load().is_thundering() && !self.get_entity().is_in_water() {
                self.sit(true);
                self.eat(false);
            } else if !self.is_eating() {
                self.sit(false);
            }
        }
        let unhappy = self.unhappy_counter.load(Ordering::Relaxed);
        if unhappy > 0 {
            if unhappy == 29 || unhappy == 14 {
                self.play_entity_sound(Sound::EntityPandaCantBreed, 1.0, 1.0);
            }
            self.set_unhappy_counter(unhappy - 1);
        }
        if self.is_sneezing() {
            let counter = self.sneeze_counter.load(Ordering::Relaxed) + 1;
            self.set_sneeze_counter(counter);
            if counter > 20 {
                self.sneeze(false);
                self.after_sneeze();
            } else if counter == 1 {
                self.play_entity_sound(Sound::EntityPandaPreSneeze, 1.0, 1.0);
            }
        }
        if self.is_rolling() {
            self.handle_roll();
        } else {
            self.roll_counter.store(0, Ordering::Relaxed);
        }
        if self.is_sitting() {
            self.get_entity().pitch.store(0.0);
        }
        self.handle_eating(&mut self.get_random());
    }

    fn pre_damage(&self, _damage_type: DamageType, _source: Option<&dyn EntityBase>) -> bool {
        self.sit(false);
        true
    }

    fn pick_up_item(&self, item: &crate::entity::item::ItemEntity) {
        if !self.main_hand_empty() || !can_pick_up_and_eat(item) {
            return;
        }
        let living = &self.mob_entity.living_entity;
        let count = item
            .get_item_stack()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .item_count;
        if !living.pickup(item.get_entity(), u32::from(count)) {
            return;
        }
        living.on_item_pickup(item);
        let taken = std::mem::replace(
            &mut *item
                .get_item_stack()
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
            ItemStack::EMPTY.clone(),
        );
        self.mob_entity
            .set_item_slot_and_drop_when_killed(&EquipmentSlot::MAIN_HAND, taken);
        item.get_entity().remove();
    }

    fn as_ageable(&self) -> Option<&dyn AgeableMob> {
        Some(self)
    }

    fn as_animal(&self) -> Option<&dyn Animal> {
        Some(self)
    }

    fn mob_write_nbt(&self, nbt: &mut NbtCompound) {
        nbt.put_string("MainGene", self.get_main_gene().as_str().to_string());
        nbt.put_string("HiddenGene", self.get_hidden_gene().as_str().to_string());
    }

    fn mob_read_nbt(&self, nbt: &NbtCompound) {
        if let Some(main) = nbt.get_string("MainGene") {
            self.set_main_gene(PandaGene::from_name(main));
        }
        if let Some(hidden) = nbt.get_string("HiddenGene") {
            self.set_hidden_gene(PandaGene::from_name(hidden));
        }
    }

    fn get_ambient_sound(&self) -> Option<pumpkin_data::sound::Sound> {
        Some(if self.is_aggressive() {
            pumpkin_data::sound::Sound::EntityPandaAggressiveAmbient
        } else if self.is_worried() {
            pumpkin_data::sound::Sound::EntityPandaWorriedAmbient
        } else {
            pumpkin_data::sound::Sound::EntityPandaAmbient
        })
    }

    fn get_mob_entity(&self) -> &MobEntity {
        &self.mob_entity
    }

    fn mob_init_data_tracker(&self) {
        let entity = self.get_entity();
        let is_baby = entity.age.load(Ordering::Relaxed) < 0;
        if is_baby {
            entity.set_synced_data(pumpkin_data::tracked_data::panda::DATA_BABY_ID, true);
        }
        entity.set_synced_data(
            pumpkin_data::tracked_data::panda::MAIN_GENE_ID,
            self.main_gene.load(Ordering::Relaxed) as i8,
        );
        entity.set_synced_data(
            pumpkin_data::tracked_data::panda::HIDDEN_GENE_ID,
            self.hidden_gene.load(Ordering::Relaxed) as i8,
        );
        entity.set_synced_data(
            pumpkin_data::tracked_data::panda::DATA_ID_FLAGS,
            self.flags.load(Ordering::Relaxed) as i8,
        );
        entity.set_synced_data(
            pumpkin_data::tracked_data::panda::UNHAPPY_COUNTER,
            VarInt(self.unhappy_counter.load(Ordering::Relaxed)),
        );
        entity.set_synced_data(
            pumpkin_data::tracked_data::panda::SNEEZE_COUNTER,
            VarInt(self.sneeze_counter.load(Ordering::Relaxed)),
        );
        entity.set_synced_data(
            pumpkin_data::tracked_data::panda::EAT_COUNTER,
            VarInt(self.eat_counter.load(Ordering::Relaxed)),
        );
    }

    fn mob_interact(&self, player: &Arc<Player>, item_stack: &mut ItemStack) -> bool {
        if self.is_food(item_stack) && self.mob_entity.get_target().is_some() {
            self.got_bamboo.store(true, Ordering::Relaxed);
        }
        self.animal_interact(player, item_stack)
    }
}
