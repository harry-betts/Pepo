use super::Digest;
use crate::Block;
use crate::Enchantment;
use crate::attributes::Attributes;
use crate::damage::DamageType;
use crate::data_component_impl::basic::SoundEvent;
use crate::data_component_impl::{
    ConsumeEffect, DataComponentImpl, EquipmentSlot, IDSet, IdOr, StatusEffectInstance,
    get_f32_hash, get_i32_hash, get_idor, get_idor_hash, get_idset_hash, get_optional_idor,
    get_str_hash, put_idor,
};
use crate::entity_type::EntityType;
use crate::item::Item;
use crate::item_stack::ItemStack;
use crate::sound::Sound;
use crate::tag::Taggable;
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_nbt::tag::NbtTag;
use std::borrow::Cow;
use std::hash::Hash;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Operation {
    AddValue,
    AddMultipliedBase,
    AddMultipliedTotal,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Modifier {
    pub r#type: &'static Attributes,
    pub id: &'static str,
    pub amount: f64,
    pub operation: Operation,
    pub slot: crate::AttributeModifierSlot,
}
impl Hash for Modifier {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.r#type.hash(state);
        self.id.hash(state);
        unsafe { (*(&raw const self.amount).cast::<u64>()).hash(state) };
        self.operation.hash(state);
        self.slot.hash(state);
    }
}

#[derive(Clone, Debug, Hash, PartialEq)]
pub struct AttributeModifiersImpl {
    pub attribute_modifiers: Cow<'static, [Modifier]>,
}
fn intern_modifier_id(id: &str) -> &'static str {
    use std::collections::HashSet;
    use std::sync::{Mutex, OnceLock};
    static IDS: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
    let mut ids = IDS
        .get_or_init(|| Mutex::new(HashSet::new()))
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(existing) = ids.get(id) {
        return existing;
    }
    let leaked: &'static str = Box::leak(id.to_owned().into_boxed_str());
    ids.insert(leaked);
    leaked
}

const fn operation_name(operation: Operation) -> &'static str {
    match operation {
        Operation::AddValue => "add_value",
        Operation::AddMultipliedBase => "add_multiplied_base",
        Operation::AddMultipliedTotal => "add_multiplied_total",
    }
}

const fn slot_name(slot: &crate::AttributeModifierSlot) -> &'static str {
    use crate::AttributeModifierSlot as S;
    match slot {
        S::Any => "any",
        S::MainHand => "mainhand",
        S::OffHand => "offhand",
        S::Hand => "hand",
        S::Feet => "feet",
        S::Legs => "legs",
        S::Chest => "chest",
        S::Head => "head",
        S::Armor => "armor",
        S::Body => "body",
        S::Saddle => "saddle",
    }
}

fn read_modifier(entry: &NbtTag) -> Option<Modifier> {
    use crate::AttributeModifierSlot as S;
    let entry = entry.extract_compound()?;
    let name = entry.get_string("type")?;
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    let attribute = Attributes::ALL.iter().find(|attribute| {
        attribute
            .name
            .strip_prefix("minecraft:")
            .unwrap_or(attribute.name)
            == name
    })?;
    let id = entry.get_string("id")?;
    let amount = match entry.get("amount")? {
        NbtTag::Double(v) => *v,
        NbtTag::Float(v) => f64::from(*v),
        NbtTag::Int(v) => f64::from(*v),
        NbtTag::Short(v) => f64::from(*v),
        NbtTag::Byte(v) => f64::from(*v),
        NbtTag::Long(v) => *v as f64,
        _ => return None,
    };
    let operation = entry.get_string("operation")?;
    let operation = match operation.strip_prefix("minecraft:").unwrap_or(operation) {
        "add_value" => Operation::AddValue,
        "add_multiplied_base" => Operation::AddMultipliedBase,
        "add_multiplied_total" => Operation::AddMultipliedTotal,
        _ => return None,
    };
    let slot = match entry.get_string("slot").unwrap_or("any") {
        "any" => S::Any,
        "mainhand" => S::MainHand,
        "offhand" => S::OffHand,
        "hand" => S::Hand,
        "feet" => S::Feet,
        "legs" => S::Legs,
        "chest" => S::Chest,
        "head" => S::Head,
        "armor" => S::Armor,
        "body" => S::Body,
        "saddle" => S::Saddle,
        _ => return None,
    };
    Some(Modifier {
        r#type: attribute,
        id: intern_modifier_id(id),
        amount,
        operation,
        slot,
    })
}

impl AttributeModifiersImpl {
    /// Vanilla `ItemAttributeModifiers.CODEC`: a list of entries (`type`, `id`, `amount`, `operation`, optional
    /// `slot`), also accepted as `{modifiers: [...]}`.
    pub fn read_data(data: &NbtTag) -> Option<Self> {
        let list = match data {
            NbtTag::List(list) => list.as_slice(),
            NbtTag::Compound(compound) => compound.get_list("modifiers")?,
            _ => return None,
        };
        let modifiers = list.iter().map(read_modifier).collect::<Option<Vec<_>>>()?;
        Some(Self {
            attribute_modifiers: Cow::Owned(modifiers),
        })
    }
}
impl DataComponentImpl for AttributeModifiersImpl {
    fn write_data(&self) -> NbtTag {
        NbtTag::List(
            self.attribute_modifiers
                .iter()
                .map(|modifier| {
                    let mut entry = NbtCompound::new();
                    entry.put_string("type", modifier.r#type.name.to_string());
                    entry.put_string("id", modifier.id.to_string());
                    entry.put_double("amount", modifier.amount);
                    entry.put_string("operation", operation_name(modifier.operation).to_string());
                    let slot = slot_name(&modifier.slot);
                    if slot != "any" {
                        // `optionalFieldOf("slot", EquipmentSlotGroup.ANY)`: the default is not written
                        entry.put_string("slot", slot.to_string());
                    }
                    NbtTag::Compound(entry)
                })
                .collect(),
        )
    }
    default_impl!(AttributeModifiers);
}

/// Vanilla `ItemEnchantments.LEVEL_CODEC` bounds encoded levels to 1..=255.
pub const MAX_ENCHANTMENT_LEVEL: i32 = 255;

/// Reads the `ItemEnchantments` map shared by `enchantments` and
/// `stored_enchantments`, rejecting levels the client refuses to decode.
fn read_enchantment_levels(data: &NbtTag) -> Option<Vec<(&'static Enchantment, i32)>> {
    let compound = data.extract_compound()?;
    let levels = &compound.child_tags;
    let mut enchantments = Vec::with_capacity(levels.len());
    for (name, level) in levels {
        let enchantment = crate::dynamic_enchantments::lookup(name.as_ref())
            .or_else(|| crate::dynamic_enchantments::lookup(&format!("minecraft:{name}")))?;
        let level = level.extract_int()?;
        if !(1..=MAX_ENCHANTMENT_LEVEL).contains(&level) {
            return None;
        }
        enchantments.push((enchantment, level));
    }
    // The compound is a `HashMap`: a fixed (registry) order keeps the encoded component stable.
    enchantments.sort_unstable_by_key(|(enchantment, _)| enchantment.id);
    Some(enchantments)
}

#[derive(Clone, Hash, PartialEq, Eq, Default)]
pub struct EnchantmentsImpl {
    pub enchantment: Cow<'static, [(&'static Enchantment, i32)]>,
}
impl EnchantmentsImpl {
    pub fn read_data(data: &NbtTag) -> Option<Self> {
        Some(Self {
            enchantment: Cow::from(read_enchantment_levels(data)?),
        })
    }
}
impl DataComponentImpl for EnchantmentsImpl {
    fn write_data(&self) -> NbtTag {
        let mut data = NbtCompound::new();
        for (enc, level) in self.enchantment.iter() {
            data.put_int(enc.name, *level);
        }
        NbtTag::Compound(data)
    }
    fn get_hash(&self) -> i32 {
        let mut digest = Digest::new();
        digest.update(&[2u8]);
        for (enc, level) in self.enchantment.iter() {
            digest.update(&get_str_hash(enc.name).to_le_bytes());
            digest.update(&get_i32_hash(*level).to_le_bytes());
        }
        digest.update(&[3u8]);
        digest.finalize() as i32
    }
    default_impl!(Enchantments);
}

