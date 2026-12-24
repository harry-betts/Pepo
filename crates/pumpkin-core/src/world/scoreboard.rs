use rustc_hash::FxHashMap;

use pumpkin_data::scoreboard::ScoreboardDisplaySlot;
use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};
use pumpkin_protocol::{
    BClientPacket, ClientPacket, NumberFormat,
    bedrock::client::{
        remove_objective::CRemoveObjective as BRemoveObjective,
        set_display_objective::CSetDisplayObjective as BSetDisplayObjective,
        set_score::{CSetScore as BSetScore, ScoreEntry as BScoreEntry},
    },
    codec::var_int::VarInt,
    java::client::play::{
        CDisplayObjective, CResetScore, CSetPlayerTeam, CUpdateObjectives, CUpdateScore, Mode,
        RenderType, TeamMethod, TeamParameters,
    },
};
use pumpkin_util::text::{TextComponent, color::NamedColor};
use pumpkin_util::version::JavaMinecraftVersion;
use serde::Deserialize;
use tracing::warn;

use super::World;
use crate::command::commands::scoreboard::DISPLAY_SLOTS;
use crate::entity::EntityBase;
use crate::entity::player::Player;

pub trait ScoreboardTarget: Send + Sync {
    fn send_editioned<J: ClientPacket + Sync, B: BClientPacket + Sync>(
        &self,
        je_packet: &J,
        be_packet: &B,
    );
    fn send_je<J: ClientPacket + Sync>(&self, je_packet: &J);

    /// Resolves a live holder's display name for automatic score formatting.
    fn score_holder_display_name(&self, _scoreboard_name: &str) -> Option<TextComponent> {
        None
    }
}

impl ScoreboardTarget for World {
    fn send_editioned<J: ClientPacket + Sync, B: BClientPacket + Sync>(
        &self,
        je_packet: &J,
        be_packet: &B,
    ) {
        self.broadcast_editioned(je_packet, be_packet);
    }

    fn send_je<J: ClientPacket + Sync>(&self, je_packet: &J) {
        self.broadcast_packet_all(je_packet);
    }

    fn score_holder_display_name(&self, scoreboard_name: &str) -> Option<TextComponent> {
        self.get_player_by_name(scoreboard_name)
            .map(|player| player.get_display_name())
            .or_else(|| {
                let uuid = uuid::Uuid::parse_str(scoreboard_name).ok()?;
                self.get_entity_by_uuid(uuid)
                    .map(|entity| entity.get_display_name())
                    .or_else(|| {
                        self.get_player_by_uuid(uuid)
                            .map(|player| player.get_display_name())
                    })
            })
    }
}

impl<T: ScoreboardTarget + ?Sized> ScoreboardTarget for &T {
    fn send_editioned<J: ClientPacket + Sync, B: BClientPacket + Sync>(
        &self,
        je_packet: &J,
        be_packet: &B,
    ) {
        (*self).send_editioned(je_packet, be_packet);
    }

    fn send_je<J: ClientPacket + Sync>(&self, je_packet: &J) {
        (*self).send_je(je_packet);
    }

    fn score_holder_display_name(&self, scoreboard_name: &str) -> Option<TextComponent> {
        (*self).score_holder_display_name(scoreboard_name)
    }
}

impl ScoreboardTarget for std::sync::Arc<World> {
    fn send_editioned<J: ClientPacket + Sync, B: BClientPacket + Sync>(
        &self,
        je_packet: &J,
        be_packet: &B,
    ) {
        self.broadcast_editioned(je_packet, be_packet);
    }

    fn send_je<J: ClientPacket + Sync>(&self, je_packet: &J) {
        self.broadcast_packet_all(je_packet);
    }

    fn score_holder_display_name(&self, scoreboard_name: &str) -> Option<TextComponent> {
        self.as_ref().score_holder_display_name(scoreboard_name)
    }
}

impl ScoreboardTarget for Player {
    fn send_editioned<J: ClientPacket + Sync, B: BClientPacket + Sync>(
        &self,
        je_packet: &J,
        be_packet: &B,
    ) {
        self.try_enqueue_packet_editioned(je_packet, be_packet);
    }

    fn send_je<J: ClientPacket + Sync>(&self, je_packet: &J) {
        self.try_send_client_packet(je_packet);
    }

    fn score_holder_display_name(&self, scoreboard_name: &str) -> Option<TextComponent> {
        self.gameprofile
            .name
            .eq_ignore_ascii_case(scoreboard_name)
            .then(|| self.get_display_name())
    }
}

impl ScoreboardTarget for std::sync::Arc<Player> {
    fn send_editioned<J: ClientPacket + Sync, B: BClientPacket + Sync>(
        &self,
        je_packet: &J,
        be_packet: &B,
    ) {
        self.try_enqueue_packet_editioned(je_packet, be_packet);
    }

    fn send_je<J: ClientPacket + Sync>(&self, je_packet: &J) {
        self.try_send_client_packet(je_packet);
    }

    fn score_holder_display_name(&self, scoreboard_name: &str) -> Option<TextComponent> {
        self.as_ref().score_holder_display_name(scoreboard_name)
    }
}

pub struct NoTarget;

impl ScoreboardTarget for NoTarget {
    fn send_editioned<J: ClientPacket + Sync, B: BClientPacket + Sync>(
        &self,
        _je_packet: &J,
        _be_packet: &B,
    ) {
    }

    fn send_je<J: ClientPacket + Sync>(&self, _je_packet: &J) {}
}

#[derive(Clone, Debug, Default)]
pub struct Scoreboard {
    objectives: FxHashMap<String, ScoreboardObjective>,
    display_slots: FxHashMap<ScoreboardDisplaySlot, String>,
    scores: FxHashMap<String, FxHashMap<String, ScoreboardScore>>,
    teams: FxHashMap<String, Team>,
}

impl Scoreboard {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub const fn get_objectives(&self) -> &FxHashMap<String, ScoreboardObjective> {
        &self.objectives
    }

    #[must_use]
    pub fn get_objective(&self, name: &str) -> Option<&ScoreboardObjective> {
        self.objectives.get(name)
    }

    /// Names of the objectives whose criterion is one of `criteria`.
    #[must_use]
    pub fn objectives_with_criterion(&self, criteria: &[&str]) -> Vec<String> {
        self.objectives
            .values()
            .filter(|o| criteria.contains(&o.criterion.as_str()))
            .map(|o| o.name.clone())
            .collect()
    }

    pub fn get_objective_mut(&mut self, name: &str) -> Option<&mut ScoreboardObjective> {
        self.objectives.get_mut(name)
    }

    #[must_use]
    pub const fn get_display_slots(&self) -> &FxHashMap<ScoreboardDisplaySlot, String> {
        &self.display_slots
    }

    #[must_use]
    pub fn get_display_objective(&self, slot: ScoreboardDisplaySlot) -> Option<&str> {
        self.display_slots.get(&slot).map(String::as_str)
    }

    #[must_use]
    pub const fn get_scores(&self) -> &FxHashMap<String, FxHashMap<String, ScoreboardScore>> {
        &self.scores
    }

    #[must_use]
    pub fn get_score(&self, entity_name: &str, objective_name: &str) -> Option<&ScoreboardScore> {
        self.scores.get(objective_name)?.get(entity_name)
    }

    #[must_use]
    pub fn get_score_value(&self, entity_name: &str, objective_name: &str) -> Option<i32> {
        self.get_score(entity_name, objective_name)
            .map(|s| s.value.0)
    }

    #[must_use]
    pub fn get_scores_for_objective(
        &self,
        objective_name: &str,
    ) -> Option<&FxHashMap<String, ScoreboardScore>> {
        self.scores.get(objective_name)
    }

