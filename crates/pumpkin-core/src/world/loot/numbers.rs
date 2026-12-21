//! Number providers beyond constant/uniform/binomial (vanilla `ContextIntProviders`/`ContextFloatProviders`) and the
//! conditions that only data packs use. Both are evaluated from their JSON.

use pumpkin_nbt::tag::NbtTag;
use pumpkin_util::loot_table::parser::parse_condition;
use pumpkin_util::random::{RandomGenerator, RandomImpl};
use serde_json::Value;

use super::{LootContextParameters, check_dynamic_condition};
use crate::command::CommandSource;
use crate::command::argument_types::argument_type::ArgumentType;
use crate::command::argument_types::nbt_path::{NbtPath, NbtPathArgumentType};
use crate::command::string_reader::StringReader;
use crate::entity::EntityBase;

fn type_name(value: &Value) -> &str {
    let name = value
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default();
    name.strip_prefix("minecraft:").unwrap_or(name)
}

pub(super) fn int_from_str(
    json: &str,
    params: &LootContextParameters<'_>,
    rng: &mut RandomGenerator,
) -> i32 {
    serde_json::from_str(json).map_or(0, |value| int(&value, params, rng))
}

pub(super) fn float_from_str(
    json: &str,
    params: &LootContextParameters<'_>,
    rng: &mut RandomGenerator,
) -> f32 {
    serde_json::from_str(json).map_or(0.0, |value| float(&value, params, rng))
}

/// `inputs`: one provider or a list of them.
fn inputs(value: &Value) -> &[Value] {
    value.get("inputs").map_or(&[], |inputs| {
        inputs
            .as_array()
            .map_or_else(|| std::slice::from_ref(inputs), Vec::as_slice)
    })
}

fn condition_passes(
    condition: &Value,
    params: &LootContextParameters<'_>,
    rng: &mut RandomGenerator,
) -> bool {
    parse_condition(condition)
        .is_some_and(|condition| check_dynamic_condition(&condition, false, false, params, rng))
}

/// `conditional`, `number_dispatcher` and `weighted_list` pick one nested provider.
fn pick<'a>(
    kind: &str,
    value: &'a Value,
    params: &LootContextParameters<'_>,
    rng: &mut RandomGenerator,
) -> Option<&'a Value> {
    match kind {
        "conditional" => {
            if condition_passes(value.get("condition")?, params, rng) {
                value.get("on_true")
            } else {
                value.get("on_false")
            }
        }
        "number_dispatcher" => value
            .get("cases")
            .and_then(Value::as_array)
            .and_then(|cases| {
                cases.iter().find(|case| {
                    case.get("condition")
                        .is_some_and(|condition| condition_passes(condition, params, rng))
                })
            })
            .and_then(|case| case.get("value"))
            .or_else(|| value.get("default")),
        "weighted_list" => {
            let list = value.get("distribution")?.as_array()?;
            let weight = |entry: &Value| {
                entry
                    .get("weight")
                    .and_then(Value::as_i64)
                    .map_or(0, |weight| weight.clamp(0, i64::from(i32::MAX)) as i32)
            };
            let total = list
                .iter()
                .fold(0i32, |sum, entry| sum.saturating_add(weight(entry)));
            if total <= 0 {
                return None;
            }
            let mut left = rng.next_bounded_i32(total);
            list.iter()
                .find(|entry| {
                    left -= weight(entry);
                    left < 0
                })
                .and_then(|entry| entry.get("data"))
        }
        _ => None,
    }
}

pub(super) fn context_entity<'a>(
    name: &str,
    params: &LootContextParameters<'a>,
) -> Option<&'a dyn EntityBase> {
    match name {
        "this" => params.this_entity,
        "attacker" | "killer" => params.killer_entity,
        "direct_attacker" | "direct_killer" => params.direct_killer_entity,
        "attacking_player" | "last_damage_player" | "killer_player" => params
            .killer_entity
            .filter(|entity| entity.get_player().is_some()),
        _ => None,
    }
}

fn score(holder: &str, objective: &str, params: &LootContextParameters<'_>) -> Option<i32> {
    params
        .world?
        .scoreboard
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get_score_value(holder, objective)
}

