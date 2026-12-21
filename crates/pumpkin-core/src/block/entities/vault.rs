//! Vault block entity, a port of vanilla `VaultBlockEntity` (`Server.tick`, `Server.tryInsertKey`), `VaultState`
//! (`tickAndGetNext`, `onEnter`, `onExit`), `VaultServerData`, `VaultSharedData` and `VaultConfig`.
use super::BlockEntity;
use crate::block::blocks::vault::vault_item_loot;
use crate::world::World;
use pumpkin_data::Block;
use pumpkin_data::block_properties::{VaultLikeProperties, VaultState};
use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::sound::{Sound, SoundCategory};
use pumpkin_data::statistic::StatisticCategory;
use pumpkin_data::world::WorldEvent;
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_nbt::tag::NbtTag;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector3::Vector3;
use pumpkin_world::chunk::io::Dirtiable;
use pumpkin_world::world::BlockFlags;
use std::sync::{Arc, Mutex, MutexGuard};
use uuid::Uuid;

const DEFAULT_LOOT_TABLE: &str = "minecraft:chests/trial_chambers/reward";
const DEFAULT_ACTIVATION_RANGE: f64 = 4.0;
const DEFAULT_DEACTIVATION_RANGE: f64 = 4.5;
/// `VaultState.UPDATE_CONNECTED_PLAYERS_TICK_RATE` and the delays between ejections.
const UPDATE_CONNECTED_PLAYERS_TICK_RATE: i64 = 20;
const DELAY_BETWEEN_EJECTIONS_TICKS: i64 = 20;
const DELAY_AFTER_LAST_EJECTION_TICKS: i64 = 20;
const DELAY_BEFORE_FIRST_EJECTION_TICKS: i64 = 20;
/// `VaultBlockEntity.Server.UNLOCKING_DELAY_TICKS`.
const UNLOCKING_DELAY_TICKS: i64 = 14;
/// `VaultBlockEntity.Server.DISPLAY_CYCLE_TICK_RATE`.
const DISPLAY_CYCLE_TICK_RATE: i64 = 20;
/// `VaultBlockEntity.Server.INSERT_FAIL_SOUND_BUFFER_TICKS`.
const INSERT_FAIL_SOUND_BUFFER_TICKS: i64 = 15;

/// `VaultConfig`.
#[derive(Clone)]
pub struct VaultConfig {
    pub loot_table: String,
    pub activation_range: f64,
    pub deactivation_range: f64,
    pub key_item: ItemStack,
    pub override_loot_table_to_display: Option<String>,
}

impl Default for VaultConfig {
    fn default() -> Self {
        Self {
            loot_table: DEFAULT_LOOT_TABLE.to_string(),
            activation_range: DEFAULT_ACTIVATION_RANGE,
            deactivation_range: DEFAULT_DEACTIVATION_RANGE,
            key_item: ItemStack::new(1, &Item::TRIAL_KEY),
            override_loot_table_to_display: None,
        }
    }
}

impl VaultConfig {
    fn read(nbt: &NbtCompound) -> Self {
        let mut config = Self::default();
        if let Some(table) = nbt.get_string("loot_table") {
            config.loot_table = table.to_string();
        }
        if let Some(range) = numeric_f64(nbt, "activation_range") {
            config.activation_range = range;
        }
        if let Some(range) = numeric_f64(nbt, "deactivation_range") {
            config.deactivation_range = range;
        }
        if let Some(key) = nbt.get_compound("key_item") {
            // `ItemStack.lenientOptionalFieldOf`: an invalid stack falls back to the default key
            if let Some(stack) = ItemStack::read_item_stack(key) {
                config.key_item = stack;
            }
        }
        if let Some(table) = nbt.get_string("override_loot_table_to_display") {
            config.override_loot_table_to_display = Some(table.to_string());
        }
        config
    }

    fn write(&self) -> NbtCompound {
        let mut nbt = NbtCompound::new();
        // `Codec.lenientOptionalFieldOf(name, default)` omits a field equal to the default (the key item stack has no equals)
        if self.loot_table != DEFAULT_LOOT_TABLE {
            nbt.put_string("loot_table", self.loot_table.clone());
        }
        if self.activation_range != DEFAULT_ACTIVATION_RANGE {
            nbt.put_double("activation_range", self.activation_range);
        }
        if self.deactivation_range != DEFAULT_DEACTIVATION_RANGE {
            nbt.put_double("deactivation_range", self.deactivation_range);
        }
        let mut key = NbtCompound::new();
        self.key_item.write_item_stack(&mut key);
        nbt.put_compound("key_item", key);
        if let Some(table) = &self.override_loot_table_to_display {
            nbt.put_string("override_loot_table_to_display", table.clone());
        }
        nbt
    }
}