    #[must_use]
    pub fn get_scores_for_entity(&self, entity_name: &str) -> FxHashMap<String, &ScoreboardScore> {
        let mut entity_scores = FxHashMap::default();
        for (obj_name, obj_scores) in &self.scores {
            if let Some(score) = obj_scores.get(entity_name) {
                entity_scores.insert(obj_name.clone(), score);
            }
        }
        entity_scores
    }

    /// Names of every score holder that has at least one score, in vanilla's hash-map order.
    #[must_use]
    pub fn get_tracked_holders(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .scores
            .values()
            .flat_map(|m| m.keys().cloned())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        // vanilla `getTrackedPlayers`: the keys of a fastutil open hash map
        crate::command::commands::data::fastutil_hash_map_order(&mut names);
        names
    }

    #[must_use]
    pub const fn get_teams(&self) -> &FxHashMap<String, Team> {
        &self.teams
    }

    #[must_use]
    pub fn get_team(&self, name: &str) -> Option<&Team> {
        self.teams.get(name)
    }

    pub fn get_team_mut(&mut self, name: &str) -> Option<&mut Team> {
        self.teams.get_mut(name)
    }

    #[must_use]
    pub fn get_entity_team(&self, entity_name: &str) -> Option<&Team> {
        self.teams
            .values()
            .find(|team| team.players.iter().any(|p| p == entity_name))
    }

    pub fn add_objective(
        &mut self,
        _target: &impl ScoreboardTarget,
        objective: ScoreboardObjective,
    ) {
        if self.objectives.contains_key(&objective.name) {
            warn!(
                "Tried to create an objective which already exists: {}",
                &objective.name
            );
            return;
        }

        // Vanilla sends an objective to the clients only once it is displayed (`startTrackingObjective`)
        self.objectives.insert(objective.name.clone(), objective);
    }

    pub fn update_objective(
        &mut self,
        target: &impl ScoreboardTarget,
        objective: ScoreboardObjective,
    ) {
        if !self.objectives.contains_key(&objective.name) {
            warn!(
                "Tried to update an objective which does not exist: {}",
                &objective.name
            );
            return;
        }

        if !self.is_objective_tracked(&objective.name) {
            self.objectives.insert(objective.name.clone(), objective);
            return;
        }
        let je_update = CUpdateObjectives::new(
            objective.name.clone(),
            Mode::Update,
            objective.display_name.clone(),
            objective.render_type,
            objective.number_format.clone(),
        );

        let be_update = BSetDisplayObjective {
            display_slot_name: "sidebar".to_string(),
            objective_name: objective.name.clone(),
            objective_display_name: objective.display_name.clone().get_text(),
            criteria_name: "dummy".to_string(),
            sort_order: VarInt(0),
        };

        target.send_editioned(&je_update, &be_update);

        self.objectives.insert(objective.name.clone(), objective);
    }

    /// Vanilla `ServerScoreboard.trackedObjectives`: an objective is known to the clients while a slot displays it.
    fn is_objective_tracked(&self, name: &str) -> bool {
        self.display_slots
            .values()
            .any(|objective| objective == name)
    }

    /// Vanilla `ServerScoreboard.getStartTrackingPackets` (objective, then its display slots are sent by the caller,
    /// then every score).
    fn send_start_tracking(&self, target: &impl ScoreboardTarget, name: &str) {
        let Some(objective) = self.objectives.get(name) else {
            return;
        };
        let je_update = CUpdateObjectives::new(
            objective.name.clone(),
            Mode::Add,
            objective.display_name.clone(),
            objective.render_type,
            objective.number_format.clone(),
        );
        let be_update = BSetDisplayObjective {
            display_slot_name: "sidebar".to_string(),
            objective_name: objective.name.clone(),
            objective_display_name: objective.display_name.clone().get_text(),
            criteria_name: "dummy".to_string(),
            sort_order: VarInt(0),
        };
        target.send_editioned(&je_update, &be_update);
    }

    fn send_tracked_scores(&self, target: &impl ScoreboardTarget, name: &str) {
        let Some(scores) = self.scores.get(name) else {
            return;
        };
        for score in scores.values() {
            let je_packet = CUpdateScore::new(
                score.entity_name.clone(),
                score.objective_name.clone(),
                score.value,
                score.display_name.clone(),
                score.number_format.clone(),
            );
            let be_packet = BSetScore {
                action: VarInt(0),
                entries: vec![BScoreEntry {
                    scoreboard_id: score.entity_name.as_ptr() as i64,
                    objective_name: score.objective_name.clone(),
                    score: score.value,
                    entry_type: VarInt(3),
                    entity_unique_id: 0,
                    custom_name: score.entity_name.clone(),
                }],
            };
            target.send_editioned(&je_packet, &be_packet);
        }
    }

    pub fn set_display_objective(
        &mut self,
        target: &impl ScoreboardTarget,
        slot: ScoreboardDisplaySlot,
        objective_name: Option<&str>,
    ) {
        let slot_str = match slot {
            ScoreboardDisplaySlot::List => "list",
            ScoreboardDisplaySlot::BelowName => "belowname",
            _ => "sidebar",
        };

        let obj_name_str = objective_name.unwrap_or("");

        let display_name = objective_name
            .and_then(|name| self.objectives.get(name))
            .map_or_else(
                || obj_name_str.to_string(),
                |o| o.display_name.clone().get_text(),
            );

        // Vanilla `ServerScoreboard.setDisplayObjective`: the previous objective of the slot stops being tracked when
        // no other slot shows it, a newly displayed one starts being tracked (objective, display, scores)
        let previous = self.display_slots.get(&slot).cloned();
        if previous.as_deref() != objective_name
            && let Some(previous) = previous.as_deref()
            && !self
                .display_slots
                .iter()
                .any(|(other, name)| *other != slot && name == previous)
        {
            let je_remove = CUpdateObjectives::new(
                previous.to_string(),
                Mode::Remove,
                TextComponent::empty(),
                RenderType::Integer,
                None,
            );
            let be_remove = BRemoveObjective {
                objective_name: previous.to_string(),
            };
            target.send_editioned(&je_remove, &be_remove);
        }
        let start_tracking = objective_name.is_some_and(|name| {
            self.objectives.contains_key(name) && !self.is_objective_tracked(name)
        });
        if start_tracking && let Some(name) = objective_name {
            self.send_start_tracking(target, name);
        }

        // vanilla sends the display packet of a cleared slot only while another slot still shows the previous objective
        // (otherwise the objective just stops being tracked: the remove packet above is all that goes out)
        let previous_still_shown = previous.as_deref().is_some_and(|previous| {
            self.display_slots
                .iter()
                .any(|(other, name)| *other != slot && name == previous)
        });
        if objective_name.is_some() || previous_still_shown {
            let je_display = CDisplayObjective::new(slot, obj_name_str.to_string());
            let be_display = BSetDisplayObjective {
                display_slot_name: slot_str.to_string(),
                objective_name: obj_name_str.to_string(),
                objective_display_name: display_name,
                criteria_name: "dummy".to_string(),
                sort_order: VarInt(0),
            };

            target.send_editioned(&je_display, &be_display);
        }

        if let Some(name) = objective_name {
            self.display_slots.insert(slot, name.to_string());
        } else {
            self.display_slots.remove(&slot);
        }
        if start_tracking && let Some(name) = objective_name {
            self.send_tracked_scores(target, name);
        }
    }

    pub fn clear_display_objective(
        &mut self,
        target: &impl ScoreboardTarget,
        slot: ScoreboardDisplaySlot,
    ) {
        self.set_display_objective(target, slot, None);
    }

