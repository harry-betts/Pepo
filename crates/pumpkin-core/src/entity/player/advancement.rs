pub mod context;
pub mod item_components;
pub mod predicate;
pub mod trigger;
mod visibility_evaluator;

use crate::data::advancement_data::AdvancementManager;
use crate::entity::EntityBase;
use crate::entity::player::Player;
use indexmap::IndexMap;
use pumpkin_data::advancement_data::{
    AdvancementNode, AdvancementProgressData, AdvancementRequirement, AdvancementReward, Criteria,
};
use pumpkin_data::{ADVANCEMENT_TREE, Advancement, translation};
use pumpkin_protocol::bedrock::server::text::SText;
use pumpkin_protocol::java::client::play::{
    CSelectAdvancementsTab, CSystemChatMessage, CUpdateAdvancements,
};
use pumpkin_util::identifier::Identifier;
use pumpkin_util::text::TextComponent;
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::to_string_pretty;
use std::collections::{HashMap, HashSet};
use std::fs::read;
use std::path::PathBuf;
use std::sync::{Arc, Weak};
use std::time::{SystemTime, UNIX_EPOCH};
use tracing::{error, warn};
use uuid::Uuid;

#[derive(Clone, Serialize, Deserialize, Debug, Default)]
pub struct CriterionProgress(pub Option<SystemTime>);

impl CriterionProgress {
    pub fn grant(&mut self) {
        self.0 = Some(SystemTime::now());
    }

    pub const fn revoke(&mut self) {
        self.0 = None;
    }

    #[must_use]
    pub const fn is_done(&self) -> bool {
        self.0.is_some()
    }
}

/// Represents the progress of a given advancement for a player.
///
/// Tracks whether the advancement has been fully completed. In the future,
/// this will also track specific criteria progress.
#[derive(Debug, Clone, Default)]
pub struct AdvancementProgress {
    /// Indicates the different progress of all criteria currently only a boolean
    pub criteria: HashMap<Arc<str>, CriterionProgress>,
    /// The Requirement for the Advancement to be mark as complete
    pub requirements: AdvancementRequirement,
}

impl AdvancementProgress {
    /// Returns `true` if the advancement is done.
    #[must_use]
    pub fn is_done(&self) -> bool {
        self.requirements.test(|s| self.is_criterion_done(s))
    }

    /// Check if a criterion his mark has complete
    pub(crate) fn is_criterion_done(&self, criterion: &str) -> bool {
        self.criteria
            .get(criterion)
            .is_some_and(CriterionProgress::is_done)
    }

    /// Returns `true` if the advancement has any progress. Currently just returns if it is fully complete.
    #[must_use]
    pub fn has_progress(&self) -> bool {
        for value in self.criteria.values() {
            if value.is_done() {
                return true;
            }
        }
        false
    }

    pub fn grant_progress(&mut self, name: &str) -> bool {
        if let Some(value) = self.criteria.get_mut(name)
            && !value.is_done()
        {
            value.grant();
            true
        } else {
            false
        }
    }

    pub fn revoke_progress(&mut self, name: &str) -> bool {
        if let Some(value) = self.criteria.get_mut(name)
            && value.is_done()
        {
            value.revoke();
            true
        } else {
            false
        }
    }

    pub fn update(&mut self, requirements: AdvancementRequirement) {
        let names = requirements.names();
        self.criteria.retain(|key, _criterion| names.contains(key));
        for name in names {
            self.criteria.entry(name).or_default();
        }
        self.requirements = requirements;
    }

    #[inline]
    pub fn get_remaining_criteria(&self) -> impl Iterator<Item = Arc<str>> {
        self.criteria
            .iter()
            .filter(|&(_id, criterion)| !criterion.is_done())
            .map(|(id, _criterion)| id.clone())
    }

    #[inline]
    pub fn get_completed_criteria(&self) -> impl Iterator<Item = Arc<str>> {
        self.criteria
            .iter()
            .filter(|&(_id, criterion)| criterion.is_done())
            .map(|(id, _criterion)| id.clone())
    }
}

impl Serialize for AdvancementProgress {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let map: HashMap<&Arc<str>, &CriterionProgress> = self
            .criteria
            .iter()
            .filter(|(_key, criteria)| criteria.is_done())
            .collect();
        map.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for AdvancementProgress {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let criteria = HashMap::<Arc<str>, CriterionProgress>::deserialize(deserializer)?;
        Ok(Self {
            criteria,
            requirements: AdvancementRequirement::default(),
        })
    }
}

#[derive(Clone, Default)]
pub struct AdvancementProgressMap {
    pub map: IndexMap<&'static Advancement, AdvancementProgress>,
}

impl AdvancementProgressMap {
    /// Gets a mutable reference to the current progress for a given advancement. Creates the state entry if missing.
    pub fn get_mut_or_start_progress(
        &mut self,
        advancement: &'static Advancement,
    ) -> &mut AdvancementProgress {
        self.map.entry(advancement).or_insert_with(|| {
            let mut progress = AdvancementProgress::default();
            progress.update(AdvancementRequirement::from_const(advancement.requirements));
            progress
        })
    }

    #[inline]
    pub fn clear(&mut self) {
        self.map.clear();
    }

    #[inline]
    pub fn insert(&mut self, advancement: &'static Advancement, progress: AdvancementProgress) {
        self.map.insert(advancement, progress);
    }

    #[must_use]
    #[inline]
    pub fn len(&self) -> usize {
        self.map.len()
    }

    #[must_use]
    #[inline]
    #[allow(dead_code)]
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

/// An active listener for an incomplete advancement criterion.
#[derive(Clone)]
pub struct ActiveCriterionListener {
    pub advancement: &'static Advancement,
    pub criterion: &'static str,
    pub conditions: Arc<predicate::CriterionConditions>,
    /// The `conditions` JSON of a data pack criterion: its `player` predicate and the entity / item / location /
    /// damage fields of the triggers that hand the real objects over are evaluated against the server state
    /// (`advancement::context`). `None` for the built-in advancements.
    pub raw: Option<Arc<serde_json::Value>>,
}

#[expect(
    clippy::missing_fields_in_debug,
    reason = "the other fields are large and not useful in a log"
)]
impl std::fmt::Debug for ActiveCriterionListener {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ActiveCriterionListener")
            .field("advancement", &self.advancement.id)
            .field("criterion", &self.criterion)
            .field("conditions", &self.conditions)
            .finish()
    }
}

static VANILLA_CONDITIONS_CACHE: std::sync::LazyLock<
    HashMap<(&'static Advancement, &'static str), Arc<predicate::CriterionConditions>>,
> = std::sync::LazyLock::new(|| {
    let mut map = HashMap::new();
    for node in &ADVANCEMENT_TREE.nodes_vector {
        for crit in node.value.criteria_definitions {
            let parsed = Arc::new(predicate::CriterionConditions::from(crit.conditions));
            map.insert((node.value, crit.name), parsed);
        }
    }
    map
});

