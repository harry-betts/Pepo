use pumpkin_data::item::Item;
pub use pumpkin_data::villager::{VillagerProfession, VillagerType};
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_protocol::codec::var_int::VarInt;
use serde::Serialize;

pub const BREEDING_FOOD_THRESHOLD: i32 = 12;

#[must_use]
pub fn get_food_points(item: &Item) -> i32 {
    use pumpkin_data::data_component::DataComponent;
    use pumpkin_data::data_component_impl::{VillagerFoodImpl, get};

    for (id, component) in item.components {
        if *id == DataComponent::VillagerFood {
            return get::<VillagerFoodImpl>(*component).nutrition;
        }
    }
    0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[repr(i32)]
pub enum GossipType {
    MajorNegative = 0,
    MinorNegative = 1,
    MinorPositive = 2,
    MajorPositive = 3,
    Trading = 4,
}

const NEXT_LEVEL_XP_THRESHOLDS: [i32; 5] = [0, 10, 70, 150, 250];

#[must_use]
pub const fn can_level_up(current_level: i32) -> bool {
    current_level >= 1 && current_level < 5
}

#[must_use]
pub const fn get_max_xp_per_level(level: i32) -> i32 {
    if can_level_up(level) {
        NEXT_LEVEL_XP_THRESHOLDS[level as usize]
    } else {
        0
    }
}

#[must_use]
pub const fn get_min_xp_per_level(level: i32) -> i32 {
    if can_level_up(level) {
        NEXT_LEVEL_XP_THRESHOLDS[level as usize - 1]
    } else {
        0
    }
}

/// Villager xp after a trade of `offer_xp` and whether that trade levels the villager up
/// (`Villager.rewardTradeXp` + `shouldIncreaseLevel`).
#[must_use]
pub const fn trade_xp(villager_xp: i32, level: i32, offer_xp: i32) -> (i32, bool) {
    let xp = villager_xp.wrapping_add(offer_xp);
    (xp, can_level_up(level) && xp >= get_max_xp_per_level(level))
}

/// The special price diff of one offer after `Villager.updateSpecialPrices`.
///
/// The special price diff of one offer after `Villager.updateSpecialPrices` (`resetSpecialPriceDiff`, the reputation discount `-floor(reputation * priceMultiplier)` and the Hero of the Village discount, computed in float like vanilla).
///
#[must_use]
pub fn special_price_diff(
    reputation: i32,
    hero_amplifier: Option<i32>,
    price_multiplier: f32,
    base_count: i32,
) -> i32 {
    let mut diff = 0i32;
    if reputation != 0 {
        diff = diff.wrapping_sub((reputation as f32 * price_multiplier).floor() as i32);
    }
    let hero = hero_amplifier.map_or(0.0f64, |amp| f64::from(0.3f32 + 0.0625f32 * amp as f32));
    if hero > 0.0 {
        let discount = (hero * f64::from(base_count)).floor() as i32;
        diff = diff.wrapping_sub(discount.max(1));
    }
    diff
}

/// The restock bookkeeping of `Villager`.
///
/// The restock bookkeeping of `Villager` (`lastRestockGameTime`, `lastRestockCheckDay`, `numberOfRestocksToday`) with the arithmetic of `shouldRestock` / `allowedToRestock` / `needsToRestock` / `restock` / `catchUpDemand` as pure functions.
///
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RestockState {
    pub last_restock_time: i64,
    pub last_restock_check_day: i64,
    pub restocks_today: i32,
}

impl RestockState {
    /// `Villager.allowedToRestock`.
    #[must_use]
    pub const fn allowed_to_restock(&self, game_time: i64) -> bool {
        self.restocks_today == 0
            || (self.restocks_today < 2 && game_time > self.last_restock_time + 2400)
    }

    /// `Villager.needsToRestock`.
    #[must_use]
    pub fn needs_to_restock(
        offers: &[pumpkin_protocol::java::client::play::MerchantOffer],
    ) -> bool {
        offers
            .iter()
            .any(pumpkin_protocol::java::client::play::MerchantOffer::needs_restock)
    }

    /// `Villager.updateDemand`.
    pub fn update_demand(offers: &mut [pumpkin_protocol::java::client::play::MerchantOffer]) {
        for offer in offers {
            offer.update_demand();
        }
    }

    /// `Villager.catchUpDemand` + `restocksToday = 0` (`resetNumberOfRestocks`).
    pub fn reset_number_of_restocks(
        &mut self,
        offers: &mut [pumpkin_protocol::java::client::play::MerchantOffer],
    ) {
        let missed_updates = 2 - self.restocks_today;
        if missed_updates > 0 {
            for offer in offers.iter_mut() {
                offer.reset_uses();
            }
        }
        for _ in 0..missed_updates {
            Self::update_demand(offers);
        }
        self.restocks_today = 0;
    }

    /// `Villager.shouldRestock` with the overworld day period count `day` (`Timelines.OVERWORLD_DAY`).
    pub fn should_restock(
        &mut self,
        offers: &mut [pumpkin_protocol::java::client::play::MerchantOffer],
        game_time: i64,
        day: i64,
    ) -> bool {
        let mut is_new_day = game_time > self.last_restock_time + 12_000;
        is_new_day |= self.last_restock_check_day > 0 && day > self.last_restock_check_day;
        self.last_restock_check_day = day;
        if is_new_day {
            self.last_restock_time = game_time;
            self.reset_number_of_restocks(offers);
        }
        self.allowed_to_restock(game_time) && Self::needs_to_restock(offers)
    }

    /// `Villager.restock`.
    pub fn restock(
        &mut self,
        offers: &mut [pumpkin_protocol::java::client::play::MerchantOffer],
        game_time: i64,
    ) {
        Self::update_demand(offers);
        for offer in offers.iter_mut() {
            offer.reset_uses();
        }
        self.last_restock_time = game_time;
        self.restocks_today += 1;
    }
}

impl GossipType {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::MajorNegative => "major_negative",
            Self::MinorNegative => "minor_negative",
            Self::MinorPositive => "minor_positive",
            Self::MajorPositive => "major_positive",
            Self::Trading => "trading",
        }
    }

    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "major_negative" => Some(Self::MajorNegative),
            "minor_negative" => Some(Self::MinorNegative),
            "major_positive" => Some(Self::MajorPositive),
            "minor_positive" => Some(Self::MinorPositive),
            "trading" => Some(Self::Trading),
            _ => None,
        }
    }

    #[must_use]
    pub const fn from_legacy_id(id: i32) -> Option<Self> {
        match id {
            0 => Some(Self::MajorNegative),
            1 => Some(Self::MinorNegative),
            2 => Some(Self::MinorPositive),
            3 => Some(Self::MajorPositive),
            4 => Some(Self::Trading),
            _ => None,
        }
    }

    #[must_use]
    pub const fn weight(self) -> i32 {
        match self {
            Self::MajorNegative => -5,
            Self::MinorNegative => -1,
            Self::MajorPositive => 5,
            Self::MinorPositive | Self::Trading => 1,
        }
    }

    #[must_use]
    pub const fn max_value(self) -> i32 {
        match self {
            Self::MajorNegative => 100,
            Self::MinorNegative => 200,
            Self::MajorPositive => 20,
            Self::MinorPositive | Self::Trading => 25,
        }
    }

    #[must_use]
    pub const fn decay_per_transfer(self) -> i32 {
        match self {
            Self::MajorNegative => 10,
            Self::MinorPositive => 5,
            Self::MinorNegative | Self::MajorPositive | Self::Trading => 20,
        }
    }

    #[must_use]
    pub const fn daily_decay(self) -> i32 {
        match self {
            Self::MajorNegative => 10,
            Self::MinorNegative => 20,
            Self::MajorPositive => 0,
            Self::MinorPositive => 1,
            Self::Trading => 2,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::GossipType;

    #[test]
    fn gossip_types_use_vanilla_names_and_values() {
        let types = [
            (GossipType::MajorNegative, "major_negative", -5, 100, 10),
            (GossipType::MinorNegative, "minor_negative", -1, 200, 20),
            (GossipType::MinorPositive, "minor_positive", 1, 25, 1),
            (GossipType::MajorPositive, "major_positive", 5, 20, 0),
            (GossipType::Trading, "trading", 1, 25, 2),
        ];

        for (index, (gossip_type, name, weight, max, decay)) in types.into_iter().enumerate() {
            assert_eq!(gossip_type.name(), name);
            assert_eq!(GossipType::from_name(name), Some(gossip_type));
            assert_eq!(GossipType::from_legacy_id(index as i32), Some(gossip_type));
            assert_eq!(gossip_type.weight(), weight);
            assert_eq!(gossip_type.max_value(), max);
            assert_eq!(gossip_type.daily_decay(), decay);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VillagerData {
    pub r#type: VarInt,
    pub profession: VarInt,
    pub level: VarInt,
}

impl pumpkin_protocol::java::client::play::MetadataSerializer for VillagerData {
    fn write_metadata(
        &self,
        writer: &mut impl std::io::Write,
        _version: &pumpkin_util::version::JavaMinecraftVersion,
    ) -> Result<(), pumpkin_protocol::ser::WritingError> {
        use pumpkin_protocol::ser::NetworkWriteExt;
        writer.write_var_int(&self.r#type)?;
        writer.write_var_int(&self.profession)?;
        writer.write_var_int(&self.level)
    }
}

impl VillagerData {
    #[must_use]
    pub const fn new(r#type: VillagerType, profession: VillagerProfession, level: i32) -> Self {
        Self {
            r#type: VarInt(r#type as i32),
            profession: VarInt(profession as i32),
            level: VarInt(level),
        }
    }

    #[must_use]
    pub fn type_enum(&self) -> VillagerType {
        VillagerType::from_i32(self.r#type.0).unwrap_or(VillagerType::Plains)
    }

    #[must_use]
    pub fn profession_enum(&self) -> VillagerProfession {
        VillagerProfession::from_i32(self.profession.0).unwrap_or(VillagerProfession::None)
    }

    #[must_use]
    pub fn read_nbt(nbt: &NbtCompound, current: Self) -> Self {
        let r#type = nbt
            .get_string("type")
            .and_then(VillagerType::from_name)
            .or_else(|| nbt.get_int("Type").and_then(VillagerType::from_i32))
            .unwrap_or_else(|| current.type_enum());
        let profession = nbt
            .get_string("profession")
            .and_then(VillagerProfession::from_name)
            .or_else(|| {
                nbt.get_int("Profession")
                    .and_then(VillagerProfession::from_i32)
            })
            .unwrap_or_else(|| current.profession_enum());
        let level = nbt
            .get_int("level")
            .or_else(|| nbt.get_int("Level"))
            .unwrap_or(current.level.0);
        Self::new(r#type, profession, level)
    }

    #[must_use]
    pub fn write_nbt(&self) -> NbtCompound {
        let mut nbt = NbtCompound::new();
        nbt.put_string("type", format!("minecraft:{}", self.type_enum().to_name()));
        nbt.put_string(
            "profession",
            format!("minecraft:{}", self.profession_enum().to_name()),
        );
        nbt.put_int("level", self.level.0);
        nbt
    }
}