    pub fn remove_objective(&mut self, target: &impl ScoreboardTarget, name: &str) {
        if !self.objectives.contains_key(name) {
            warn!(
                "Tried to remove an objective which does not exist: {}",
                name
            );
            return;
        }

        if self.is_objective_tracked(name) {
            let je_packet = CUpdateObjectives::new(
                name.to_string(),
                Mode::Remove,
                TextComponent::empty(),
                RenderType::Integer,
                None,
            );

            let be_packet = BRemoveObjective {
                objective_name: name.to_string(),
            };

            target.send_editioned(&je_packet, &be_packet);
        }

        self.objectives.remove(name);
        self.scores.remove(name);
        self.display_slots.retain(|_, obj| obj != name);
    }

    pub fn update_score(&mut self, target: &impl ScoreboardTarget, score: ScoreboardScore) {
        if !self.objectives.contains_key(&score.objective_name) {
            warn!(
                "Tried to place a score into an objective which does not exist: {}",
                &score.objective_name
            );
            return;
        }

        // Vanilla `onScoreChanged`: only a displayed (tracked) objective's scores reach the clients
        if self.is_objective_tracked(&score.objective_name) {
            let je_packet = CUpdateScore::new(
                score.entity_name.clone(),
                score.objective_name.clone(),
                score.value,
                score.display_name.clone(),
                score.number_format.clone(),
            );

            let be_packet = BSetScore {
                action: VarInt(0), // Change
                entries: vec![BScoreEntry {
                    scoreboard_id: score.entity_name.as_ptr() as i64, // Internal ID
                    objective_name: score.objective_name.clone(),
                    score: score.value,
                    entry_type: VarInt(3), // Fake player / Literal
                    entity_unique_id: 0,
                    custom_name: score.entity_name.clone(),
                }],
            };

            target.send_editioned(&je_packet, &be_packet);
        }

        self.scores
            .entry(score.objective_name.clone())
            .or_default()
            .insert(score.entity_name.clone(), score);
    }

    pub fn set_score_value(
        &mut self,
        target: &impl ScoreboardTarget,
        entity_name: impl Into<String>,
        objective_name: impl Into<String>,
        value: i32,
    ) {
        let entity_s = entity_name.into();
        let objective_s = objective_name.into();
        let score_display_name = if self
            .get_objective(&objective_s)
            .is_some_and(|objective| objective.display_auto_update)
        {
            target.score_holder_display_name(&entity_s)
        } else {
            None
        };
        self.set_score_value_with_display_name(
            target,
            entity_s,
            objective_s,
            value,
            score_display_name,
        );
    }

    /// Sets a score with an explicit resolved holder name for auto-updating objectives.
    pub fn set_score_value_with_display_name(
        &mut self,
        target: &impl ScoreboardTarget,
        entity_name: impl Into<String>,
        objective_name: impl Into<String>,
        value: i32,
        score_display_name: Option<TextComponent>,
    ) {
        let entity_name = entity_name.into();
        let objective_name = objective_name.into();
        let locked = self
            .get_score(&entity_name, &objective_name)
            .is_none_or(|score| score.locked);
        self.set_score_value_with_display_name_and_locked(
            target,
            entity_name,
            objective_name,
            value,
            score_display_name,
            locked,
        );
    }

