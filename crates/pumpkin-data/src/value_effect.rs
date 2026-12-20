//! Vanilla `EnchantmentValueEffect` (add, all_of, multiply, remove_binomial, set), as the enchantment definitions' effect
//! components carry them. Lives here (not in `pumpkin-core`) because `ItemStack::hurt_and_break` needs the `item_damage`
//! effects (Unbreaking) and the data crate cannot see the engine: the engine installs [`ITEM_DAMAGE_EFFECTS`].

use std::sync::OnceLock;

use pumpkin_util::random::RandomImpl;

use crate::enchantment::LevelBasedValue;
use crate::item_stack::ItemStack;

#[derive(Debug, Clone)]
pub enum ValueEffect {
    Add(LevelBasedValue),
    Multiply(LevelBasedValue),
    Set(LevelBasedValue),
    RemoveBinomial(LevelBasedValue),
    AllOf(Vec<ValueEffect>),
}

impl ValueEffect {
    /// Vanilla `EnchantmentValueEffect.process(level, random, value)`.
    #[must_use]
    pub fn process<R: RandomImpl>(&self, level: i32, random: &mut R, value: f32) -> f32 {
        match self {
            Self::Add(amount) => value + amount.calculate(level),
            Self::Multiply(factor) => value * factor.calculate(level),
            Self::Set(amount) => amount.calculate(level),
            Self::AllOf(effects) => effects
                .iter()
                .fold(value, |v, effect| effect.process(level, random, v)),
            Self::RemoveBinomial(chance) => {
                value - Self::removed(chance.calculate(level), random, value) as f32
            }
        }
    }

    /// Vanilla `RemoveBinomial.process`: how many of `value` units are removed. Small counts draw one `nextFloat` per unit,
    /// large ones use the normal approximation (one `nextGaussian`).
    fn removed<R: RandomImpl>(chance: f32, random: &mut R, value: f32) -> i32 {
        if value <= 128.0 || value * chance < 20.0 || value * (1.0 - chance) < 20.0 {
            let mut removed = 0;
            let mut i = 0i32;
            while (i as f32) < value {
                if random.next_f32() < chance {
                    removed += 1;
                }
                i += 1;
            }
            removed
        } else {
            let mean = f64::from(value * chance).floor();
            let sd = f64::from(value * chance * (1.0 - chance)).sqrt();
            let x = mean + random.next_gaussian() * sd;
            // Java `Math.round(double)`: floor(x + 0.5) computed exactly, saturating, NaN -> 0
            let f = x.floor();
            let rounded = if x - f >= 0.5 { f + 1.0 } else { f };
            let rounded = if rounded.is_nan() { 0 } else { rounded as i64 };
            // Math.clamp(long, 0, (int) value)
            rounded.clamp(0, i64::from(value as i32)) as i32
        }
    }
}

/// The `minecraft:item_damage` value effects that apply to a stack (their `requirements` already checked), with the
/// enchantment level: installed by `pumpkin-core`'s enchantment engine.
pub type ItemDamageEffects = fn(&ItemStack) -> Vec<(i32, &'static ValueEffect)>;

pub static ITEM_DAMAGE_EFFECTS: OnceLock<ItemDamageEffects> = OnceLock::new();