fn numeric_f64(nbt: &NbtCompound, name: &str) -> Option<f64> {
    match nbt.get(name)? {
        NbtTag::Double(v) => Some(*v),
        NbtTag::Float(v) => Some(f64::from(*v)),
        NbtTag::Int(v) => Some(f64::from(*v)),
        NbtTag::Short(v) => Some(f64::from(*v)),
        NbtTag::Byte(v) => Some(f64::from(*v)),
        NbtTag::Long(v) => Some(*v as f64),
        _ => None,
    }
}

/// `VaultServerData` + `VaultSharedData` + the config.
pub struct VaultData {
    pub config: VaultConfig,
    rewarded_players: Vec<Uuid>,
    state_updating_resumes_at: i64,
    items_to_eject: Vec<ItemStack>,
    total_ejections_needed: i32,
    last_insert_fail_timestamp: i64,
    display_item: Option<ItemStack>,
    connected_players: Vec<Uuid>,
    server_dirty: bool,
    shared_dirty: bool,
}

impl VaultData {
    fn new() -> Self {
        Self {
            config: VaultConfig::default(),
            rewarded_players: Vec::new(),
            state_updating_resumes_at: 0,
            items_to_eject: Vec::new(),
            total_ejections_needed: 0,
            last_insert_fail_timestamp: 0,
            display_item: None,
            connected_players: Vec::new(),
            server_dirty: false,
            shared_dirty: false,
        }
    }

    fn set_display_item(&mut self, item: Option<ItemStack>) {
        let same = match (&self.display_item, &item) {
            (None, None) => true,
            (Some(a), Some(b)) => {
                a.item_count == b.item_count && a.are_items_and_components_equal(b)
            }
            _ => false,
        };
        if !same {
            self.display_item = item;
            self.shared_dirty = true;
        }
    }

    fn next_item_to_eject(&self) -> Option<ItemStack> {
        self.items_to_eject.last().cloned()
    }

    fn pop_next_item_to_eject(&mut self) -> Option<ItemStack> {
        let stack = self.items_to_eject.pop();
        if stack.is_some() {
            self.server_dirty = true;
        }
        stack
    }

    /// `VaultServerData.ejectionProgress`.
    fn ejection_progress(&self) -> f32 {
        if self.total_ejections_needed == 1 {
            return 1.0;
        }
        // `Mth.inverseLerp(size, 1, total)`
        let size = self.items_to_eject.len() as f32;
        let total = self.total_ejections_needed as f32;
        1.0 - (size - 1.0) / (total - 1.0)
    }

    fn can_eject_reward(&self, state: VaultState) -> bool {
        self.config.key_item.item_count > 0 && state != VaultState::Inactive
    }

    /// `VaultSharedData.updateConnectedPlayersWithinRange` with `PlayerDetector.INCLUDING_CREATIVE_PLAYERS`.
    fn update_connected_players(&mut self, world: &World, pos: &BlockPos, range: f64) {
        let mut found: Vec<Uuid> = Vec::new();
        for player in world.players.load().iter() {
            if player.gamemode.load() == pumpkin_util::GameMode::Spectator {
                continue;
            }
            let p = player.living_entity.entity.block_pos.load().0;
            let (dx, dy, dz) = (
                f64::from(p.x - pos.0.x),
                f64::from(p.y - pos.0.y),
                f64::from(p.z - pos.0.z),
            );
            // `BlockPos.closerThan(pos, range)`: squared distance below range^2
            if dx * dx + dy * dy + dz * dz < range * range {
                let id = player.gameprofile.id;
                if !self.rewarded_players.contains(&id) {
                    found.push(id);
                }
            }
        }
        // vanilla compares the (linked) sets
        let same = found.len() == self.connected_players.len()
            && found.iter().all(|id| self.connected_players.contains(id));
        if !same {
            self.connected_players = found;
            self.shared_dirty = true;
        }
    }
}

pub struct VaultBlockEntity {
    pub position: BlockPos,
    pub data: Mutex<VaultData>,
}