    /// Sets a score and its lock state using an explicit resolved holder name.
    #[expect(
        clippy::useless_let_if_seq,
        reason = "the branches follow vanilla's statements"
    )]
    pub fn set_score_value_with_display_name_and_locked(
        &mut self,
        target: &impl ScoreboardTarget,
        entity_name: impl Into<String>,
        objective_name: impl Into<String>,
        value: i32,
        score_display_name: Option<TextComponent>,
        locked: bool,
    ) {
        let entity_s = entity_name.into();
        let obj_s = objective_name.into();
        let existing = self.get_score(&entity_s, &obj_s).cloned();
        let mut display_name = existing
            .as_ref()
            .and_then(|score| score.display_name.clone());
        if self
            .get_objective(&obj_s)
            .is_some_and(|objective| objective.display_auto_update)
            && let Some(holder_display_name) = score_display_name
        {
            display_name = Some(holder_display_name);
        }
        let score = ScoreboardScore {
            entity_name: entity_s,
            objective_name: obj_s,
            value: VarInt(value),
            display_name,
            number_format: existing.as_ref().and_then(|s| s.number_format.clone()),
            locked,
        };
        self.update_score(target, score);
    }

    pub fn add_score(
        &mut self,
        target: &impl ScoreboardTarget,
        entity_name: impl Into<String>,
        objective_name: impl Into<String>,
        delta: i32,
    ) -> i32 {
        let entity_s = entity_name.into();
        let obj_s = objective_name.into();
        let score_display_name = if self
            .get_objective(&obj_s)
            .is_some_and(|objective| objective.display_auto_update)
        {
            target.score_holder_display_name(&entity_s)
        } else {
            None
        };
        self.add_score_with_display_name(target, entity_s, obj_s, delta, score_display_name)
    }

    pub fn add_score_with_display_name(
        &mut self,
        target: &impl ScoreboardTarget,
        entity_name: impl Into<String>,
        objective_name: impl Into<String>,
        delta: i32,
        score_display_name: Option<TextComponent>,
    ) -> i32 {
        let entity_s = entity_name.into();
        let obj_s = objective_name.into();
        let current_val = self.get_score_value(&entity_s, &obj_s).unwrap_or(0);
        let new_val = current_val.wrapping_add(delta);
        self.set_score_value_with_display_name(
            target,
            entity_s,
            obj_s,
            new_val,
            score_display_name,
        );
        new_val
    }

    pub fn remove_score(
        &mut self,
        target: &impl ScoreboardTarget,
        entity_name: &str,
        objective_name: &str,
    ) {
        if let Some(objective_scores) = self.scores.get_mut(objective_name) {
            objective_scores.remove(entity_name);
        }

        // Vanilla `Scoreboard.resetSinglePlayerScore`: a holder left without any score is removed as a whole
        // (`onPlayerRemoved`: reset packet without objective while any objective is displayed), otherwise
        // `onPlayerScoreRemoved` (reset packet naming the objective, only for a displayed objective).
        let holder_has_scores = self
            .scores
            .values()
            .any(|scores| scores.contains_key(entity_name));
        let objective_tracked = self
            .display_slots
            .values()
            .any(|name| name == objective_name);
        let objective = if holder_has_scores {
            if !objective_tracked {
                return;
            }
            Some(objective_name.to_string())
        } else {
            if self.display_slots.is_empty() {
                return;
            }
            None
        };
        let je_packet = CResetScore::new(entity_name.to_string(), objective);

        let be_packet = BSetScore {
            action: VarInt(1), // Remove
            entries: vec![BScoreEntry {
                scoreboard_id: entity_name.as_ptr() as i64,
                objective_name: objective_name.to_string(),
                score: VarInt(0),
                entry_type: VarInt(3),
                entity_unique_id: 0,
                custom_name: entity_name.to_string(),
            }],
        };

        target.send_editioned(&je_packet, &be_packet);
    }

    pub fn reset_scores_for_entity(&mut self, target: &impl ScoreboardTarget, entity_name: &str) {
        let je_packet = CResetScore::new(entity_name.to_string(), None);

        let mut be_entries = Vec::new();
        for (obj_name, obj_scores) in &self.scores {
            if obj_scores.contains_key(entity_name) {
                be_entries.push(BScoreEntry {
                    scoreboard_id: entity_name.as_ptr() as i64,
                    objective_name: obj_name.clone(),
                    score: VarInt(0),
                    entry_type: VarInt(3),
                    entity_unique_id: 0,
                    custom_name: entity_name.to_string(),
                });
            }
        }

        let be_packet = BSetScore {
            action: VarInt(1), // Remove
            entries: be_entries,
        };

        target.send_editioned(&je_packet, &be_packet);

        for obj_scores in self.scores.values_mut() {
            obj_scores.remove(entity_name);
        }
    }

    pub fn add_team(&mut self, target: &impl ScoreboardTarget, team: Team) {
        if self.teams.contains_key(&team.name) {
            warn!("Tried to create Team which already exists, {}", team.name);
            return;
        }

        if crate::parity_trace() {
            crate::trace_line(format_args!("[PARITY_TRACE team] create {}", team.name));
        }
        let parameters = TeamParameters {
            display_name: &team.display_name,
            options: team.options,
            nametag_visibility: team.nametag_visibility.to_str(),
            collision_rule: team.collision_rule.to_str(),
            color: team.color as i32,
            player_prefix: &team.player_prefix,
            player_suffix: &team.player_suffix,
        };

        target.send_je(&CSetPlayerTeam {
            team_name: team.name.clone(),
            method: TeamMethod::Create,
            parameters: Some(parameters),
            players: team.players.clone().into(),
        });

        self.teams.insert(team.name.clone(), team);
    }

    pub fn create_team(&mut self, target: &impl ScoreboardTarget, team: Team) {
        self.add_team(target, team);
    }

    pub fn update_team(&mut self, target: &impl ScoreboardTarget, team: Team) {
        if !self.teams.contains_key(&team.name) {
            warn!("Tried to update Team which does not exist, {}", team.name);
            return;
        }

        let parameters = TeamParameters {
            display_name: &team.display_name,
            options: team.options,
            nametag_visibility: team.nametag_visibility.to_str(),
            collision_rule: team.collision_rule.to_str(),
            color: team.color as i32,
            player_prefix: &team.player_prefix,
            player_suffix: &team.player_suffix,
        };

        target.send_je(&CSetPlayerTeam {
            team_name: team.name.clone(),
            method: TeamMethod::Update,
            parameters: Some(parameters),
            players: Box::new([]),
        });

        self.teams.insert(team.name.clone(), team);
    }

    pub fn remove_team(&mut self, target: &impl ScoreboardTarget, name: &str) {
        if !self.teams.contains_key(name) {
            warn!("Tried to remove Team which does not exist, {}", name);
            return;
        }

        target.send_je(&CSetPlayerTeam {
            team_name: name.to_string(),
            method: TeamMethod::Remove,
            parameters: None,
            players: Box::new([]),
        });

        self.teams.remove(name);
    }

    pub fn add_player_to_team(
        &mut self,
        target: &impl ScoreboardTarget,
        team_name: &str,
        player: String,
    ) {
        if !self.teams.contains_key(team_name) {
            warn!(
                "Tried to add player to Team which does not exist, {}",
                team_name
            );
            return;
        }

        // vanilla `Scoreboard.addPlayerToTeam`: a player on a team (this one included) leaves it first, which the
        // clients are told (`REMOVE` then `ADD`)
        let current = self
            .teams
            .iter()
            .find(|(_, team)| team.players.contains(&player))
            .map(|(name, _)| name.clone());
        if let Some(current) = current {
            self.remove_player_from_team(target, &current, &player);
        }
        let Some(team) = self.teams.get_mut(team_name) else {
            return;
        };

        target.send_je(&CSetPlayerTeam {
            team_name: team_name.to_string(),
            method: TeamMethod::AddPlayers,
            parameters: None,
            players: vec![player.clone()].into(),
        });

        team.players.push(player);
    }

    pub fn remove_player_from_team(
        &mut self,
        target: &impl ScoreboardTarget,
        team_name: &str,
        player: &str,
    ) {
        let Some(team) = self.teams.get_mut(team_name) else {
            warn!(
                "Tried to remove player from Team which does not exist, {}",
                team_name
            );
            return;
        };

        if !team.players.contains(&player.to_string()) {
            return;
        }

        target.send_je(&CSetPlayerTeam {
            team_name: team_name.to_string(),
            method: TeamMethod::RemovePlayers,
            parameters: None,
            players: vec![player.to_string()].into(),
        });

        team.players.retain(|p| p != player);
    }

    pub fn clear_team_players(&mut self, target: &impl ScoreboardTarget, team_name: &str) {
        let Some(team) = self.teams.get_mut(team_name) else {
            warn!(
                "Tried to clear players from Team which does not exist, {}",
                team_name
            );
            return;
        };

        if team.players.is_empty() {
            return;
        }

        let players_to_remove = team.players.clone();
        target.send_je(&CSetPlayerTeam {
            team_name: team_name.to_string(),
            method: TeamMethod::RemovePlayers,
            parameters: None,
            players: players_to_remove.into(),
        });

        team.players.clear();
    }

    pub fn send_to_player(&self, player: &Player) {
        // vanilla `PlayerList.updateEntireScoreboard`: only the tracked (displayed) objectives and their scores
        for objective in self
            .objectives
            .values()
            .filter(|objective| self.is_objective_tracked(&objective.name))
        {
            let je_update = CUpdateObjectives::new(
                objective.name.clone(),
                Mode::Add,
                objective.display_name.clone(),
                objective.render_type,
                objective.number_format.clone(),
            );
            let be_update = BSetDisplayObjective {
                display_slot_name: "sidebar".to_string(),
                objective_name: objective.name.clone(),
                objective_display_name: objective.display_name.clone().get_text(),
                criteria_name: "dummy".to_string(),
                sort_order: VarInt(0),
            };
            player.try_enqueue_packet_editioned(&je_update, &be_update);
        }

        for (slot, objective_name) in &self.display_slots {
            let slot_str = match slot {
                ScoreboardDisplaySlot::List => "list",
                ScoreboardDisplaySlot::BelowName => "belowname",
                _ => "sidebar",
            };
            let display_name = self.objectives.get(objective_name).map_or_else(
                || objective_name.clone(),
                |o| o.display_name.clone().get_text(),
            );
            let je_display = CDisplayObjective::new(*slot, objective_name.clone());
            let be_display = BSetDisplayObjective {
                display_slot_name: slot_str.to_string(),
                objective_name: objective_name.clone(),
                objective_display_name: display_name,
                criteria_name: "dummy".to_string(),
                sort_order: VarInt(0),
            };
            player.try_enqueue_packet_editioned(&je_display, &be_display);
        }

        for objective_scores in self
            .scores
            .iter()
            .filter(|(name, _)| self.is_objective_tracked(name))
            .map(|(_, scores)| scores)
        {
            for score in objective_scores.values() {
                let je_packet = CUpdateScore::new(
                    score.entity_name.clone(),
                    score.objective_name.clone(),
                    score.value,
                    score.display_name.clone(),
                    score.number_format.clone(),
                );
                let be_packet = BSetScore {
                    action: VarInt(0),
                    entries: vec![BScoreEntry {
                        scoreboard_id: score.entity_name.as_ptr() as i64,
                        objective_name: score.objective_name.clone(),
                        score: score.value,
                        entry_type: VarInt(3),
                        entity_unique_id: 0,
                        custom_name: score.entity_name.clone(),
                    }],
                };
                player.try_enqueue_packet_editioned(&je_packet, &be_packet);
            }
        }

        for team in self.teams.values() {
            let parameters = TeamParameters {
                display_name: &team.display_name,
                options: team.options,
                nametag_visibility: team.nametag_visibility.to_str(),
                collision_rule: team.collision_rule.to_str(),
                color: team.color as i32,
                player_prefix: &team.player_prefix,
                player_suffix: &team.player_suffix,
            };
            let je_packet = CSetPlayerTeam {
                team_name: team.name.clone(),
                method: TeamMethod::Create,
                parameters: Some(parameters),
                players: team.players.clone().into(),
            };
            player.try_send_client_packet(&je_packet);
        }
    }
}

