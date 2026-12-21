//! Pure state machine for a living entity's active effects, mirroring vanilla `MobEffectInstance`
//! (`update`, `tickServer`, hidden-effect chain) and the bookkeeping of `LivingEntity.addEffect` /
//! `tickEffects`.
//!
//! It is free of any world/entity access so it can be driven by the parity harness
//! (`tools/parity/harnesses/effects.py`).
//!
//! Behaviour in short:
//! * adding an effect of a type that is already active never simply overwrites it: a higher amplifier
//!   replaces the current one (the old one is kept as a "hidden" effect when it outlasts the new one), the
//!   same amplifier only extends the duration, a lower amplifier with a longer duration is parked as a
//!   hidden effect to resume later;
//! * an effect with a duration of one tick still applies its tick and is removed in the same pass;
//! * when an effect runs out and a hidden one is parked below it, the hidden one takes over.

use pumpkin_data::effect::StatusEffect;
use pumpkin_data::potion::Effect;
use rustc_hash::FxHashMap;

/// Duration value meaning "never expires".
pub const INFINITE_DURATION: i32 = -1;

/// An effect together with the weaker/shorter effects parked below it.
#[derive(Clone)]
pub struct EffectState {
    pub effect: Effect,
    pub hidden: Option<Box<Self>>,
}

pub type HiddenEffects = FxHashMap<&'static StatusEffect, Box<EffectState>>;

/// What `add_effect_to` did.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AddOutcome {
    /// There was no effect of that type; the new one is now active.
    Added,
    /// The existing effect changed (vanilla `update` returned true).
    Updated,
    /// The existing effect was left as it was (the new effect was weaker/shorter).
    Unchanged,
}

const fn is_infinite(e: &Effect) -> bool {
    e.duration == INFINITE_DURATION
}

/// Vanilla `isShorterDurationThan`: `this` is shorter than `other`.
const fn is_shorter_than(this: &Effect, other: &Effect) -> bool {
    !is_infinite(this) && (this.duration < other.duration || is_infinite(other))
}

impl EffectState {
    #[must_use]
    pub const fn new(effect: Effect) -> Self {
        Self {
            effect,
            hidden: None,
        }
    }

    fn copy_without_hidden(&self) -> Self {
        Self::new(self.effect.clone())
    }

    /// Vanilla `MobEffectInstance.update(other)`; `other` must be of the same type.
    pub fn update(&mut self, other: &Effect) -> bool {
        let mut changed = false;
        if other.amplifier > self.effect.amplifier {
            if is_shorter_than(other, &self.effect) {
                let old_hidden = self.hidden.take();
                let mut parked = self.copy_without_hidden();
                parked.hidden = old_hidden;
                self.hidden = Some(Box::new(parked));
            }
            self.effect.amplifier = other.amplifier;
            self.effect.duration = other.duration;
            changed = true;
        } else if is_shorter_than(&self.effect, other) {
            if other.amplifier == self.effect.amplifier {
                self.effect.duration = other.duration;
                changed = true;
            } else if let Some(hidden) = self.hidden.as_mut() {
                hidden.update(other);
            } else {
                self.hidden = Some(Box::new(Self::new(other.clone())));
            }
        }
        if (!other.ambient && self.effect.ambient) || changed {
            self.effect.ambient = other.ambient;
            changed = true;
        }
        if other.show_particles != self.effect.show_particles {
            self.effect.show_particles = other.show_particles;
            changed = true;
        }
        if other.show_icon != self.effect.show_icon {
            self.effect.show_icon = other.show_icon;
            changed = true;
        }
        changed
    }

    /// Vanilla `hasRemainingDuration`.
    #[must_use]
    pub const fn has_remaining_duration(&self) -> bool {
        is_infinite(&self.effect) || self.effect.duration > 0
    }