/// An advancement defined by a data pack (`data/<ns>/advancement/*.json`), leaked to `'static` so the player
/// advancement tracking (which keys on `&'static Advancement`) can use it like a built-in one.
///
/// Data pack advancements take part in criterion listening, completion, rewards and the chat announcement. They
/// are not part of the static `ADVANCEMENT_TREE`, so they are not sent to the client's advancement screen.
#[derive(Clone)]
pub struct DynamicAdvancement {
    pub advancement: &'static Advancement,
    pub conditions: HashMap<&'static str, Arc<predicate::CriterionConditions>>,
    /// The `conditions` JSON of every criterion.
    pub raw: HashMap<&'static str, Arc<serde_json::Value>>,
    /// `rewards.loot` (loot table ids) and `rewards.function`: the static `AdvancementReward` only carries experience
    /// and recipes.
    pub loot: Vec<String>,
    pub function: Option<String>,
}

static DYNAMIC_ADVANCEMENTS: std::sync::RwLock<Vec<DynamicAdvancement>> =
    std::sync::RwLock::new(Vec::new());

fn leak_str(s: &str) -> &'static str {
    Box::leak(s.to_owned().into_boxed_str())
}

/// Parses a `title`/`description` JSON value: a plain string or `{"text": ..}` is literal text, `{"translate": ..}`
/// is a translation key. Returns the text and whether it is literal.
fn display_text(value: Option<&serde_json::Value>) -> (&'static str, bool) {
    match value {
        Some(serde_json::Value::String(s)) => (leak_str(s), true),
        Some(serde_json::Value::Object(o)) => o
            .get("translate")
            .and_then(serde_json::Value::as_str)
            .map_or_else(
                || {
                    o.get("text")
                        .and_then(serde_json::Value::as_str)
                        .map_or(("", true), |t| (leak_str(t), true))
                },
                |t| (leak_str(t), false),
            ),
        _ => ("", true),
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "one flat sequence that follows vanilla's source"
)]
fn build_dynamic_advancement(
    def: &crate::data::datapack::advancement_loader::DynamicAdvancementDefinition,
) -> Option<DynamicAdvancement> {
    use pumpkin_data::advancement_data::{
        AdvancementCondition, AdvancementCriterion, AdvancementDisplay, FrameType,
    };
    let val: serde_json::Value = serde_json::from_str(&def.json).ok()?;
    let id = Identifier::parse(&def.id).ok()?;
    let parent = val
        .get("parent")
        .and_then(serde_json::Value::as_str)
        .and_then(|p| Identifier::parse(p).ok());

    let display = val.get("display").and_then(|d| {
        let icon_id = d
            .get("icon")
            .and_then(|i| i.get("id").or(Some(i)))
            .and_then(serde_json::Value::as_str)?;
        let icon_id = icon_id.strip_prefix("minecraft:").unwrap_or(icon_id);
        let item = pumpkin_data::item::Item::from_registry_key(icon_id)?;
        let (title, title_lit) = display_text(d.get("title"));
        let (description, _) = display_text(d.get("description"));
        let frame = match d.get("frame").and_then(serde_json::Value::as_str) {
            Some("challenge") => FrameType::Challenge,
            Some("goal") => FrameType::Goal,
            _ => FrameType::Task,
        };
        let flag = |name: &str, default: bool| {
            d.get(name)
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(default)
        };
        let mut display = AdvancementDisplay::new(
            title,
            description,
            pumpkin_data::item_stack::ItemStack::new(1, item),
            frame,
            d.get("background")
                .and_then(serde_json::Value::as_str)
                .map(leak_str),
            flag("show_toast", true),
            flag("hidden", false),
            flag("announce_to_chat", true),
            0.0,
            0.0,
        );
        if title_lit {
            display = display.with_literal_text();
        }
        Some(&*Box::leak(Box::new(display)))
    });

    let experience = val
        .get("rewards")
        .and_then(|r| r.get("experience"))
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(0) as i32;
    let recipes: Vec<&'static str> = val
        .get("rewards")
        .and_then(|r| r.get("recipes"))
        .and_then(serde_json::Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(serde_json::Value::as_str)
                .map(leak_str)
                .collect()
        })
        .unwrap_or_default();
    let reward: &'static pumpkin_data::advancement_data::AdvancementReward = Box::leak(Box::new(
        pumpkin_data::advancement_data::AdvancementReward {
            experience,
            recipes: Box::leak(recipes.into_boxed_slice()),
        },
    ));

    let mut names: Vec<&String> = def.criteria.keys().collect();
    names.sort();
    let criteria: Vec<&'static str> = names.iter().map(|n| leak_str(n)).collect();
    let mut criteria_definitions = Vec::new();
    let mut conditions = HashMap::new();
    let mut raw = HashMap::new();
    for name in &names {
        let (trigger, parsed) = &def.criteria[*name];
        let name: &'static str = leak_str(name);
        raw.insert(
            name,
            Arc::new(
                val.get("criteria")
                    .and_then(|c| c.get(name))
                    .and_then(|c| c.get("conditions"))
                    .cloned()
                    .unwrap_or_else(|| serde_json::json!({})),
            ),
        );
        criteria_definitions.push(AdvancementCriterion {
            name,
            trigger: leak_str(trigger),
            conditions: AdvancementCondition::Empty,
        });
        conditions.insert(name, parsed.clone());
    }

    // `requirements` is a list of OR groups; the default is one group per criterion (all are required).
    let groups: Vec<Vec<&'static str>> = val
        .get("requirements")
        .and_then(serde_json::Value::as_array)
        .map_or_else(
            || criteria.iter().map(|c| vec![*c]).collect(),
            |groups| {
                groups
                    .iter()
                    .map(|g| {
                        g.as_array()
                            .map(|g| {
                                g.iter()
                                    .filter_map(serde_json::Value::as_str)
                                    .map(leak_str)
                                    .collect()
                            })
                            .unwrap_or_default()
                    })
                    .collect()
            },
        );
    let requirements: Vec<&'static [&'static str]> = groups
        .into_iter()
        .map(|g| &*Box::leak(g.into_boxed_slice()))
        .collect();

    let advancement: &'static Advancement = Box::leak(Box::new(Advancement {
        id,
        parent,
        send_telemetry: false,
        display,
        reward,
        requirements: Box::leak(requirements.into_boxed_slice()),
        criteria: Box::leak(criteria.into_boxed_slice()),
        criteria_definitions: Box::leak(criteria_definitions.into_boxed_slice()),
    }));
    let loot = match val.get("rewards").and_then(|r| r.get("loot")) {
        Some(serde_json::Value::Array(a)) => a
            .iter()
            .filter_map(serde_json::Value::as_str)
            .map(ToString::to_string)
            .collect(),
        Some(serde_json::Value::String(s)) => vec![s.clone()],
        _ => Vec::new(),
    };
    let function = val
        .get("rewards")
        .and_then(|r| r.get("function"))
        .and_then(serde_json::Value::as_str)
        .map(ToString::to_string);
    Some(DynamicAdvancement {
        advancement,
        conditions,
        raw,
        loot,
        function,
    })
}

/// Replaces the data pack advancement set (called when data packs are (re)loaded). Ids that are built-in
/// advancements are skipped.
#[expect(clippy::implicit_hasher, reason = "the maps are the default hasher's")]
pub fn install_dynamic_advancements(
    defs: &HashMap<String, crate::data::datapack::advancement_loader::DynamicAdvancementDefinition>,
) {
    let mut built: Vec<DynamicAdvancement> = defs
        .values()
        .filter(|d| Advancement::from_minecraft_name(&d.id).is_none())
        .filter_map(build_dynamic_advancement)
        .collect();
    built.sort_by(|a, b| {
        a.advancement
            .id
            .to_string()
            .cmp(&b.advancement.id.to_string())
    });
    *DYNAMIC_ADVANCEMENTS
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = built;
}

