use std::any::Any;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use pumpkin_data::item_stack::ItemStack;
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_nbt::tag::NbtTag;
use pumpkin_util::math::position::BlockPos;

use crate::block::entities::BlockEntity;
use crate::world::World;
use pumpkin_inventory::{Clearable, Inventory};

/// Matches vanilla's `JukeboxBlockEntity`
pub struct JukeboxBlockEntity {
    position: BlockPos,
    world: OnceLock<Weak<World>>,
    /// The record item stored in the jukebox (`RecordItem` in NBT)
    record_stack: Arc<Mutex<ItemStack>>,
    /// Ticks since the current song started playing
    ticks_since_song_started: AtomicU64,
    /// Length of the current song in ticks (0 if not playing)
    song_length_ticks: AtomicU64,
    dirty: AtomicBool,
    comparator_dirty: AtomicBool,
}

const RECORD_ITEM_NBT_KEY: &str = "RecordItem";
const TICKS_SINCE_SONG_STARTED_NBT_KEY: &str = "ticks_since_song_started";
/// Vanilla `JukeboxSong.hasFinished`: a song is over `lengthInTicks + 20` ticks after it started.
const SONG_GRACE_TICKS: u64 = 20;

impl BlockEntity for JukeboxBlockEntity {
    fn resource_location(&self) -> &'static str {
        Self::ID
    }

    fn get_position(&self) -> BlockPos {
        self.position
    }

    fn from_nbt(nbt: &NbtCompound, position: BlockPos) -> Self
    where
        Self: Sized,
    {
        let record_stack = nbt
            .get_compound(RECORD_ITEM_NBT_KEY)
            .and_then(ItemStack::read_item_stack)
            .unwrap_or_else(|| ItemStack::EMPTY.clone());

        // vanilla `loadAdditional`: the song player is set (without playing) only when `ticks_since_song_started` is
        // present, the item is a playable record and the song has not finished (`setSongWithoutPlaying`)
        let mut ticks_since_song_started = 0u64;
        let mut song_length_ticks = 0u64;
        if let Some(ticks) = nbt.get_long(TICKS_SINCE_SONG_STARTED_NBT_KEY)
            && let Some(length) = Self::song_length_of(&record_stack)
            && (ticks.max(0) as u64) < length + SONG_GRACE_TICKS
        {
            ticks_since_song_started = ticks as u64;
            song_length_ticks = length;
        }

        Self {
            position,
            world: OnceLock::new(),
            record_stack: Arc::new(Mutex::new(record_stack)),
            ticks_since_song_started: AtomicU64::new(ticks_since_song_started),
            song_length_ticks: AtomicU64::new(song_length_ticks),
            dirty: AtomicBool::new(false),
            comparator_dirty: AtomicBool::new(false),
        }
    }

    fn write_nbt(&self, nbt: &mut NbtCompound) {
        let record = self
            .record_stack
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !record.is_empty() {
            let mut record_nbt = NbtCompound::new();
            record.write_item_stack(&mut record_nbt);
            nbt.put(RECORD_ITEM_NBT_KEY, record_nbt);
        }

        // vanilla saves the counter exactly while a song is set (`getSong() != null`), including 0
        if self.song_length_ticks.load(Ordering::Relaxed) > 0 {
            nbt.put_long(
                TICKS_SINCE_SONG_STARTED_NBT_KEY,
                self.ticks_since_song_started.load(Ordering::Relaxed) as i64,
            );
        }
    }

    /// Vanilla `JukeboxBlockEntity.preRemoveSideEffects` -> `popOutTheItem`: removal by anything but a player (whose
    /// `broken` hook already popped the record) drops the disc and sends the stop-playing level event once.
    fn on_block_replaced(self: Arc<Self>, world: &Arc<World>, position: &BlockPos) {
        let has_record = !self
            .record_stack
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_empty();
        if has_record {
            crate::block::blocks::jukebox::JukeboxBlock::drop_record(position, world);
            world.sync_world_event(
                pumpkin_data::world::WorldEvent::SoundStopJukeboxSong,
                *position,
                0,
            );
        }
    }

    fn on_added_to_world(&self, world: &Arc<World>) {
        self.world.get_or_init(|| Arc::downgrade(world));
    }

    fn tick(&self, world: &Arc<World>) {
        self.world.get_or_init(|| Arc::downgrade(world));
        // vanilla `JukeboxBlock.getTicker`: the entity only ticks while `has_record` is true
        let (block, state) = world.get_block_and_state(&self.position);
        if block != &pumpkin_data::Block::JUKEBOX
            || !pumpkin_data::block_properties::JukeboxLikeProperties::from_state_id(state.id)
                .has_record
        {
            return;
        }
        // vanilla `JukeboxSongPlayer.tick`
        let song_length = self.song_length_ticks.load(Ordering::Relaxed);
        if song_length == 0 {
            return;
        }
        let ticks = self.ticks_since_song_started.load(Ordering::Relaxed);
        if ticks >= song_length + SONG_GRACE_TICKS {
            self.stop_playing();
            return;
        }
        if ticks.is_multiple_of(20) {
            world.emit_game_event(
                pumpkin_data::game_event::GameEvent::JukeboxPlay.name(),
                self.position.to_centered_f64(),
            );
            // vanilla `spawnMusicParticles`: one note at the top of the block, colour from `nextInt(4) / 24`
            let color = f32::from(rand::random_range(0u8..4)) / 24.0;
            world.spawn_particles(
                pumpkin_data::particle::Particle::Note,
                pumpkin_util::math::vector3::Vector3::new(
                    f64::from(self.position.0.x) + 0.5,
                    f64::from(self.position.0.y) + f64::from(1.2_f32),
                    f64::from(self.position.0.z) + 0.5,
                ),
                0,
                pumpkin_util::math::vector3::Vector3::new(color, 0.0, 0.0),
                1.0,
            );
        }
        self.ticks_since_song_started
            .fetch_add(1, Ordering::Relaxed);
    }

    fn is_comparator_dirty(&self) -> bool {
        self.comparator_dirty.load(Ordering::Relaxed)
    }

    fn clear_comparator_dirty(&self) {
        self.comparator_dirty.store(false, Ordering::Relaxed);
    }

    fn is_dirty(&self) -> bool {
        self.dirty.load(Ordering::Relaxed)
    }

    fn chunk_data_nbt(&self) -> Option<NbtCompound> {
        let mut nbt = NbtCompound::new();
        if let Ok(record) = self.record_stack.try_lock()
            && !record.is_empty()
        {
            let mut record_nbt = NbtCompound::new();
            record.write_item_stack(&mut record_nbt);
            nbt.put("RecordItem", NbtTag::Compound(record_nbt));
        }
        nbt.put_long(
            "ticks_since_song_started",
            self.ticks_since_song_started.load(Ordering::Relaxed) as i64,
        );
        Some(nbt)
    }

    fn bedrock_block_actor_data(
        &self,
        _state_id: pumpkin_data::BlockStateId,
    ) -> Option<NbtCompound> {
        let record_guard = self.record_stack.lock().ok();
        let record = record_guard.as_deref();
        Some(build_jukebox_actor(
            self.position,
            record,
            self.ticks_since_song_started.load(Ordering::Relaxed),
        ))
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get_inventory(self: Arc<Self>) -> Option<Arc<dyn Inventory>> {
        Some(self)
    }
}