/// `ScoreboardNameProvider`: an entity of the context or a fixed name.
fn score_holder(target: &Value, params: &LootContextParameters<'_>) -> Option<String> {
    if let Some(name) = target.as_str() {
        return Some(context_entity(name, params)?.get_scoreboard_name());
    }
    if type_name(target) == "fixed" {
        return Some(target.get("name")?.as_str()?.to_owned());
    }
    Some(context_entity(target.get("target")?.as_str()?, params)?.get_scoreboard_name())
}

pub(super) fn nbt_path(path: &str) -> Option<NbtPath> {
    <NbtPathArgumentType as ArgumentType<CommandSource>>::parse(
        &NbtPathArgumentType,
        &mut StringReader::new(path),
    )
    .ok()
}

pub(super) fn storage_compound(id: &str, params: &LootContextParameters<'_>) -> Option<NbtTag> {
    let server = params.world?.server.upgrade()?;
    let key = if id.contains(':') {
        id.to_owned()
    } else {
        format!("minecraft:{id}")
    };
    let compound = server
        .command_storage
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get(&key)
        .cloned()
        .unwrap_or_default();
    Some(NbtTag::Compound(compound))
}

fn storage_number(value: &Value, params: &LootContextParameters<'_>) -> Option<f64> {
    let root = storage_compound(value.get("storage")?.as_str()?, params)?;
    let tags = nbt_path(value.get("path")?.as_str()?)?.get(&root).ok()?;
    let [tag] = tags.as_slice() else {
        return None;
    };
    Some(match tag {
        NbtTag::Byte(v) => f64::from(*v),
        NbtTag::Short(v) => f64::from(*v),
        NbtTag::Int(v) => f64::from(*v),
        NbtTag::Long(v) => *v as f64,
        NbtTag::Float(v) => f64::from(*v),
        NbtTag::Double(v) => *v,
        _ => return None,
    })
}

/// Vanilla `ContextIntProvider.getInt`: arithmetic errors give 0.
#[expect(
    clippy::too_many_lines,
    reason = "one flat sequence that follows vanilla's source"
)]
pub(super) fn int(
    value: &Value,
    params: &LootContextParameters<'_>,
    rng: &mut RandomGenerator,
) -> i32 {
    if let Some(number) = value.as_i64() {
        return i32::try_from(number).unwrap_or(0);
    }
    if let Some(number) = value.as_f64() {
        return number as i32;
    }
    let side = |key: &str, rng: &mut RandomGenerator| {
        value.get(key).map_or(0, |value| int(value, params, rng))
    };
    let all = |rng: &mut RandomGenerator| -> Vec<i64> {
        inputs(value)
            .iter()
            .map(|value| i64::from(int(value, params, rng)))
            .collect()
    };
    let narrow = |number: i64| i32::try_from(number).unwrap_or(0);
    match type_name(value) {
        "constant" => side("value", rng),
        "uniform" | "" => {
            let min = side("min", rng);
            let max = side("max", rng);
            if min >= max {
                min
            } else {
                min + rng.next_bounded_i32(max.saturating_sub(min).saturating_add(1))
            }
        }
        "binomial" => {
            let n = side("n", rng);
            let p = value.get("p").map_or(0.0, |p| float(p, params, rng));
            (0..n).filter(|_| rng.next_f32() < p).count() as i32
        }
        "add" => narrow(all(rng).into_iter().fold(0, i64::saturating_add)),
        "mul" => narrow(all(rng).into_iter().fold(1, i64::saturating_mul)),
        "avg" => {
            let values = all(rng);
            let count = values.len() as i64;
            let sum = values.into_iter().fold(0, i64::saturating_add);
            sum.checked_div(count).map_or(0, narrow)
        }
        "max" => narrow(all(rng).into_iter().max().unwrap_or(0)),
        "min" => narrow(all(rng).into_iter().min().unwrap_or(0)),
        "sub" => {
            let left = side("left", rng);
            left.checked_sub(side("right", rng)).unwrap_or(0)
        }
        "div" => {
            let left = side("left", rng);
            left.checked_div(side("right", rng)).unwrap_or(0)
        }
        "mod" => {
            let left = side("left", rng);
            left.checked_rem(side("right", rng)).unwrap_or(0)
        }
        "floor_div" => {
            let left = side("left", rng);
            let right = side("right", rng);
            left.checked_div(right).map_or(0, |quotient| {
                if left % right != 0 && (left < 0) != (right < 0) {
                    quotient - 1
                } else {
                    quotient
                }
            })
        }
        "floor_mod" => {
            let left = side("left", rng);
            let right = side("right", rng);
            left.checked_rem(right).map_or(0, |rest| {
                if rest != 0 && (rest < 0) != (right < 0) {
                    rest + right
                } else {
                    rest
                }
            })
        }
        "pow" => {
            let base = side("base", rng);
            let exponent = side("exponent", rng);
            u32::try_from(exponent)
                .ok()
                .and_then(|exponent| base.checked_pow(exponent))
                .unwrap_or(0)
        }
        "abs" => side("input", rng).checked_abs().unwrap_or(0),
        "negate" => side("input", rng).checked_neg().unwrap_or(0),
        "from_float" => value
            .get("input")
            .map_or(0, |input| float(input, params, rng) as i32),
        "storage" => storage_number(value, params)
            .map_or_else(|| side("fallback", rng), |number| number as i32),
        "score" => value
            .get("target")
            .and_then(|target| score_holder(target, params))
            .zip(value.get("score").and_then(Value::as_str))
            .and_then(|(holder, objective)| score(&holder, objective, params))
            .unwrap_or_else(|| side("fallback", rng)),
        kind @ ("conditional" | "number_dispatcher" | "weighted_list") => {
            pick(kind, value, params, rng).map_or(0, |value| int(value, params, rng))
        }
        other => {
            tracing::debug!("Unsupported int provider {other}");
            0
        }
    }
}