impl BlockEntity for VaultBlockEntity {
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
        let mut data = VaultData::new();
        if let Some(config) = nbt.get_compound("config") {
            data.config = VaultConfig::read(config);
        }
        if let Some(server) = nbt.get_compound("server_data") {
            if let Some(list) = server.get_list("rewarded_players") {
                data.rewarded_players = list.iter().filter_map(NbtTag::extract_uuid).collect();
            }
            data.state_updating_resumes_at =
                server.get_long("state_updating_resumes_at").unwrap_or(0);
            if let Some(list) = server.get_list("items_to_eject") {
                data.items_to_eject = list
                    .iter()
                    .filter_map(|t| t.extract_compound().and_then(ItemStack::read_item_stack))
                    .collect();
            }
            data.total_ejections_needed = server.get_int("total_ejections_needed").unwrap_or(0);
        }
        if let Some(shared) = nbt.get_compound("shared_data") {
            if let Some(item) = shared.get_compound("display_item") {
                data.display_item = ItemStack::read_item_stack(item);
            }
            if let Some(list) = shared.get_list("connected_players") {
                data.connected_players = list.iter().filter_map(NbtTag::extract_uuid).collect();
            }
        }
        Self {
            position,
            data: Mutex::new(data),
        }
    }

    fn write_nbt(&self, nbt: &mut NbtCompound) {
        let data = self.lock();
        nbt.put_compound("config", data.config.write());
        nbt.put_compound("server_data", Self::server_nbt(&data));
        nbt.put_compound("shared_data", Self::shared_nbt(&data));
    }

    fn chunk_data_nbt(&self) -> Option<NbtCompound> {
        let data = self.data.try_lock().ok()?;
        let mut nbt = NbtCompound::new();
        nbt.put_compound("shared_data", Self::shared_nbt(&data));
        Some(nbt)
    }

    fn tick(&self, world: &Arc<World>) {
        self.server_tick(world);
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

impl VaultBlockEntity {
    pub const ID: &'static str = "minecraft:vault";

    #[must_use]
    pub fn new(position: BlockPos) -> Self {
        Self {
            position,
            data: Mutex::new(VaultData::new()),
        }
    }

    fn lock(&self) -> MutexGuard<'_, VaultData> {
        self.data
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn server_nbt(data: &VaultData) -> NbtCompound {
        let mut nbt = NbtCompound::new();
        if !data.rewarded_players.is_empty() {
            nbt.put_list(
                "rewarded_players",
                data.rewarded_players
                    .iter()
                    .map(|id| NbtTag::uuid(*id))
                    .collect(),
            );
        }
        nbt.put_long("state_updating_resumes_at", data.state_updating_resumes_at);
        if !data.items_to_eject.is_empty() {
            nbt.put_list(
                "items_to_eject",
                data.items_to_eject
                    .iter()
                    .map(|stack| {
                        let mut c = NbtCompound::new();
                        stack.write_item_stack(&mut c);
                        NbtTag::Compound(c)
                    })
                    .collect(),
            );
        }
        if data.total_ejections_needed != 0 {
            nbt.put_int("total_ejections_needed", data.total_ejections_needed);
        }
        nbt
    }

    fn shared_nbt(data: &VaultData) -> NbtCompound {
        let mut nbt = NbtCompound::new();
        if let Some(item) = &data.display_item {
            let mut c = NbtCompound::new();
            item.write_item_stack(&mut c);
            nbt.put_compound("display_item", c);
        }
        if !data.connected_players.is_empty() {
            nbt.put_list(
                "connected_players",
                data.connected_players
                    .iter()
                    .map(|id| NbtTag::uuid(*id))
                    .collect(),
            );
        }
        nbt
    }

    fn state_of(world: &World, pos: &BlockPos) -> Option<VaultLikeProperties> {
        let state_id = world.get_block_state_id(pos);
        if Block::from_state_id(state_id).id != Block::VAULT.id {
            return None;
        }
        Some(VaultLikeProperties::from_state_id(state_id))
    }

    /// Vanilla `VaultBlockEntity.Server.tick`.
    fn server_tick(&self, world: &Arc<World>) {
        let pos = self.position;
        let Some(props) = Self::state_of(world, &pos) else {
            return;
        };
        let game_time = world.get_world_age();
        let state = props.vault_state;
        let mut data = self.lock();
        if game_time % DISPLAY_CYCLE_TICK_RATE == 0 && state == VaultState::Active {
            Self::cycle_display_item(world, &mut data, state, &pos);
        }
        if game_time >= data.state_updating_resumes_at {
            let next = Self::tick_and_get_next(world, &mut data, state, &pos, game_time);
            if next != state {
                let mut new_props = props;
                new_props.vault_state = next;
                Self::set_vault_state(world, &mut data, &pos, state, new_props, props.ominous);
            }
        }
        if data.server_dirty || data.shared_dirty {
            let shared = data.shared_dirty;
            data.server_dirty = false;
            data.shared_dirty = false;
            drop(data);
            // `setChanged` (the chunk is saved) and, for the client synced data, `sendBlockUpdated`
            if let Some(entity) = world.get_block_entity(&pos) {
                if shared {
                    world.update_block_entity(&entity);
                } else {
                    world
                        .level
                        .read_chunk_sync(&pos.chunk_position(), |chunk| chunk.mark_dirty(true));
                }
            }
        }
    }

    /// `VaultState.tickAndGetNext`.
    fn tick_and_get_next(
        world: &Arc<World>,
        data: &mut VaultData,
        state: VaultState,
        pos: &BlockPos,
        game_time: i64,
    ) -> VaultState {
        match state {
            VaultState::Inactive => {
                let range = data.config.activation_range;
                Self::update_state_for_connected_players(data, world, pos, range, game_time)
            }
            VaultState::Active => {
                let range = data.config.deactivation_range;
                Self::update_state_for_connected_players(data, world, pos, range, game_time)
            }
            VaultState::Unlocking => {
                data.state_updating_resumes_at = game_time + DELAY_BEFORE_FIRST_EJECTION_TICKS;
                data.server_dirty = true;
                VaultState::Ejecting
            }
            VaultState::Ejecting => {
                if data.items_to_eject.is_empty() {
                    data.total_ejections_needed = 0;
                    data.server_dirty = true;
                    let range = data.config.deactivation_range;
                    return Self::update_state_for_connected_players(
                        data, world, pos, range, game_time,
                    );
                }
                let progress = data.ejection_progress();
                if let Some(stack) = data.pop_next_item_to_eject() {
                    Self::eject_result_item(world, pos, stack, progress);
                }
                let next = data.next_item_to_eject();
                data.set_display_item(next);
                let delay = if data.items_to_eject.is_empty() {
                    DELAY_AFTER_LAST_EJECTION_TICKS
                } else {
                    DELAY_BETWEEN_EJECTIONS_TICKS
                };
                data.state_updating_resumes_at = game_time + delay;
                data.server_dirty = true;
                VaultState::Ejecting
            }
        }
    }

    /// `VaultState.updateStateForConnectedPlayers`.
    fn update_state_for_connected_players(
        data: &mut VaultData,
        world: &World,
        pos: &BlockPos,
        range: f64,
        game_time: i64,
    ) -> VaultState {
        data.update_connected_players(world, pos, range);
        data.state_updating_resumes_at = game_time + UPDATE_CONNECTED_PLAYERS_TICK_RATE;
        data.server_dirty = true;
        if data.connected_players.is_empty() {
            VaultState::Inactive
        } else {
            VaultState::Active
        }
    }

    /// `VaultBlockEntity.Server.setVaultState`.
    fn set_vault_state(
        world: &Arc<World>,
        data: &mut VaultData,
        pos: &BlockPos,
        old: VaultState,
        new_props: VaultLikeProperties,
        ominous: bool,
    ) {
        world.set_block_state(
            pos,
            new_props.to_state_id(&Block::VAULT),
            BlockFlags::NOTIFY_ALL,
        );
        Self::on_transition(world, data, pos, old, new_props.vault_state, ominous);
    }

    /// `VaultState.onTransition`: `old.onExit`, then `new.onEnter`.
    fn on_transition(
        world: &Arc<World>,
        data: &mut VaultData,
        pos: &BlockPos,
        old: VaultState,
        new: VaultState,
        ominous: bool,
    ) {
        let center = pos.to_centered_f64();
        if old == VaultState::Ejecting {
            world.play_sound(
                Sound::BlockVaultCloseShutter,
                SoundCategory::Blocks,
                &center,
            );
        }
        match new {
            VaultState::Inactive => {
                data.set_display_item(None);
                world.sync_world_event(
                    WorldEvent::AnimationVaultDeactivate,
                    *pos,
                    i32::from(ominous),
                );
            }
            VaultState::Active => {
                if data.display_item.is_none() {
                    Self::cycle_display_item(world, data, new, pos);
                }
                world.sync_world_event(
                    WorldEvent::AnimationVaultActivate,
                    *pos,
                    i32::from(ominous),
                );
            }
            VaultState::Unlocking => {
                world.play_sound(Sound::BlockVaultInsertItem, SoundCategory::Blocks, &center);
            }
            VaultState::Ejecting => {
                world.play_sound(Sound::BlockVaultOpenShutter, SoundCategory::Blocks, &center);
            }
        }
    }

    /// `VaultBlockEntity.Server.cycleDisplayItemFromLootTable`.
    fn cycle_display_item(
        world: &Arc<World>,
        data: &mut VaultData,
        state: VaultState,
        pos: &BlockPos,
    ) {
        if !data.can_eject_reward(state) {
            data.set_display_item(None);
            return;
        }
        let table = data
            .config
            .override_loot_table_to_display
            .clone()
            .unwrap_or_else(|| data.config.loot_table.clone());
        let item = vault_item_loot(world, pos, &table, None).and_then(|mut stacks| {
            if stacks.is_empty() {
                return None;
            }
            let i = rand::random_range(0..stacks.len());
            Some(stacks.swap_remove(i))
        });
        data.set_display_item(item);
    }

    /// `ejectResultItem`: dispenser style spawn of speed 2 upwards, level event 3017 and the eject sound.
    fn eject_result_item(world: &Arc<World>, pos: &BlockPos, stack: ItemStack, progress: f32) {
        crate::block::blocks::redstone::dispenser::spawn_item_like_dispenser(
            world,
            stack,
            2.0,
            Vector3::new(
                f64::from(pos.0.x) + 0.5,
                f64::from(pos.0.y) + 1.2,
                f64::from(pos.0.z) + 0.5,
            ),
        );
        world.sync_world_event(WorldEvent::AnimationVaultEjectItem, *pos, 0);
        world.play_sound_fine(
            Sound::BlockVaultEjectItem,
            SoundCategory::Blocks,
            &pos.to_centered_f64(),
            1.0,
            0.8 + 0.4 * progress,
        );
    }

    /// Vanilla `VaultBlockEntity.Server.tryInsertKey` (the block already checked a non empty stack and the `active` state).
    pub fn try_insert_key(
        &self,
        world: &Arc<World>,
        player: &Arc<crate::entity::player::Player>,
        stack: &mut ItemStack,
    ) {
        let pos = self.position;
        let Some(props) = Self::state_of(world, &pos) else {
            return;
        };
        let state = props.vault_state;
        // the key is inserted by a packet: see `World::in_packet_phase`
        let game_time = world.get_world_age() - i64::from(world.in_packet_phase());
        let mut data = self.lock();
        if !data.can_eject_reward(state) {
            return;
        }
        let valid = stack.are_items_and_components_equal(&data.config.key_item)
            && stack.item_count >= data.config.key_item.item_count;
        if !valid {
            Self::play_insert_fail(
                world,
                &mut data,
                &pos,
                Sound::BlockVaultInsertItemFail,
                game_time,
            );
            return;
        }
        let player_id = player.gameprofile.id;
        if data.rewarded_players.contains(&player_id) {
            Self::play_insert_fail(
                world,
                &mut data,
                &pos,
                Sound::BlockVaultRejectRewardedPlayer,
                game_time,
            );
            return;
        }
        let Some(items) = vault_item_loot(
            world,
            &pos,
            &data.config.loot_table,
            Some((player.as_ref(), stack.clone())),
        ) else {
            return;
        };
        if items.is_empty() {
            return;
        }
        player.increment_stat(StatisticCategory::Used, i32::from(stack.item.id), 1);
        let count = data.config.key_item.item_count;
        stack.decrement_unless_creative(player.gamemode.load(), count);
        // `unlock`
        data.items_to_eject = items;
        data.total_ejections_needed = data.items_to_eject.len() as i32;
        data.server_dirty = true;
        let next = data.next_item_to_eject();
        data.set_display_item(next);
        data.state_updating_resumes_at = game_time + UNLOCKING_DELAY_TICKS;
        let mut new_props = props;
        new_props.vault_state = VaultState::Unlocking;
        Self::set_vault_state(world, &mut data, &pos, state, new_props, props.ominous);
        data.rewarded_players.push(player_id);
        data.server_dirty = true;
        let range = data.config.deactivation_range;
        data.update_connected_players(world, &pos, range);
    }

    /// `playInsertFailSound`: at most one every 15 ticks.
    fn play_insert_fail(
        world: &Arc<World>,
        data: &mut VaultData,
        pos: &BlockPos,
        sound: Sound,
        game_time: i64,
    ) {
        if game_time >= data.last_insert_fail_timestamp + INSERT_FAIL_SOUND_BUFFER_TICKS {
            world.play_sound(sound, SoundCategory::Blocks, &pos.to_centered_f64());
            data.last_insert_fail_timestamp = game_time;
        }
    }
}
