pub use pumpkin_data::statistic::{CustomStatistic, StatisticCategory};
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_nbt::tag::NbtTag;
use rustc_hash::FxHashMap;

#[derive(Default)]
pub struct Statistics {
    /// (Category ID, Statistic ID) -> Value
    pub stats: FxHashMap<(i32, i32), i32>,
    /// Statistics changed since the last `award_stats` (vanilla `ServerStatsCounter.dirty`); a request sends only these.
    dirty: rustc_hash::FxHashSet<(i32, i32)>,
}

const CATEGORY_NAMES: [&str; 9] = [
    "mined",
    "crafted",
    "used",
    "broken",
    "picked_up",
    "dropped",
    "killed",
    "killed_by",
    "custom",
];

/// `CamelCase` variant name to the registry snake case (`InteractWithBlastFurnace` -> `interact_with_blast_furnace`).
fn snake_case(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 4);
    for (i, c) in name.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// Registry key (without namespace) of statistic `stat` of `category`, `None` for an id that no longer exists.
fn stat_key(category: i32, stat: i32) -> Option<String> {
    use pumpkin_data::tag::Taggable;
    let id = u16::try_from(stat).ok()?;
    match StatisticCategory::from_i32(category)? {
        StatisticCategory::Mined => {
            pumpkin_data::BlockId::new(id).map(|b| pumpkin_data::Block::from_id(b).name.to_string())
        }
        StatisticCategory::Crafted
        | StatisticCategory::Used
        | StatisticCategory::Broken
        | StatisticCategory::PickedUp
        | StatisticCategory::Dropped => {
            pumpkin_data::item::Item::from_id(id).map(|i| i.registry_key.to_string())
        }
        StatisticCategory::Killed | StatisticCategory::KilledBy => {
            pumpkin_data::entity::EntityType::from_raw(id)
                .map(|e| Taggable::registry_key(e).to_string())
        }
        StatisticCategory::Custom => {
            CustomStatistic::from_i32(stat).map(|c| snake_case(&format!("{c:?}")))
        }
    }
}

fn stat_id(category: i32, key: &str) -> Option<i32> {
    use pumpkin_data::tag::Taggable;
    let key = key.strip_prefix("minecraft:").unwrap_or(key);
    match StatisticCategory::from_i32(category)? {
        StatisticCategory::Mined => {
            pumpkin_data::Block::from_registry_key(key).map(|b| i32::from(b.id.as_u16()))
        }
        StatisticCategory::Crafted
        | StatisticCategory::Used
        | StatisticCategory::Broken
        | StatisticCategory::PickedUp
        | StatisticCategory::Dropped => {
            pumpkin_data::item::Item::from_registry_key(key).map(|i| i32::from(i.id))
        }
        StatisticCategory::Killed | StatisticCategory::KilledBy => {
            pumpkin_data::entity::EntityType::from_name(key)
                .map(|e| i32::from(Taggable::registry_id(e)))
        }
        StatisticCategory::Custom => (0..256).find(|id| {
            CustomStatistic::from_i32(*id).is_some_and(|c| snake_case(&format!("{c:?}")) == key)
        }),
    }
}

impl Statistics {
    /// Vanilla `ServerStatsCounter` file: `{"stats": {"minecraft:<type>": {"minecraft:<stat>": value}}, "DataVersion": n}`.
    #[must_use]
    pub fn to_json(&self) -> String {
        let mut by_cat: std::collections::BTreeMap<i32, std::collections::BTreeMap<String, i32>> =
            std::collections::BTreeMap::new();
        for ((category, stat), value) in &self.stats {
            if let Some(key) = stat_key(*category, *stat) {
                by_cat
                    .entry(*category)
                    .or_default()
                    .insert(format!("minecraft:{key}"), *value);
            }
        }
        let mut stats = serde_json::Map::new();
        for (category, entries) in by_cat {
            let Some(name) = usize::try_from(category)
                .ok()
                .and_then(|i| CATEGORY_NAMES.get(i))
            else {
                continue;
            };
            let map: serde_json::Map<String, serde_json::Value> = entries
                .into_iter()
                .map(|(k, v)| (k, serde_json::Value::from(v)))
                .collect();
            stats.insert(format!("minecraft:{name}"), serde_json::Value::Object(map));
        }
        let mut root = serde_json::Map::new();
        root.insert("stats".to_string(), serde_json::Value::Object(stats));
        root.insert(
            "DataVersion".to_string(),
            serde_json::Value::from(pumpkin_world::CURRENT_MC_DATA_VERSION),
        );
        serde_json::to_string(&serde_json::Value::Object(root)).unwrap_or_default()
    }