/// `ScoreboardSaveData` (`data/minecraft/scoreboard.dat`) codec. Like vanilla's codec, fields with their default value are omitted.
impl Scoreboard {
    const SAVE_VERSION: JavaMinecraftVersion = JavaMinecraftVersion::V_26_4;
    const SEE_FRIENDLY_INVISIBLES: i8 = 0x02;

    fn text_to_nbt(text: &TextComponent) -> NbtTag {
        text.to_nbt_tag_for_version(&Self::SAVE_VERSION)
    }

    /// Vanilla `NumberFormatTypes.CODEC`: `{type:"minecraft:blank"}`, `{type:"minecraft:fixed", value:<component>}` or
    /// `{type:"minecraft:styled", <style fields>}`.
    fn number_format_to_nbt(format: &NumberFormat) -> NbtTag {
        let mut c = NbtCompound::new();
        match format {
            NumberFormat::Blank => c.put_string("type", "minecraft:blank".to_string()),
            NumberFormat::Fixed(text) => {
                c.put_string("type", "minecraft:fixed".to_string());
                c.put("value", Self::text_to_nbt(text));
            }
            NumberFormat::Styled(style) => {
                c.put_string("type", "minecraft:styled".to_string());
                let mut component = TextComponent::empty();
                *component.0.style = style.clone();
                if let NbtTag::Compound(styled) = Self::text_to_nbt(&component) {
                    for (key, value) in styled.child_tags {
                        if &*key != "text" {
                            c.put(&key, value);
                        }
                    }
                }
            }
        }
        NbtTag::Compound(c)
    }

    fn number_format_from_nbt(tag: &NbtTag) -> Option<NumberFormat> {
        let c = tag.extract_compound()?;
        match c.get_string("type")?.trim_start_matches("minecraft:") {
            "blank" => Some(NumberFormat::Blank),
            "fixed" => c
                .get("value")
                .map(|v| NumberFormat::Fixed(TextComponent::from_nbt(v))),
            "styled" => {
                let mut styled = c.clone();
                styled.child_tags.remove("type");
                styled.put_string("text", String::new());
                Some(NumberFormat::Styled(
                    TextComponent::from_nbt(&NbtTag::Compound(styled))
                        .0
                        .style
                        .as_ref()
                        .clone(),
                ))
            }
            _ => None,
        }
    }

    #[must_use]
    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    pub fn to_nbt(&self) -> NbtCompound {
        let mut data = NbtCompound::new();
        let mut objective_names: Vec<&String> = self.objectives.keys().collect();
        objective_names.sort();
        let objectives = objective_names
            .into_iter()
            .map(|name| {
                let objective = &self.objectives[name];
                let mut c = NbtCompound::new();
                c.put_string("Name", objective.name.clone());
                if objective.criterion != "dummy" {
                    c.put_string("CriteriaName", objective.criterion.clone());
                }
                c.put("DisplayName", Self::text_to_nbt(&objective.display_name));
                if objective.render_type == RenderType::Hearts {
                    c.put_string("RenderType", "hearts".to_string());
                }
                if objective.display_auto_update {
                    c.put_bool("display_auto_update", true);
                }
                if let Some(format) = &objective.number_format {
                    c.put("format", Self::number_format_to_nbt(format));
                }
                NbtTag::Compound(c)
            })
            .collect();
        data.put_list("Objectives", objectives);

        let mut scores = Vec::new();
        for (objective, holders) in &self.scores {
            for score in holders.values() {
                let mut c = NbtCompound::new();
                c.put_string("Name", score.entity_name.clone());
                c.put_string("Objective", objective.clone());
                c.put_int("Score", score.value.0);
                c.put_bool("Locked", score.locked);
                if let Some(display) = &score.display_name {
                    c.put("display", Self::text_to_nbt(display));
                }
                if let Some(format) = &score.number_format {
                    c.put("format", Self::number_format_to_nbt(format));
                }
                scores.push(NbtTag::Compound(c));
            }
        }
        data.put_list("PlayerScores", scores);

        let mut slots = NbtCompound::new();
        for (slot, objective) in &self.display_slots {
            if let Some((name, _)) = DISPLAY_SLOTS.iter().find(|(_, s)| s == slot) {
                slots.put_string(name, objective.clone());
            }
        }
        // vanilla `ScoreboardSaveData.Packed` omits empty display slots and an empty team list
        if !slots.child_tags.is_empty() {
            data.put_compound("DisplaySlots", slots);
        }

        let teams: Vec<NbtTag> = self
            .teams
            .values()
            .map(|team| {
                let mut c = NbtCompound::new();
                c.put_string("Name", team.name.clone());
                c.put("DisplayName", Self::text_to_nbt(&team.display_name));
                if team.color != NamedColor::White {
                    c.put_string("TeamColor", team.color.name().to_string());
                }
                if !team.is_allow_friendly_fire() {
                    c.put_bool("AllowFriendlyFire", false);
                }
                if team.options & Self::SEE_FRIENDLY_INVISIBLES == 0 {
                    c.put_bool("SeeFriendlyInvisibles", false);
                }
                if team.player_prefix != TextComponent::empty() {
                    c.put("MemberNamePrefix", Self::text_to_nbt(&team.player_prefix));
                }
                if team.player_suffix != TextComponent::empty() {
                    c.put("MemberNameSuffix", Self::text_to_nbt(&team.player_suffix));
                }
                if team.nametag_visibility.to_str() != "always" {
                    c.put_string(
                        "NameTagVisibility",
                        team.nametag_visibility.to_str().to_string(),
                    );
                }
                if team.collision_rule.to_str() != "always" {
                    c.put_string("CollisionRule", team.collision_rule.to_str().to_string());
                }
                if team.death_message_visibility.to_str() != "always" {
                    c.put_string(
                        "DeathMessageVisibility",
                        team.death_message_visibility.to_str().to_string(),
                    );
                }
                if !team.players.is_empty() {
                    c.put_list(
                        "Players",
                        team.players
                            .iter()
                            .map(|p| NbtTag::String(p.clone().into_boxed_str()))
                            .collect(),
                    );
                }
                NbtTag::Compound(c)
            })
            .collect();
        if !teams.is_empty() {
            data.put_list("Teams", teams);
        }
        data
    }