/// Vanilla `ContextFloatProvider.getFloat`.
pub(super) fn float(
    value: &Value,
    params: &LootContextParameters<'_>,
    rng: &mut RandomGenerator,
) -> f32 {
    if let Some(number) = value.as_f64() {
        return number as f32;
    }
    let side = |key: &str, rng: &mut RandomGenerator| {
        value
            .get(key)
            .map_or(0.0, |value| float(value, params, rng))
    };
    let all = |rng: &mut RandomGenerator| -> Vec<f32> {
        inputs(value)
            .iter()
            .map(|value| float(value, params, rng))
            .collect()
    };
    let result = match type_name(value) {
        "constant" => side("value", rng),
        "uniform" | "" => {
            let min = side("min", rng);
            let max = side("max", rng);
            if min >= max {
                min
            } else {
                min + rng.next_f32() * (max - min)
            }
        }
        "add" => all(rng).iter().sum(),
        "mul" => all(rng).iter().product(),
        "avg" => {
            let values = all(rng);
            values.iter().sum::<f32>() / values.len() as f32
        }
        "max" => all(rng).into_iter().reduce(f32::max).unwrap_or(0.0),
        "min" => all(rng).into_iter().reduce(f32::min).unwrap_or(0.0),
        "length" => all(rng).iter().map(|v| v * v).sum::<f32>().sqrt(),
        "sub" => side("left", rng) - side("right", rng),
        "div" => side("left", rng) / side("right", rng),
        "mod" => side("left", rng) % side("right", rng),
        "pow" => {
            let base = side("base", rng);
            base.powf(side("exponent", rng))
        }
        "abs" => side("input", rng).abs(),
        "negate" => -side("input", rng),
        "ceil" => side("input", rng).ceil(),
        "floor" => side("input", rng).floor(),
        // `Math.round`: half up
        "round" => (side("input", rng) + 0.5).floor(),
        "truncate" => side("input", rng).trunc(),
        "sqrt" => side("input", rng).sqrt(),
        "sin" => side("input", rng).sin(),
        "cos" => side("input", rng).cos(),
        "from_int" => value
            .get("input")
            .map_or(0.0, |input| int(input, params, rng) as f32),
        // vanilla `EnchantmentLevelProvider`: a level based value of the enchantment being evaluated
        "enchantment_level" => value.get("amount").map_or(0.0, |amount| {
            level_based_value(amount, params.enchantment_level.unwrap_or(0))
        }),
        "storage" => storage_number(value, params)
            .map_or_else(|| side("fallback", rng), |number| number as f32),
        kind @ ("conditional" | "number_dispatcher" | "weighted_list") => {
            pick(kind, value, params, rng).map_or(0.0, |value| float(value, params, rng))
        }
        other => {
            tracing::debug!("Unsupported float provider {other}");
            0.0
        }
    };
    if result.is_finite() { result } else { 0.0 }
}