fn dynamic_advancements() -> Vec<DynamicAdvancement> {
    DYNAMIC_ADVANCEMENTS
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

/// Looks up a data pack advancement by its full id (`namespace:path`).
#[must_use]
pub fn find_dynamic_advancement(id: &str) -> Option<&'static Advancement> {
    DYNAMIC_ADVANCEMENTS
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .iter()
        .find(|d| d.advancement.id.to_string() == id)
        .map(|d| d.advancement)
}

/// All data pack advancements, sorted by id.
#[must_use]
pub fn all_dynamic_advancements() -> Vec<&'static Advancement> {
    dynamic_advancements()
        .into_iter()
        .map(|d| d.advancement)
        .collect()
}

/// Whether `advancement` is a data pack one (not in the static tree).
fn is_dynamic(advancement: &Advancement) -> bool {
    ADVANCEMENT_TREE.get_node_from_id(&advancement.id).is_none()
}

fn find_advancement(id: &str) -> Option<&'static Advancement> {
    Advancement::from_minecraft_name(id).or_else(|| {
        DYNAMIC_ADVANCEMENTS
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .find(|d| d.advancement.id.to_string() == id)
            .map(|d| d.advancement)
    })
}

/// Vanilla `PlayerPredicate.advancements`: advancement id -> `true`/`false` (the advancement is done or not) or a
/// map of criterion name -> done.
///
/// An advancement the server does not know is skipped. Takes the player's advancement lock,
/// so it must not be called while that lock is held.
#[must_use]
pub fn player_advancements_match(player: &Player, expected: &serde_json::Value) -> bool {
    let Some(entries) = expected.as_object() else {
        return false;
    };
    let Some(tracker) = player.lock_advancements() else {
        return false;
    };
    entries.iter().all(|(id, wanted)| {
        let full = if id.contains(':') {
            id.clone()
        } else {
            format!("minecraft:{id}")
        };
        let Some(advancement) = find_advancement(&full) else {
            return true;
        };
        let progress = tracker.progress.map.get(advancement);
        match wanted {
            serde_json::Value::Bool(done) => {
                progress.is_some_and(AdvancementProgress::is_done) == *done
            }
            serde_json::Value::Object(criteria) => criteria.iter().all(|(name, done)| {
                advancement.get_criterion(name).is_some()
                    && done.as_bool().is_some_and(|done| {
                        progress.is_some_and(|p| p.is_criterion_done(name)) == done
                    })
            }),
            _ => false,
        }
    })
}

/// Parsed conditions of a criterion: the cached vanilla ones, a data pack's, or a conversion of the static value.
fn criterion_conditions(
    advancement: &'static Advancement,
    criterion_def: &pumpkin_data::advancement_data::AdvancementCriterion,
) -> Arc<predicate::CriterionConditions> {
    if let Some(c) = VANILLA_CONDITIONS_CACHE.get(&(advancement, criterion_def.name)) {
        return c.clone();
    }
    if let Some(c) = DYNAMIC_ADVANCEMENTS
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .iter()
        .find(|d| d.advancement == advancement)
        .and_then(|d| d.conditions.get(criterion_def.name).cloned())
    {
        return c;
    }
    Arc::new(predicate::CriterionConditions::from(
        criterion_def.conditions,
    ))
}

/// The `conditions` JSON of a data pack criterion.
fn criterion_raw(
    advancement: &'static Advancement,
    criterion_def: &pumpkin_data::advancement_data::AdvancementCriterion,
) -> Option<Arc<serde_json::Value>> {
    DYNAMIC_ADVANCEMENTS
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .iter()
        .find(|d| d.advancement == advancement)
        .and_then(|d| d.raw.get(criterion_def.name).cloned())
}

/// Manages a player's collection of advancements.
///
/// This handles saving, loading, and tracking the state of granted / revoked advancements.
pub struct PlayerAdvancement {
    pub progress: AdvancementProgressMap,
    pub is_first_packet: bool,
    pub roots_to_update: HashSet<&'static AdvancementNode>,
    pub visible: HashSet<&'static Advancement>,
    pub progress_changed: HashSet<&'static Advancement>,
    pub manager: Arc<AdvancementManager>,
    pub path: PathBuf,
    pub last_selected_tab: Option<&'static Advancement>,
    /// A weak reference to the player who owns these advancements.
    pub player: Weak<Player>,
    /// Active criteria listeners keyed by trigger identifier (e.g. `minecraft:inventory_changed`).
    pub active_listeners: HashMap<&'static str, Vec<ActiveCriterionListener>>,
}

/// The state changes produced by awarding an advancement criterion.
///
/// Completion side effects are deliberately deferred until after the caller releases the
/// player's advancement lock.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[must_use]
pub struct AdvancementAward {
    awarded: bool,
    completed: bool,
}

impl AdvancementAward {
    #[must_use]
    pub const fn awarded(self) -> bool {
        self.awarded
    }

    pub const fn combine(self, other: Self) -> Self {
        Self {
            awarded: self.awarded || other.awarded,
            completed: self.completed || other.completed,
        }
    }
}

/// Errors that can occur when saving or loading advancement data.
#[derive(Debug, thiserror::Error)]
pub enum AdvancementDataError {
    #[error("IO error: {0}")]
    Io(std::io::Error),
    #[error("JSON error: {0}")]
    Json(serde_json::Error),
}

impl PlayerAdvancement {
    /// Creates a new instance of `PlayerAdvancement`.
    #[must_use]
    pub fn new(manager: Arc<AdvancementManager>, uuid: Uuid) -> Self {
        let mut pa = Self {
            progress: AdvancementProgressMap::default(),
            path: manager.advancement_path.join(format!("{uuid}.json")),
            manager,
            player: Weak::new(),
            is_first_packet: true,
            roots_to_update: HashSet::default(),
            visible: HashSet::default(),
            progress_changed: HashSet::default(),
            last_selected_tab: None,
            active_listeners: HashMap::default(),
        };
        pa.register_all_listeners();
        pa
    }

    /// Associates the `PlayerAdvancement` data with the given player.
    pub fn set_player(&mut self, player: &Arc<Player>) {
        self.player = Arc::downgrade(player);
    }

    /// Registers active listeners for all incomplete criteria across all advancements.
    pub fn register_all_listeners(&mut self) {
        self.active_listeners.clear();
        for node in &ADVANCEMENT_TREE.nodes_vector {
            self.register_listeners(node.value);
        }
        for dynamic in dynamic_advancements() {
            self.register_listeners(dynamic.advancement);
        }
    }