fn block_predicate_matches(predicate: &NbtTag, block: &Block) -> bool {
    match predicate {
        NbtTag::Compound(c) => {
            if let Some(list) = c.get_list("predicates") {
                return list.iter().any(|p| block_predicate_matches(p, block));
            }
            if let Some(blocks_tag) = c.get("blocks") {
                IDSet::<Block>::read(blocks_tag).is_some_and(|idset| match &idset {
                    IDSet::Tag(tag) => block.is_tagged_with(tag).unwrap_or(false),
                    IDSet::IDs(blocks) => blocks.iter().any(|b| b.id == block.id),
                })
            } else {
                true
            }
        }
        NbtTag::List(list) => list.iter().any(|p| block_predicate_matches(p, block)),
        _ => false,
    }
}

/// An adventure-mode block predicate, kept as its raw NBT (a compound or list)
/// since Pumpkin does not yet model block predicates.
// TODO: replace `predicate` with a typed block predicate once block predicates are modelled.
#[derive(Clone, Debug, PartialEq)]
pub struct CanPlaceOnImpl {
    pub predicate: NbtTag,
}
impl CanPlaceOnImpl {
    pub fn read_data(data: &NbtTag) -> Option<Self> {
        Some(Self {
            predicate: data.clone(),
        })
    }

    #[must_use]
    pub fn matches_block(&self, block: &Block) -> bool {
        block_predicate_matches(&self.predicate, block)
    }
}
impl DataComponentImpl for CanPlaceOnImpl {
    fn write_data(&self) -> NbtTag {
        self.predicate.clone()
    }
    default_impl!(CanPlaceOn);
}

/// An adventure-mode block predicate, kept as its raw NBT (a compound or list)
/// since Pumpkin does not yet model block predicates.
// TODO: replace `predicate` with a typed block predicate once block predicates are modelled.
#[derive(Clone, Debug, PartialEq)]
pub struct CanBreakImpl {
    pub predicate: NbtTag,
}
impl CanBreakImpl {
    pub fn read_data(data: &NbtTag) -> Option<Self> {
        Some(Self {
            predicate: data.clone(),
        })
    }

    #[must_use]
    pub fn matches_block(&self, block: &Block) -> bool {
        block_predicate_matches(&self.predicate, block)
    }
}
impl DataComponentImpl for CanBreakImpl {
    fn write_data(&self) -> NbtTag {
        self.predicate.clone()
    }
    default_impl!(CanBreak);
}

#[derive(Clone, Debug, Hash, PartialEq, Eq, Default)]
pub struct RepairCostImpl {
    pub cost: i32,
}
impl RepairCostImpl {
    pub const DEFAULT: Self = Self { cost: 0 };