impl JukeboxBlockEntity {
    pub const ID: &'static str = "minecraft:jukebox";

    #[must_use]
    pub fn new(position: BlockPos) -> Self {
        Self {
            position,
            world: OnceLock::new(),
            record_stack: Arc::new(Mutex::new(ItemStack::EMPTY.clone())),
            ticks_since_song_started: AtomicU64::new(0),
            song_length_ticks: AtomicU64::new(0),
            dirty: AtomicBool::new(false),
            comparator_dirty: AtomicBool::new(false),
        }
    }

    /// Get the current record stack
    pub fn get_record(&self) -> ItemStack {
        self.record_stack
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Set the record stack - matches vanilla's `setStack()`
    /// Note: The caller is responsible for updating block state and playing music
    pub fn set_record(&self, stack: ItemStack) {
        *self
            .record_stack
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = stack;
        self.mark_dirty();
    }

    /// Clear the stack and return what was there - used for dropping
    pub fn clear_record(&self) -> ItemStack {
        self.stop_playing();
        let mut record = self
            .record_stack
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let taken = record.clone();
        *record = ItemStack::EMPTY.clone();
        self.mark_dirty();
        taken
    }

    /// Start playing a song with the given length in ticks
    pub fn start_playing(&self, length_in_ticks: u64) {
        self.ticks_since_song_started.store(0, Ordering::Relaxed);
        self.song_length_ticks
            .store(length_in_ticks, Ordering::Relaxed);
        self.mark_dirty();
        self.notify_song_changed();
    }

    /// vanilla `onSongChanged`: neighbours re-read the (weak) power and comparator output
    fn notify_song_changed(&self) {
        if let Some(world) = self.world.get().and_then(Weak::upgrade) {
            let block = world.get_block(&self.position);
            if block == &pumpkin_data::Block::JUKEBOX {
                world.update_neighbors_at(&self.position, block, None);
            }
        }
    }

    /// Stop playing the current song
    pub fn stop_playing(&self) {
        self.ticks_since_song_started.store(0, Ordering::Relaxed);
        let playing = self.song_length_ticks.swap(0, Ordering::Relaxed) != 0;
        if playing && let Some(world) = self.world.get().and_then(Weak::upgrade) {
            world.emit_game_event(
                pumpkin_data::game_event::GameEvent::JukeboxStopPlay.name(),
                self.position.to_centered_f64(),
            );
        }
        self.mark_dirty();
        if playing {
            self.notify_song_changed();
        }
    }

    /// Check if a song is currently playing
    pub fn is_playing(&self) -> bool {
        self.song_length_ticks.load(Ordering::Relaxed) > 0
    }

    /// Length in ticks of the song a record plays (`jukebox_playable`), if it is a playable record.
    fn song_length_of(stack: &ItemStack) -> Option<u64> {
        let playable =
            stack.get_data_component::<pumpkin_data::data_component_impl::JukeboxPlayableImpl>()?;
        let name = playable.song.split(':').nth(1)?;
        pumpkin_data::jukebox_song::JukeboxSong::from_name(name).map(|song| song.length_in_ticks())
    }

    fn mark_dirty(&self) {
        self.dirty.store(true, Ordering::Relaxed);
        self.comparator_dirty.store(true, Ordering::Relaxed);
    }
}

/// Implements single-slot inventory for jukebox (matches vanilla's `SingleStackInventory`)
impl Inventory for JukeboxBlockEntity {
    fn size(&self) -> usize {
        1
    }

