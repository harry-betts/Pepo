use crate::data_component_impl::{
    DataComponentImpl, IdOr, get_i32_hash, get_idor_hash, get_str_hash,
};
use crate::sound::Sound;
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_nbt::tag::NbtTag;
use pumpkin_util::text::TextComponent;
use pumpkin_util::version::JavaMinecraftVersion;
use std::borrow::Cow;

fn read_text_component(data: &NbtTag) -> Option<TextComponent> {
    matches!(
        data,
        NbtTag::String(_) | NbtTag::Compound(_) | NbtTag::List(_)
    )
    .then(|| TextComponent::from_nbt(data))
}

#[derive(Clone, Debug, PartialEq)]
pub struct CustomDataImpl {
    pub data: NbtCompound,
}
impl CustomDataImpl {
    #[must_use]
    pub const fn new(data: NbtCompound) -> Self {
        Self { data }
    }
    #[must_use]
    pub fn read_data(tag: &NbtTag) -> Option<Self> {
        if let NbtTag::Compound(c) = tag {
            Some(Self { data: c.clone() })
        } else {
            None
        }
    }
}
impl DataComponentImpl for CustomDataImpl {
    fn write_data(&self) -> NbtTag {
        NbtTag::Compound(self.data.clone())
    }
    fn get_hash(&self) -> i32 {
        0
    }
    default_impl!(CustomData);
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct MaxStackSizeImpl {
    pub size: u8,
}
impl MaxStackSizeImpl {
    pub fn read_data(data: &NbtTag) -> Option<Self> {
        let size = data.extract_int()?;
        (1..=99)
            .contains(&size)
            .then_some(Self { size: size as u8 })
    }
}
impl DataComponentImpl for MaxStackSizeImpl {
    fn write_data(&self) -> NbtTag {
        NbtTag::Int(self.size as i32)
    }
    fn get_hash(&self) -> i32 {
        get_i32_hash(self.size as i32) as i32
    }
    default_impl!(MaxStackSize);
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct MaxDamageImpl {
    pub max_damage: i32,
}
impl MaxDamageImpl {
    pub fn read_data(data: &NbtTag) -> Option<Self> {
        let max_damage = data.extract_int()?;
        (max_damage > 0).then_some(Self { max_damage })
    }
}
impl DataComponentImpl for MaxDamageImpl {
    fn write_data(&self) -> NbtTag {
        NbtTag::Int(self.max_damage)
    }
    default_impl!(MaxDamage);
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct DamageImpl {
    pub damage: i32,
}
impl DamageImpl {
    pub fn read_data(data: &NbtTag) -> Option<Self> {
        let damage = data.extract_int()?;
        (damage >= 0).then_some(Self { damage })
    }
}
impl DataComponentImpl for DamageImpl {
    fn write_data(&self) -> NbtTag {
        NbtTag::Int(self.damage)
    }
    fn get_hash(&self) -> i32 {
        get_i32_hash(self.damage) as i32
    }
    default_impl!(Damage);
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct UnbreakableImpl;
impl UnbreakableImpl {
    pub fn read_data(data: &NbtTag) -> Option<Self> {
        matches!(data, NbtTag::Compound(_)).then_some(Self)
    }
}
impl DataComponentImpl for UnbreakableImpl {
    fn write_data(&self) -> NbtTag {
        NbtTag::Compound(NbtCompound::new())
    }
    fn get_hash(&self) -> i32 {
        0
    }
    default_impl!(Unbreakable);
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct CustomNameImpl {
    pub name: TextComponent,
}
impl CustomNameImpl {
    pub fn read_data(data: &NbtTag) -> Option<Self> {
        read_text_component(data).map(|name| Self { name })
    }
}
impl DataComponentImpl for CustomNameImpl {
    fn write_data(&self) -> NbtTag {
        self.name
            .to_nbt_tag_for_version(&JavaMinecraftVersion::V_26_4)
    }
    fn get_hash(&self) -> i32 {
        get_str_hash(self.name.clone().get_text().as_str()) as i32
    }
    default_impl!(CustomName);
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub enum ItemNameValue {
    Translation(Cow<'static, str>),
    Component(TextComponent),
}
impl ItemNameValue {
    #[must_use]
    pub const fn translation(key: &'static str) -> Self {
        Self::Translation(Cow::Borrowed(key))
    }

    #[must_use]
    pub fn from_nbt(tag: &NbtTag) -> Self {
        if let NbtTag::Compound(component) = tag
            && component.child_tags.len() == 1
            && let Some(key) = component.get_string("translate")
        {
            return Self::Translation(Cow::Owned(key.to_owned()));
        }
        Self::Component(TextComponent::from_nbt(tag))
    }

    #[must_use]
    #[allow(deprecated)]
    pub fn to_text_component(&self) -> TextComponent {
        match self {
            Self::Translation(key) => TextComponent::translate(key.clone(), &[]),
            Self::Component(component) => component.clone(),
        }
    }

    #[must_use]
    pub fn to_nbt_tag(&self) -> NbtTag {
        match self {
            Self::Translation(key) => {
                let mut component = NbtCompound::new();
                component.put_string("translate", key.to_string());
                NbtTag::Compound(component)
            }
            Self::Component(component) => {
                component.to_nbt_tag_for_version(&JavaMinecraftVersion::V_26_4)
            }
        }
    }

    fn get_hash(&self) -> i32 {
        match self {
            Self::Translation(key) => get_str_hash(key) as i32,
            Self::Component(component) => {
                get_str_hash(&component.to_json_for_version(&JavaMinecraftVersion::V_26_4)) as i32
            }
        }
    }
}
impl From<TextComponent> for ItemNameValue {
    fn from(component: TextComponent) -> Self {
        Self::Component(component)
    }
}
impl From<Cow<'static, str>> for ItemNameValue {
    fn from(key: Cow<'static, str>) -> Self {
        Self::Translation(key)
    }
}
impl From<String> for ItemNameValue {
    fn from(key: String) -> Self {
        Self::Translation(Cow::Owned(key))
    }
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct ItemNameImpl {
    pub name: ItemNameValue,
}
impl ItemNameImpl {
    pub fn read_data(data: &NbtTag) -> Option<Self> {
        matches!(
            data,
            NbtTag::String(_) | NbtTag::Compound(_) | NbtTag::List(_)
        )
        .then(|| Self {
            name: ItemNameValue::from_nbt(data),
        })
    }
}
impl DataComponentImpl for ItemNameImpl {
    fn write_data(&self) -> NbtTag {
        self.name.to_nbt_tag()
    }
    fn get_hash(&self) -> i32 {
        self.name.get_hash()
    }
    default_impl!(ItemName);
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct ItemModelImpl {
    pub id: Cow<'static, str>,
}
impl ItemModelImpl {
    pub fn read_data(data: &NbtTag) -> Option<Self> {
        data.extract_string().map(|id| Self {
            id: Cow::Owned(super::namespaced_id(id)),
        })
    }
}
impl DataComponentImpl for ItemModelImpl {
    fn write_data(&self) -> NbtTag {
        NbtTag::String(self.id.clone().into_owned().into())
    }
    fn get_hash(&self) -> i32 {
        get_str_hash(self.id.as_ref()) as i32
    }
    default_impl!(ItemModel);
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct LoreImpl {
    pub lines: Vec<TextComponent>,
}
impl LoreImpl {
    pub fn read_data(data: &NbtTag) -> Option<Self> {
        let NbtTag::List(lines) = data else {
            return None;
        };

        Some(Self {
            lines: lines
                .iter()
                .map(read_text_component)
                .collect::<Option<_>>()?,
        })
    }
}
impl DataComponentImpl for LoreImpl {
    fn write_data(&self) -> NbtTag {
        NbtTag::List(
            self.lines
                .iter()
                .map(|line| line.to_nbt_tag_for_version(&JavaMinecraftVersion::V_26_4))
                .collect(),
        )
    }
    default_impl!(Lore);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Rarity {
    #[default]
    Common = 0,
    Uncommon = 1,
    Rare = 2,
    Epic = 3,
}

impl Rarity {
    #[must_use]
    pub fn from_id(id: i32) -> Option<Self> {
        match id {
            0 => Some(Self::Common),
            1 => Some(Self::Uncommon),
            2 => Some(Self::Rare),
            3 => Some(Self::Epic),
            _ => None,
        }
    }