    pub fn read_data(data: &NbtTag) -> Option<Self> {
        Some(Self {
            cost: data.extract_int()?,
        })
    }
}
impl DataComponentImpl for RepairCostImpl {
    fn write_data(&self) -> NbtTag {
        NbtTag::Int(self.cost)
    }
    default_impl!(RepairCost);
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct IntangibleProjectileImpl;
impl IntangibleProjectileImpl {
    pub const fn read_data(_data: &NbtTag) -> Option<Self> {
        Some(Self)
    }
}
impl DataComponentImpl for IntangibleProjectileImpl {
    fn write_data(&self) -> NbtTag {
        NbtTag::Compound(NbtCompound::new())
    }
    default_impl!(IntangibleProjectile);
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum DamageResistantType {
    AlwaysHurtsEnderDragons,
    AlwaysKillsArmorStands,
    AlwaysMostSignificantFall,
    AlwaysTriggersSilverfish,
    AvoidsGuardianThorns,
    BurnsArmorStands,
    BurnFromStepping,
    BypassesArmor,
    BypassesCooldown,
    BypassesEffects,
    BypassesEnchantments,
    BypassesInvulnerability,
    BypassesResistance,
    BypassesShield,
    BypassesWolfArmor,
    CanBreakArmorStands,
    DamagesHelmet,
    IgnitesArmorStands,
    Drowning,
    Explosion,
    Fall,
    Fire,
    Freezing,
    Lightning,
    PlayerAttack,
    Projectile,
    MaceSmash,
    NoAnger,
    NoImpact,
    NoKnockback,
    PanicCauses,
    PanicEnvironmentalCauses,
    WitchResistantTo,
    WitherImmuneTo,
    Generic,
}

impl DamageResistantType {
    pub fn from_tag(s: &str) -> Self {
        // `#is_fire` names the tag `#minecraft:is_fire` (bare tag paths get the `minecraft:` namespace too)
        let owned;
        let s = match s.strip_prefix('#') {
            Some(path) if !path.contains(':') => {
                owned = format!("#minecraft:{path}");
                owned.as_str()
            }
            _ => s,
        };
        match s {
            "#minecraft:always_hurts_ender_dragons"
            | "minecraft:always_hurts_ender_dragons"
            | "always_hurts_ender_dragons" => Self::AlwaysHurtsEnderDragons,
            "#minecraft:always_kills_armor_stands"
            | "minecraft:always_kills_armor_stands"
            | "always_kills_armor_stands" => Self::AlwaysKillsArmorStands,
            "#minecraft:always_most_significant_fall"
            | "minecraft:always_most_significant_fall"
            | "always_most_significant_fall" => Self::AlwaysMostSignificantFall,
            "#minecraft:always_triggers_silverfish"
            | "minecraft:always_triggers_silverfish"
            | "always_triggers_silverfish" => Self::AlwaysTriggersSilverfish,
            "#minecraft:avoids_guardian_thorns"
            | "minecraft:avoids_guardian_thorns"
            | "avoids_guardian_thorns" => Self::AvoidsGuardianThorns,
            "#minecraft:burns_armor_stands"
            | "minecraft:burns_armor_stands"
            | "burns_armor_stands" => Self::BurnsArmorStands,
            "#minecraft:burn_from_stepping"
            | "minecraft:burn_from_stepping"
            | "burn_from_stepping" => Self::BurnFromStepping,
            "#minecraft:bypasses_armor" | "minecraft:bypasses_armor" | "bypasses_armor" => {
                Self::BypassesArmor
            }
            "#minecraft:bypasses_cooldown"
            | "minecraft:bypasses_cooldown"
            | "bypasses_cooldown" => Self::BypassesCooldown,
            "#minecraft:bypasses_effects" | "minecraft:bypasses_effects" | "bypasses_effects" => {
                Self::BypassesEffects
            }
            "#minecraft:bypasses_enchantments"
            | "minecraft:bypasses_enchantments"
            | "bypasses_enchantments" => Self::BypassesEnchantments,
            "#minecraft:bypasses_invulnerability"
            | "minecraft:bypasses_invulnerability"
            | "bypasses_invulnerability" => Self::BypassesInvulnerability,
            "#minecraft:bypasses_resistance"
            | "minecraft:bypasses_resistance"
            | "bypasses_resistance" => Self::BypassesResistance,
            "#minecraft:bypasses_shield" | "minecraft:bypasses_shield" | "bypasses_shield" => {
                Self::BypassesShield
            }
            "#minecraft:bypasses_wolf_armor"
            | "minecraft:bypasses_wolf_armor"
            | "bypasses_wolf_armor" => Self::BypassesWolfArmor,
            "#minecraft:can_break_armor_stand"
            | "minecraft:can_break_armor_stand"
            | "can_break_armor_stand" => Self::CanBreakArmorStands,
            "#minecraft:damages_helmet" | "minecraft:damages_helmet" | "damages_helmet" => {
                Self::DamagesHelmet
            }
            "#minecraft:ignites_armor_stands"
            | "minecraft:ignites_armor_stands"
            | "ignites_armor_stands" => Self::IgnitesArmorStands,
            "#minecraft:is_drowning" | "minecraft:is_drowning" | "is_drowning" => Self::Drowning,
            "#minecraft:is_explosion" | "minecraft:is_explosion" | "is_explosion" | "explosion" => {
                Self::Explosion
            }
            "#minecraft:is_fall" | "minecraft:is_fall" | "is_fall" | "fall" => Self::Fall,
            "#minecraft:is_fire" | "minecraft:is_fire" | "is_fire" | "fire" | "in_fire"
            | "minecraft:in_fire" => Self::Fire,
            "#minecraft:is_freezing" | "minecraft:is_freezing" | "is_freezing" => Self::Freezing,
            "#minecraft:is_lightning" | "minecraft:is_lightning" | "is_lightning" => {
                Self::Lightning
            }
            "#minecraft:is_player_attack" | "minecraft:is_player_attack" | "is_player_attack" => {
                Self::PlayerAttack
            }
            "#minecraft:is_projectile" | "minecraft:is_projectile" | "is_projectile" => {
                Self::Projectile
            }
            "#minecraft:mace_smash" | "minecraft:mace_smash" | "mace_smash" => Self::MaceSmash,
            "#minecraft:no_anger" | "minecraft:no_anger" | "no_anger" => Self::NoAnger,
            "#minecraft:no_impact" | "minecraft:no_impact" | "no_impact" => Self::NoImpact,
            "#minecraft:no_knockback" | "minecraft:no_knockback" | "no_knockback" => {
                Self::NoKnockback
            }
            "#minecraft:panic_causes" | "minecraft:panic_causes" | "panic_causes" => {
                Self::PanicCauses
            }
            "#minecraft:panic_environmental_causes"
            | "minecraft:panic_environmental_causes"
            | "panic_environmental_causes" => Self::PanicEnvironmentalCauses,
            "#minecraft:witch_resistant_to"
            | "minecraft:witch_resistant_to"
            | "witch_resistant_to" => Self::WitchResistantTo,
            "#minecraft:wither_immune_to" | "minecraft:wither_immune_to" | "wither_immune_to" => {
                Self::WitherImmuneTo
            }
            _ => Self::Generic,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::AlwaysHurtsEnderDragons => "#minecraft:always_hurts_ender_dragons",
            Self::AlwaysKillsArmorStands => "#minecraft:always_kills_armor_stands",
            Self::AlwaysMostSignificantFall => "#minecraft:always_most_significant_fall",
            Self::AlwaysTriggersSilverfish => "#minecraft:always_triggers_silverfish",
            Self::AvoidsGuardianThorns => "#minecraft:avoids_guardian_thorns",
            Self::BurnsArmorStands => "#minecraft:burns_armor_stands",
            Self::BurnFromStepping => "#minecraft:burn_from_stepping",
            Self::BypassesArmor => "#minecraft:bypasses_armor",
            Self::BypassesCooldown => "#minecraft:bypasses_cooldown",
            Self::BypassesEffects => "#minecraft:bypasses_effects",
            Self::BypassesEnchantments => "#minecraft:bypasses_enchantments",
            Self::BypassesInvulnerability => "#minecraft:bypasses_invulnerability",
            Self::BypassesResistance => "#minecraft:bypasses_resistance",
            Self::BypassesShield => "#minecraft:bypasses_shield",
            Self::BypassesWolfArmor => "#minecraft:bypasses_wolf_armor",
            Self::CanBreakArmorStands => "#minecraft:can_break_armor_stand",
            Self::DamagesHelmet => "#minecraft:damages_helmet",
            Self::IgnitesArmorStands => "#minecraft:ignites_armor_stands",
            Self::Drowning => "#minecraft:is_drowning",
            Self::Explosion => "#minecraft:is_explosion",
            Self::Fall => "#minecraft:is_fall",
            Self::Fire => "#minecraft:is_fire",
            Self::Freezing => "#minecraft:is_freezing",
            Self::Lightning => "#minecraft:is_lightning",
            Self::PlayerAttack => "#minecraft:is_player_attack",
            Self::Projectile => "#minecraft:is_projectile",
            Self::MaceSmash => "#minecraft:mace_smash",
            Self::NoAnger => "#minecraft:no_anger",
            Self::NoImpact => "#minecraft:no_impact",
            Self::NoKnockback => "#minecraft:no_knockback",
            Self::PanicCauses => "#minecraft:panic_causes",
            Self::PanicEnvironmentalCauses => "#minecraft:panic_environmental_causes",
            Self::WitchResistantTo => "#minecraft:witch_resistant_to",
            Self::WitherImmuneTo => "#minecraft:wither_immune_to",
            Self::Generic => "minecraft:generic",
        }
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct DamageResistantImpl {
    pub res_type: DamageResistantType,
}
impl DamageResistantImpl {
    pub fn read_data(data: &NbtTag) -> Option<Self> {
        let compound = data.extract_compound()?;
        let type_str = compound.get_string("types")?;
        Some(Self {
            res_type: DamageResistantType::from_tag(type_str),
        })
    }
}
impl std::str::FromStr for DamageResistantType {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(DamageResistantType::from_tag(s))
    }
}
impl DataComponentImpl for DamageResistantImpl {
    fn write_data(&self) -> NbtTag {
        let mut compound = NbtCompound::new();
        compound.put_string("types", self.res_type.as_str().to_string());
        NbtTag::Compound(compound)
    }
    fn get_hash(&self) -> i32 {
        get_str_hash(self.res_type.as_str()) as i32
    }
    default_impl!(DamageResistant);
}

#[derive(Clone, PartialEq)]
pub struct ToolRule {
    pub blocks: IDSet<Block>,
    pub speed: Option<f32>,
    pub correct_for_drops: Option<bool>,
}
impl Hash for ToolRule {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.blocks.hash(state);
        if let Some(val) = self.speed {
            true.hash(state);
            unsafe { (*(&raw const val).cast::<u32>()).hash(state) };
        } else {
            false.hash(state);
        }
        self.correct_for_drops.hash(state);
    }
}

#[derive(Clone, PartialEq)]
pub struct ToolImpl {
    pub rules: Cow<'static, [ToolRule]>,
    pub default_mining_speed: f32,
    pub damage_per_block: u32,
    pub can_destroy_blocks_in_creative: bool,
}
impl ToolImpl {
    pub fn read_data(data: &NbtTag) -> Option<Self> {
        let compound = data.extract_compound()?;
        let mut rules = Vec::new();
        if let Some(list) = compound.get_list("rules") {
            for rule_tag in list {
                if let Some(rule_compound) = rule_tag.extract_compound()
                    && let Some(blocks_tag) = rule_compound.get("blocks")
                    && let Some(blocks) = IDSet::<Block>::read(blocks_tag)
                {
                    rules.push(ToolRule {
                        blocks,
                        speed: rule_compound.get_numeric_float("speed"),
                        correct_for_drops: rule_compound.get_bool("correct_for_drops"),
                    });
                }
            }
        }
        let default_mining_speed = compound
            .get_numeric_float("default_mining_speed")
            .unwrap_or(1.0);
        let damage_per_block = compound.get_int("damage_per_block").unwrap_or(1).max(0) as u32;
        let can_destroy_blocks_in_creative = compound
            .get_bool("can_destroy_blocks_in_creative")
            .unwrap_or(true);
        Some(Self {
            rules: Cow::Owned(rules),
            default_mining_speed,
            damage_per_block,
            can_destroy_blocks_in_creative,
        })
    }
}
impl DataComponentImpl for ToolImpl {
    fn write_data(&self) -> NbtTag {
        let mut compound = NbtCompound::new();
        let mut rules_list = Vec::new();
        for rule in self.rules.iter() {
            let mut rule_compound = NbtCompound::new();
            rule.blocks.write(&mut rule_compound, "blocks");
            if let Some(speed) = rule.speed {
                rule_compound.put_float("speed", speed);
            }
            if let Some(correct_for_drops) = rule.correct_for_drops {
                rule_compound.put_bool("correct_for_drops", correct_for_drops);
            }
            rules_list.push(NbtTag::Compound(rule_compound));
        }
        compound.put_list("rules", rules_list);
        // vanilla's `optionalFieldOf(.., default)` omits a default value
        #[allow(clippy::float_cmp)]
        if self.default_mining_speed != 1.0 {
            compound.put_float("default_mining_speed", self.default_mining_speed);
        }
        if self.damage_per_block != 1 {
            compound.put_int("damage_per_block", self.damage_per_block as i32);
        }
        // vanilla's `optionalFieldOf(.., true)` omits the default
        if !self.can_destroy_blocks_in_creative {
            compound.put_bool("can_destroy_blocks_in_creative", false);
        }
        NbtTag::Compound(compound)
    }
    default_impl!(Tool);
}
impl Hash for ToolImpl {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.rules.hash(state);
        unsafe { (*(&raw const self.default_mining_speed).cast::<u32>()).hash(state) };
        self.damage_per_block.hash(state);
        self.can_destroy_blocks_in_creative.hash(state);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WeaponImpl {
    pub item_damage_per_attack: u32,
    pub disable_blocking_for_seconds: f32,
}
impl Hash for WeaponImpl {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.item_damage_per_attack.hash(state);
        self.disable_blocking_for_seconds.to_bits().hash(state);
    }
}
impl WeaponImpl {
    pub fn read_data(data: &NbtTag) -> Option<Self> {
        let compound = data.extract_compound()?;
        let item_damage_per_attack = compound
            .get_int("item_damage_per_attack")
            .unwrap_or(1)
            .max(0) as u32;
        let disable_blocking_for_seconds = compound
            .get_numeric_float("disable_blocking_for_seconds")
            .unwrap_or(0.0);
        Some(Self {
            item_damage_per_attack,
            disable_blocking_for_seconds,
        })
    }
}
impl DataComponentImpl for WeaponImpl {
    fn write_data(&self) -> NbtTag {
        let mut compound = NbtCompound::new();
        if self.item_damage_per_attack != 1 {
            // `optionalFieldOf("item_damage_per_attack", 1)`: the default is not written
            compound.put_int("item_damage_per_attack", self.item_damage_per_attack as i32);
        }
        if self.disable_blocking_for_seconds != 0.0 {
            // default 0 is omitted (codec `optionalFieldOf`)
            compound.put_float(
                "disable_blocking_for_seconds",
                self.disable_blocking_for_seconds,
            );
        }
        NbtTag::Compound(compound)
    }
    fn get_hash(&self) -> i32 {
        let mut digest = Digest::new();
        digest.update(&get_i32_hash(self.item_damage_per_attack as i32).to_le_bytes());
        digest.update(&get_f32_hash(self.disable_blocking_for_seconds).to_le_bytes());
        digest.finalize() as i32
    }
    default_impl!(Weapon);
}

#[derive(Clone, Debug, PartialEq)]
pub struct AttackRangeImpl {
    pub min_reach: f32,
    pub max_reach: f32,
    pub min_creative_reach: f32,
    pub max_creative_reach: f32,
    pub hitbox_margin: f32,
    pub mob_factor: f32,
}
impl AttackRangeImpl {
    pub fn read_data(data: &NbtTag) -> Option<Self> {
        let compound = data.extract_compound()?;
        Some(Self {
            min_reach: compound.get_numeric_float("min_reach").unwrap_or(0.0),
            max_reach: compound.get_numeric_float("max_reach").unwrap_or(3.0),
            min_creative_reach: compound
                .get_numeric_float("min_creative_reach")
                .unwrap_or(0.0),
            max_creative_reach: compound
                .get_numeric_float("max_creative_reach")
                .unwrap_or(5.0),
            hitbox_margin: compound.get_numeric_float("hitbox_margin").unwrap_or(0.3),
            mob_factor: compound.get_numeric_float("mob_factor").unwrap_or(1.0),
        })
    }
    fn values(&self) -> [f32; 6] {
        [
            self.min_reach,
            self.max_reach,
            self.min_creative_reach,
            self.max_creative_reach,
            self.hitbox_margin,
            self.mob_factor,
        ]
    }
}
impl DataComponentImpl for AttackRangeImpl {
    fn write_data(&self) -> NbtTag {
        let mut compound = NbtCompound::new();
        compound.put_float("min_reach", self.min_reach);
        compound.put_float("max_reach", self.max_reach);
        compound.put_float("min_creative_reach", self.min_creative_reach);
        compound.put_float("max_creative_reach", self.max_creative_reach);
        compound.put_float("hitbox_margin", self.hitbox_margin);
        compound.put_float("mob_factor", self.mob_factor);
        NbtTag::Compound(compound)
    }
    fn get_hash(&self) -> i32 {
        let mut digest = Digest::new();
        for value in self.values() {
            digest.update(&get_f32_hash(value).to_le_bytes());
        }
        digest.finalize() as i32
    }
    default_impl!(AttackRange);
}
impl Hash for AttackRangeImpl {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        for value in self.values() {
            value.to_bits().hash(state);
        }
    }
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct EnchantableImpl {
    pub value: i32,
}
impl EnchantableImpl {
    pub fn read_data(data: &NbtTag) -> Option<Self> {
        let compound = data.extract_compound()?;
        let value = compound.get_int("value")?;
        Some(Self { value })
    }
}
impl DataComponentImpl for EnchantableImpl {
    fn write_data(&self) -> NbtTag {
        let mut compound = NbtCompound::new();
        compound.put_int("value", self.value);
        NbtTag::Compound(compound)
    }
    default_impl!(Enchantable);
}

#[derive(Clone, Hash, PartialEq)]
pub struct EquippableImpl {
    pub slot: &'static EquipmentSlot,
    pub equip_sound: Option<IdOr<SoundEvent>>,
    pub asset_id: Option<Cow<'static, str>>,
    pub camera_overlay: Option<Cow<'static, str>>,
    pub allowed_entities: Option<IDSet<EntityType>>,
    pub dispensable: bool,
    pub swappable: bool,
    pub damage_on_hurt: bool,
    pub equip_on_interact: bool,
    pub can_be_sheared: bool,
    pub shearing_sound: Option<IdOr<SoundEvent>>,
}
impl EquippableImpl {
    pub fn read_data(data: &NbtTag) -> Option<Self> {
        let compound = data.extract_compound()?;
        let slot = EquipmentSlot::get_from_name(compound.get_string("slot")?)?;
        let asset_id = compound
            .get_string("asset_id")
            .map(|str| Cow::Owned(str.to_owned()));
        let camera_overlay = compound
            .get_string("camera_overlay")
            .map(|str| Cow::Owned(str.to_owned()));
        let dispensable = compound.get_bool("dispensable").unwrap_or(true);
        let swappable = compound.get_bool("swappable").unwrap_or(true);
        let damage_on_hurt = compound.get_bool("damage_on_hurt").unwrap_or(true);
        let equip_on_interact = compound.get_bool("equip_on_interact").unwrap_or(false);
        let can_be_sheared = compound.get_bool("can_be_sheared").unwrap_or(false);
        let equip_sound = compound
            .get("equip_sound")
            .is_some()
            .then(|| get_idor(compound, "equip_sound", Sound::ItemArmorEquipGeneric));
        let shearing_sound = compound
            .get("shearing_sound")
            .is_some()
            .then(|| get_idor(compound, "shearing_sound", Sound::ItemShearsSnip));
        let allowed_entities = if let Some(nbt) = compound.get("allowed_entities") {
            IDSet::<EntityType>::read(nbt)
        } else {
            None
        };
        Some(Self {
            slot,
            equip_sound,
            asset_id,
            camera_overlay,
            allowed_entities,
            dispensable,
            swappable,
            damage_on_hurt,
            equip_on_interact,
            can_be_sheared,
            shearing_sound,
        })
    }
}
impl DataComponentImpl for EquippableImpl {
    fn get_hash(&self) -> i32 {
        let mut digest = Digest::new();
        digest.update(&[16u8]);
        digest.update(&get_i32_hash(self.slot.get_slot_index()).to_le_bytes());
        if let Some(equip_sound) = &self.equip_sound {
            digest.update(&get_idor_hash(equip_sound).to_le_bytes());
        }
        if let Some(asset) = &self.asset_id {
            digest.update(&[1u8]);
            digest.update(&get_str_hash(asset).to_le_bytes());
        }
        if let Some(overlay) = &self.camera_overlay {
            digest.update(&[2u8]);
            digest.update(&get_str_hash(overlay).to_le_bytes());
        }
        if let Some(allowed_entities) = &self.allowed_entities {
            digest.update(&[3u8]);
            digest.update(&get_idset_hash(allowed_entities).to_le_bytes());
        }
        digest.update(&[self.dispensable as u8]);
        digest.update(&[self.swappable as u8]);
        digest.update(&[self.damage_on_hurt as u8]);
        digest.update(&[self.equip_on_interact as u8]);
        digest.update(&[self.can_be_sheared as u8]);
        if let Some(shearing_sound) = &self.shearing_sound {
            digest.update(&get_idor_hash(shearing_sound).to_le_bytes());
        }
        digest.finalize() as i32
    }
    fn write_data(&self) -> NbtTag {
        // Vanilla `Equippable.CODEC` uses `optionalFieldOf(name, default)`, which drops a value equal to its default.
        let mut compound = NbtCompound::new();
        compound.put_string("slot", self.slot.to_name().to_string());
        if let Some(equip_sound) = &self.equip_sound {
            put_idor(&mut compound, "equip_sound", equip_sound);
        }
        if let Some(shearing_sound) = &self.shearing_sound {
            put_idor(&mut compound, "shearing_sound", shearing_sound);
        }
        if let Some(asset_id) = &self.asset_id {
            compound.put_string("asset_id", asset_id.to_string());
        }
        if let Some(camera_overlay) = &self.camera_overlay {
            compound.put_string("camera_overlay", camera_overlay.to_string());
        }
        if let Some(allowed_entities) = &self.allowed_entities {
            allowed_entities.write(&mut compound, "allowed_entities");
        }
        if !self.dispensable {
            compound.put_bool("dispensable", false);
        }
        if !self.swappable {
            compound.put_bool("swappable", false);
        }
        if !self.damage_on_hurt {
            compound.put_bool("damage_on_hurt", false);
        }
        if self.equip_on_interact {
            compound.put_bool("equip_on_interact", true);
        }
        if self.can_be_sheared {
            compound.put_bool("can_be_sheared", true);
        }
        NbtTag::Compound(compound)
    }
    default_impl!(Equippable);
}

#[derive(Clone, Debug, PartialEq)]
pub struct RepairableImpl {
    pub items: IDSet<Item>,
}

impl Hash for RepairableImpl {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        get_idset_hash(&self.items).hash(state);
    }
}

impl RepairableImpl {
    #[must_use]
    pub fn is_valid_repair_item(&self, repair_item: &ItemStack) -> bool {
        if repair_item.is_empty() {
            return false;
        }
        match &self.items {
            IDSet::Tag(tag) => repair_item.item.is_tagged_with(tag).unwrap_or(false),
            IDSet::IDs(items) => items.iter().any(|item| item.id == repair_item.item.id),
        }
    }