    fn is_empty(&self) -> bool {
        self.record_stack
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_empty()
    }

    fn get_stack(&self, _slot: usize) -> ItemStack {
        self.record_stack
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    fn remove_stack(&self, _slot: usize) -> ItemStack {
        self.stop_playing();
        let mut record = self
            .record_stack
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let taken = record.clone();
        *record = ItemStack::EMPTY.clone();
        self.mark_dirty();
        taken
    }

    fn remove_stack_specific(&self, _slot: usize, _amount: u8) -> ItemStack {
        // Jukebox only holds one item, so remove the whole stack
        self.remove_stack(0)
    }

    fn set_stack(&self, _slot: usize, stack: ItemStack) {
        let has_record = !stack.is_empty();
        // Vanilla `setTheItem` starts the song of a playable record; a playing jukebox emits redstone power.
        let song_length = stack
            .get_data_component::<pumpkin_data::data_component_impl::JukeboxPlayableImpl>()
            .and_then(|playable| {
                let name = playable.song.split(':').nth(1)?;
                pumpkin_data::jukebox_song::JukeboxSong::from_name(name)
            })
            .map(|song| song.length_in_ticks());
        if let Some(length) = song_length {
            self.start_playing(length);
        } else {
            // vanilla `setTheItem`: no record, or a non-playable item, stops the song
            self.stop_playing();
        }
        *self
            .record_stack
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = stack;
        self.mark_dirty();
        // Vanilla `JukeboxBlockEntity.setTheItem` -> `notifyItemChangedInJukebox` keeps `has_record` in sync when
        // the item is set through the container (hoppers, `/item replace`, ...), not only when a player uses it.
        // (Song start/stop on such changes is not modelled here.)
        if let Some(world) = self.world.get().and_then(Weak::upgrade) {
            let (block, state) = world.get_block_and_state(&self.position);
            if block == &pumpkin_data::Block::JUKEBOX {
                let mut props =
                    pumpkin_data::block_properties::JukeboxLikeProperties::from_state_id(state.id);
                if props.has_record != has_record {
                    props.has_record = has_record;
                    world.set_block_state(
                        &self.position,
                        props.to_state_id(block),
                        pumpkin_world::world::BlockFlags::NOTIFY_ALL,
                    );
                }
            }
        }
    }

    fn mark_dirty(&self) {
        self.dirty.store(true, Ordering::Relaxed);
        self.comparator_dirty.store(true, Ordering::Relaxed);
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

impl Clearable for JukeboxBlockEntity {
    fn clear(&self) {
        self.stop_playing();
        *self
            .record_stack
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = ItemStack::EMPTY.clone();
        self.mark_dirty();
    }
}

/// Builds the Bedrock block-actor NBT for jukeboxes.
#[must_use]
pub fn build_jukebox_actor(
    position: BlockPos,
    record: Option<&ItemStack>,
    ticks_since_song_started: u64,
) -> NbtCompound {
    let mut builder = super::bedrock::BedrockBlockActorBuilder::new("Jukebox", position)
        .put_long("TicksSinceSongStarted", ticks_since_song_started as i64);

    if let Some(record_stack) = record
        && !record_stack.is_empty()
    {
        let mut rec_nbt = NbtCompound::new();
        rec_nbt.put_string(
            "Name",
            super::bedrock::bedrock_item_name(record_stack.item.registry_key),
        );
        rec_nbt.put_byte("Count", 1);
        builder = builder.put_compound("RecordItem", rec_nbt);
    }

    builder.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::{Entity, ai::test_support::world, passive::allay::AllayEntity};
    use pumpkin_data::{entity::EntityType, item::Item};
    use pumpkin_util::math::{vector2::Vector2, vector3::Vector3};

    #[test]
    fn jukebox_actor_builder() {
        let pos = BlockPos::new(8, 64, 8);
        let record = ItemStack::new(1, &Item::MUSIC_DISC_CAT);
        let nbt = build_jukebox_actor(pos, Some(&record), 100);
        assert_eq!(nbt.get_string("id"), Some("Jukebox"));
        assert_eq!(nbt.get_long("TicksSinceSongStarted"), Some(100));
        let rec = nbt.get_compound("RecordItem").expect("RecordItem missing");
        assert_eq!(rec.get_string("Name"), Some("minecraft:music_disc_cat"));
    }

    #[tokio::test]
    async fn removing_the_record_through_inventory_stops_allay_dancing()
    -> Result<(), Box<dyn std::error::Error>> {
        let folder = tempfile::tempdir()?;
        let world = world(&folder);
        world.level.loaded_chunks.insert(
            Vector2::new(0, 0),
            pumpkin_world::chunk::ChunkData::empty_sync(0, 0),
        );
        let allay = AllayEntity::new(Entity::new(
            world.clone(),
            Vector3::new(1.5, 64.0, 0.5),
            &EntityType::ALLAY,
        ));
        world.add_entity_silent(allay.clone());
        // vanilla only ticks a jukebox whose block state has `has_record`
        let mut props = pumpkin_data::block_properties::JukeboxLikeProperties::default(
            &pumpkin_data::Block::JUKEBOX,
        );
        props.has_record = true;
        world.set_block_state(
            &BlockPos::new(0, 64, 0),
            props.to_state_id(&pumpkin_data::Block::JUKEBOX),
            crate::world::BlockFlags::empty(),
        );
        let jukebox = JukeboxBlockEntity::new(BlockPos::new(0, 64, 0));
        jukebox.start_playing(100);
        jukebox.tick(&world);
        assert!(allay.is_dancing());
        jukebox.remove_stack(0);
        assert!(!allay.is_dancing());
        world.level.shutdown().await;
        Ok(())
    }
}