    /// Reads the `data` compound of `scoreboard.dat`; malformed entries are skipped.
    #[must_use]
    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    pub fn from_nbt(data: &NbtCompound) -> Self {
        let mut board = Self::new();
        let compounds = |key: &str| {
            data.get_list(key)
                .unwrap_or_default()
                .iter()
                .filter_map(NbtTag::extract_compound)
                .collect::<Vec<_>>()
        };
        for c in compounds("Objectives") {
            let Some(name) = c.get_string("Name") else {
                continue;
            };
            let display_name = c.get("DisplayName").map_or_else(
                || TextComponent::text(name.to_string()),
                TextComponent::from_nbt,
            );
            let render_type = if c.get_string("RenderType") == Some("hearts") {
                RenderType::Hearts
            } else {
                RenderType::Integer
            };
            let mut objective = ScoreboardObjective::new(
                name,
                display_name,
                render_type,
                c.get("format").and_then(Self::number_format_from_nbt),
                c.get_string("CriteriaName").unwrap_or("dummy"),
            );
            objective.display_auto_update = c.get_bool("display_auto_update").unwrap_or(false);
            board.objectives.insert(objective.name.clone(), objective);
        }
        for c in compounds("PlayerScores") {
            let (Some(holder), Some(objective)) = (c.get_string("Name"), c.get_string("Objective"))
            else {
                continue;
            };
            let mut score = ScoreboardScore::new(
                holder,
                objective,
                VarInt(c.get_int("Score").unwrap_or(0)),
                c.get("display").map(TextComponent::from_nbt),
                c.get("format").and_then(Self::number_format_from_nbt),
            );
            score.locked = c.get_bool("Locked").unwrap_or(false);
            board
                .scores
                .entry(objective.to_string())
                .or_default()
                .insert(holder.to_string(), score);
        }
        if let Some(slots) = data.get_compound("DisplaySlots") {
            for (name, slot) in DISPLAY_SLOTS {
                if let Some(objective) = slots.get_string(name) {
                    board.display_slots.insert(slot, objective.to_string());
                }
            }
        }
        for c in compounds("Teams") {
            let Some(name) = c.get_string("Name") else {
                continue;
            };
            let text = |key: &str| c.get(key).map(TextComponent::from_nbt);
            let mut options = 0;
            if c.get_bool("AllowFriendlyFire").unwrap_or(true) {
                options |= Team::ALLOW_FRIENDLY_FIRE;
            }
            if c.get_bool("SeeFriendlyInvisibles").unwrap_or(true) {
                options |= Self::SEE_FRIENDLY_INVISIBLES;
            }
            let team = Team {
                name: name.to_string(),
                display_name: text("DisplayName")
                    .unwrap_or_else(|| TextComponent::text(name.to_string())),
                options,
                nametag_visibility: match c.get_string("NameTagVisibility") {
                    Some("never") => NameTagVisibility::Never,
                    Some("hideForOtherTeams") => NameTagVisibility::HideForOtherTeams,
                    Some("hideForOwnTeam") => NameTagVisibility::HideForOwnTeam,
                    _ => NameTagVisibility::Always,
                },
                death_message_visibility: match c.get_string("DeathMessageVisibility") {
                    Some("never") => NameTagVisibility::Never,
                    Some("hideForOtherTeams") => NameTagVisibility::HideForOtherTeams,
                    Some("hideForOwnTeam") => NameTagVisibility::HideForOwnTeam,
                    _ => NameTagVisibility::Always,
                },
                collision_rule: match c.get_string("CollisionRule") {
                    Some("never") => CollisionRule::Never,
                    Some("pushOtherTeams") => CollisionRule::PushOtherTeams,
                    Some("pushOwnTeam") => CollisionRule::PushOwnTeam,
                    _ => CollisionRule::Always,
                },
                color: c
                    .get_string("TeamColor")
                    .and_then(|color| {
                        NamedColor::deserialize(serde::de::value::StrDeserializer::<
                            serde::de::value::Error,
                        >::new(color))
                        .ok()
                    })
                    .unwrap_or(NamedColor::White),
                player_prefix: text("MemberNamePrefix").unwrap_or_else(TextComponent::empty),
                player_suffix: text("MemberNameSuffix").unwrap_or_else(TextComponent::empty),
                players: c
                    .get_list("Players")
                    .unwrap_or_default()
                    .iter()
                    .filter_map(|p| p.extract_string().map(str::to_string))
                    .collect(),
            };
            board.teams.insert(team.name.clone(), team);
        }
        board
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScoreboardObjective {
    pub name: String,
    pub display_name: TextComponent,
    /// Whether value writes refresh each live score holder's display name.
    pub display_auto_update: bool,
    pub render_type: RenderType,
    pub number_format: Option<NumberFormat>,
    pub criterion: String,
}

/// Set (and never cleared) once any objective with a player-stat criterion (`health`, `food`, `air`, `armor`, `xp`,
/// `level`) has been created: lets `Player::tick_health` skip the scoreboard lock and the stat reads on servers that
/// never used those criteria.
static STAT_CRITERION_USED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Whether an objective with a player-stat criterion may exist.
#[must_use]
pub fn stat_criterion_possible() -> bool {
    STAT_CRITERION_USED.load(std::sync::atomic::Ordering::Relaxed)
}

impl ScoreboardObjective {
    #[must_use]
    pub fn new(
        name: impl Into<String>,
        display_name: TextComponent,
        render_type: RenderType,
        number_format: Option<NumberFormat>,
        criterion: impl Into<String>,
    ) -> Self {
        let criterion = criterion.into();
        if matches!(
            criterion.as_str(),
            "health" | "food" | "air" | "armor" | "xp" | "level"
        ) {
            STAT_CRITERION_USED.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        Self {
            name: name.into(),
            display_name,
            display_auto_update: false,
            render_type,
            number_format,
            criterion,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScoreboardScore {
    pub entity_name: String,
    pub objective_name: String,
    pub value: VarInt,
    pub display_name: Option<TextComponent>,
    pub number_format: Option<NumberFormat>,
    pub locked: bool,
}

impl ScoreboardScore {
    #[must_use]
    pub fn new(
        entity_name: impl Into<String>,
        objective_name: impl Into<String>,
        value: VarInt,
        display_name: Option<TextComponent>,
        number_format: Option<NumberFormat>,
    ) -> Self {
        Self {
            entity_name: entity_name.into(),
            objective_name: objective_name.into(),
            value,
            display_name,
            number_format,
            locked: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameTagVisibility {
    Always,
    Never,
    HideForOtherTeams,
    HideForOwnTeam,
}

impl NameTagVisibility {
    #[must_use]
    pub const fn to_str(&self) -> &'static str {
        match self {
            Self::Always => "always",
            Self::Never => "never",
            Self::HideForOtherTeams => "hideForOtherTeams",
            Self::HideForOwnTeam => "hideForOwnTeam",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollisionRule {
    Always,
    Never,
    PushOtherTeams,
    PushOwnTeam,
}

impl CollisionRule {
    #[must_use]
    pub const fn to_str(&self) -> &'static str {
        match self {
            Self::Always => "always",
            Self::Never => "never",
            Self::PushOtherTeams => "pushOtherTeams",
            Self::PushOwnTeam => "pushOwnTeam",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Team {
    pub name: String,
    pub display_name: TextComponent,
    pub options: i8,
    pub nametag_visibility: NameTagVisibility,
    pub collision_rule: CollisionRule,
    pub death_message_visibility: NameTagVisibility,
    pub color: NamedColor,
    pub player_prefix: TextComponent,
    pub player_suffix: TextComponent,
    pub players: Vec<String>,
}

impl Team {
    pub(crate) const ALLOW_FRIENDLY_FIRE: i8 = 0x01;

    #[must_use]
    pub const fn is_allow_friendly_fire(&self) -> bool {
        self.options & Self::ALLOW_FRIENDLY_FIRE != 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BedrockSortOrder {
    Ascending,
    Descending,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BedrockDisplaySlot {
    PlayerList,
    Sidebar,
    BelowName,
}

impl BedrockDisplaySlot {
    #[must_use]
    pub const fn to_str(&self) -> &'static str {
        match self {
            Self::PlayerList => "list",
            Self::Sidebar => "sidebar",
            Self::BelowName => "belowname",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BedrockObjective {
    pub name: String,
    pub display_name: String,
    pub sort_order: BedrockSortOrder,
}

#[derive(Clone, Debug, Default)]
pub struct BedrockScoreboard {
    pub objectives: FxHashMap<String, BedrockObjective>,
    pub display_slots: FxHashMap<BedrockDisplaySlot, String>,
    pub scores: FxHashMap<(String, String), i32>,
}

impl BedrockScoreboard {
    pub fn add_objective(&mut self, player: &Player, objective: BedrockObjective) {
        let be_update = BSetDisplayObjective {
            display_slot_name: "sidebar".to_string(),
            objective_name: objective.name.clone(),
            objective_display_name: objective.display_name.clone(),
            criteria_name: "dummy".to_string(),
            sort_order: VarInt(match objective.sort_order {
                BedrockSortOrder::Ascending => 0,
                BedrockSortOrder::Descending => 1,
            }),
        };
        player.try_enqueue_packet_editioned(
            &pumpkin_protocol::java::client::play::CUpdateObjectives::new(
                objective.name.clone(),
                pumpkin_protocol::java::client::play::Mode::Add,
                TextComponent::text(objective.display_name.clone()),
                pumpkin_protocol::java::client::play::RenderType::Integer,
                None,
            ),
            &be_update,
        );

        self.objectives.insert(objective.name.clone(), objective);
    }

    pub fn update_objective(&mut self, player: &Player, objective: BedrockObjective) {
        let be_update = BSetDisplayObjective {
            display_slot_name: "sidebar".to_string(),
            objective_name: objective.name.clone(),
            objective_display_name: objective.display_name.clone(),
            criteria_name: "dummy".to_string(),
            sort_order: VarInt(match objective.sort_order {
                BedrockSortOrder::Ascending => 0,
                BedrockSortOrder::Descending => 1,
            }),
        };
        player.try_enqueue_packet_editioned(
            &pumpkin_protocol::java::client::play::CUpdateObjectives::new(
                objective.name.clone(),
                pumpkin_protocol::java::client::play::Mode::Update,
                TextComponent::text(objective.display_name.clone()),
                pumpkin_protocol::java::client::play::RenderType::Integer,
                None,
            ),
            &be_update,
        );

        self.objectives.insert(objective.name.clone(), objective);
    }

    pub fn remove_objective(&mut self, player: &Player, name: &str) {
        let be_remove = BRemoveObjective {
            objective_name: name.to_string(),
        };
        player.try_enqueue_packet_editioned(
            &pumpkin_protocol::java::client::play::CUpdateObjectives::new(
                name.to_string(),
                pumpkin_protocol::java::client::play::Mode::Remove,
                TextComponent::text(""),
                pumpkin_protocol::java::client::play::RenderType::Integer,
                None,
            ),
            &be_remove,
        );
        self.objectives.remove(name);
        self.display_slots.retain(|_, v| v != name);
        self.scores.retain(|(_, obj), _| obj != name);
    }

    pub fn set_display_objective(
        &mut self,
        player: &Player,
        slot: BedrockDisplaySlot,
        objective_name: Option<&str>,
    ) {
        let obj_name_str = objective_name.unwrap_or("");
        let display_name = objective_name
            .and_then(|name| self.objectives.get(name))
            .map_or_else(|| obj_name_str.to_string(), |o| o.display_name.clone());

        let be_display = BSetDisplayObjective {
            display_slot_name: slot.to_str().to_string(),
            objective_name: obj_name_str.to_string(),
            objective_display_name: display_name,
            criteria_name: "dummy".to_string(),
            sort_order: VarInt(0),
        };
        player.try_enqueue_packet_editioned(
            &pumpkin_protocol::java::client::play::CDisplayObjective::new(
                match slot {
                    BedrockDisplaySlot::PlayerList => ScoreboardDisplaySlot::List,
                    BedrockDisplaySlot::Sidebar => ScoreboardDisplaySlot::Sidebar,
                    BedrockDisplaySlot::BelowName => ScoreboardDisplaySlot::BelowName,
                },
                obj_name_str.to_string(),
            ),
            &be_display,
        );

        if let Some(name) = objective_name {
            self.display_slots.insert(slot, name.to_string());
        } else {
            self.display_slots.remove(&slot);
        }
    }

    pub fn clear_display_objective(&mut self, player: &Player, slot: BedrockDisplaySlot) {
        self.set_display_objective(player, slot, None);
    }

    pub fn update_score(
        &mut self,
        player: &Player,
        entity_name: &str,
        objective_name: &str,
        value: i32,
    ) {
        let score = ScoreboardScore::new(
            entity_name.to_string(),
            objective_name.to_string(),
            VarInt(value),
            None,
            None,
        );
        let be_score = BSetScore {
            action: VarInt(0),
            entries: vec![],
        };
        player.try_enqueue_packet_editioned(
            &pumpkin_protocol::java::client::play::CUpdateScore::new(
                score.entity_name.clone(),
                score.objective_name.clone(),
                score.value,
                score.display_name.clone(),
                score.number_format,
            ),
            &be_score,
        );

        self.scores
            .insert((entity_name.to_string(), objective_name.to_string()), value);
    }

    pub fn add_score(
        &mut self,
        player: &Player,
        entity_name: impl Into<String>,
        objective_name: impl Into<String>,
        delta: i32,
    ) -> i32 {
        let entity_s = entity_name.into();
        let obj_s = objective_name.into();
        let current = self
            .scores
            .get(&(entity_s.clone(), obj_s.clone()))
            .copied()
            .unwrap_or(0);
        let new_val = current + delta;
        self.update_score(player, &entity_s, &obj_s, new_val);
        new_val
    }

    pub fn remove_score(&mut self, player: &Player, entity_name: &str, objective_name: &str) {
        let be_score = BSetScore {
            action: VarInt(1),
            entries: vec![],
        };
        player.try_enqueue_packet_editioned(
            &pumpkin_protocol::java::client::play::CResetScore::new(
                entity_name.to_string(),
                Some(objective_name.to_string()),
            ),
            &be_score,
        );
        self.scores
            .remove(&(entity_name.to_string(), objective_name.to_string()));
    }

    pub fn reset_scores_for_entity(&mut self, player: &Player, entity_name: &str) {
        let be_score = BSetScore {
            action: VarInt(1),
            entries: vec![],
        };
        player.try_enqueue_packet_editioned(
            &pumpkin_protocol::java::client::play::CResetScore::new(entity_name.to_string(), None),
            &be_score,
        );
        self.scores.retain(|(entity, _), _| entity != entity_name);
    }

    pub fn send_to_player(&self, player: &Player) {
        for objective in self.objectives.values() {
            let be_update = BSetDisplayObjective {
                display_slot_name: "sidebar".to_string(),
                objective_name: objective.name.clone(),
                objective_display_name: objective.display_name.clone(),
                criteria_name: "dummy".to_string(),
                sort_order: VarInt(match objective.sort_order {
                    BedrockSortOrder::Ascending => 0,
                    BedrockSortOrder::Descending => 1,
                }),
            };
            player.try_enqueue_packet_editioned(
                &pumpkin_protocol::java::client::play::CUpdateObjectives::new(
                    objective.name.clone(),
                    pumpkin_protocol::java::client::play::Mode::Add,
                    TextComponent::text(objective.display_name.clone()),
                    pumpkin_protocol::java::client::play::RenderType::Integer,
                    None,
                ),
                &be_update,
            );
        }

        for (slot, objective_name) in &self.display_slots {
            let display_name = self
                .objectives
                .get(objective_name)
                .map_or_else(|| objective_name.clone(), |o| o.display_name.clone());
            let be_display = BSetDisplayObjective {
                display_slot_name: slot.to_str().to_string(),
                objective_name: objective_name.clone(),
                objective_display_name: display_name,
                criteria_name: "dummy".to_string(),
                sort_order: VarInt(0),
            };
            player.try_enqueue_packet_editioned(
                &pumpkin_protocol::java::client::play::CDisplayObjective::new(
                    match slot {
                        BedrockDisplaySlot::PlayerList => ScoreboardDisplaySlot::List,
                        BedrockDisplaySlot::Sidebar => ScoreboardDisplaySlot::Sidebar,
                        BedrockDisplaySlot::BelowName => ScoreboardDisplaySlot::BelowName,
                    },
                    objective_name.clone(),
                ),
                &be_display,
            );
        }

        for ((entity_name, objective_name), value) in &self.scores {
            let score = ScoreboardScore::new(
                entity_name.clone(),
                objective_name.clone(),
                VarInt(*value),
                None,
                None,
            );
            let be_score = BSetScore {
                action: VarInt(0),
                entries: vec![],
            };
            player.try_enqueue_packet_editioned(
                &pumpkin_protocol::java::client::play::CUpdateScore::new(
                    score.entity_name,
                    score.objective_name,
                    score.value,
                    score.display_name,
                    score.number_format,
                ),
                &be_score,
            );
        }
    }
}

#[derive(Default, Debug)]
pub struct ScoreboardBuilder {
    scoreboard: Scoreboard,
}

impl ScoreboardBuilder {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn objective(mut self, name: impl Into<String>, display_name: TextComponent) -> Self {
        let obj = ScoreboardObjective::new(
            name.into(),
            display_name,
            RenderType::Integer,
            None,
            "dummy",
        );
        self.scoreboard.objectives.insert(obj.name.clone(), obj);
        self
    }

    #[must_use]
    pub fn objective_with_render(
        mut self,
        name: impl Into<String>,
        display_name: TextComponent,
        render_type: RenderType,
    ) -> Self {
        let obj = ScoreboardObjective::new(name.into(), display_name, render_type, None, "dummy");
        self.scoreboard.objectives.insert(obj.name.clone(), obj);
        self
    }

    #[must_use]
    pub fn display_slot(
        mut self,
        slot: ScoreboardDisplaySlot,
        objective_name: impl Into<String>,
    ) -> Self {
        self.scoreboard
            .display_slots
            .insert(slot, objective_name.into());
        self
    }

    #[must_use]
    pub fn score(
        mut self,
        entity_name: impl Into<String>,
        objective_name: impl Into<String>,
        value: i32,
    ) -> Self {
        let entity_s = entity_name.into();
        let obj_s = objective_name.into();
        let score =
            ScoreboardScore::new(entity_s.clone(), obj_s.clone(), VarInt(value), None, None);
        self.scoreboard
            .scores
            .entry(entity_s)
            .or_default()
            .insert(obj_s, score);
        self
    }

    #[must_use]
    pub fn team(mut self, team: Team) -> Self {
        self.scoreboard.teams.insert(team.name.clone(), team);
        self
    }

    #[must_use]
    pub fn build(self) -> Scoreboard {
        self.scoreboard
    }
}

#[derive(Default, Debug)]
pub struct BedrockScoreboardBuilder {
    scoreboard: BedrockScoreboard,
}

impl BedrockScoreboardBuilder {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn objective(
        mut self,
        name: impl Into<String>,
        display_name: impl Into<String>,
        sort_order: BedrockSortOrder,
    ) -> Self {
        let name = name.into();
        let obj = BedrockObjective {
            name: name.clone(),
            display_name: display_name.into(),
            sort_order,
        };
        self.scoreboard.objectives.insert(name, obj);
        self
    }

    #[must_use]
    pub fn display_slot(
        mut self,
        slot: BedrockDisplaySlot,
        objective_name: impl Into<String>,
    ) -> Self {
        self.scoreboard
            .display_slots
            .insert(slot, objective_name.into());
        self
    }

    #[must_use]
    pub fn score(
        mut self,
        entity_name: impl Into<String>,
        objective_name: impl Into<String>,
        value: i32,
    ) -> Self {
        self.scoreboard
            .scores
            .insert((entity_name.into(), objective_name.into()), value);
        self
    }

    #[must_use]
    pub fn build(self) -> BedrockScoreboard {
        self.scoreboard
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct HolderDisplayTarget(TextComponent);

    impl ScoreboardTarget for HolderDisplayTarget {
        fn send_editioned<J: ClientPacket + Sync, B: BClientPacket + Sync>(
            &self,
            _je_packet: &J,
            _be_packet: &B,
        ) {
        }

        fn send_je<J: ClientPacket + Sync>(&self, _je_packet: &J) {}

        fn score_holder_display_name(&self, _scoreboard_name: &str) -> Option<TextComponent> {
            Some(self.0.clone())
        }
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    fn display_auto_update_uses_resolved_holder_names_on_score_writes() {
        let target = HolderDisplayTarget(TextComponent::text("Holder"));
        let mut scoreboard = Scoreboard::new();
        scoreboard.add_objective(
            &target,
            ScoreboardObjective::new(
                "objective",
                TextComponent::text("Objective"),
                RenderType::Integer,
                None,
                "dummy",
            ),
        );

        scoreboard.set_score_value_with_display_name(
            &target,
            "holder",
            "objective",
            1,
            Some(TextComponent::text("Resolved elsewhere")),
        );
        assert_eq!(
            scoreboard
                .get_score("holder", "objective")
                .unwrap()
                .display_name,
            None
        );

        let mut objective = scoreboard.get_objective("objective").unwrap().clone();
        objective.display_auto_update = true;
        scoreboard.update_objective(&target, objective);
        scoreboard.set_score_value_with_display_name(&target, "fake holder", "objective", 1, None);
        assert_eq!(
            scoreboard
                .get_score("fake holder", "objective")
                .unwrap()
                .display_name,
            None
        );

        scoreboard.set_score_value_with_display_name(
            &target,
            "holder",
            "objective",
            2,
            Some(TextComponent::text("Resolved elsewhere")),
        );
        assert_eq!(
            scoreboard
                .get_score("holder", "objective")
                .unwrap()
                .display_name,
            Some(TextComponent::text("Resolved elsewhere"))
        );

        scoreboard.set_score_value_with_display_name(
            &target,
            "holder",
            "objective",
            2,
            Some(TextComponent::text("Updated elsewhere")),
        );
        assert_eq!(
            scoreboard
                .get_score("holder", "objective")
                .unwrap()
                .display_name,
            Some(TextComponent::text("Updated elsewhere"))
        );

        let mut score = scoreboard.get_score("holder", "objective").unwrap().clone();
        score.display_name = Some(TextComponent::text("Manual"));
        scoreboard.update_score(&target, score);
        scoreboard.set_score_value_with_display_name(
            &target,
            "holder",
            "objective",
            3,
            Some(TextComponent::text("Updated elsewhere")),
        );
        assert_eq!(
            scoreboard
                .get_score("holder", "objective")
                .unwrap()
                .display_name,
            Some(TextComponent::text("Updated elsewhere"))
        );

        let mut objective = scoreboard.get_objective("objective").unwrap().clone();
        objective.display_auto_update = false;
        scoreboard.update_objective(&target, objective);
        let mut score = scoreboard.get_score("holder", "objective").unwrap().clone();
        score.display_name = Some(TextComponent::text("Manual"));
        scoreboard.update_score(&target, score);
        let target = HolderDisplayTarget(TextComponent::text("Renamed"));
        scoreboard.set_score_value_with_display_name(
            &target,
            "holder",
            "objective",
            4,
            Some(TextComponent::text("Changed elsewhere")),
        );
        assert_eq!(
            scoreboard
                .get_score("holder", "objective")
                .unwrap()
                .display_name,
            Some(TextComponent::text("Manual"))
        );
    }
}
