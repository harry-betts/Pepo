//! Player locator-bar waypoints (vanilla `ServerWaypointManager` + `WaypointTransmitter` connections), reduced to
//! player transmitters.
//!
//! Every ordered pair (receiver, source) holds at most one connection (block, chunk or azimuth).
//! The tracker is re-evaluated once per world tick, and only for pairs where the receiver or the source changed block,
//! chunk, spectator state or world membership since the previous tick, so a world where nobody moves costs nothing.

use std::collections::HashMap;
use std::sync::Arc;

use pumpkin_data::attributes::Attributes;
use pumpkin_protocol::java::client::play::{CWaypoint, WaypointOperation, WaypointTarget};
use pumpkin_util::GameMode;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector2::Vector2;
use pumpkin_util::version::JavaMinecraftVersion;
use uuid::Uuid;

use crate::entity::EntityBase as _;
use crate::entity::player::Player;
use crate::net::ClientPlatform;

/// `WaypointTransmitter.REALLY_FAR_DISTANCE`.
const REALLY_FAR_DISTANCE: f32 = 332.0;
/// Vanilla `EntityAzimuthConnection.update` threshold (0.5 degrees in radians).
const AZIMUTH_EPSILON: f32 = 0.008_726_646;

#[derive(Clone, Copy)]
enum Conn {
    Block(BlockPos),
    Chunk(Vector2<i32>),
    Azimuth(f32),
}

#[derive(Clone, Copy, PartialEq)]
struct Snap {
    block: BlockPos,
    chunk: Vector2<i32>,
    spectator: bool,
    /// `isTransmittingWaypoint` (transmit range > 0; the crouch modifier zeroes it).
    transmitting: bool,
}

#[derive(Default)]
pub struct WaypointTracker {
    /// receiver -> source -> connection
    conns: HashMap<Uuid, HashMap<Uuid, Conn>>,
    last: HashMap<Uuid, Snap>,
    /// Players whose waypoint was skipped because they had not finished their first tick: vanilla connects them to
    /// everybody (`trackWaypoint`) as soon as that tick is done, so they are re-evaluated once it is.
    pending: std::collections::HashSet<Uuid>,
}

fn snap(player: &Player) -> Snap {
    let entity = player.get_entity();
    Snap {
        block: entity.block_pos.load(),
        chunk: entity.chunk_pos.load(),
        spectator: player.gamemode.load() == GameMode::Spectator,
        transmitting: transmit_range(player) > 0.0,
    }
}

/// Players that were sneaking at the end of the previous waypoint pass.
static LAGGED_SNEAK: std::sync::Mutex<Vec<Uuid>> = std::sync::Mutex::new(Vec::new());

/// `WAYPOINT_TRANSMIT_RANGE` with `ServerPlayer.updatePlayerAttributes`' crouch modifier
/// (`waypoint_transmit_range_crouch`, `add_multiplied_total` -1) applied.
fn transmit_range(player: &Player) -> f64 {
    // Vanilla applies the crouch modifier in the player's own tick, so the locator bar sees a sneak one tick later.
    if LAGGED_SNEAK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .contains(&player.gameprofile.id)
    {
        return 0.0;
    }
    player
        .living_entity
        .get_attribute_value(&Attributes::WAYPOINT_TRANSMIT_RANGE)
}

/// Whether `player` can show a locator bar (a Java client new enough to know the packet).
fn can_receive(player: &Player) -> bool {
    match player.client.as_ref() {
        ClientPlatform::Java(client) => client.version.load() >= JavaMinecraftVersion::V_1_21_6,
        ClientPlatform::Bedrock(_) => false,
    }
}

const fn manhattan(a: BlockPos, b: BlockPos) -> i32 {
    (a.0.x - b.0.x).abs() + (a.0.y - b.0.y).abs() + (a.0.z - b.0.z).abs()
}

fn chessboard(a: Vector2<i32>, b: Vector2<i32>) -> i32 {
    (a.x - b.x).abs().max((a.y - b.y).abs())
}