    #[must_use]
    pub fn to_id(self) -> i32 {
        self as i32
    }

    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "common" => Some(Self::Common),
            "uncommon" => Some(Self::Uncommon),
            "rare" => Some(Self::Rare),
            "epic" => Some(Self::Epic),
            _ => None,
        }
    }

    #[must_use]
    pub fn to_name(self) -> &'static str {
        match self {
            Self::Common => "common",
            Self::Uncommon => "uncommon",
            Self::Rare => "rare",
            Self::Epic => "epic",
        }
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct RarityImpl {
    pub rarity: Rarity,
}

impl RarityImpl {
    pub fn read_data(data: &NbtTag) -> Option<Self> {
        let name = data.extract_string()?;
        Some(Self {
            rarity: Rarity::from_name(name)?,
        })
    }
}

impl DataComponentImpl for RarityImpl {
    fn write_data(&self) -> NbtTag {
        NbtTag::String(self.rarity.to_name().into())
    }

    fn get_hash(&self) -> i32 {
        crate::data_component_impl::get_i32_hash(self.rarity.to_id()) as i32
    }

    default_impl!(Rarity);
}

#[derive(Clone, Debug, PartialEq)]
pub struct CustomModelDataImpl {
    pub floats: Vec<f32>,
    pub flags: Vec<bool>,
    pub strings: Vec<String>,
    pub colors: Vec<i32>,
}
impl CustomModelDataImpl {
    pub fn read_data(data: &NbtTag) -> Option<Self> {
        let compound = data.extract_compound()?;
        let floats = compound
            .get_list("floats")
            .map(|l| l.iter().filter_map(NbtTag::extract_float).collect())
            .unwrap_or_default();
        let flags = compound
            .get_list("flags")
            .map(|l| l.iter().filter_map(NbtTag::extract_bool).collect())
            .unwrap_or_default();
        let strings = compound
            .get_list("strings")
            .map(|l| {
                l.iter()
                    .filter_map(|t| t.extract_string().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        // Vanilla encodes the color list as ints, but tolerate a packed int array too.
        let colors = if let Some(arr) = compound.get_int_array("colors") {
            arr.to_vec()
        } else if let Some(l) = compound.get_list("colors") {
            l.iter().filter_map(NbtTag::extract_int).collect()
        } else {
            Vec::new()
        };
        Some(Self {
            floats,
            flags,
            strings,
            colors,
        })
    }
}
impl DataComponentImpl for CustomModelDataImpl {
    fn write_data(&self) -> NbtTag {
        let mut compound = NbtCompound::new();
        compound.put_list(
            "floats",
            self.floats.iter().map(|f| NbtTag::Float(*f)).collect(),
        );
        compound.put_list(
            "flags",
            self.flags.iter().map(|b| NbtTag::Byte(*b as i8)).collect(),
        );
        compound.put_list(
            "strings",
            self.strings
                .iter()
                .map(|s| NbtTag::String(s.clone().into()))
                .collect(),
        );
        compound.put_list(
            "colors",
            self.colors.iter().map(|c| NbtTag::Int(*c)).collect(),
        );
        NbtTag::Compound(compound)
    }
    default_impl!(CustomModelData);
}

/// Vanilla `TooltipDisplay(hideTooltip, hiddenComponents)`.
#[derive(Clone, Debug, Hash, PartialEq, Eq, Default)]
pub struct TooltipDisplayImpl {
    pub split_lines: bool,
    pub hide_tooltip: bool,
    /// Insertion-ordered set (vanilla `SequencedSet`).
    pub hidden_components: Vec<crate::data_component::DataComponent>,
}
impl TooltipDisplayImpl {
    pub fn read_data(data: &NbtTag) -> Option<Self> {
        let compound = data.extract_compound()?;
        let mut hidden_components = Vec::new();
        for tag in compound.get_list("hidden_components").unwrap_or_default() {
            let component =
                crate::data_component::DataComponent::try_from_name(tag.extract_string()?)?;
            if !hidden_components.contains(&component) {
                hidden_components.push(component);
            }
        }
        Some(Self {
            split_lines: compound.get_bool("split_lines").unwrap_or(true),
            hide_tooltip: compound.get_bool("hide_tooltip").unwrap_or(false),
            hidden_components,
        })
    }
}
impl DataComponentImpl for TooltipDisplayImpl {
    fn write_data(&self) -> NbtTag {
        // the record codec omits fields equal to their defaults (false, empty set)
        let mut compound = NbtCompound::new();
        if !self.split_lines {
            compound.put_bool("split_lines", false);
        }
        if self.hide_tooltip {
            compound.put_bool("hide_tooltip", true);
        }
        if !self.hidden_components.is_empty() {
            compound.put_list(
                "hidden_components",
                self.hidden_components
                    .iter()
                    .map(|c| NbtTag::String(c.to_name().into()))
                    .collect(),
            );
        }
        NbtTag::Compound(compound)
    }
    default_impl!(TooltipDisplay);
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct CreativeSlotLockImpl;
impl CreativeSlotLockImpl {
    pub const fn read_data(_data: &NbtTag) -> Option<Self> {
        Some(Self)
    }
}
impl DataComponentImpl for CreativeSlotLockImpl {
    default_impl!(CreativeSlotLock);
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct EnchantmentGlintOverrideImpl {
    pub glint: bool,
}
impl EnchantmentGlintOverrideImpl {
    pub fn read_data(data: &NbtTag) -> Option<Self> {
        Some(Self {
            glint: data.extract_bool().unwrap_or(true),
        })
    }
}
impl DataComponentImpl for EnchantmentGlintOverrideImpl {
    fn write_data(&self) -> NbtTag {
        NbtTag::Byte(self.glint as i8)
    }
    default_impl!(EnchantmentGlintOverride);
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct TooltipStyleImpl {
    pub id: String,
}
impl TooltipStyleImpl {
    pub fn read_data(data: &NbtTag) -> Option<Self> {
        data.extract_string().map(|id| Self { id: id.to_string() })
    }
}
impl DataComponentImpl for TooltipStyleImpl {
    fn write_data(&self) -> NbtTag {
        NbtTag::String(self.id.clone().into())
    }
    fn get_hash(&self) -> i32 {
        get_str_hash(&self.id) as i32
    }
    default_impl!(TooltipStyle);
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct NoteBlockSoundImpl {
    pub sound: String,
}
impl NoteBlockSoundImpl {
    pub fn read_data(data: &NbtTag) -> Option<Self> {
        // an `Identifier`: a bare path gets the `minecraft:` namespace (sent and saved in full)
        data.extract_string().map(|sound| Self {
            sound: super::namespaced_id(sound),
        })
    }
}
impl DataComponentImpl for NoteBlockSoundImpl {
    fn write_data(&self) -> NbtTag {
        NbtTag::String(self.sound.clone().into())
    }
    fn get_hash(&self) -> i32 {
        get_str_hash(&self.sound) as i32
    }
    default_impl!(NoteBlockSound);
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct BaseColorImpl {
    pub color: String,
}
impl BaseColorImpl {
    pub fn read_data(data: &NbtTag) -> Option<Self> {
        data.extract_string().map(|color| Self {
            color: color.to_string(),
        })
    }
}
impl DataComponentImpl for BaseColorImpl {
    fn write_data(&self) -> NbtTag {
        NbtTag::String(self.color.clone().into())
    }
    fn get_hash(&self) -> i32 {
        get_str_hash(&self.color) as i32
    }
    default_impl!(BaseColor);
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct InstrumentImpl {
    pub instrument: Cow<'static, str>,
}
impl InstrumentImpl {
    pub fn read_data(data: &NbtTag) -> Option<Self> {
        let instrument = match data {
            NbtTag::String(s) => super::namespaced_id(s),
            NbtTag::Compound(c) => c.get_string("instrument")?.to_string(),
            _ => return None,
        };
        Some(Self {
            instrument: Cow::Owned(instrument),
        })
    }
}
impl DataComponentImpl for InstrumentImpl {
    fn write_data(&self) -> NbtTag {
        NbtTag::String(self.instrument.to_string().into())
    }
    fn get_hash(&self) -> i32 {
        get_str_hash(&self.instrument) as i32
    }
    default_impl!(Instrument);
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct ProvidesTrimMaterialImpl {
    pub material: Cow<'static, str>,
}
impl ProvidesTrimMaterialImpl {
    pub fn read_data(data: &NbtTag) -> Option<Self> {
        data.extract_string().map(|material| Self {
            material: Cow::Owned(material.to_string()),
        })
    }
}
impl DataComponentImpl for ProvidesTrimMaterialImpl {
    fn write_data(&self) -> NbtTag {
        NbtTag::String(self.material.to_string().into())
    }
    fn get_hash(&self) -> i32 {
        get_str_hash(&self.material) as i32
    }
    default_impl!(ProvidesTrimMaterial);
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct ProvidesBannerPatternsImpl {
    pub key: Cow<'static, str>,
}
impl ProvidesBannerPatternsImpl {
    pub fn read_data(data: &NbtTag) -> Option<Self> {
        data.extract_string().map(|key| Self {
            key: Cow::Owned(key.to_string()),
        })
    }
}
impl DataComponentImpl for ProvidesBannerPatternsImpl {
    fn write_data(&self) -> NbtTag {
        NbtTag::String(self.key.to_string().into())
    }
    fn get_hash(&self) -> i32 {
        get_str_hash(&self.key) as i32
    }
    default_impl!(ProvidesBannerPatterns);
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct ProvidesPotteryPatternImpl {
    pub pattern: Cow<'static, str>,
}
impl ProvidesPotteryPatternImpl {
    pub fn read_data(data: &NbtTag) -> Option<Self> {
        data.extract_string().map(|pattern| Self {
            pattern: Cow::Owned(pattern.to_string()),
        })
    }
}
impl DataComponentImpl for ProvidesPotteryPatternImpl {
    fn write_data(&self) -> NbtTag {
        NbtTag::String(self.pattern.to_string().into())
    }
    fn get_hash(&self) -> i32 {
        get_str_hash(&self.pattern) as i32
    }
    default_impl!(ProvidesPotteryPattern);
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct CushionColorImpl {
    pub color: crate::dye_color::DyeColor,
}
impl CushionColorImpl {
    pub fn read_data(data: &NbtTag) -> Option<Self> {
        let color = if let Some(s) = data.extract_string() {
            crate::dye_color::DyeColor::by_name(s)?
        } else if let Some(id) = data.extract_int() {
            crate::dye_color::DyeColor::by_id(id as u8)?
        } else {
            return None;
        };
        Some(Self { color })
    }
}
impl DataComponentImpl for CushionColorImpl {
    fn write_data(&self) -> NbtTag {
        NbtTag::String(self.color.name().into())
    }
    fn get_hash(&self) -> i32 {
        get_str_hash(self.color.name()) as i32
    }
    default_impl!(CushionColor);
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct BannerPatternLayer {
    pub pattern: String,
    pub color: crate::dye_color::DyeColor,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq, Default)]
pub struct BannerPatternsImpl {
    pub layers: Vec<BannerPatternLayer>,
}

impl BannerPatternsImpl {
    pub const EMPTY: Self = Self { layers: Vec::new() };

    #[must_use]
    pub fn read_data(data: &NbtTag) -> Option<Self> {
        let mut layers = Vec::new();
        if let NbtTag::List(list) = data {
            for tag in list {
                if let Some(compound) = tag.extract_compound() {
                    let pattern = super::namespaced_id(compound.get_string("pattern")?);
                    let color_str = compound.get_string("color")?;
                    let color = crate::dye_color::DyeColor::by_name(color_str).unwrap_or_default();
                    layers.push(BannerPatternLayer { pattern, color });
                }
            }
        }
        Some(Self { layers })
    }
}

impl DataComponentImpl for BannerPatternsImpl {
    fn write_data(&self) -> NbtTag {
        let mut list = Vec::new();
        for layer in &self.layers {
            let mut compound = NbtCompound::new();
            compound.put_string("pattern", layer.pattern.clone());
            compound.put_string("color", layer.color.name().to_string());
            list.push(NbtTag::Compound(compound));
        }
        NbtTag::List(list)
    }

    default_impl!(BannerPatterns);
}

#[derive(Clone, Debug, Hash, PartialEq, Eq, Default)]
pub struct PotDecorationsImpl {
    pub sherds: Vec<Cow<'static, str>>,
}
#[allow(non_upper_case_globals)]
pub const PotDecorationsImpl: PotDecorationsImpl = PotDecorationsImpl { sherds: Vec::new() };
impl PotDecorationsImpl {
    /// The sides in vanilla `PotDecorations` order.
    pub const SIDES: [&'static str; 4] = ["back", "left", "right", "front"];

    /// 26.x `PotDecorations.CODEC`: `{back,left,right,front}` item templates (`{id:..}` or a bare id); an absent side is
    /// stored as an empty string. The pre-26 list of four ids is still read.
    pub fn read_data(data: &NbtTag) -> Option<Self> {
        let mut sherds: Vec<Cow<'static, str>> = Vec::new();
        match data {
            NbtTag::List(list) => {
                for tag in list {
                    let id = tag.extract_string().unwrap_or("");
                    sherds.push(Cow::Owned(if id.is_empty() {
                        String::new()
                    } else {
                        super::namespaced_id(id)
                    }));
                }
            }
            NbtTag::Compound(c) => {
                for side in Self::SIDES {
                    let id = match c.get(side) {
                        Some(NbtTag::String(id)) => super::namespaced_id(id),
                        Some(NbtTag::Compound(t)) => t
                            .get_string("id")
                            .map(super::namespaced_id)
                            .unwrap_or_default(),
                        _ => String::new(),
                    };
                    sherds.push(Cow::Owned(id));
                }
                if sherds.iter().all(|s| s.is_empty()) {
                    sherds.clear();
                }
            }
            _ => return None,
        }
        Some(Self { sherds })
    }
}
impl DataComponentImpl for PotDecorationsImpl {
    fn write_data(&self) -> NbtTag {
        let mut out = NbtCompound::new();
        for (side, id) in Self::SIDES.iter().zip(&self.sherds) {
            if !id.is_empty() {
                let mut item = NbtCompound::new();
                item.put_string("id", id.to_string());
                out.put_compound(side, item);
            }
        }
        NbtTag::Compound(out)
    }
    default_impl!(PotDecorations);
}

/// The lock's item predicate, kept as its raw NBT compound since Pumpkin does
/// not yet model item predicates.
// TODO: replace `predicate` with a typed item predicate once item predicates are modelled.
#[derive(Clone, Debug, PartialEq)]
pub struct LockImpl {
    pub predicate: NbtCompound,
}
impl LockImpl {
    pub fn read_data(data: &NbtTag) -> Option<Self> {
        let mut predicate = data.extract_compound()?.clone();
        // `items` is a `HolderSet<Item>`: re-encoded with namespaced ids (`"stick"` -> `"minecraft:stick"`, `"#x"` -> `"#minecraft:x"`)
        let id = |s: &str| match s.strip_prefix('#') {
            Some(tag) => format!("#{}", super::namespaced_id(tag)),
            None => super::namespaced_id(s),
        };
        let items = match predicate.get("items") {
            Some(NbtTag::String(s)) => Some(NbtTag::String(id(s).into())),
            Some(NbtTag::List(list)) => Some(NbtTag::List(
                list.iter()
                    .map(|t| match t {
                        NbtTag::String(s) => NbtTag::String(id(s).into()),
                        other => other.clone(),
                    })
                    .collect(),
            )),
            _ => None,
        };
        if let Some(items) = items {
            predicate.put("items", items);
        }
        Some(Self { predicate })
    }
}
impl DataComponentImpl for LockImpl {
    fn write_data(&self) -> NbtTag {
        NbtTag::Compound(self.predicate.clone())
    }
    default_impl!(Lock);
}

#[derive(Clone, Debug, Hash, PartialEq)]
pub struct BreakSoundImpl {
    pub sound: IdOr<SoundEvent>,
}
impl BreakSoundImpl {
    pub fn read_data(data: &NbtTag) -> Option<Self> {
        let sound = if let Some(s) = data.extract_string() {
            let name = s.strip_prefix("minecraft:").unwrap_or(s);
            if let Some(sound) = Sound::from_name(name) {
                IdOr::Id(sound)
            } else {
                IdOr::Value(SoundEvent {
                    sound_name: s.to_string(),
                    range: None,
                })
            }
        } else if let Some(c) = data.extract_compound() {
            let sound_name = c.get_string("sound_id")?.to_string();
            let range = c.get_numeric_float("range");
            IdOr::Value(SoundEvent { sound_name, range })
        } else {
            return None;
        };
        Some(Self { sound })
    }
}
impl DataComponentImpl for BreakSoundImpl {
    fn write_data(&self) -> NbtTag {
        match &self.sound {
            IdOr::Id(sound) => NbtTag::String(format!("minecraft:{}", sound.to_name()).into()),
            IdOr::Value(event) => {
                let mut compound = NbtCompound::new();
                compound.put_string("sound_id", event.sound_name.clone());
                if let Some(range) = event.range {
                    compound.put_float("range", range);
                }
                NbtTag::Compound(compound)
            }
        }
    }
    fn get_hash(&self) -> i32 {
        get_idor_hash(&self.sound) as i32
    }
    default_impl!(BreakSound);
}

#[derive(Clone, Debug, PartialEq)]
pub struct SoundEvent {
    pub sound_name: String,
    pub range: Option<f32>,
}
impl std::hash::Hash for SoundEvent {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.sound_name.hash(state);
        if let Some(val) = self.range {
            true.hash(state);
            unsafe { (*(&raw const val).cast::<u32>()).hash(state) };
        } else {
            false.hash(state);
        }
    }
}
impl SoundEvent {
    pub const fn new(sound_name: String, range: Option<f32>) -> Self {
        Self { sound_name, range }
    }
}
