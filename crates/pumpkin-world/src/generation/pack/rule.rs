//! Vanilla `MaterialRules` (surface rules and conditions) from data pack documents.
use pumpkin_data::{
    Block, BlockState,
    biome::Biome,
    material_rule::{
        AboveYMaterialCondition, BadLandsMaterialRule, BiomeMaterialCondition, BlockMaterialRule,
        ConditionMaterialRule, DensityOreVeinMaterialRule, HoleMaterialCondition,
        MaterialCondition, MaterialRule, NoiseThresholdMaterialCondition, NotMaterialCondition,
        SequenceMaterialRule, StoneDepthMaterialCondition, SurfaceMaterialCondition,
        VerticalGradientMaterialCondition, WaterMaterialCondition,
    },
    noise_router::BaseVeinRouter,
    tag::{RegistryKey, get_tag_ids},
};
use pumpkin_util::{
    math::vertical_surface_type::VerticalSurfaceType,
    y_offset::{AboveBottom, Absolute, BelowTop, RelativeToSeaLevel, YOffset},
};
use serde_json::Value;

use super::{PackWorldgen, Result, block_state, full_id, json_bool};

/// Stands for "no rule matched" between the surface and carver stages.
pub const UNMATCHED: &Block = &Block::JIGSAW;

#[expect(
    clippy::struct_field_names,
    reason = "`rule` is the rule itself, next to what it needs"
)]
pub struct Rule {
    /// Whether the rule writes [`UNMATCHED`] where vanilla leaves the position empty.
    pub clears_unmatched: bool,
    pub rule: &'static MaterialRule,
    pub vein_routers: &'static [BaseVeinRouter],
    /// The block the noise stage fills solid terrain with before the rule replaces it.
    pub default_block: &'static BlockState,
}

struct Builder<'a> {
    pack: &'a PackWorldgen,
    veins: Vec<BaseVeinRouter>,
    depth: u32,
    nodes: u32,
}

pub fn surface_rule(pack: &PackWorldgen, value: &Value) -> Result<Rule> {
    let mut builder = Builder {
        pack,
        veins: Vec::new(),
        depth: 0,
        nodes: 0,
    };
    let rule = builder.rule(value)?;
    let mut clears_unmatched = false;
    let (rule, default_block) = if let Some(state) = final_block(&rule) {
        (rule, state)
    } else {
        // vanilla leaves a position no rule matches empty, but carvers still see it as solid terrain: mark it
        // and clear the marks after carving
        let unmatched = MaterialRule::Block(BlockMaterialRule {
            result_state: UNMATCHED.default_state,
        });
        clears_unmatched = true;
        let sequence = vec![rule, unmatched].leak();
        (
            MaterialRule::Sequence(SequenceMaterialRule { sequence }),
            Block::STONE.default_state,
        )
    };
    Ok(Rule {
        rule: Box::leak(Box::new(rule)),
        vein_routers: builder.veins.leak(),
        default_block,
        clears_unmatched,
    })
}

/// The unconditional block a rule ends in.
fn final_block(rule: &MaterialRule) -> Option<&'static BlockState> {
    match rule {
        MaterialRule::Block(block) => Some(block.result_state),
        MaterialRule::Sequence(sequence) => sequence.sequence.last().and_then(final_block),
        _ => None,
    }
}