/// `ChunkTrackingView.isInViewDistance` (`isWithinDistance(.., includeOuterChunksAdjacentToViewBorder = false)`):
/// one chunk of slack, unlike the outer-inclusive `Cylindrical::is_within_distance` used for chunk sending.
#[expect(
    clippy::non_zero_suggestions,
    reason = "the distance is compared as a plain number"
)]
fn chunk_visible(receiver: &Player, chunk: Vector2<i32>) -> bool {
    let view = receiver.watched_section.load();
    let vd = i64::from(view.view_distance.get());
    if vd == 1 {
        return false;
    }
    let dx = (i64::from(chunk.x - view.center.x).abs() - 1).max(0);
    let dz = (i64::from(chunk.y - view.center.y).abs() - 1).max(0);
    dx * dx + dz * dz < vd * vd
}

fn azimuth(receiver: &Player, source: &Player) -> f32 {
    let r = receiver.get_entity().pos.load();
    let s = source.get_entity().pos.load();
    // `Vec3.rotateClockwise90` of (receiver - source), then `atan2(z, x)`.
    (r.x - s.x).atan2(-(r.z - s.z)) as f32
}

/// `isTransmittingWaypoint` of a player (the members of vanilla's `ServerWaypointManager.transmitters()` for `/waypoint list`).
#[must_use]
pub fn is_transmitting(player: &Player) -> bool {
    transmit_range(player) > 0.0
}

/// The `/waypoint modify ... color` of a source as `0xRRGGBB`, or white (vanilla `Icon.color.orElse(-1)`).
#[must_use]
pub fn icon_color(source: Uuid) -> i32 {
    ICONS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()
        .and_then(|m| m.get(&source))
        .and_then(|(_, c)| *c)
        .unwrap_or(-1)
}

/// Per-source waypoint icon set by `/waypoint modify` (style key, `0xRRGGBB` colour); absent = vanilla default.
#[expect(clippy::type_complexity, reason = "a one-off map of this module")]
static ICONS: std::sync::Mutex<Option<HashMap<Uuid, (Option<String>, Option<i32>)>>> =
    std::sync::Mutex::new(None);

/// `/waypoint modify <source> style|color ...`: `style` / `color` are each `Some(new value)` to change that part.
pub fn set_icon(source: Uuid, style: Option<Option<String>>, color: Option<Option<i32>>) {
    let mut guard = ICONS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let entry = guard
        .get_or_insert_with(HashMap::new)
        .entry(source)
        .or_default();
    if let Some(style) = style {
        entry.0 = style;
    }
    if let Some(color) = color {
        entry.1 = color;
    }
}

fn send(receiver: &Player, op: WaypointOperation, source: Uuid, target: WaypointTarget) {
    // an untrack carries an empty waypoint (default icon, no target)
    let icon = ICONS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()
        .and_then(|m| m.get(&source).cloned())
        .filter(|_| op != WaypointOperation::Untrack);
    let packet = match &icon {
        Some((style, color)) => CWaypoint::with_target(
            op,
            source,
            Some(pumpkin_protocol::java::client::play::WaypointIcon {
                style: style.as_deref(),
                color: *color,
            }),
            target,
        ),
        None => CWaypoint::with_target(op, source, None, target),
    };
    receiver.try_send_client_packet(&packet);
}

const fn target_of(conn: Conn) -> WaypointTarget {
    match conn {
        Conn::Block(pos) => WaypointTarget::Position(pos),
        Conn::Chunk(c) => WaypointTarget::Chunk { x: c.x, z: c.y },
        Conn::Azimuth(a) => WaypointTarget::Azimuth(a),
    }
}