    /// Loads a vanilla stats file (unknown names are skipped).
    pub fn read_json(&mut self, text: &str) {
        let Ok(serde_json::Value::Object(mut root)) =
            serde_json::from_str::<serde_json::Value>(text)
        else {
            return;
        };
        pumpkin_world::datafix::upgrade_stats_json(&mut root);
        let Some(serde_json::Value::Object(stats)) = root.get("stats") else {
            return;
        };
        for (cat_key, entries) in stats {
            let name = cat_key.strip_prefix("minecraft:").unwrap_or(cat_key);
            let Some(category) = CATEGORY_NAMES.iter().position(|n| *n == name) else {
                continue;
            };
            let Some(entries) = entries.as_object() else {
                continue;
            };
            for (key, value) in entries {
                if let (Some(id), Some(v)) = (stat_id(category as i32, key), value.as_i64()) {
                    self.stats.insert((category as i32, id), v as i32);
                    self.dirty.insert((category as i32, id));
                }
            }
        }
    }

    pub fn increment(&mut self, category: StatisticCategory, stat: i32, amount: i32) {
        let entry = self.stats.entry((category as i32, stat)).or_insert(0);
        *entry = entry.saturating_add(amount);
        self.dirty.insert((category as i32, stat));
    }

    /// Takes the statistics changed since the previous call, with their current values.
    pub fn take_dirty(&mut self) -> Vec<((i32, i32), i32)> {
        let mut out: Vec<((i32, i32), i32)> = self
            .dirty
            .drain()
            .map(|key| (key, self.stats.get(&key).copied().unwrap_or(0)))
            .collect();
        out.sort_unstable_by_key(|(key, _)| *key);
        out
    }

    pub fn increment_custom(&mut self, stat: CustomStatistic, amount: i32) {
        self.increment(StatisticCategory::Custom, stat as i32, amount);
    }

    pub fn set(&mut self, category: StatisticCategory, stat: i32, value: i32) {
        self.stats.insert((category as i32, stat), value);
        self.dirty.insert((category as i32, stat));
    }

    /// The value of a statistic named like in the data pack format (`minecraft:custom`, `minecraft:jump`).
    #[must_use]
    pub fn value_by_name(&self, category: &str, stat: &str) -> Option<i32> {
        let category = category.strip_prefix("minecraft:").unwrap_or(category);
        let category = CATEGORY_NAMES.iter().position(|name| *name == category)? as i32;
        let stat = stat_id(category, stat)?;
        Some(self.stats.get(&(category, stat)).copied().unwrap_or(0))
    }

    #[must_use]
    pub fn get(&self, category: StatisticCategory, stat: i32) -> i32 {
        *self.stats.get(&(category as i32, stat)).unwrap_or(&0)
    }

    pub fn write_nbt(&self, nbt: &mut NbtCompound) {
        let mut stats_compound = NbtCompound::new();
        for ((category, stat), value) in &self.stats {
            stats_compound.put_int(&format!("{category}:{stat}"), *value);
        }
        nbt.put_compound("Statistics", stats_compound);
    }

    pub fn read_nbt(&mut self, nbt: &NbtCompound) {
        if let Some(stats_compound) = nbt.get_compound("Statistics") {
            for (key, tag) in &stats_compound.child_tags {
                let parts: Vec<&str> = key.split(':').collect();
                if let (NbtTag::Int(value), [cat_str, stat_str]) = (tag, parts.as_slice())
                    && let (Ok(category), Ok(stat)) =
                        (cat_str.parse::<i32>(), stat_str.parse::<i32>())
                {
                    self.stats.insert((category, stat), *value);
                    self.dirty.insert((category, stat));
                }
            }
        }
    }
}