    /// Registers listeners for any incomplete criteria of the given advancement.
    pub fn register_listeners(&mut self, advancement: &'static Advancement) {
        if !self.manager.enabled {
            return;
        }
        if let Some(progress) = self.progress.map.get(advancement) {
            if !progress.is_done() {
                for criterion_def in advancement.criteria_definitions {
                    if !progress.is_criterion_done(criterion_def.name) {
                        let conditions = criterion_conditions(advancement, criterion_def);
                        self.active_listeners
                            .entry(criterion_def.trigger)
                            .or_default()
                            .push(ActiveCriterionListener {
                                advancement,
                                criterion: criterion_def.name,
                                conditions,
                                raw: criterion_raw(advancement, criterion_def),
                            });
                    }
                }
            }
        } else {
            // Not in progress map means 0 criteria completed: register all criteria
            for criterion_def in advancement.criteria_definitions {
                let conditions = criterion_conditions(advancement, criterion_def);
                self.active_listeners
                    .entry(criterion_def.trigger)
                    .or_default()
                    .push(ActiveCriterionListener {
                        advancement,
                        criterion: criterion_def.name,
                        conditions,
                        raw: criterion_raw(advancement, criterion_def),
                    });
            }
        }
    }

    /// Unregisters listeners for completed criteria or for a completed advancement.
    pub fn unregister_listeners(&mut self, advancement: &'static Advancement) {
        let Some(progress) = self.progress.map.get(advancement) else {
            return;
        };
        let adv_done = progress.is_done();
        for criterion_def in advancement.criteria_definitions {
            if (adv_done || progress.is_criterion_done(criterion_def.name))
                && let Some(listeners) = self.active_listeners.get_mut(criterion_def.trigger)
            {
                listeners.retain(|l| {
                    !(l.advancement == advancement && l.criterion == criterion_def.name)
                });
            }
        }
    }

    /// Unregisters a single criterion listener for the given advancement.
    pub fn unregister_criterion_listener(
        &mut self,
        advancement: &'static Advancement,
        criterion: &str,
    ) {
        if let Some(criterion_def) = advancement.get_criterion(criterion) {
            if let Some(listeners) = self.active_listeners.get_mut(criterion_def.trigger) {
                listeners.retain(|l| !(l.advancement == advancement && l.criterion == criterion));
            }
        } else {
            for listeners in self.active_listeners.values_mut() {
                listeners.retain(|l| !(l.advancement == advancement && l.criterion == criterion));
            }
        }
    }

    /// Returns whether advancement saving is enabled for this player.
    #[must_use]
    #[inline]
    pub fn is_save_enabled(&self) -> bool {
        self.manager.save_enabled
    }

    ///reload the advancements from the file
    pub fn reload(&mut self) -> Result<(), AdvancementDataError> {
        self.active_listeners.clear();
        self.progress.clear();
        self.visible.clear();
        self.roots_to_update.clear();
        self.progress_changed.clear();
        self.is_first_packet = true;
        self.last_selected_tab = None;
        self.load()
    }

    /// Vanilla `PlayerList.reloadResources` -> `PlayerAdvancements.reload`: the advancement tree and the criterion
    /// listeners are rebuilt from the reloaded data (progress is kept) and the whole state is sent again as a first packet.
    pub fn resync_after_reload(&mut self, player: &Player) {
        if !self.manager.enabled {
            return;
        }
        for node in &ADVANCEMENT_TREE.nodes_vector {
            if node.parent.is_none() {
                self.roots_to_update.insert(node);
            }
        }
        let known: Vec<&'static Advancement> = self.progress.map.keys().copied().collect();
        self.progress_changed.extend(known);
        self.visible.clear();
        self.is_first_packet = true;
        self.register_all_listeners();
        self.flush_dirty(player, true);
    }

    /// Saves the player's advancement progress to disk as JSON.
    pub async fn save(&self) -> Result<(), AdvancementDataError> {
        if !self.is_save_enabled() {
            return Ok(());
        }
        let json = to_string_pretty(self).map_err(AdvancementDataError::Json)?;
        let Some(parent) = self.path.parent() else {
            return Ok(());
        };
        if let Err(e) = tokio::fs::create_dir_all(parent).await {
            error!("Failed to create player advancement directory : {e}");
            return Err(AdvancementDataError::Io(e));
        }
        tokio::fs::write(&self.path, json)
            .await
            .map_err(AdvancementDataError::Io)?;
        Ok(())
    }

    /// Loads the player's advancement progress from disk.
    pub fn load(&mut self) -> Result<(), AdvancementDataError> {
        // Vanilla `PlayerAdvancements.load/applyFrom` re-evaluates every root, so a new player still gets the visible
        // roots in the first `update_advancements` packet.
        for node in &ADVANCEMENT_TREE.nodes_vector {
            if node.parent.is_none() {
                self.roots_to_update.insert(node);
            }
        }
        if !self.path.exists() || !self.is_save_enabled() {
            self.register_all_listeners();
            return Ok(());
        }

        let json = read(&self.path).map_err(AdvancementDataError::Io)?;

        let mut loaded_json: serde_json::Map<String, serde_json::Value> =
            serde_json::from_slice(&json).map_err(AdvancementDataError::Json)?;
        pumpkin_world::datafix::upgrade_advancements_json(&mut loaded_json);
        let loaded_data: Vec<(String, AdvancementProgress)> = loaded_json
            .into_iter()
            .filter(|(id, _)| id != "DataVersion")
            .filter_map(|(id, value)| progress_from_json(value).map(|p| (id, p)))
            .collect();

        self.progress.clear();
        for (advancement_id, mut progress) in loaded_data {
            if let Some(advancement_ref) = find_advancement(&advancement_id) {
                progress.update(AdvancementRequirement::from_const(
                    advancement_ref.requirements,
                ));
                self.progress.insert(advancement_ref, progress);
                self.progress_changed.insert(advancement_ref);
                self.mark_for_visibility_update(advancement_ref);
            } else {
                warn!("The Advancement name {} is invalid", advancement_id);
            }
        }
        self.register_all_listeners();
        Ok(())
    }

    fn mark_for_visibility_update(&mut self, advancement: &'static Advancement) {
        let node = ADVANCEMENT_TREE.get_node_from_id(&advancement.id);
        if let Some(node) = node {
            self.roots_to_update.insert(node.root());
        }
    }

    fn update_tree_visibility(
        &mut self,
        root: &AdvancementNode,
        added: &mut Vec<&'static Advancement>,
        removed: &mut Vec<Identifier>,
    ) {
        visibility_evaluator::evaluate_visibility(
            root,
            self,
            &mut |player_advancement, node| {
                player_advancement
                    .progress
                    .get_mut_or_start_progress(node.value)
                    .is_done()
            },
            &mut move |player_advancement, node, should_be_visible| {
                let advancement = node.value;
                if should_be_visible {
                    if player_advancement.visible.insert(advancement) {
                        added.push(advancement);
                        if player_advancement.progress.map.contains_key(advancement) {
                            player_advancement.progress_changed.insert(advancement);
                        }
                    }
                } else if player_advancement.visible.remove(advancement) {
                    removed.push(advancement.id.clone());
                }
            },
        );
    }