    pub fn read_data(data: &NbtTag) -> Option<Self> {
        if let NbtTag::Compound(c) = data {
            let items_tag = c.get("items")?;
            let items = IDSet::read(items_tag)?;
            Some(Self { items })
        } else if let Some(items) = IDSet::read(data) {
            Some(Self { items })
        } else {
            None
        }
    }
}

impl DataComponentImpl for RepairableImpl {
    fn write_data(&self) -> NbtTag {
        let mut compound = NbtCompound::new();
        self.items.write(&mut compound, "items");
        NbtTag::Compound(compound)
    }

    default_impl!(Repairable);
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct GliderImpl;
impl GliderImpl {
    pub const fn read_data(_data: &NbtTag) -> Option<Self> {
        Some(Self)
    }
}
impl DataComponentImpl for GliderImpl {
    fn write_data(&self) -> NbtTag {
        NbtTag::Compound(NbtCompound::new())
    }
    default_impl!(Glider);
}

/// `DeathProtection`: the consume effects that run when the item saves its holder from dying.
#[derive(Clone, Debug, PartialEq)]
pub struct DeathProtectionImpl {
    pub death_effects: Cow<'static, [ConsumeEffect]>,
}
impl Hash for DeathProtectionImpl {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.death_effects.len().hash(state);
    }
}
impl DeathProtectionImpl {
    /// The totem of undying: clear every effect, then regeneration II (900), absorption II (100) and fire resistance (800).
    pub const TOTEM: Self = Self {
        death_effects: Cow::Borrowed(&[
            ConsumeEffect::ClearAllEffects,
            ConsumeEffect::ApplyEffects((
                Cow::Borrowed(&[
                    StatusEffectInstance {
                        effect_id: Cow::Borrowed("minecraft:regeneration"),
                        amplifier: 1,
                        duration: 900,
                        ambient: false,
                        show_particles: true,
                        show_icon: true,
                    },
                    StatusEffectInstance {
                        effect_id: Cow::Borrowed("minecraft:absorption"),
                        amplifier: 1,
                        duration: 100,
                        ambient: false,
                        show_particles: true,
                        show_icon: true,
                    },
                    StatusEffectInstance {
                        effect_id: Cow::Borrowed("minecraft:fire_resistance"),
                        amplifier: 0,
                        duration: 800,
                        ambient: false,
                        show_particles: true,
                        show_icon: true,
                    },
                ]),
                1.0,
            )),
        ]),
    };

