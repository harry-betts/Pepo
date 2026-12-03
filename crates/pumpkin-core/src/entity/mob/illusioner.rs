use std::sync::atomic::{AtomicI32, AtomicU8, Ordering};
use std::sync::{Arc, Weak};

use pumpkin_data::effect::StatusEffect;
use pumpkin_data::entity::EntityType;
use pumpkin_data::potion::Effect;
use pumpkin_data::sound::Sound;
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_util::difficulty::Difficulty;

use crate::entity::ai::behavior::fleeing::{self, Flee};
use crate::entity::ai::behavior::hunting::{self, Hunt};
use crate::entity::ai::control::LookControlTrait;
use crate::entity::ai::target_match::TargetMatch;
use crate::entity::mob::equipment::RegionalDifficulty;
use crate::entity::mob::evoker::IllagerSpell;
use crate::entity::{
    Entity, EntityBase,
    ai::goal::{
        Controls, Goal, bow_attack::BowAttackGoal, look_at_entity::LookAtEntityGoal,
        swim::SwimGoal, to_goal_ticks, wander_around::WanderAroundGoal,
    },
    mob::{
        Mob, MobEntity,
        patrol::{LongDistancePatrolGoal, PatrolData, PatrollingMonster},
        raider::{
            self, ObtainRaidLeaderBannerGoal, PathfindToRaidGoal, Raider, RaiderCelebrationGoal,
            RaiderData, RaiderMoveThroughVillageGoal,
        },
    },
};

const ILLUSIONER_FLEES: &[Flee] = &[raider::flee_creaking(3, 1.0, 1.2)];

const ILLUSIONER_HUNTS: &[Hunt] = &[
    Hunt::new(2, TargetMatch::Type(&EntityType::PLAYER), true).forget_unseen_after(300),
    Hunt::new(3, TargetMatch::VILLAGER_LIKE, false).forget_unseen_after(300),
    Hunt::new(3, TargetMatch::Type(&EntityType::IRON_GOLEM), false).forget_unseen_after(300),
];

pub struct IllusionerEntity {
    pub mob_entity: MobEntity,
    pub raider_data: RaiderData,
    spell_casting_tick_count: AtomicI32,
    current_spell: AtomicU8,
}

impl IllusionerEntity {
    #[must_use]
    pub fn new(entity: Entity) -> Arc<Self> {
        let mob_entity = MobEntity::new(entity);
        let illusioner = Self {
            mob_entity,
            raider_data: RaiderData::default(),
            spell_casting_tick_count: AtomicI32::new(0),
            current_spell: AtomicU8::new(IllagerSpell::None as u8),
        };
        let mob_arc = Arc::new(illusioner);
        let spell_weak: Weak<Self> = Arc::downgrade(&mob_arc);
        let mob_weak: Weak<dyn Mob> = {
            let mob_arc: Arc<dyn Mob> = mob_arc.clone();
            Arc::downgrade(&mob_arc)
        };

        {
            let goal_selector = &mob_arc.mob_entity.goals_selector;

            goal_selector.add_goal(0, Box::new(SwimGoal::default()));
            goal_selector.add_goal(1, Box::new(IllusionerCastingGoal(spell_weak.clone())));
            goal_selector.add_goal(1, Box::new(ObtainRaidLeaderBannerGoal::default()));
            fleeing::apply(goal_selector, ILLUSIONER_FLEES);
            goal_selector.add_goal(3, Box::new(PathfindToRaidGoal::default()));
            goal_selector.add_goal(
                4,
                Box::new(IllusionerSpellGoal::new(spell_weak.clone(), Spell::Mirror)),
            );
            goal_selector.add_goal(4, Box::new(LongDistancePatrolGoal::new(0.7, 0.595)));
            goal_selector.add_goal(4, Box::new(RaiderMoveThroughVillageGoal::new(1.05)));
            goal_selector.add_goal(
                5,
                Box::new(IllusionerSpellGoal::new(spell_weak, Spell::Blindness)),
            );
            goal_selector.add_goal(5, Box::new(RaiderCelebrationGoal));
            goal_selector.add_goal(6, Box::new(BowAttackGoal::new(0.5, 20, 15.0)));
            goal_selector.add_goal(8, Box::new(WanderAroundGoal::new(0.6)));
            goal_selector.add_goal(
                9,
                Box::new(LookAtEntityGoal::new(
                    mob_weak.clone(),
                    &EntityType::PLAYER,
                    3.0,
                    1.0,
                    false,
                )),
            );
            goal_selector.add_goal(
                10,
                Box::new(LookAtEntityGoal::matching(
                    mob_weak,
                    TargetMatch::Mob,
                    8.0,
                    0.02,
                    false,
                )),
            );

            let target_selector = &mob_arc.mob_entity.target_selector;
            target_selector.add_goal(1, raider::revenge_goal());
            hunting::apply(target_selector, &mob_arc.mob_entity, ILLUSIONER_HUNTS);
        };

        mob_arc
    }