    fn tick_down(&mut self) {
        if let Some(hidden) = self.hidden.as_mut() {
            hidden.tick_down();
        }
        // Vanilla `mapDuration`: infinite and already-zero durations are left alone.
        if !is_infinite(&self.effect) && self.effect.duration != 0 {
            self.effect.duration -= 1;
        }
    }

    /// When this effect ran out and an effect is parked below it, that one takes over.
    fn downgrade_to_hidden(&mut self) -> bool {
        if self.effect.duration == 0
            && let Some(hidden) = self.hidden.take()
        {
            let Self {
                effect: h,
                hidden: next,
            } = *hidden;
            self.effect.duration = h.duration;
            self.effect.amplifier = h.amplifier;
            self.effect.ambient = h.ambient;
            self.effect.show_particles = h.show_particles;
            self.effect.show_icon = h.show_icon;
            self.hidden = next;
            true
        } else {
            false
        }
    }

    /// Vanilla `tickServer` without the entity-dependent tick action. `apply` is called with the
    /// duration used for the periodic-effect check (`tick_count` for infinite effects) when the effect
    /// has time left, before the duration is decremented. Returns `(still_active, downgraded)`.
    pub fn tick(&mut self, entity_age: i32, mut apply: impl FnMut(&Effect, i32)) -> (bool, bool) {
        if !self.has_remaining_duration() {
            return (false, false);
        }
        let tick_duration = if is_infinite(&self.effect) {
            entity_age
        } else {
            self.effect.duration
        };
        apply(&self.effect, tick_duration);
        self.tick_down();
        let downgraded = self.downgrade_to_hidden();
        (self.has_remaining_duration(), downgraded)
    }
}

/// `LivingEntity.addEffect` bookkeeping: put a new effect or `update` the existing one, keeping the
/// hidden chain in `hidden`.
#[expect(clippy::implicit_hasher, reason = "the maps are the default hasher's")]
pub fn add_effect_to(
    active: &mut FxHashMap<&'static StatusEffect, Effect>,
    hidden: &mut HiddenEffects,
    new: Effect,
) -> AddOutcome {
    let Some(current) = active.get_mut(new.effect_type) else {
        hidden.remove(new.effect_type);
        active.insert(new.effect_type, new);
        return AddOutcome::Added;
    };
    let mut state = EffectState {
        effect: current.clone(),
        hidden: hidden.remove(new.effect_type),
    };
    let changed = state.update(&new);
    *current = state.effect;
    if let Some(h) = state.hidden {
        hidden.insert(new.effect_type, h);
    }
    if changed {
        AddOutcome::Updated
    } else {
        AddOutcome::Unchanged
    }
}

/// Result of one `tick_effects_in` pass.
#[derive(Default)]
pub struct TickOutcome {
    /// Effects that expired and are gone.
    pub removed: Vec<&'static StatusEffect>,
    /// Effects whose values changed because a hidden effect took over.
    pub updated: Vec<&'static StatusEffect>,
}

/// One `LivingEntity.tickEffects` pass over every active effect. `apply` is invoked for every effect
/// that is still running before its duration is decremented.
#[expect(clippy::implicit_hasher, reason = "the maps are the default hasher's")]
pub fn tick_effects_in(
    active: &mut FxHashMap<&'static StatusEffect, Effect>,
    hidden: &mut HiddenEffects,
    entity_age: i32,
    mut apply: impl FnMut(&Effect, i32),
) -> TickOutcome {
    let mut outcome = TickOutcome::default();
    for (ty, effect) in active.iter_mut() {
        let mut state = EffectState {
            effect: effect.clone(),
            hidden: hidden.remove(ty),
        };
        let (alive, downgraded) = state.tick(entity_age, &mut apply);
        *effect = state.effect;
        if alive {
            if let Some(h) = state.hidden {
                hidden.insert(ty, h);
            }
            if downgraded {
                outcome.updated.push(ty);
            }
        } else {
            outcome.removed.push(ty);
        }
    }
    for ty in &outcome.removed {
        active.remove(ty);
        hidden.remove(ty);
    }
    outcome
}