    pub fn read_data(data: &NbtTag) -> Option<Self> {
        let compound = data.extract_compound()?;
        let death_effects = compound
            .get_list("death_effects")
            .map(|list| list.iter().filter_map(ConsumeEffect::read_data).collect())
            .unwrap_or_default();
        Some(Self { death_effects })
    }
}
impl DataComponentImpl for DeathProtectionImpl {
    fn write_data(&self) -> NbtTag {
        let mut compound = NbtCompound::new();
        if !self.death_effects.is_empty() {
            compound.put_list(
                "death_effects",
                self.death_effects
                    .iter()
                    .map(ConsumeEffect::as_nbt)
                    .collect(),
            );
        }
        NbtTag::Compound(compound)
    }
    fn get_hash(&self) -> i32 {
        let mut digest = Digest::new();
        digest.update(&[2u8]);
        for effect in self.death_effects.iter() {
            digest.update(&effect.get_hash().to_le_bytes());
        }
        digest.update(&[3u8]);
        digest.finalize() as i32
    }
    default_impl!(DeathProtection);
}

/// A set of damage types of a `blocks_attacks` reduction or bypass: a tag (without `#`) or damage type names.
#[derive(Clone, Debug, PartialEq)]
pub enum DamageTypeSet {
    Tag(Cow<'static, str>),
    Names(Cow<'static, [Cow<'static, str>]>),
}
impl DamageTypeSet {
    pub fn read(tag: &NbtTag) -> Option<Self> {
        match tag {
            NbtTag::String(name) => Some(name.strip_prefix('#').map_or_else(
                || Self::Names(Cow::Owned(vec![Cow::Owned(name.to_string())])),
                |tag| Self::Tag(Cow::Owned(tag.to_string())),
            )),
            NbtTag::List(list) => Some(Self::Names(Cow::Owned(
                list.iter()
                    .filter_map(|tag| match tag {
                        NbtTag::String(name) => Some(Cow::Owned(name.to_string())),
                        _ => None,
                    })
                    .collect(),
            ))),
            _ => None,
        }
    }

    #[must_use]
    pub fn write(&self) -> NbtTag {
        match self {
            Self::Tag(tag) => NbtTag::String(format!("#{tag}").into_boxed_str()),
            Self::Names(names) => NbtTag::List(
                names
                    .iter()
                    .map(|name| NbtTag::String(name.to_string().into_boxed_str()))
                    .collect(),
            ),
        }
    }

    #[must_use]
    pub fn contains(&self, damage_type: &DamageType) -> bool {
        match self {
            Self::Tag(tag) => damage_type.is_tagged_with(tag).unwrap_or(false),
            Self::Names(names) => names.iter().any(|name| {
                name.strip_prefix("minecraft:").unwrap_or(name) == damage_type.message_id
            }),
        }
    }
}

/// `BlocksAttacks.DamageReduction`
#[derive(Clone, Debug, PartialEq)]
pub struct DamageReduction {
    pub horizontal_blocking_angle: f32,
    /// `type`: the damage types it applies to, every type when absent.
    pub damage_types: Option<DamageTypeSet>,
    pub base: f32,
    pub factor: f32,
}
impl DamageReduction {
    /// `DamageReduction.resolve`: the blocked part of `damage` for a hit from `angle` radians off the view direction.
    #[must_use]
    pub fn resolve(&self, damage_type: &DamageType, damage: f32, angle: f64) -> f32 {
        if angle.abs() > f64::from(self.horizontal_blocking_angle.to_radians()) {
            return 0.0;
        }
        if let Some(types) = &self.damage_types
            && !types.contains(damage_type)
        {
            return 0.0;
        }
        self.factor.mul_add(damage, self.base).clamp(0.0, damage)
    }
}

/// The `blocks_attacks` component (the shield). Defaults are those of the codec: a 90 degree reduction of everything.
#[derive(Clone, Debug, PartialEq)]
pub struct BlocksAttacksImpl {
    pub block_delay_seconds: f32,
    pub disable_cooldown_scale: f32,
    pub damage_reductions: Cow<'static, [DamageReduction]>,
    /// `ItemDamageFunction`: threshold, base, factor.
    pub item_damage: (f32, f32, f32),
    pub bypassed_by: Option<DamageTypeSet>,
    pub block_sound: Option<IdOr<SoundEvent>>,
    pub disable_sound: Option<IdOr<SoundEvent>>,
}
impl Hash for BlocksAttacksImpl {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.block_delay_seconds.to_bits().hash(state);
        self.disable_cooldown_scale.to_bits().hash(state);
    }
}
impl BlocksAttacksImpl {
    const DEFAULT_REDUCTION: DamageReduction = DamageReduction {
        horizontal_blocking_angle: 90.0,
        damage_types: None,
        base: 0.0,
        factor: 1.0,
    };