    /// Decides which data pack advancements the client should know (vanilla `AdvancementVisibilityEvaluator`: a
    /// displayed advancement is visible when it is done or its parent or grandparent is done, roots always; hidden
    /// ones only once done) and records the changes against `self.visible`.
    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    fn update_dynamic_visibility(
        &mut self,
        added: &mut Vec<&'static Advancement>,
        removed: &mut Vec<Identifier>,
    ) {
        let dynamics = dynamic_advancements();
        if dynamics.is_empty() && !self.visible.iter().any(|a| is_dynamic(a)) {
            return;
        }
        // Same algorithm as the static tree (`visibility_evaluator`, vanilla `AdvancementVisibilityEvaluator`): a node is
        // visible when it or a descendant is done, or the nearest of itself and its two ancestors that is done (show)
        // or hidden-and-unfinished (hide) says show.
        #[derive(Clone, Copy, PartialEq, Eq)]
        #[expect(
            clippy::items_after_statements,
            reason = "the helper sits next to its only use"
        )]
        enum Rule {
            Show,
            Hide,
            NoChange,
        }
        let ids: Vec<String> = dynamics
            .iter()
            .map(|d| d.advancement.id.to_string())
            .collect();
        let parent_index: Vec<Option<usize>> = dynamics
            .iter()
            .map(|d| {
                d.advancement
                    .parent
                    .as_ref()
                    .and_then(|p| ids.iter().position(|i| *i == p.to_string()))
            })
            .collect();
        // Vanilla `AdvancementVisibilityEvaluator` asks `getOrStartProgress(...).isDone()` for every node, so each data
        // pack advancement gets a progress entry and goes out with its progress once it becomes visible.
        let mut done_flags: Vec<bool> = Vec::with_capacity(dynamics.len());
        for d in &dynamics {
            done_flags.push(
                self.progress
                    .get_mut_or_start_progress(d.advancement)
                    .is_done(),
            );
        }
        fn eval(
            idx: usize,
            dynamics: &[DynamicAdvancement],
            parent_index: &[Option<usize>],
            done_flags: &[bool],
            stack: &mut Vec<Rule>,
            visible: &mut Vec<bool>,
        ) -> bool {
            let rule = match dynamics[idx].advancement.display {
                None => Rule::Hide,
                Some(_) if done_flags[idx] => Rule::Show,
                Some(display) if display.hidden => Rule::Hide,
                Some(_) => Rule::NoChange,
            };
            stack.push(rule);
            let mut any_done = done_flags[idx];
            for child in 0..dynamics.len() {
                if parent_index[child] == Some(idx) {
                    any_done |= eval(child, dynamics, parent_index, done_flags, stack, visible);
                }
            }
            let start = stack.len().saturating_sub(3);
            let by_rule = stack[start..]
                .iter()
                .rev()
                .find_map(|r| match r {
                    Rule::Show => Some(true),
                    Rule::Hide => Some(false),
                    Rule::NoChange => None,
                })
                .unwrap_or(false);
            stack.pop();
            visible[idx] = any_done || by_rule;
            any_done
        }
        let mut visible_flags = vec![false; dynamics.len()];
        let mut stack = Vec::new();
        for idx in 0..dynamics.len() {
            if parent_index[idx].is_none() {
                eval(
                    idx,
                    &dynamics,
                    &parent_index,
                    &done_flags,
                    &mut stack,
                    &mut visible_flags,
                );
            }
        }
        let mut wanted: Vec<&'static Advancement> = Vec::new();
        for (idx, dynamic) in dynamics.iter().enumerate() {
            if dynamic.advancement.display.is_some() && visible_flags[idx] {
                wanted.push(dynamic.advancement);
            }
        }
        for &adv in &wanted {
            if self.visible.insert(adv) {
                added.push(adv);
                if self.progress.map.contains_key(adv) {
                    self.progress_changed.insert(adv);
                }
            }
        }
        let stale: Vec<&'static Advancement> = self
            .visible
            .iter()
            .copied()
            .filter(|a| is_dynamic(a) && !wanted.iter().any(|w| w.id == a.id))
            .collect();
        for adv in stale {
            self.visible.remove(adv);
            removed.push(adv.id.clone());
        }
    }

    /// Flushes any pending advancement state down to the client.
    pub fn flush_dirty(&mut self, player: &Player, show_advancement: bool) {
        if !self.manager.enabled {
            return;
        }
        if self.is_first_packet
            || !self.roots_to_update.is_empty()
            || !self.progress_changed.is_empty()
        {
            let mut progress: HashMap<Identifier, &AdvancementProgress> = HashMap::new();
            let mut added: Vec<&Advancement> = Vec::new();
            let mut removed: Vec<Identifier> = Vec::new();
            for root in self.roots_to_update.clone() {
                self.update_tree_visibility(root, &mut added, &mut removed);
            }
            self.roots_to_update.clear();
            self.update_dynamic_visibility(&mut added, &mut removed);
            for advancement in &self.progress_changed {
                if self.visible.contains(advancement) {
                    progress.insert(advancement.id.clone(), &self.progress.map[advancement]);
                }
            }
            self.progress_changed.clear();
            if !progress.is_empty() || !added.is_empty() || !removed.is_empty() {
                let parsed_progress: Vec<AdvancementProgressData> = progress
                    .into_iter()
                    .map(|(key, val)| AdvancementProgressData {
                        id: key,
                        progress: val
                            .criteria
                            .iter()
                            .map(|(key, val)| Criteria {
                                criterion_id: key.clone(),
                                achieve_date: val.0.map(|time| {
                                    time.duration_since(UNIX_EPOCH)
                                        .map_or(0, |d| d.as_millis() as i64)
                                }),
                            })
                            .collect(),
                    })
                    .collect();
                player.try_send_client_packet(&CUpdateAdvancements::new(
                    self.is_first_packet,
                    added,
                    parsed_progress,
                    removed,
                    show_advancement,
                ));
            }
        }
        self.is_first_packet = false;
    }

    /// Grants the rewards (like experience) associated with completing an advancement.
    pub fn grant_reward(player: &Arc<Player>, reward: &'static AdvancementReward) {
        Self::grant_reward_of(player, None, reward);
    }

    /// Vanilla `AdvancementRewards.grant`: experience, the loot tables' items (into the inventory, else dropped at
    /// the player with no pickup delay, for them only), recipes, then the function run as the player (permission 2,
    /// output suppressed).
    fn grant_reward_of(
        player: &Arc<Player>,
        advancement: Option<&'static Advancement>,
        reward: &'static AdvancementReward,
    ) {
        let extras = advancement.and_then(|a| {
            DYNAMIC_ADVANCEMENTS
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .iter()
                .find(|d| std::ptr::eq(d.advancement, a))
                .map(|d| (d.loot.clone(), d.function.clone()))
        });
        player.add_experience_points(reward.experience);
        let server = player.world().server.upgrade();
        if let (Some((loot, _)), Some(server)) = (&extras, &server) {
            for table_id in loot {
                let key = if table_id.contains(':') {
                    table_id.clone()
                } else {
                    format!("minecraft:{table_id}")
                };
                let Some(table) = server.datapack_manager.get_loot_table(&key) else {
                    continue;
                };
                let world = player.world();
                let params = crate::world::loot::LootContextParameters {
                    world: Some(&world),
                    this_entity: Some(player.as_ref()),
                    position: Some(player.get_entity().pos.load()),
                    ..Default::default()
                };
                let seed: i64 = rand::random();
                for mut stack in
                    crate::world::loot::generate_loot_from_handle(&table, seed, &params)
                {
                    if player.inventory().insert_stack_anywhere(&mut stack) && stack.is_empty() {
                        let entity = player.get_entity();
                        world.play_sound_fine(
                            pumpkin_data::sound::Sound::EntityItemPickup,
                            pumpkin_data::sound::SoundCategory::Players,
                            &entity.pos.load(),
                            0.2,
                            ((rand::random::<f32>() - rand::random::<f32>()) * 0.7 + 1.0) * 2.0,
                        );
                    } else if !stack.is_empty() {
                        player
                            .throw_item(stack, 0)
                            .set_target(Some(player.gameprofile.id));
                    }
                }
            }
        }
        if !reward.recipes.is_empty() {
            player.award_recipes(reward.recipes.iter().copied());
        }
        if let (Some((_, Some(function))), Some(server)) = (&extras, &server) {
            // vanilla `player.createCommandSourceStack().withSuppressedOutput().withPermission(2)`: level 2 whatever the
            // player's own rights (a non-operator's reward function still runs its `give`s)
            let mut source = player
                .get_command_source(server)
                .with_output(crate::command::CommandSender::Dummy);
            source.silent = true;
            if let Err(err) = server
                .datapack_manager
                .execute_function(server, &source, function)
            {
                tracing::warn!("advancement reward function {function} failed: {err}");
            }
        }
    }

    /// Records a criterion award while the player's advancement state is locked.
    ///
    /// Call [`Self::finish_award`] after releasing the lock so completion events and rewards can
    /// safely re-enter advancement APIs.
    pub fn award(
        &mut self,
        advancement: &'static Advancement,
        criterion: &str,
    ) -> AdvancementAward {
        let mut result = AdvancementAward::default();
        if !self.manager.enabled {
            return result;
        }
        let (granted, now_done) = {
            let progress = self.progress.get_mut_or_start_progress(advancement);
            let was_done = progress.is_done();
            let granted = progress.grant_progress(criterion);
            let now_done = !was_done && progress.is_done();
            (granted, now_done)
        };

        if granted {
            self.unregister_criterion_listener(advancement, criterion);
            result.awarded = true;
            self.progress_changed.insert(advancement);
            if now_done {
                result.completed = true;
                self.unregister_listeners(advancement);
            }
        }
        if now_done {
            self.mark_for_visibility_update(advancement);
        }
        result
    }

    /// Runs the callback-producing side effects of a completed award.
    ///
    /// This must only be called after releasing the player's advancement lock.
    pub fn finish_award(
        player: &Arc<Player>,
        advancement: &'static Advancement,
        result: AdvancementAward,
    ) {
        if !result.completed {
            return;
        }

        if let Some(server) = player.world().server.upgrade() {
            let mut event =
                crate::plugin::api::events::player::player_advancement_done::PlayerAdvancementDoneEvent::new(
                    player.clone(),
                    advancement.id.to_string(),
                );
            server.plugin_manager.fire_blocking(&server, &mut event);
        }
        Self::grant_reward_of(player, Some(advancement), advancement.reward);
        // Every vanilla recipe advancement rewards the recipe of its `has_the_recipe` criterion; the generated table
        // lost that reward for part of them (stonecutting, `*_from_*`), so derive it from the criterion.
        if advancement.reward.recipes.is_empty() {
            let derived: Vec<&'static str> = advancement
                .criteria_definitions
                .iter()
                .filter_map(|c| match c.conditions {
                    pumpkin_data::advancement_data::AdvancementCondition::RecipeUnlocked(r)
                        if !r.is_empty() =>
                    {
                        Some(r)
                    }
                    _ => None,
                })
                .collect();
            if !derived.is_empty() {
                player.award_recipes(derived);
            }
        }
        if let Some(display) = advancement.display
            && display.announce_to_chat
            && player
                .world()
                .level_info
                .load()
                .game_rules
                .show_advancement_messages
        {
            let player_name = player.get_display_name();
            let je_component = TextComponent::translate(
                display.frame_type.get_translation(),
                [player_name.clone(), advancement.name()],
            );
            let je_packet = CSystemChatMessage::new(&je_component, false);

            let be_packet = SText::translation(
                translation::bedrock::CHAT_TYPE_ACHIEVEMENT.to_string(),
                vec![
                    player_name.0.to_bedrock_string(),
                    display.get_title().0.to_bedrock_string(),
                ],
            );

            // vanilla `PlayerList.broadcastSystemMessage`: every player of the server, in whichever dimension
            let world = player.world();
            world.broadcast_editioned(&je_packet, &be_packet);
            if let Some(server) = world.server.upgrade() {
                for other in server.worlds.load().iter() {
                    if !std::ptr::eq(other.as_ref(), world.as_ref()) {
                        other.broadcast_editioned(&je_packet, &be_packet);
                    }
                }
            }
        }
    }

    /// Revokes a previously awarded advancement, clearing its progress state.
    pub fn revoke(&mut self, advancement: &'static Advancement, criterion: &str) -> bool {
        let mut result = false;
        let (revoked, became_incomplete) = {
            let progress = self.progress.get_mut_or_start_progress(advancement);
            let was_done = progress.is_done();
            let revoked = progress.revoke_progress(criterion);
            let became_incomplete = was_done && !progress.is_done();
            (revoked, became_incomplete)
        };

        if revoked {
            self.register_listeners(advancement);
            self.progress_changed.insert(advancement);
            result = true;
        }

        if became_incomplete {
            self.mark_for_visibility_update(advancement);
        }
        result
    }

    /// set the selected advancement tab of the player
    pub fn set_selected_tab(&mut self, advancement: Option<&'static Advancement>) {
        let old = self.last_selected_tab;
        if let Some(value) = advancement
            && value.is_root()
            && value.display.is_some()
        {
            self.last_selected_tab = advancement;
        } else {
            self.last_selected_tab = None;
        }
        if old != self.last_selected_tab
            && let Some(player) = self.player.upgrade()
        {
            let tab_id = self.last_selected_tab.map(|adv| adv.id.clone());
            player.try_send_client_packet(&CSelectAdvancementsTab::new(tab_id));
        }
    }
}