/// Vanilla `ServerWaypointManager.createConnection` / `updateConnection` for one pair.
fn step(existing: Option<Conn>, receiver: &Player, source: &Player) -> Option<Conn> {
    let src = source.get_entity();
    let src_block = src.block_pos.load();
    let src_chunk = src.chunk_pos.load();
    // `WaypointTransmitter.doesSourceIgnoreReceiver`: a spectator receiver never ignores; a spectator source does.
    // Plus `isTransmittingWaypoint` (a source that stopped transmitting loses every connection) and, for a
    // non-spectator receiver, the `min(transmit, receive)` range check.
    let receiver_spectator = receiver.gamemode.load() == GameMode::Spectator;
    let ignore = transmit_range(source) <= 0.0
        || (!receiver_spectator
            && (source.gamemode.load() == GameMode::Spectator || {
                let a = receiver.get_entity().pos.load();
                let b = src.pos.load();
                let d = a.sub(&b);
                let dist = (d.x * d.x + d.y * d.y + d.z * d.z).sqrt() as f32;
                let range = transmit_range(source).min(
                    receiver
                        .living_entity
                        .get_attribute_value(&Attributes::WAYPOINT_RECEIVE_RANGE),
                );
                f64::from(dist) >= range
            }));
    let visible = |c: Vector2<i32>| chunk_visible(receiver, c);
    let far = || {
        let a = receiver.get_entity().pos.load();
        let b = src.pos.load();
        let d = a.sub(&b);
        ((d.x * d.x + d.y * d.y + d.z * d.z).sqrt() as f32) > REALLY_FAR_DISTANCE
    };
    let id = source.gameprofile.id;

    let mut existing = existing;
    if let Some(conn) = existing {
        let broken = match conn {
            Conn::Block(last) => manhattan(last, src_block) > 1 || ignore,
            Conn::Chunk(last) => chessboard(last, src_chunk) > 1 || ignore || visible(last),
            Conn::Azimuth(_) => ignore || visible(src_chunk) || !far(),
        };
        if !broken {
            return Some(match conn {
                Conn::Block(last) if manhattan(last, src_block) > 0 => {
                    send(
                        receiver,
                        WaypointOperation::Update,
                        id,
                        WaypointTarget::Position(src_block),
                    );
                    Conn::Block(src_block)
                }
                Conn::Chunk(last) if chessboard(last, src_chunk) > 0 => {
                    send(
                        receiver,
                        WaypointOperation::Update,
                        id,
                        WaypointTarget::Chunk {
                            x: src_chunk.x,
                            z: src_chunk.y,
                        },
                    );
                    Conn::Chunk(src_chunk)
                }
                Conn::Azimuth(last) => {
                    let angle = azimuth(receiver, source);
                    if (angle - last).abs() > AZIMUTH_EPSILON {
                        send(
                            receiver,
                            WaypointOperation::Update,
                            id,
                            WaypointTarget::Azimuth(angle),
                        );
                        Conn::Azimuth(angle)
                    } else {
                        conn
                    }
                }
                other => other,
            });
        }
        send(
            receiver,
            WaypointOperation::Untrack,
            id,
            WaypointTarget::Empty,
        );
        existing = None;
    }
    debug_assert!(existing.is_none());
    // `LivingEntity.makeWaypointConnectionWith`: nothing for a source that has not finished its first tick.
    if ignore || src.first_tick.load(std::sync::atomic::Ordering::Relaxed) {
        return None;
    }
    let conn = if far() {
        Conn::Azimuth(azimuth(receiver, source))
    } else if !visible(src_chunk) {
        Conn::Chunk(src_chunk)
    } else {
        Conn::Block(src_block)
    };
    send(receiver, WaypointOperation::Track, id, target_of(conn));
    Some(conn)
}

impl WaypointTracker {
    fn eval_pair(&mut self, receiver: &Player, source: &Player) {
        let (rid, sid) = (receiver.gameprofile.id, source.gameprofile.id);
        if rid == sid || !can_receive(receiver) {
            return;
        }
        let map = self.conns.entry(rid).or_default();
        let new = step(map.get(&sid).copied(), receiver, source);
        match new {
            Some(c) => {
                map.insert(sid, c);
            }
            None => {
                map.remove(&sid);
            }
        }
    }

    /// Vanilla `ServerWaypointManager.remakeConnections`: every receiver connected to `source` loses the connection
    /// (untrack) and gets a new one (track, now with the changed icon).
    pub fn remake(&mut self, source: Uuid, players: &[Arc<Player>]) {
        let Some(src) = players.iter().find(|p| p.gameprofile.id == source) else {
            return;
        };
        for receiver in players {
            let rid = receiver.gameprofile.id;
            if rid == source {
                continue;
            }
            let had = self
                .conns
                .get_mut(&rid)
                .is_some_and(|m| m.remove(&source).is_some());
            if had {
                send(
                    receiver,
                    WaypointOperation::Untrack,
                    source,
                    WaypointTarget::Empty,
                );
                self.eval_pair(receiver, src);
            }
        }
    }

