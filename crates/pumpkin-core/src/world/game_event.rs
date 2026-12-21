use std::cell::Cell;

use pumpkin_data::{
    Block,
    game_event::GameEvent,
    tag::{self, Taggable},
};
use pumpkin_util::math::{
    boundingbox::BoundingBox,
    position::{BlockPos, chunk_section_from_pos},
    vector3::Vector3,
};
use pumpkin_world::generation::section_coords::section_to_block;

use super::{World, entity_islands};
use crate::entity::EntityBase;

pub struct GameEventContext<'a> {
    pub source_entity: Option<&'a dyn EntityBase>,
}

thread_local! {
    /// Vanilla `GameEvent.Context.affectedState` reduced to what listeners read: whether the state is in
    /// `#dampens_vibrations` (wool, carpets). Listeners run synchronously inside `post_game_event`, so a scoped flag
    /// replaces a field every one of the ~30 emit sites would have to fill in.
    static AFFECTED_STATE_DAMPENS: Cell<bool> = const { Cell::new(false) };
}

/// Whether the event being dispatched carries an affected block state that dampens vibrations.
#[must_use]
pub fn affected_state_dampens_vibrations() -> bool {
    AFFECTED_STATE_DAMPENS.with(Cell::get)
}

/// Vanilla `BlockState.is(BlockTags.DAMPENS_VIBRATIONS)`.
#[must_use]
pub fn block_dampens_vibrations(block: &Block) -> bool {
    block.has_tag(&tag::Block::MINECRAFT_DAMPENS_VIBRATIONS)
}

struct AffectedStateScope(bool);

impl Drop for AffectedStateScope {
    fn drop(&mut self) {
        AFFECTED_STATE_DAMPENS.with(|flag| flag.set(self.0));
    }
}

pub trait GameEventListener {
    fn listener_position(&self) -> Vector3<f64>;

    fn listener_radius(&self) -> i32;

    fn handle_game_event(
        &self,
        world: &World,
        event: GameEvent,
        context: &GameEventContext<'_>,
        source_position: Vector3<f64>,
    ) -> bool;
}

fn notified_sections(center: BlockPos, radius: i32) -> (Vector3<i32>, Vector3<i32>) {
    (
        chunk_section_from_pos(&center.offset(Vector3::new(-radius, -radius, -radius))),
        chunk_section_from_pos(&center.offset(Vector3::new(radius, radius, radius))),
    )
}

/// The chunk sections whose listeners an event at `position` can notify.
#[must_use]
pub fn notified_area(position: Vector3<f64>, radius: i32) -> BoundingBox {
    let (section_min, section_max) = notified_sections(BlockPos::floored_v(position), radius);
    let block_min = |section: i32| f64::from(section_to_block(section));
    BoundingBox::new(
        Vector3::new(
            block_min(section_min.x),
            block_min(section_min.y),
            block_min(section_min.z),
        ),
        Vector3::new(
            block_min(section_max.x + 1),
            block_min(section_max.y + 1),
            block_min(section_max.z + 1),
        ),
    )
}

impl World {
    /// Vanilla `Level.gameEvent(event, pos, Context.of(entity, state))` (`Block.playerWillDestroy`, `BlockItem.place`,
    /// `Projectile.onHit`): like `emit_game_event_with_context`, with the affected block that sculk listeners test
    /// against `#dampens_vibrations`.
    pub fn emit_game_event_affecting_block(
        &self,
        event_key: impl AsRef<str> + Into<String>,
        position: Vector3<f64>,
        context: &GameEventContext<'_>,
        affected_block: &Block,
    ) {
        let _scope = AffectedStateScope(affected_state_dampens_vibrations());
        AFFECTED_STATE_DAMPENS.with(|flag| flag.set(block_dampens_vibrations(affected_block)));
        self.emit_game_event_with_context(event_key, position, context);
    }

    pub(super) fn post_game_event(
        &self,
        event: GameEvent,
        position: Vector3<f64>,
        context: &GameEventContext<'_>,
    ) {
        let radius = event.notification_radius();
        let center = BlockPos::floored_v(position);
        let (section_min, section_max) = notified_sections(center, radius);
        let area = notified_area(position, radius);
        if !self.game_event_block_listeners.is_empty() {
            self.notify_block_listeners(event, position, context, center, radius);
        }
        for entity in self.entity_index.listeners(self.entities.load_full(), area) {
            let Some(mob) = entity.get_mob() else {
                continue;
            };
            if !self
                .level
                .is_chunk_loaded(&entity.get_entity().chunk_pos.load())
            {
                continue;
            }
            mob.for_each_game_event_listener(&mut |listener| {
                let listener_block = BlockPos::floored_v(listener.listener_position());
                let section = chunk_section_from_pos(&listener_block);
                let listener_radius = listener.listener_radius();
                if section.x < section_min.x
                    || section.y < section_min.y
                    || section.z < section_min.z
                    || section.x > section_max.x
                    || section.y > section_max.y
                    || section.z > section_max.z
                    || listener_block.squared_distance(&center) > listener_radius * listener_radius
                {
                    return;
                }
                entity_islands::check_reached(entity.get_entity().entity_id);
                listener.handle_game_event(self, event, context, position);
            });
        }
    }
}

impl World {
    /// Block-entity listeners (sculk sensors, shriekers) in the chunks around the event.
    fn notify_block_listeners(
        &self,
        event: GameEvent,
        position: Vector3<f64>,
        context: &GameEventContext<'_>,
        center: BlockPos,
        radius: i32,
    ) {
        let (section_min, section_max) = notified_sections(center, radius);
        for chunk_x in ((center.0.x - radius) >> 4)..=((center.0.x + radius) >> 4) {
            for chunk_z in ((center.0.z - radius) >> 4)..=((center.0.z + radius) >> 4) {
                let Some(listeners) = self
                    .game_event_block_listeners
                    .get(&pumpkin_util::math::vector2::Vector2::new(chunk_x, chunk_z))
                else {
                    continue;
                };
                for block_entity in listeners.iter() {
                    let Some(listener) = block_entity.game_event_listener() else {
                        continue;
                    };
                    let listener_block = BlockPos::floored_v(listener.listener_position());
                    let section = chunk_section_from_pos(&listener_block);
                    let listener_radius = listener.listener_radius();
                    if section.x < section_min.x
                        || section.y < section_min.y
                        || section.z < section_min.z
                        || section.x > section_max.x
                        || section.y > section_max.y
                        || section.z > section_max.z
                        || listener_block.squared_distance(&center)
                            > listener_radius * listener_radius
                    {
                        continue;
                    }
                    listener.handle_game_event(self, event, context, position);
                }
            }
        }
    }
}