/// Vanilla `PlayerAdvancements` date format: `yyyy-MM-dd HH:mm:ss Z` (always UTC here).
fn format_advancement_time(time: SystemTime) -> String {
    let secs = time
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    // civil from days (H. Hinnant)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02} +0000",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

fn parse_advancement_time(text: &str) -> Option<SystemTime> {
    let mut parts = text.split_whitespace();
    let date = parts.next()?;
    let clock = parts.next()?;
    let zone = parts.next().unwrap_or("+0000");
    let mut d = date.split('-');
    let year: i64 = d.next()?.parse().ok()?;
    let month: i64 = d.next()?.parse().ok()?;
    let day: i64 = d.next()?.parse().ok()?;
    let mut c = clock.split(':');
    let hour: i64 = c.next()?.parse().ok()?;
    let minute: i64 = c.next()?.parse().ok()?;
    let second: i64 = c.next()?.parse().ok()?;
    // days from civil (H. Hinnant)
    let y = year - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let zone_secs = zone
        .get(1..5)
        .and_then(|z| z.parse::<i64>().ok())
        .map_or(0, |hhmm| {
            (hhmm / 100 * 3600 + hhmm % 100 * 60) * if zone.starts_with('-') { -1 } else { 1 }
        });
    let secs = days * 86_400 + hour * 3600 + minute * 60 + second - zone_secs;
    u64::try_from(secs)
        .ok()
        .map(|s| SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(s))
}

impl Serialize for PlayerAdvancement {
    /// Vanilla layout: `{"<id>": {"criteria": {"<name>": "<date>"}, "done": bool}, ..., "DataVersion": n}`; only obtained
    /// criteria are listed.
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let filtered_map: Vec<(&'static Advancement, &AdvancementProgress)> = self
            .progress
            .map
            .iter()
            .filter(|(_key, value)| value.has_progress())
            .map(|(&key, val)| (key, val))
            .collect();
        let mut map = serializer.serialize_map(Some(filtered_map.len() + 1))?;

        for (advancement, progress) in &filtered_map {
            let criteria: std::collections::BTreeMap<&str, String> = progress
                .criteria
                .iter()
                .filter_map(|(name, c)| c.0.map(|t| (&**name, format_advancement_time(t))))
                .collect();
            map.serialize_entry(
                &advancement.id,
                &serde_json::json!({ "criteria": criteria, "done": progress.is_done() }),
            )?;
        }
        map.serialize_entry(
            "DataVersion",
            &pumpkin_world::chunk::format::anvil::WORLD_DATA_VERSION,
        )?;
        map.end()
    }
}

/// Reads one saved advancement entry: the vanilla `{"criteria": {name: date}, "done": bool}` layout or the older Pumpkin
/// `{name: {secs_since_epoch, nanos_since_epoch} | null}` map.
fn progress_from_json(value: serde_json::Value) -> Option<AdvancementProgress> {
    if let Some(criteria) = value.get("criteria").and_then(serde_json::Value::as_object) {
        let criteria = criteria
            .iter()
            .map(|(name, date)| {
                let time = date.as_str().and_then(parse_advancement_time);
                (Arc::from(name.as_str()), CriterionProgress(time))
            })
            .collect();
        return Some(AdvancementProgress {
            criteria,
            requirements: AdvancementRequirement::default(),
        });
    }
    serde_json::from_value(value).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::advancement_data::AdvancementManager;
    use pumpkin_data::Advancement;
    use tempfile::tempdir;

    #[test]
    fn advancement_progress() {
        let mut criteria = HashMap::new();
        criteria.insert(Arc::from("testCriteria"), CriterionProgress::default());
        criteria.insert(Arc::from("testCriteria2"), CriterionProgress::default());
        let requirements = AdvancementRequirement {
            requirements: vec![
                vec![Arc::from("testCriteria")],
                vec![Arc::from("testCriteria2")],
            ],
        };
        let mut progress = AdvancementProgress {
            criteria,
            requirements,
        };
        assert!(!progress.is_done());
        assert!(!progress.has_progress());
        progress.grant_progress("testCriteria");
        assert!(!progress.is_done());
        assert!(progress.has_progress());
        progress.grant_progress("testCriteria2");
        assert!(progress.is_done());
        assert!(progress.has_progress());
    }

    #[test]
    fn new_player_advancement() {
        let temp_dir = tempdir().unwrap();
        let manager = Arc::new(AdvancementManager::new(temp_dir.path(), true, true));
        let id = Uuid::new_v4();
        let pa = PlayerAdvancement::new(manager, id);
        assert!(pa.is_save_enabled());
        assert!(pa.is_first_packet);
        assert!(pa.roots_to_update.is_empty());
        assert!(pa.progress.is_empty());
    }

    #[test]
    fn get_or_start_progress() {
        let temp_dir = tempdir().unwrap();
        let manager = Arc::new(AdvancementManager::new(temp_dir.path(), true, true));
        let id = Uuid::new_v4();
        let mut pa = PlayerAdvancement::new(manager, id);
        let adv = Advancement::STORY_ROOT;
        let progress = pa.progress.get_mut_or_start_progress(adv);
        assert!(
            !progress.is_done(),
            "New progress should not be marked done by default"
        );
    }

    #[tokio::test]
    async fn disabled_advancements_preserve_saved_progress_and_reject_awards() {
        let temp_dir = tempdir().unwrap();
        let id = Uuid::new_v4();
        let manager = Arc::new(AdvancementManager::new(temp_dir.path(), true, true));
        let mut enabled = PlayerAdvancement::new(manager, id);
        let advancement = Advancement::STORY_ROOT;
        assert!(enabled.award(advancement, "crafting_table").completed);
        enabled.save().await.unwrap();
        let saved = std::fs::read(&enabled.path).unwrap();

        let manager = Arc::new(AdvancementManager::new(temp_dir.path(), false, true));
        let mut disabled = PlayerAdvancement::new(manager, id);
        disabled.load().unwrap();
        disabled.register_listeners(advancement);
        assert!(disabled.active_listeners.is_empty());
        assert!(disabled.progress.is_empty());
        assert!(!disabled.award(advancement, "crafting_table").awarded);
        assert!(disabled.progress.is_empty());
        disabled.save().await.unwrap();
        assert_eq!(std::fs::read(&disabled.path).unwrap(), saved);
    }

    #[test]
    fn revoke_advancement() {
        let temp_dir = tempdir().unwrap();
        let manager = Arc::new(AdvancementManager::new(temp_dir.path(), true, true));
        let id = Uuid::new_v4();
        let mut pa = PlayerAdvancement::new(manager, id);
        let adv = Advancement::STORY_ROOT;
        {
            let progress_mut = pa.progress.get_mut_or_start_progress(adv);
            progress_mut.grant_progress("crafting_table");
        };
        assert!(pa.progress.get_mut_or_start_progress(adv).is_done());
        pa.revoke(adv, "crafting_table");
        assert!(!pa.progress.get_mut_or_start_progress(adv).is_done());
    }

    #[tokio::test]
    async fn save_advancement_progress() {
        let temp_dir = tempdir().unwrap();
        let manager = Arc::new(AdvancementManager::new(temp_dir.path(), true, true));
        let id = Uuid::new_v4();
        let mut pa = PlayerAdvancement::new(manager, id);

        // Add some advancement progress
        let adv = Advancement::STORY_ROOT;
        {
            let progress_mut = pa.progress.get_mut_or_start_progress(adv);
            progress_mut.grant_progress("crafting_table");
        };

        // Save should succeed
        assert!(pa.save().await.is_ok(), "Save should succeed");

        // File should exist
        assert!(pa.path.exists(), "Saved file should exist");

        // Content should be valid JSON
        let content = std::fs::read_to_string(&pa.path).unwrap();
        assert!(!content.is_empty(), "Saved file should not be empty");
        let json: serde_json::Value =
            serde_json::from_str(&content).expect("Saved content should be valid JSON");
        assert!(
            json.get("DataVersion")
                .is_some_and(serde_json::Value::is_number)
        );
        let key = serde_json::to_value(&Advancement::STORY_ROOT.id).unwrap();
        assert!(
            json[key.as_str().unwrap()]["criteria"]["crafting_table"].is_string(),
            "criteria are saved as vanilla date strings"
        );
    }

    #[tokio::test]
    async fn save_disabled() {
        let temp_dir = tempdir().unwrap();
        let manager = Arc::new(AdvancementManager::new(temp_dir.path(), true, false));
        let id = Uuid::new_v4();
        let mut pa = PlayerAdvancement::new(manager, id);

        // Add some advancement progress
        let adv = Advancement::STORY_ROOT;
        {
            let progress_mut = pa.progress.get_mut_or_start_progress(adv);
            progress_mut.grant_progress("crafting_table");
        };

        // Save should return Ok but not actually save
        assert!(
            pa.save().await.is_ok(),
            "Save with disabled saving should return Ok"
        );
        assert!(
            !pa.path.exists(),
            "File should not be created when saving is disabled"
        );
    }

    #[tokio::test]
    async fn load_nonexistent_file() {
        let temp_dir = tempdir().unwrap();
        let manager = Arc::new(AdvancementManager::new(temp_dir.path(), true, true));
        let id = Uuid::new_v4();
        let mut pa = PlayerAdvancement::new(manager, id);

        // Load from nonexistent file should return Ok (not error)
        assert!(
            pa.load().is_ok(),
            "Loading from nonexistent file should return Ok"
        );
        assert!(pa.progress.is_empty(), "Advancements should remain empty");
    }

    #[tokio::test]
    async fn load_advancement_progress() {
        let temp_dir = tempdir().unwrap();
        let manager = Arc::new(AdvancementManager::new(temp_dir.path(), true, true));

        let id = Uuid::new_v4();
        let mut pa = PlayerAdvancement::new(manager, id);
        // Create a JSON file with advancement data
        let adv = Advancement::STORY_ROOT;
        let mut progress = AdvancementProgress::default();
        progress.update(AdvancementRequirement::from_const(adv.requirements));
        progress.grant_progress("crafting_table");
        let data = serde_json::json!({ adv.id.to_string():progress });
        std::fs::write(&pa.path, data.to_string()).unwrap();

        // Load the file
        assert!(pa.load().is_ok(), "Load should succeed");

        // Verify the advancement was loaded
        let loaded_progress = pa.progress.get_mut_or_start_progress(adv);
        assert!(
            loaded_progress.is_done(),
            "Loaded advancement should be marked complete"
        );
    }

    #[tokio::test]
    async fn save_load_roundtrip() {
        let temp_dir = tempdir().unwrap();

        // Create and save advancements
        let manager = Arc::new(AdvancementManager::new(temp_dir.path(), true, true));
        let id = Uuid::new_v4();
        let mut pa = PlayerAdvancement::new(manager.clone(), id);

        let adv = Advancement::STORY_ROOT;
        {
            let progress_mut = pa.progress.get_mut_or_start_progress(adv);
            progress_mut.grant_progress("crafting_table");
        };

        assert!(pa.save().await.is_ok(), "Save should succeed");

        // Load the saved advancements into a new instance
        let mut pa_loaded = PlayerAdvancement::new(manager, id);
        assert!(pa_loaded.load().is_ok(), "Load should succeed");

        // Verify the loaded data matches the saved data
        let loaded_progress = pa_loaded.progress.get_mut_or_start_progress(adv);
        assert!(
            loaded_progress.is_done(),
            "Loaded progress should match saved progress"
        );
        assert_eq!(
            pa_loaded.progress.len(),
            pa.progress.len(),
            "Loaded advancements count should match"
        );
    }

    #[tokio::test]
    async fn load_invalid_advancement_id() {
        let temp_dir = tempdir().unwrap();
        let manager = Arc::new(AdvancementManager::new(temp_dir.path(), true, true));

        // Create a JSON file with invalid advancement ID
        let mut criteria = HashMap::new();
        criteria.insert(Arc::from("testCriteria"), CriterionProgress::default());
        let requirements = AdvancementRequirement {
            requirements: vec![vec![Arc::from("testCriteria")]],
        };
        let progress = AdvancementProgress {
            criteria,
            requirements,
        };
        let data = serde_json::json!({
            "invalid_advancement_id_12345": progress
        });
        let id = Uuid::new_v4();
        let mut pa = PlayerAdvancement::new(manager, id);
        std::fs::write(&pa.path, data.to_string()).unwrap();

        // Load should still succeed but skip the invalid entry

        assert!(
            pa.load().is_ok(),
            "Load should succeed even with invalid IDs"
        );
        assert!(
            pa.progress.is_empty(),
            "Invalid advancements should be skipped"
        );
    }

    #[tokio::test]
    async fn save_multiple_advancements() {
        let temp_dir = tempdir().unwrap();
        let manager = Arc::new(AdvancementManager::new(temp_dir.path(), true, true));
        let id = Uuid::new_v4();
        let mut pa = PlayerAdvancement::new(manager, id);

        // Add multiple advancements
        let adv1 = Advancement::STORY_ROOT;
        let adv2 = Advancement::NETHER_ROOT;

        {
            let progress_mut1 = pa.progress.get_mut_or_start_progress(adv1);
            progress_mut1.grant_progress("crafting_table");
        };
        {
            let progress_mut2 = pa.progress.get_mut_or_start_progress(adv2);
            progress_mut2.grant_progress("entered_nether");
        };

        assert!(pa.save().await.is_ok(), "Save should succeed");

        // Verify both were saved
        let content = std::fs::read_to_string(&pa.path).unwrap();
        // Vanilla layout: one entry per advancement plus the `DataVersion` number.
        let saved_data: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(&content).unwrap();
        let entries = saved_data.keys().filter(|k| *k != "DataVersion").count();
        assert_eq!(entries, 2, "Should have saved both advancements");
    }

    #[tokio::test]
    async fn ignore_loading() {
        let temp_dir = tempdir().unwrap();
        let manager = Arc::new(AdvancementManager::new(temp_dir.path(), true, false));

        let id = Uuid::new_v4();
        let mut pa = PlayerAdvancement::new(manager, id);
        // Create a JSON file with advancement data
        let adv = Advancement::STORY_ROOT;
        let data = serde_json::json!({ adv.id.to_string(): { "complete": true } });
        std::fs::write(&pa.path, data.to_string()).unwrap();

        //try load the file
        assert!(pa.load().is_ok(), "Load should succeed");

        // Verify that the advancement was not loaded
        assert!(
            pa.progress.is_empty(),
            "The advancement shouldn't have been loaded"
        );
    }

    #[test]
    fn active_listeners_lifecycle() {
        let temp_dir = tempdir().unwrap();
        let manager = Arc::new(AdvancementManager::new(temp_dir.path(), true, true));
        let id = Uuid::new_v4();
        let mut pa = PlayerAdvancement::new(manager, id);

        assert!(!pa.active_listeners.is_empty());
        assert!(
            pa.active_listeners
                .contains_key("minecraft:inventory_changed")
        );

        // Awarding unregisters listener
        let _ = pa.award(Advancement::STORY_ROOT, "crafting_table");
        let listeners = pa
            .active_listeners
            .get("minecraft:inventory_changed")
            .unwrap();
        let still_has_crafting_table = listeners
            .iter()
            .any(|l| l.advancement == Advancement::STORY_ROOT && l.criterion == "crafting_table");
        assert!(!still_has_crafting_table);

        // Revoking re-registers listener
        pa.revoke(Advancement::STORY_ROOT, "crafting_table");
        let listeners = pa
            .active_listeners
            .get("minecraft:inventory_changed")
            .unwrap();
        let has_crafting_table_again = listeners
            .iter()
            .any(|l| l.advancement == Advancement::STORY_ROOT && l.criterion == "crafting_table");
        assert!(has_crafting_table_again);
    }
}