    /// The shield: 0.25 s delay, the whole damage from the front (90 degrees) except `#minecraft:bypasses_shield`,
    /// item damage from 3 on (`1 + damage`).
    pub const SHIELD: Self = Self {
        block_delay_seconds: 0.25,
        disable_cooldown_scale: 1.0,
        damage_reductions: Cow::Borrowed(&[Self::DEFAULT_REDUCTION]),
        item_damage: (3.0, 1.0, 1.0),
        bypassed_by: Some(DamageTypeSet::Tag(Cow::Borrowed(
            "minecraft:bypasses_shield",
        ))),
        block_sound: Some(IdOr::Id(Sound::ItemShieldBlock)),
        disable_sound: Some(IdOr::Id(Sound::ItemShieldBreak)),
    };

    /// `ItemDamageFunction.apply`: damage below the threshold costs no durability, otherwise `floor(base + factor * damage)`.
    #[must_use]
    pub fn item_damage_for(&self, blocked_damage: f32) -> i32 {
        let (threshold, base, factor) = self.item_damage;
        if blocked_damage < threshold {
            return 0;
        }
        factor.mul_add(blocked_damage, base).floor() as i32
    }

    /// `resolveBlockedDamage`: `None` when the damage type bypasses the blocking item, else the blocked part of
    /// `damage` (clamped to `0..=damage`) for a hit that comes `angle` radians off the view direction.
    #[must_use]
    pub fn resolve_blocked_damage(
        &self,
        damage_type: &DamageType,
        damage: f32,
        angle: f64,
    ) -> Option<f32> {
        if self
            .bypassed_by
            .as_ref()
            .is_some_and(|bypass| bypass.contains(damage_type))
        {
            return None;
        }
        let blocked: f32 = self
            .damage_reductions
            .iter()
            .map(|reduction| reduction.resolve(damage_type, damage, angle))
            .sum();
        Some(blocked.clamp(0.0, damage))
    }

    /// Ticks of use before the item blocks (`blockDelaySeconds * 20`, vanilla `ceil`ed through the use duration).
    #[must_use]
    pub fn block_delay_ticks(&self) -> i32 {
        (self.block_delay_seconds * 20.0) as i32
    }

    pub fn read_data(data: &NbtTag) -> Option<Self> {
        let compound = data.extract_compound()?;
        let damage_reductions = match compound.get_list("damage_reductions") {
            Some(list) => list
                .iter()
                .filter_map(|tag| {
                    let c = tag.extract_compound()?;
                    Some(DamageReduction {
                        horizontal_blocking_angle: c
                            .get_numeric_float("horizontal_blocking_angle")
                            .unwrap_or(90.0),
                        damage_types: c.get("type").and_then(DamageTypeSet::read),
                        base: c.get_numeric_float("base")?,
                        factor: c.get_numeric_float("factor")?,
                    })
                })
                .collect(),
            None => Cow::Owned(vec![Self::DEFAULT_REDUCTION]),
        };
        let item_damage = compound
            .get_compound("item_damage")
            .map_or((3.0, 1.0, 1.0), |c| {
                (
                    c.get_numeric_float("threshold").unwrap_or(3.0),
                    c.get_numeric_float("base").unwrap_or(1.0),
                    c.get_numeric_float("factor").unwrap_or(1.0),
                )
            });
        Some(Self {
            block_delay_seconds: compound
                .get_numeric_float("block_delay_seconds")
                .unwrap_or(0.0),
            disable_cooldown_scale: compound
                .get_numeric_float("disable_cooldown_scale")
                .unwrap_or(1.0),
            damage_reductions,
            item_damage,
            bypassed_by: compound.get("bypassed_by").and_then(DamageTypeSet::read),
            block_sound: get_optional_idor(compound, "block_sound"),
            disable_sound: get_optional_idor(compound, "disabled_sound"),
        })
    }
}
impl DataComponentImpl for BlocksAttacksImpl {
    fn write_data(&self) -> NbtTag {
        let mut compound = NbtCompound::new();
        if self.block_delay_seconds != 0.0 {
            compound.put_float("block_delay_seconds", self.block_delay_seconds);
        }
        if self.disable_cooldown_scale != 1.0 {
            compound.put_float("disable_cooldown_scale", self.disable_cooldown_scale);
        }
        if self.damage_reductions.as_ref() != [Self::DEFAULT_REDUCTION] {
            compound.put_list(
                "damage_reductions",
                self.damage_reductions
                    .iter()
                    .map(|reduction| {
                        let mut c = NbtCompound::new();
                        if reduction.horizontal_blocking_angle != 90.0 {
                            c.put_float(
                                "horizontal_blocking_angle",
                                reduction.horizontal_blocking_angle,
                            );
                        }
                        if let Some(types) = &reduction.damage_types {
                            c.put("type", types.write());
                        }
                        c.put_float("base", reduction.base);
                        c.put_float("factor", reduction.factor);
                        NbtTag::Compound(c)
                    })
                    .collect(),
            );
        }
        if self.item_damage != (3.0, 1.0, 1.0) {
            let mut c = NbtCompound::new();
            c.put_float("threshold", self.item_damage.0);
            c.put_float("base", self.item_damage.1);
            c.put_float("factor", self.item_damage.2);
            compound.put_compound("item_damage", c);
        }
        if let Some(bypass) = &self.bypassed_by {
            compound.put("bypassed_by", bypass.write());
        }
        put_optional_idor(&mut compound, "block_sound", self.block_sound.as_ref());
        put_optional_idor(&mut compound, "disabled_sound", self.disable_sound.as_ref());
        NbtTag::Compound(compound)
    }
    fn get_hash(&self) -> i32 {
        let mut digest = Digest::new();
        digest.update(&[2u8]);
        digest.update(&get_f32_hash(self.block_delay_seconds).to_le_bytes());
        digest.update(&get_f32_hash(self.disable_cooldown_scale).to_le_bytes());
        for reduction in self.damage_reductions.iter() {
            digest.update(&get_f32_hash(reduction.horizontal_blocking_angle).to_le_bytes());
            digest.update(&get_f32_hash(reduction.base).to_le_bytes());
            digest.update(&get_f32_hash(reduction.factor).to_le_bytes());
        }
        digest.update(&get_f32_hash(self.item_damage.0).to_le_bytes());
        digest.update(&get_f32_hash(self.item_damage.1).to_le_bytes());
        digest.update(&get_f32_hash(self.item_damage.2).to_le_bytes());
        update_optional_idor(&mut digest, self.block_sound.as_ref());
        update_optional_idor(&mut digest, self.disable_sound.as_ref());
        digest.update(&[3u8]);
        digest.finalize() as i32
    }
    default_impl!(BlocksAttacks);
}

fn put_optional_idor(compound: &mut NbtCompound, key: &str, sound: Option<&IdOr<SoundEvent>>) {
    if let Some(sound) = sound {
        put_idor(compound, key, sound);
    }
}

fn update_optional_idor(digest: &mut Digest, sound: Option<&IdOr<SoundEvent>>) {
    if let Some(sound) = sound {
        digest.update(&[1u8]);
        digest.update(&get_idor_hash(sound).to_le_bytes());
    } else {
        digest.update(&[0u8]);
    }
}

#[derive(Clone, Debug, Hash, PartialEq)]
pub struct PiercingWeaponImpl {
    pub deals_knockback: bool,
    pub dismounts: bool,
    pub sound: Option<IdOr<SoundEvent>>,
    pub hit_sound: Option<IdOr<SoundEvent>>,
}
impl PiercingWeaponImpl {
    pub fn read_data(data: &NbtTag) -> Option<Self> {
        let compound = data.extract_compound()?;
        Some(Self {
            deals_knockback: compound.get_bool("deals_knockback").unwrap_or(true),
            dismounts: compound.get_bool("dismounts").unwrap_or(false),
            sound: get_optional_idor(compound, "sound"),
            hit_sound: get_optional_idor(compound, "hit_sound"),
        })
    }
}
impl DataComponentImpl for PiercingWeaponImpl {
    fn write_data(&self) -> NbtTag {
        let mut compound = NbtCompound::new();
        compound.put_bool("deals_knockback", self.deals_knockback);
        compound.put_bool("dismounts", self.dismounts);
        put_optional_idor(&mut compound, "sound", self.sound.as_ref());
        put_optional_idor(&mut compound, "hit_sound", self.hit_sound.as_ref());
        NbtTag::Compound(compound)
    }
    fn get_hash(&self) -> i32 {
        let mut digest = Digest::new();
        digest.update(&[self.deals_knockback as u8, self.dismounts as u8]);
        update_optional_idor(&mut digest, self.sound.as_ref());
        update_optional_idor(&mut digest, self.hit_sound.as_ref());
        digest.finalize() as i32
    }
    default_impl!(PiercingWeapon);
}