fn strip(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

fn integer(value: &Value, name: &str) -> Result<i32> {
    value
        .get(name)
        .and_then(Value::as_i64)
        .and_then(|i| i32::try_from(i).ok())
        .ok_or_else(|| format!("missing integer {name} in {value}"))
}

fn boolean(value: &Value, name: &str) -> Result<bool> {
    value
        .get(name)
        .and_then(json_bool)
        .ok_or_else(|| format!("missing boolean {name} in {value}"))
}

/// Vanilla `VerticalAnchor`.
fn anchor(value: &Value) -> Result<YOffset> {
    let get = |name: &str| {
        value
            .get(name)
            .and_then(Value::as_i64)
            .and_then(|i| i16::try_from(i).ok())
    };
    get("absolute").map_or_else(
        || {
            get("above_bottom").map_or_else(
                || {
                    get("below_top").map_or_else(
                        || {
                            get("relative_to_sea_level").map_or_else(
                                || Err(format!("not a vertical anchor: {value}")),
                                |relative_to_sea_level| {
                                    Ok(YOffset::RelativeToSeaLevel(RelativeToSeaLevel {
                                        relative_to_sea_level,
                                    }))
                                },
                            )
                        },
                        |below_top| Ok(YOffset::BelowTop(BelowTop { below_top })),
                    )
                },
                |above_bottom| Ok(YOffset::AboveBottom(AboveBottom { above_bottom })),
            )
        },
        |absolute| Ok(YOffset::Absolute(Absolute { absolute })),
    )
}

/// `biome_is`: an id, a `#tag` or a list of ids.
fn biomes(value: &Value, out: &mut Vec<&'static Biome>) -> Result<()> {
    match value {
        Value::String(id) => {
            if let Some(tag) = id.strip_prefix('#') {
                let ids = get_tag_ids(RegistryKey::WorldgenBiome, &full_id(tag))
                    .ok_or_else(|| format!("unknown biome tag {id}"))?;
                out.extend(
                    ids.iter()
                        .filter_map(|&id| u8::try_from(id).ok().and_then(Biome::from_id)),
                );
            } else {
                // a biome Pumpkin does not know matches nothing
                out.extend(Biome::from_name(strip(id)));
            }
        }
        Value::Array(list) => {
            for entry in list {
                biomes(entry, out)?;
            }
        }
        other => return Err(format!("not a biome list: {other}")),
    }
    Ok(())
}

impl Builder<'_> {
    fn enter(&mut self) -> Result<()> {
        self.depth += 1;
        self.nodes += 1;
        if self.depth > 256 || self.nodes > 100_000 {
            return Err("material rules nest too deep (a reference cycle?)".to_owned());
        }
        Ok(())
    }

    /// An inline object, or the document a string names.
    fn resolve(&self, registry: &'static str, value: &Value) -> Result<Value> {
        match value {
            Value::String(id) => self
                .pack
                .document(registry, id)
                .ok_or_else(|| format!("unknown {registry} {id}")),
            other => Ok(other.clone()),
        }
    }

    fn rule(&mut self, value: &Value) -> Result<MaterialRule> {
        self.enter()?;
        let value = self.resolve("material_rule", value)?;
        let rule = if value.is_string() {
            self.rule(&value)?
        } else {
            let kind = value
                .get("type")
                .and_then(Value::as_str)
                .ok_or_else(|| format!("material rule without a type: {value}"))?;
            match strip(kind) {
                "block" => MaterialRule::Block(BlockMaterialRule {
                    result_state: block_state(
                        value
                            .get("result_state")
                            .ok_or("block rule without result_state")?,
                    )?,
                }),
                "sequence" => {
                    let list = value
                        .get("sequence")
                        .and_then(Value::as_array)
                        .filter(|list| !list.is_empty())
                        .ok_or("Need at least 1 rule for a sequence")?;
                    let sequence = list
                        .iter()
                        .map(|entry| self.rule(entry))
                        .collect::<Result<Vec<_>>>()?;
                    MaterialRule::Sequence(SequenceMaterialRule {
                        sequence: sequence.leak(),
                    })
                }
                "condition" => {
                    let if_true = self.condition(
                        value
                            .get("if_true")
                            .ok_or("condition rule without if_true")?,
                    )?;
                    let then_run = self.rule(
                        value
                            .get("then_run")
                            .ok_or("condition rule without then_run")?,
                    )?;
                    MaterialRule::Condition(ConditionMaterialRule {
                        if_true,
                        then_run: Box::leak(Box::new(then_run)),
                    })
                }
                "bandlands" => MaterialRule::Badlands(BadLandsMaterialRule),
                "ore_vein" => {
                    let state = |name: &str| {
                        block_state(
                            value
                                .get(name)
                                .ok_or_else(|| format!("ore_vein without {name}"))?,
                        )
                    };
                    let rule = DensityOreVeinMaterialRule {
                        ore_block: state("ore_block")?,
                        raw_ore_block: state("raw_ore_block")?,
                        filler_block: state("filler_block")?,
                        raw_ore_chance: value
                            .get("raw_ore_chance")
                            .and_then(Value::as_f64)
                            .ok_or("ore_vein without raw_ore_chance")?
                            as f32,
                        router: self.veins.len(),
                    };
                    let router = super::router::vein_router(self.pack, &value)?;
                    self.veins.push(router);
                    MaterialRule::DensityOreVein(rule)
                }
                other => return Err(format!("unknown material rule type {other}")),
            }
        };
        self.depth -= 1;
        Ok(rule)
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    fn condition(&mut self, value: &Value) -> Result<MaterialCondition> {
        self.enter()?;
        let value = self.resolve("material_condition", value)?;
        let condition = if value.is_string() {
            self.condition(&value)?
        } else {
            let kind = value
                .get("type")
                .and_then(Value::as_str)
                .ok_or_else(|| format!("material condition without a type: {value}"))?;
            match strip(kind) {
                "biome" => {
                    let mut biome_is = Vec::new();
                    biomes(
                        value
                            .get("biome_is")
                            .ok_or("biome condition without biome_is")?,
                        &mut biome_is,
                    )?;
                    MaterialCondition::Biome(BiomeMaterialCondition {
                        biome_is: biome_is.leak(),
                    })
                }
                "noise_threshold" => {
                    let number = |name: &str| {
                        value
                            .get(name)
                            .and_then(Value::as_f64)
                            .ok_or_else(|| format!("noise_threshold without {name}"))
                    };
                    let noise = value
                        .get("noise")
                        .and_then(Value::as_str)
                        .ok_or("noise_threshold without noise")?;
                    let parameters = self.pack.noise(noise)?;
                    MaterialCondition::NoiseThreshold(NoiseThresholdMaterialCondition {
                        noise: pumpkin_data::chunk::DoublePerlinNoiseParameters {
                            id: parameters.id,
                            first_octave: parameters.first_octave,
                            amplitudes: parameters.amplitudes,
                            lo: parameters.lo,
                            hi: parameters.hi,
                            string_hash: parameters.string_hash,
                            shape: parameters.shape,
                        },
                        min_threshold: number("min_threshold")?,
                        max_threshold: number("max_threshold")?,
                        is_3d: value.get("is_3d").and_then(json_bool).unwrap_or(false),
                    })
                }
                "vertical_gradient" => {
                    let name = value
                        .get("random_name")
                        .and_then(Value::as_str)
                        .ok_or("vertical_gradient without random_name")?;
                    let hash = md5::compute(full_id(name).as_bytes());
                    let (lo, hi) = hash.0.split_at(8);
                    let word =
                        |bytes: &[u8]| u64::from_be_bytes(bytes.try_into().unwrap_or_default());
                    MaterialCondition::VerticalGradient(VerticalGradientMaterialCondition {
                        random_lo: word(lo),
                        random_hi: word(hi),
                        true_at_and_below: anchor(
                            value
                                .get("true_at_and_below")
                                .ok_or("vertical_gradient without true_at_and_below")?,
                        )?,
                        false_at_and_above: anchor(
                            value
                                .get("false_at_and_above")
                                .ok_or("vertical_gradient without false_at_and_above")?,
                        )?,
                    })
                }
                "y_above" => MaterialCondition::YAbove(AboveYMaterialCondition {
                    anchor: anchor(value.get("anchor").ok_or("y_above without anchor")?)?,
                    surface_depth_multiplier: integer(&value, "surface_depth_multiplier")?,
                    add_stone_depth: boolean(&value, "add_stone_depth")?,
                }),
                "water" => MaterialCondition::Water(WaterMaterialCondition {
                    offset: integer(&value, "offset")?,
                    surface_depth_multiplier: integer(&value, "surface_depth_multiplier")?,
                    add_stone_depth: boolean(&value, "add_stone_depth")?,
                }),
                "temperature" => MaterialCondition::Temperature,
                "steep" => MaterialCondition::Steep,
                "not" => {
                    let invert =
                        self.condition(value.get("invert").ok_or("not without invert")?)?;
                    MaterialCondition::Not(NotMaterialCondition {
                        invert: Box::leak(Box::new(invert)),
                    })
                }
                "hole" => MaterialCondition::Hole(HoleMaterialCondition),
                "above_preliminary_surface" => {
                    MaterialCondition::AbovePreliminarySurface(SurfaceMaterialCondition)
                }
                "stone_depth" => MaterialCondition::StoneDepth(StoneDepthMaterialCondition {
                    offset: integer(&value, "offset")?,
                    add_surface_depth: boolean(&value, "add_surface_depth")?,
                    secondary_depth_range: integer(&value, "secondary_depth_range")?,
                    surface_type: match value.get("surface_type").and_then(Value::as_str) {
                        Some("floor") => VerticalSurfaceType::Floor,
                        Some("ceiling") => VerticalSurfaceType::Ceiling,
                        other => return Err(format!("unknown surface_type {other:?}")),
                    },
                }),
                other => return Err(format!("unknown material condition type {other}")),
            }
        };
        self.depth -= 1;
        Ok(condition)
    }
}