    fn is_casting_spell(&self) -> bool {
        self.spell_casting_tick_count.load(Ordering::Relaxed) > 0
    }

    fn set_is_casting_spell(&self, spell: IllagerSpell) {
        self.current_spell.store(spell as u8, Ordering::Relaxed);
        self.mob_entity.living_entity.entity.set_synced_data(
            pumpkin_data::tracked_data::illusioner::DATA_SPELL_CASTING_ID,
            spell as u8 as i8,
        );
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Spell {
    Mirror,
    Blindness,
}

/// Vanilla `SpellcasterIllager.SpellcasterCastingSpellGoal`: stands still while a spell is cast.
struct IllusionerCastingGoal(Weak<IllusionerEntity>);

impl Goal for IllusionerCastingGoal {
    fn can_start(&mut self, _mob: &dyn Mob) -> bool {
        self.0.upgrade().is_some_and(|m| m.is_casting_spell())
    }

    fn should_continue(&mut self, _mob: &dyn Mob) -> bool {
        self.0.upgrade().is_some_and(|m| m.is_casting_spell())
    }

    fn start(&mut self, mob: &dyn Mob) {
        mob.get_mob_entity().steered().navigator().stop();
    }

    fn tick(&mut self, mob: &dyn Mob) {
        if let Some(target) = mob.get_mob_entity().get_target() {
            let (yaw, pitch) = (mob.get_max_head_rotation(), mob.get_max_look_pitch_change());
            mob.get_mob_entity()
                .look_control
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .look_at_entity_with_range(&target, yaw, pitch);
        }
    }

    fn stop(&mut self, _mob: &dyn Mob) {
        if let Some(m) = self.0.upgrade() {
            m.set_is_casting_spell(IllagerSpell::None);
        }
    }

    fn controls(&self) -> Controls {
        Controls::MOVE | Controls::LOOK
    }
}

/// Vanilla `Illusioner.IllusionerMirrorSpellGoal` / `IllusionerBlindnessSpellGoal` (`SpellcasterUseSpellGoal`: 20 tick warm-up,
/// casting time 20, interval 340 / 180). Mirror: invisibility for 1200 ticks on itself while not already invisible.
/// Blindness: 400 ticks of blindness on a target it has not blinded last, only when the regional difficulty at the target
/// is above 2 (hard in practice).
struct IllusionerSpellGoal {
    illusioner: Weak<IllusionerEntity>,
    spell: Spell,
    warmup_delay: i32,
    next_attack_tick: i32,
    last_target_id: i32,
}

impl IllusionerSpellGoal {
    const fn new(illusioner: Weak<IllusionerEntity>, spell: Spell) -> Self {
        Self {
            illusioner,
            spell,
            warmup_delay: 0,
            next_attack_tick: 0,
            last_target_id: 0,
        }
    }
}

impl Goal for IllusionerSpellGoal {
    fn can_start(&mut self, _mob: &dyn Mob) -> bool {
        let Some(m) = self.illusioner.upgrade() else {
            return false;
        };
        let Some(target) = m.mob_entity.get_target() else {
            return false;
        };
        if target
            .get_living_entity()
            .is_none_or(|l| !l.entity.is_alive() || l.is_dead_or_dying())
        {
            return false;
        }
        if m.is_casting_spell()
            || m.mob_entity
                .living_entity
                .entity
                .tick_count
                .load(Ordering::Relaxed)
                < self.next_attack_tick
        {
            return false;
        }
        match self.spell {
            Spell::Mirror => !m
                .mob_entity
                .living_entity
                .has_effect(&StatusEffect::INVISIBILITY),
            Spell::Blindness => {
                if target.get_entity().entity_id == self.last_target_id {
                    return false;
                }
                let world = target.get_entity().world.load_full();
                let difficulty = world.level_info.load().difficulty;
                difficulty != Difficulty::Peaceful
                    && RegionalDifficulty::at(&world, m.mob_entity.living_entity.entity.pos.load())
                        .effective_difficulty
                        > 2.0
            }
        }
    }

    fn should_continue(&mut self, _mob: &dyn Mob) -> bool {
        self.warmup_delay > 0
            && self.illusioner.upgrade().is_some_and(|m| {
                m.mob_entity.get_target().is_some_and(|t| {
                    t.get_living_entity()
                        .is_some_and(|l| l.entity.is_alive() && !l.is_dead_or_dying())
                })
            })
    }

    fn start(&mut self, _mob: &dyn Mob) {
        let Some(m) = self.illusioner.upgrade() else {
            return;
        };
        self.warmup_delay = to_goal_ticks(20);
        m.spell_casting_tick_count.store(20, Ordering::Relaxed);
        let entity = &m.mob_entity.living_entity.entity;
        let interval = match self.spell {
            Spell::Mirror => 340,
            Spell::Blindness => 180,
        };
        self.next_attack_tick = entity.tick_count.load(Ordering::Relaxed) + interval;
        if self.spell == Spell::Blindness
            && let Some(t) = m.mob_entity.get_target()
        {
            self.last_target_id = t.get_entity().entity_id;
        }
        entity.play_sound(match self.spell {
            Spell::Mirror => Sound::EntityIllusionerPrepareMirror,
            Spell::Blindness => Sound::EntityIllusionerPrepareBlindness,
        });
        m.set_is_casting_spell(match self.spell {
            Spell::Mirror => IllagerSpell::Disappear,
            Spell::Blindness => IllagerSpell::Blindness,
        });
    }

    fn tick(&mut self, _mob: &dyn Mob) {
        self.warmup_delay -= 1;
        if self.warmup_delay != 0 {
            return;
        }
        let Some(m) = self.illusioner.upgrade() else {
            return;
        };
        match self.spell {
            Spell::Mirror => m.mob_entity.living_entity.add_effect(Effect {
                effect_type: &StatusEffect::INVISIBILITY,
                duration: 1200,
                amplifier: 0,
                ambient: false,
                show_particles: true,
                show_icon: true,
                blend: false,
            }),
            Spell::Blindness => {
                if let Some(living) = m
                    .mob_entity
                    .get_target()
                    .as_ref()
                    .and_then(|t| t.get_living_entity())
                {
                    living.add_effect(Effect {
                        effect_type: &StatusEffect::BLINDNESS,
                        duration: 400,
                        amplifier: 0,
                        ambient: false,
                        show_particles: true,
                        show_icon: true,
                        blend: false,
                    });
                }
            }
        }
        m.mob_entity
            .living_entity
            .entity
            .play_sound(Sound::EntityIllusionerCastSpell);
    }

    fn controls(&self) -> Controls {
        Controls::empty()
    }
}

impl Mob for IllusionerEntity {
    fn get_mob_entity(&self) -> &MobEntity {
        &self.mob_entity
    }

    fn as_patrolling_monster(&self) -> Option<&dyn PatrollingMonster> {
        Some(self)
    }

    fn as_raider(&self) -> Option<&dyn Raider> {
        Some(self)
    }

    fn mob_write_nbt(&self, nbt: &mut NbtCompound) {
        self.write_raider_nbt(nbt);
        nbt.put_int(
            "SpellTicks",
            self.spell_casting_tick_count.load(Ordering::Relaxed),
        );
    }

    fn mob_read_nbt(&self, nbt: &NbtCompound) {
        self.read_raider_nbt(nbt);
        if let Some(ticks) = nbt.get_int("SpellTicks") {
            self.spell_casting_tick_count
                .store(ticks, Ordering::Relaxed);
        }
    }

    /// Vanilla `SpellcasterIllager.customServerAiStep`: the casting time counts down.
    fn mob_tick(&self, _caller: &dyn EntityBase) {
        let ticks = self.spell_casting_tick_count.load(Ordering::Relaxed);
        if ticks > 0 {
            self.spell_casting_tick_count
                .store(ticks - 1, Ordering::Relaxed);
        }
    }
}

impl PatrollingMonster for IllusionerEntity {
    fn get_patrol_data(&self) -> &PatrolData {
        &self.raider_data.patrol_data
    }
}

impl Raider for IllusionerEntity {
    fn get_raider_data(&self) -> &RaiderData {
        &self.raider_data
    }

    fn get_celebrate_sound(&self) -> Sound {
        Sound::EntityEvokerCelebrate
    }
}