#[derive(Clone, Debug, PartialEq)]
pub struct KineticConditionImpl {
    pub max_duration_ticks: i32,
    pub min_speed: f32,
    pub min_relative_speed: f32,
}
impl KineticConditionImpl {
    /// `entity_factor` scales both speed thresholds: 1 for players, 0.2 for mobs.
    pub fn test(
        &self,
        ticks_used: i32,
        attacker_speed: f64,
        relative_speed: f64,
        entity_factor: f64,
    ) -> bool {
        ticks_used <= self.max_duration_ticks
            && attacker_speed >= f64::from(self.min_speed) * entity_factor
            && relative_speed >= f64::from(self.min_relative_speed) * entity_factor
    }
    fn read(compound: &NbtCompound, key: &str) -> Option<Self> {
        let condition = compound.get_compound(key)?;
        Some(Self {
            max_duration_ticks: condition.get_int("max_duration_ticks")?,
            min_speed: condition.get_numeric_float("min_speed").unwrap_or(0.0),
            min_relative_speed: condition
                .get_numeric_float("min_relative_speed")
                .unwrap_or(0.0),
        })
    }
    fn write(&self, compound: &mut NbtCompound, key: &str) {
        let mut condition = NbtCompound::new();
        condition.put_int("max_duration_ticks", self.max_duration_ticks);
        condition.put_float("min_speed", self.min_speed);
        condition.put_float("min_relative_speed", self.min_relative_speed);
        compound.put(key, NbtTag::Compound(condition));
    }
    fn update_digest(&self, digest: &mut Digest) {
        digest.update(&get_i32_hash(self.max_duration_ticks).to_le_bytes());
        digest.update(&get_f32_hash(self.min_speed).to_le_bytes());
        digest.update(&get_f32_hash(self.min_relative_speed).to_le_bytes());
    }
}
impl Hash for KineticConditionImpl {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.max_duration_ticks.hash(state);
        self.min_speed.to_bits().hash(state);
        self.min_relative_speed.to_bits().hash(state);
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct KineticWeaponImpl {
    pub contact_cooldown_ticks: i32,
    pub delay_ticks: i32,
    pub dismount_conditions: Option<KineticConditionImpl>,
    pub knockback_conditions: Option<KineticConditionImpl>,
    pub damage_conditions: Option<KineticConditionImpl>,
    pub forward_movement: f32,
    pub damage_multiplier: f32,
    pub sound: Option<IdOr<SoundEvent>>,
    pub hit_sound: Option<IdOr<SoundEvent>>,
}
impl KineticWeaponImpl {
    pub fn read_data(data: &NbtTag) -> Option<Self> {
        let compound = data.extract_compound()?;
        Some(Self {
            contact_cooldown_ticks: compound.get_int("contact_cooldown_ticks").unwrap_or(10),
            delay_ticks: compound.get_int("delay_ticks").unwrap_or(0),
            dismount_conditions: KineticConditionImpl::read(compound, "dismount_conditions"),
            knockback_conditions: KineticConditionImpl::read(compound, "knockback_conditions"),
            damage_conditions: KineticConditionImpl::read(compound, "damage_conditions"),
            forward_movement: compound
                .get_numeric_float("forward_movement")
                .unwrap_or(0.0),
            damage_multiplier: compound
                .get_numeric_float("damage_multiplier")
                .unwrap_or(1.0),
            sound: get_optional_idor(compound, "sound"),
            hit_sound: get_optional_idor(compound, "hit_sound"),
        })
    }
    fn conditions(&self) -> [(&str, Option<&KineticConditionImpl>); 3] {
        [
            ("dismount_conditions", self.dismount_conditions.as_ref()),
            ("knockback_conditions", self.knockback_conditions.as_ref()),
            ("damage_conditions", self.damage_conditions.as_ref()),
        ]
    }
}
impl DataComponentImpl for KineticWeaponImpl {
    fn write_data(&self) -> NbtTag {
        let mut compound = NbtCompound::new();
        compound.put_int("contact_cooldown_ticks", self.contact_cooldown_ticks);
        compound.put_int("delay_ticks", self.delay_ticks);
        for (key, condition) in self.conditions() {
            if let Some(condition) = condition {
                condition.write(&mut compound, key);
            }
        }
        compound.put_float("forward_movement", self.forward_movement);
        compound.put_float("damage_multiplier", self.damage_multiplier);
        put_optional_idor(&mut compound, "sound", self.sound.as_ref());
        put_optional_idor(&mut compound, "hit_sound", self.hit_sound.as_ref());
        NbtTag::Compound(compound)
    }
    fn get_hash(&self) -> i32 {
        let mut digest = Digest::new();
        digest.update(&get_i32_hash(self.contact_cooldown_ticks).to_le_bytes());
        digest.update(&get_i32_hash(self.delay_ticks).to_le_bytes());
        for (_, condition) in self.conditions() {
            if let Some(condition) = condition {
                digest.update(&[1u8]);
                condition.update_digest(&mut digest);
            } else {
                digest.update(&[0u8]);
            }
        }
        digest.update(&get_f32_hash(self.forward_movement).to_le_bytes());
        digest.update(&get_f32_hash(self.damage_multiplier).to_le_bytes());
        update_optional_idor(&mut digest, self.sound.as_ref());
        update_optional_idor(&mut digest, self.hit_sound.as_ref());
        digest.finalize() as i32
    }
    default_impl!(KineticWeapon);
}
impl Hash for KineticWeaponImpl {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.contact_cooldown_ticks.hash(state);
        self.delay_ticks.hash(state);
        self.dismount_conditions.hash(state);
        self.knockback_conditions.hash(state);
        self.damage_conditions.hash(state);
        self.forward_movement.to_bits().hash(state);
        self.damage_multiplier.to_bits().hash(state);
        self.sound.hash(state);
        self.hit_sound.hash(state);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum SwingAnimationType {
    None = 0,
    #[default]
    Whack = 1,
    Stab = 2,
}

impl SwingAnimationType {
    #[must_use]
    pub fn from_id(id: i32) -> Option<Self> {
        match id {
            0 => Some(Self::None),
            1 => Some(Self::Whack),
            2 => Some(Self::Stab),
            _ => None,
        }
    }

    #[must_use]
    pub fn to_id(&self) -> i32 {
        *self as i32
    }

    #[must_use]
    pub fn to_name(&self) -> &'static str {
        match self {
            Self::Whack => "whack",
            Self::Stab => "stab",
            Self::None => "none",
        }
    }

    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "whack" => Some(Self::Whack),
            "stab" => Some(Self::Stab),
            "none" => Some(Self::None),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct SwingAnimationImpl {
    pub animation_type: SwingAnimationType,
    pub duration: i32,
}

impl Default for SwingAnimationImpl {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl SwingAnimationImpl {
    pub const DEFAULT: Self = Self {
        animation_type: SwingAnimationType::Whack,
        duration: 6,
    };

    pub fn read_data(data: &NbtTag) -> Option<Self> {
        match data {
            NbtTag::Compound(compound) => {
                let animation_type = compound
                    .get("type")
                    .and_then(|tag| match tag {
                        NbtTag::String(name) => SwingAnimationType::from_name(name),
                        NbtTag::Int(id) => SwingAnimationType::from_id(*id),
                        NbtTag::Byte(id) => SwingAnimationType::from_id(*id as i32),
                        _ => None,
                    })
                    .unwrap_or(Self::DEFAULT.animation_type);
                let duration = compound
                    .get("duration")
                    .and_then(|tag| tag.extract_int())
                    .unwrap_or(Self::DEFAULT.duration);
                Some(Self {
                    animation_type,
                    duration,
                })
            }
            _ => Some(Self::DEFAULT),
        }
    }
}

impl DataComponentImpl for SwingAnimationImpl {
    fn write_data(&self) -> NbtTag {
        let mut compound = NbtCompound::new();
        compound.put_string("type", self.animation_type.to_name().to_string());
        compound.put_int("duration", self.duration);
        NbtTag::Compound(compound)
    }