    /// Vanilla `ServerWaypointManager.breakAllConnections` (the `locator_bar` rule switched off): every connection is
    /// disconnected, which tells its receiver to untrack the source.
    pub fn break_all(&mut self, players: &[Arc<Player>]) {
        for (rid, map) in std::mem::take(&mut self.conns) {
            let Some(receiver) = players.iter().find(|p| p.gameprofile.id == rid) else {
                continue;
            };
            for sid in map.into_keys() {
                send(
                    receiver,
                    WaypointOperation::Untrack,
                    sid,
                    WaypointTarget::Empty,
                );
            }
        }
    }

    #[must_use]
    /// Whether `receiver` already has connections.
    pub fn is_receiver(&self, receiver: Uuid) -> bool {
        self.conns.contains_key(&receiver)
    }

    /// Vanilla `addPlayer` for a joining receiver: connections to every transmitting player already present.
    pub fn add_receiver(&mut self, receiver: &Player, players: &[Arc<Player>]) {
        for source in players {
            self.eval_pair(receiver, source);
        }
    }

    /// One world tick: reconcile the connections of every pair that changed.
    pub fn tick(&mut self, locator_bar: bool, players: &[Arc<Player>]) {
        self.tick_inner(locator_bar, players);
        let mut lagged = LAGGED_SNEAK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for p in players {
            lagged.retain(|id| *id != p.gameprofile.id);
            if p.get_entity().is_sneaking() {
                lagged.push(p.gameprofile.id);
            }
        }
    }

    fn tick_inner(&mut self, locator_bar: bool, players: &[Arc<Player>]) {
        if !locator_bar {
            return;
        }
        if players.len() < 2 && self.conns.is_empty() {
            self.last.clear();
            return;
        }
        // Players that left this world: the receiver loses its connections, the others lose that source.
        let membership_same = self.last.len() == players.len()
            && players
                .iter()
                .all(|p| self.last.contains_key(&p.gameprofile.id));
        if !membership_same {
            let present: std::collections::HashSet<Uuid> =
                players.iter().map(|p| p.gameprofile.id).collect();
            let gone: Vec<Uuid> = self
                .last
                .keys()
                .filter(|id| !present.contains(id))
                .copied()
                .collect();
            for id in gone {
                self.last.remove(&id);
                self.conns.remove(&id);
                for (rid, map) in &mut self.conns {
                    if map.remove(&id).is_some()
                        && let Some(receiver) = players.iter().find(|p| p.gameprofile.id == *rid)
                    {
                        send(
                            receiver,
                            WaypointOperation::Untrack,
                            id,
                            WaypointTarget::Empty,
                        );
                    }
                }
            }
        }
        let snaps: Vec<Snap> = players.iter().map(|p| snap(p)).collect();
        let first_tick = |p: &Arc<Player>| {
            p.get_entity()
                .first_tick
                .load(std::sync::atomic::Ordering::Relaxed)
        };
        let changed: Vec<bool> = players
            .iter()
            .zip(&snaps)
            .map(|(p, s)| {
                self.last.get(&p.gameprofile.id) != Some(s)
                    || (self.pending.contains(&p.gameprofile.id) && !first_tick(p))
            })
            .collect();
        for p in players {
            if first_tick(p) {
                self.pending.insert(p.gameprofile.id);
            } else {
                self.pending.remove(&p.gameprofile.id);
            }
        }
        if changed.iter().any(|c| *c) {
            for (ri, receiver) in players.iter().enumerate() {
                for (si, source) in players.iter().enumerate() {
                    if ri != si && (changed[ri] || changed[si]) {
                        self.eval_pair(receiver, source);
                    }
                }
            }
        }
        for (p, s) in players.iter().zip(snaps) {
            self.last.insert(p.gameprofile.id, s);
        }
    }
}