/// Vanilla `LevelBasedValue` (a constant or one of the typed objects) at `level`.
pub fn level_based_value(value: &Value, level: i32) -> f32 {
    if let Some(number) = value.as_f64() {
        return number as f32;
    }
    let field = |name: &str| value.get(name).and_then(Value::as_f64).unwrap_or(0.0) as f32;
    let level_f = level as f32;
    match type_name(value) {
        "linear" => field("base") + field("per_level_above_first") * (level_f - 1.0),
        "levels_squared" => field("added") + level_f * level_f,
        "clamped" => value
            .get("value")
            .map_or(0.0, |inner| level_based_value(inner, level))
            .clamp(field("min"), field("max")),
        "fraction" => {
            let numerator = value
                .get("numerator")
                .map_or(0.0, |inner| level_based_value(inner, level));
            let denominator = value
                .get("denominator")
                .map_or(0.0, |inner| level_based_value(inner, level));
            if denominator == 0.0 {
                0.0
            } else {
                numerator / denominator
            }
        }
        "lookup" => usize::try_from(level - 1)
            .ok()
            .and_then(|index| {
                value
                    .get("values")
                    .and_then(Value::as_array)
                    .and_then(|values| values.get(index))
                    .and_then(Value::as_f64)
            })
            .map_or_else(
                || {
                    value
                        .get("fallback")
                        .map_or(0.0, |inner| level_based_value(inner, level))
                },
                |v| v as f32,
            ),
        _ => 0.0,
    }
}

/// `IntRangePredicate` / `FloatRangePredicate`: an exact value or `{min, max}` of providers.
fn in_range(
    actual: f64,
    range: Option<&Value>,
    integer: bool,
    params: &LootContextParameters<'_>,
    rng: &mut RandomGenerator,
) -> bool {
    let Some(range) = range else {
        return false;
    };
    let mut resolve = |value: &Value| {
        if integer {
            f64::from(int(value, params, rng))
        } else {
            f64::from(float(value, params, rng))
        }
    };
    if range.as_object().is_none_or(|map| map.contains_key("type")) {
        return actual == resolve(range);
    }
    range.get("min").is_none_or(|min| actual >= resolve(min))
        && range.get("max").is_none_or(|max| actual <= resolve(max))
}

/// `entity_scores`, `int_value_check`, `float_value_check`, `random_chance` with a provider and
/// `enchantment_active_check` (an enchantment effect context). `environment_attribute_check` needs a context a loot
/// table does not have here and fails.
pub(super) fn matches_other(
    condition: &Value,
    params: &LootContextParameters<'_>,
    rng: &mut RandomGenerator,
) -> bool {
    let name = condition
        .get("condition")
        .or_else(|| condition.get("type"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    match name.strip_prefix("minecraft:").unwrap_or(name) {
        "int_value_check" => {
            let actual = condition.get("value").map_or(0, |v| int(v, params, rng));
            in_range(f64::from(actual), condition.get("range"), true, params, rng)
        }
        "float_value_check" => {
            let actual = condition
                .get("value")
                .map_or(0.0, |v| float(v, params, rng));
            in_range(
                f64::from(actual),
                condition.get("range"),
                false,
                params,
                rng,
            )
        }
        // vanilla `RandomChance`: `chance` is a float provider
        "random_chance" => {
            let chance = condition
                .get("chance")
                .map_or(0.0, |v| float(v, params, rng));
            rng.next_f32() < chance
        }
        // vanilla `EnchantmentActiveCheck`: the effect is in force exactly when the context says so
        "enchantment_active_check" => {
            let expected = condition
                .get("active")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            params.enchantment_active == Some(expected)
        }
        "entity_scores" => {
            let Some(holder) = condition
                .get("entity")
                .and_then(Value::as_str)
                .and_then(|name| context_entity(name, params))
                .map(crate::entity::EntityBase::get_scoreboard_name)
            else {
                return false;
            };
            condition
                .get("scores")
                .and_then(Value::as_object)
                .is_some_and(|scores| {
                    scores.iter().all(|(objective, range)| {
                        score(&holder, objective, params).is_some_and(|actual| {
                            in_range(f64::from(actual), Some(range), true, params, rng)
                        })
                    })
                })
        }
        other => {
            tracing::debug!("Unsupported loot condition {other}");
            false
        }
    }
}