    default_impl!(AttackAnimation);
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct InteractAnimationImpl {
    pub animation_type: SwingAnimationType,
    pub duration: i32,
}

impl Default for InteractAnimationImpl {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl InteractAnimationImpl {
    pub const DEFAULT: Self = Self {
        animation_type: SwingAnimationType::Whack,
        duration: 6,
    };

    pub fn read_data(data: &NbtTag) -> Option<Self> {
        let swing = SwingAnimationImpl::read_data(data)?;
        Some(Self {
            animation_type: swing.animation_type,
            duration: swing.duration,
        })
    }
}

impl DataComponentImpl for InteractAnimationImpl {
    fn write_data(&self) -> NbtTag {
        let mut compound = NbtCompound::new();
        compound.put_string("type", self.animation_type.to_name().to_string());
        compound.put_int("duration", self.duration);
        NbtTag::Compound(compound)
    }

    default_impl!(InteractAnimation);
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, Default)]
pub struct AdditionalTradeCostImpl {
    pub cost: i32,
}
impl AdditionalTradeCostImpl {
    pub fn read_data(data: &NbtTag) -> Option<Self> {
        Some(Self {
            cost: data.extract_int().unwrap_or(0),
        })
    }
}
impl DataComponentImpl for AdditionalTradeCostImpl {
    fn write_data(&self) -> NbtTag {
        NbtTag::Int(self.cost)
    }
    fn get_hash(&self) -> i32 {
        get_i32_hash(self.cost) as i32
    }
    default_impl!(AdditionalTradeCost);
}

/// Scales how far the listed mobs notice the wearer, vanilla `MobVisibility`. Mob heads.
#[derive(Clone, Debug, PartialEq)]
pub struct MobVisibilityImpl {
    pub targeting_entity_types: IDSet<EntityType>,
    pub visibility: f32,
}
impl Hash for MobVisibilityImpl {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        get_idset_hash(&self.targeting_entity_types).hash(state);
        self.visibility.to_bits().hash(state);
    }
}
impl MobVisibilityImpl {
    pub const MAX_VISIBILITY: f32 = 10.0;

    /// Vanilla `floatRange(0, MAX_VISIBILITY)`, which also rejects NaN.
    #[must_use]
    pub fn is_valid_visibility(visibility: f32) -> bool {
        (0.0..=Self::MAX_VISIBILITY).contains(&visibility)
    }

    pub fn read_data(data: &NbtTag) -> Option<Self> {
        let compound = data.extract_compound()?;
        let targeting_entity_types =
            IDSet::<EntityType>::read(compound.get("targeting_entity_types")?)?;
        let visibility = compound.get_numeric_float("visibility")?;
        Self::is_valid_visibility(visibility).then_some(Self {
            targeting_entity_types,
            visibility,
        })
    }
}
impl DataComponentImpl for MobVisibilityImpl {
    fn write_data(&self) -> NbtTag {
        let mut compound = NbtCompound::new();
        self.targeting_entity_types
            .write(&mut compound, "targeting_entity_types");
        compound.put_float("visibility", self.visibility);
        NbtTag::Compound(compound)
    }
    fn get_hash(&self) -> i32 {
        let mut digest = Digest::new();
        digest.update(&get_idset_hash(&self.targeting_entity_types).to_le_bytes());
        digest.update(&get_f32_hash(self.visibility).to_le_bytes());
        digest.finalize() as i32
    }
    default_impl!(MobVisibility);
}

#[derive(Clone, Hash, PartialEq, Eq)]
pub struct StoredEnchantmentsImpl {
    pub enchantment: Cow<'static, [(&'static Enchantment, i32)]>,
}
impl StoredEnchantmentsImpl {
    pub fn read_data(data: &NbtTag) -> Option<Self> {
        Some(Self {
            enchantment: Cow::from(read_enchantment_levels(data)?),
        })
    }
}
impl DataComponentImpl for StoredEnchantmentsImpl {
    fn write_data(&self) -> NbtTag {
        let mut data = NbtCompound::new();
        for (enc, level) in self.enchantment.iter() {
            data.put_int(enc.name, *level);
        }
        NbtTag::Compound(data)
    }
    fn get_hash(&self) -> i32 {
        let mut digest = Digest::new();
        digest.update(&[2u8]);
        for (enc, level) in self.enchantment.iter() {
            digest.update(&get_str_hash(enc.name).to_le_bytes());
            digest.update(&get_i32_hash(*level).to_le_bytes());
        }
        digest.update(&[3u8]);
        digest.finalize() as i32
    }
    default_impl!(StoredEnchantments);
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct OminousBottleAmplifierImpl {
    pub amplifier: i32,
}
impl OminousBottleAmplifierImpl {
    pub fn read_data(data: &NbtTag) -> Option<Self> {
        data.extract_int().map(|amplifier| Self { amplifier })
    }
}
impl DataComponentImpl for OminousBottleAmplifierImpl {
    fn write_data(&self) -> NbtTag {
        NbtTag::Int(self.amplifier)
    }
    fn get_hash(&self) -> i32 {
        get_i32_hash(self.amplifier) as i32
    }
    default_impl!(OminousBottleAmplifier);
}

/// An armor trim's material and pattern, kept as their raw NBT (each a registry
/// id or an inline definition) since Pumpkin does not yet model trim registries.
// TODO: replace `material`/`pattern` with typed trim material/pattern once those registries are modelled.
#[derive(Clone, Debug, PartialEq)]
pub struct TrimImpl {
    pub material: NbtTag,
    pub pattern: NbtTag,
}
impl TrimImpl {
    pub fn read_data(data: &NbtTag) -> Option<Self> {
        let compound = data.extract_compound()?;
        // registry references by id are `Identifier`s: a bare path gets the `minecraft:` namespace
        let holder = |tag: &NbtTag| match tag {
            NbtTag::String(id) => NbtTag::String(super::namespaced_id(id).into()),
            other => other.clone(),
        };
        Some(Self {
            material: holder(compound.get("material")?),
            pattern: holder(compound.get("pattern")?),
        })
    }

    #[must_use]
    pub fn new(
        material: crate::trim_material::TrimMaterial,
        pattern: crate::trim_pattern::TrimPattern,
    ) -> Self {
        Self {
            material: NbtTag::String(super::namespaced_id(material.asset_id()).into()),
            pattern: NbtTag::String(super::namespaced_id(pattern.asset_id()).into()),
        }
    }

    #[must_use]
    pub fn material_enum(&self) -> Option<crate::trim_material::TrimMaterial> {
        self.material
            .extract_string()
            .and_then(crate::trim_material::TrimMaterial::from_name)
    }

    #[must_use]
    pub fn pattern_enum(&self) -> Option<crate::trim_pattern::TrimPattern> {
        self.pattern
            .extract_string()
            .and_then(crate::trim_pattern::TrimPattern::from_name)
    }
}
impl DataComponentImpl for TrimImpl {
    fn write_data(&self) -> NbtTag {
        let mut compound = NbtCompound::new();
        compound.put("material", self.material.clone());
        compound.put("pattern", self.pattern.clone());
        NbtTag::Compound(compound)
    }
    default_impl!(Trim);
}

#[derive(Clone, Debug, PartialEq)]
pub struct MinimumAttackChargeImpl {
    pub charge: f32,
}
impl MinimumAttackChargeImpl {
    pub fn read_data(data: &NbtTag) -> Option<Self> {
        data.extract_float().map(|charge| Self { charge })
    }
}
impl DataComponentImpl for MinimumAttackChargeImpl {
    fn write_data(&self) -> NbtTag {
        NbtTag::Float(self.charge)
    }
    fn get_hash(&self) -> i32 {
        get_f32_hash(self.charge) as i32
    }
    default_impl!(MinimumAttackCharge);
}
impl Hash for MinimumAttackChargeImpl {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.charge.to_bits().hash(state);
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DamageTypeImpl {
    pub damage_type: DamageType,
}
impl DamageTypeImpl {
    pub fn read_data(data: &NbtTag) -> Option<Self> {
        let name = data.extract_string()?;
        let damage_type = DamageType::from_name(name.strip_prefix("minecraft:").unwrap_or(name))?;
        Some(Self { damage_type })
    }
}
impl DataComponentImpl for DamageTypeImpl {
    fn write_data(&self) -> NbtTag {
        NbtTag::String(format!("minecraft:{}", self.damage_type.registry_key()).into())
    }
    fn get_hash(&self) -> i32 {
        get_str_hash(self.damage_type.registry_key()) as i32
    }
    default_impl!(DamageType);
}
impl Hash for DamageTypeImpl {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.damage_type.id.hash(state);
    }
}
