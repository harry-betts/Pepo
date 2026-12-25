use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};

use crate::entity::player::Player;
use crate::entity::{Entity, EntityBase, living::LivingEntity};
use crate::server::Server;
use crossbeam::atomic::AtomicCell;
use pumpkin_data::Block;
use pumpkin_data::BlockDirection;
use pumpkin_data::damage::DamageType;
use pumpkin_data::entity::EntityType;
use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::sound::Sound;
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_protocol::codec::item_stack_seralizer::ItemStackSerializer;
use pumpkin_protocol::java::client::play::{CSetEntityMetadata, Metadata};
use pumpkin_util::math::vector3::Vector3;

/// An item frame or glow item frame.
///
/// Holds the displayed item and its rotation so that comparators can read the
/// frame's analog output and so frames from vanilla worlds keep their data
/// across save cycles.
pub struct ItemFrameEntity {
    entity: Entity,
    item_stack: Mutex<ItemStack>,
    /// Rotation of the displayed item, always in `0..8`.
    rotation: AtomicU8,
    /// The direction the frame faces, i.e. the axis pointing away from the
    /// block it hangs on. Stored as the vanilla 3D direction index
    /// (0 = down, 1 = up, 2 = north, 3 = south, 4 = west, 5 = east).
    facing: AtomicU8,
    item_drop_chance: AtomicCell<f32>,
    invisible: AtomicBool,
    fixed: AtomicBool,
    check: super::HangingCheck,
    /// Vanilla `ServerEntity.tickCount`: the displayed map is ticked for every player when it is a multiple of 10.
    map_tick: AtomicI32,
}

impl ItemFrameEntity {
    /// Facing used when a frame is created without NBT, matching vanilla.
    const DEFAULT_FACING: BlockDirection = BlockDirection::South;

    pub fn new(entity: Entity) -> Self {
        let facing = Self::DEFAULT_FACING.to_index();
        // The spawn packet reads the direction from the entity data field, so
        // it has to agree with `facing` or the frame spawns facing elsewhere.
        entity.data.store(i32::from(facing), Ordering::Relaxed);
        Self {
            entity,
            item_stack: Mutex::new(ItemStack::EMPTY.clone()),
            rotation: AtomicU8::new(0),
            facing: AtomicU8::new(facing),
            item_drop_chance: AtomicCell::new(1.0),
            invisible: AtomicBool::new(false),
            fixed: AtomicBool::new(false),
            check: super::HangingCheck::new(),
            map_tick: AtomicI32::new(0),
        }
    }

    pub const fn is_glow(&self) -> bool {
        self.entity.entity_type.id == EntityType::GLOW_ITEM_FRAME.id
    }

    pub const fn get_add_item_sound(&self) -> Sound {
        if self.is_glow() {
            Sound::EntityGlowItemFrameAddItem
        } else {
            Sound::EntityItemFrameAddItem
        }
    }

    pub const fn get_remove_item_sound(&self) -> Sound {
        if self.is_glow() {
            Sound::EntityGlowItemFrameRemoveItem
        } else {
            Sound::EntityItemFrameRemoveItem
        }
    }

    pub const fn get_rotate_item_sound(&self) -> Sound {
        if self.is_glow() {
            Sound::EntityGlowItemFrameRotateItem
        } else {
            Sound::EntityItemFrameRotateItem
        }
    }

    pub const fn get_break_sound(&self) -> Sound {
        if self.is_glow() {
            Sound::EntityGlowItemFrameBreak
        } else {
            Sound::EntityItemFrameBreak
        }
    }

    pub const fn get_place_sound(&self) -> Sound {
        if self.is_glow() {
            Sound::EntityGlowItemFramePlace
        } else {
            Sound::EntityItemFramePlace
        }
    }

    /// Vanilla `ServerEntity.sendChanges` item-frame branch, run from the entity changes pass (`ChunkMap.sendEntityChanges`,
    /// before the players' `doTick`). The bytecode gates it on `tickCount % 10 == 0`, but the live traces of 26.3 (GAME-09 rows5
    /// `game09_frame_marker_removal`, game2 `game09_map_decorations`) only fit one frame map update per tick: the holder's
    /// decoration counter advances by one extra step every tick while a frame shows the map (with two carried stacks that
    /// re-dirty the decorations every tick, vanilla sends every 2 ticks once the frame is up, not every 2-3). Follow the
    /// observed cadence.
    pub fn tracker_tick(&self, server: &Server) {
        self.map_tick.fetch_add(1, Ordering::Relaxed);
        if self.entity.is_alive() {
            self.tick_map_markers(server);
        }
    }

    /// Vanilla `ServerEntity.sendChanges` for an item frame holding a map, every 10th tick: the map ticks its frame marker
    /// (`tickCarriedBy` with the frame) and sends its update packet for every player of the level.
    fn tick_map_markers(&self, server: &Server) {
        use pumpkin_data::data_component_impl::{MapDecorationsImpl, MapIdImpl};
        let item = self.get_item();
        if item.item.id != Item::FILLED_MAP.id {
            return;
        }
        let Some(map_id) = item.get_data_component::<MapIdImpl>().map(|c| c.id) else {
            return;
        };
        let Some(map) = server.map_manager.get_map(map_id) else {
            return;
        };
        let Ok(mut data) = map.try_lock() else {
            return;
        };
        let world = self.entity.world.load();
        let world_age = world.get_world_age();
        let pos = self.entity.block_pos.load();
        // `Direction.get2DDataValue() * 90`: south 0, west 90, north 180, east 270, -90 for up and down
        let rotation = match self.get_facing() {
            BlockDirection::South => 0,
            BlockDirection::West => 90,
            BlockDirection::North => 180,
            BlockDirection::East => 270,
            _ => -90,
        };
        for player in world.players.load().iter() {
            data.holder_mut(player.gameprofile.id, &player.gameprofile.name);
            data.tick_frame_marker(&pos, self.entity.entity_id, rotation, world_age);
            if let Some(component) = item.get_data_component::<MapDecorationsImpl>() {
                data.add_component_decorations(component, world_age);
            }
            player.send_map_update(map_id, &mut data);
        }
    }

    /// Vanilla `ItemFrame.removeFramedMap`: the map forgets this frame's marker.
    fn remove_framed_map(&self, item: &ItemStack) {
        use pumpkin_data::data_component_impl::MapIdImpl;
        let Some(map_id) = item.get_data_component::<MapIdImpl>().map(|c| c.id) else {
            return;
        };
        let Some(server) = self.entity.world.load().server.upgrade() else {
            return;
        };
        let Some(map) = server.map_manager.get_map(map_id) else {
            return;
        };
        map.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .removed_from_frame(&self.entity.block_pos.load(), self.entity.entity_id);
    }

    pub fn get_facing(&self) -> BlockDirection {
        BlockDirection::from_index(self.facing.load(Ordering::Relaxed))
            .unwrap_or(Self::DEFAULT_FACING)
    }

    pub fn set_facing(&self, facing: BlockDirection) {
        let index = facing.to_index();
        self.facing.store(index, Ordering::Relaxed);
        self.entity.data.store(i32::from(index), Ordering::Relaxed);
        super::set_hanging_rotation(&self.entity, index);
    }

    pub fn get_item(&self) -> ItemStack {
        self.item_stack
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    pub fn set_item(&self, mut item_stack: ItemStack, update_neighbours: bool) {
        if !item_stack.is_empty() {
            item_stack.item_count = 1;
        }

        let play_sound = !item_stack.is_empty();
        let item_serializer = ItemStackSerializer::from(item_stack.clone());
        *self
            .item_stack
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = item_stack;

        self.entity.set_synced_data(
            pumpkin_data::tracked_data::item_frame::ITEM,
            item_serializer,
        );

        if play_sound {
            self.entity.play_sound(self.get_add_item_sound());
        }

        if update_neighbours {
            let world = self.entity.world.load();
            let pos = self.entity.block_pos.load();
            world.update_neighbors(&pos, None);
        }
    }

    pub fn get_rotation(&self) -> u8 {
        self.rotation.load(Ordering::Relaxed) % 8
    }

    pub fn set_rotation(&self, rotation: u8, update_neighbours: bool) {
        let rot = rotation % 8;
        self.rotation.store(rot, Ordering::Relaxed);

        self.entity
            .set_synced_data(pumpkin_data::tracked_data::item_frame::ROTATION, rot as i32);

        if update_neighbours {
            let world = self.entity.world.load();
            let pos = self.entity.block_pos.load();
            world.update_neighbors(&pos, None);
        }
    }

    pub fn get_drop_chance(&self) -> f32 {
        self.item_drop_chance.load()
    }

    pub fn set_drop_chance(&self, chance: f32) {
        self.item_drop_chance.store(chance);
    }

    pub fn is_fixed(&self) -> bool {
        self.fixed.load(Ordering::Relaxed)
    }

    pub fn set_fixed(&self, fixed: bool) {
        self.fixed.store(fixed, Ordering::Relaxed);
    }

    pub fn is_invisible(&self) -> bool {
        self.invisible.load(Ordering::Relaxed)
    }

    pub fn set_invisible(&self, invisible: bool) {
        self.invisible.store(invisible, Ordering::Relaxed);
        self.entity.set_invisible(invisible);
    }

    pub fn get_frame_item_stack(&self) -> ItemStack {
        if self.is_glow() {
            ItemStack::new(1, &Item::GLOW_ITEM_FRAME)
        } else {
            ItemStack::new(1, &Item::ITEM_FRAME)
        }
    }

    pub fn get_frame_item_stack_with_data(&self) -> ItemStack {
        let mut stack = self.get_frame_item_stack();
        if let Some(custom_name) = self.entity.custom_name.load().as_ref().clone() {
            stack.set_custom_name(custom_name.to_pretty_console());
        }
        stack
    }

    pub fn get_pick_result(&self) -> ItemStack {
        let framed_stack = self.get_item();
        if framed_stack.is_empty() {
            self.get_frame_item_stack_with_data()
        } else {
            framed_stack
        }
    }

    /// The comparator signal this frame produces.
    ///
    /// Vanilla: `getItem().isEmpty() ? 0 : getRotation() % 8 + 1`.
    pub fn get_analog_output(&self) -> u8 {
        if self
            .item_stack
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_empty()
        {
            0
        } else {
            self.rotation.load(Ordering::Relaxed) % 8 + 1
        }
    }

    /// The block it hangs on must still be solid (or a repeater/comparator for wall frames).
    pub(crate) fn survives(&self) -> bool {
        let facing = self.get_facing();
        let world = self.entity.world.load();
        let pos = self.entity.block_pos.load();
        let wall = pos.offset(facing.opposite().to_offset());
        let (block, state) = world.get_block_and_state(&wall);
        (state.is_solid()
            || (facing.is_horizontal()
                && (block == &Block::REPEATER || block == &Block::COMPARATOR)))
            && !super::overlaps_hanging(&self.entity)
    }

    /// Vanilla `Entity.gameEvent(BLOCK_CHANGE, actor)`: at the frame's own position with the actor as the source.
    fn block_change_event(&self, actor: Option<&dyn EntityBase>) {
        self.entity.world.load().emit_game_event_with_context(
            pumpkin_data::game_event::GameEvent::BlockChange.name(),
            self.entity.pos.load(),
            &crate::world::game_event::GameEventContext {
                source_entity: actor,
            },
        );
    }

    pub fn drop_item(&self, caused_by: Option<&dyn EntityBase>, with_frame: bool) {
        if self.is_fixed() {
            return;
        }

        let item_stack = self.get_item();
        *self
            .item_stack
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = ItemStack::EMPTY.clone();
        let item_serializer = ItemStackSerializer::from(ItemStack::EMPTY.clone());
        self.entity.set_synced_data(
            pumpkin_data::tracked_data::item_frame::ITEM,
            item_serializer,
        );
        if !item_stack.is_empty() {
            // vanilla `setItem` -> `updateNeighbourForOutputSignal` (comparators)
            let world = self.entity.world.load();
            world.update_neighbors(&self.entity.block_pos.load(), None);
        }

        // vanilla `ItemFrame.dropItem`: nothing is dropped without `entity_drops`
        if !self
            .entity
            .world
            .load()
            .level_info
            .load()
            .game_rules
            .entity_drops
        {
            if caused_by.is_none() {
                self.remove_framed_map(&item_stack);
            }
            return;
        }

        let is_creative_player = caused_by.is_some_and(|s| {
            s.cast_any()
                .downcast_ref::<Player>()
                .is_some_and(Player::is_creative)
        });

        if is_creative_player {
            self.remove_framed_map(&item_stack);
            return;
        }

        // vanilla `HangingEntity.spawnAtLocation`: the item entity starts 0.15 in front of the frame (no `popResource`
        // offsets), 26.4 lowers it by 0.25 under a ceiling frame; the drop chance is drawn from the level random
        let y_item_offset = if self.get_facing() == BlockDirection::Down {
            -0.25
        } else {
            0.0
        };
        if with_frame {
            super::spawn_hanging_drop_with_offset(
                &self.entity,
                self.get_facing(),
                self.get_frame_item_stack_with_data(),
                y_item_offset,
            );
        }

        if !item_stack.is_empty() {
            self.remove_framed_map(&item_stack);
            let drop_chance = self.item_drop_chance.load();
            if self.entity.world.load().random_float() < drop_chance {
                super::spawn_hanging_drop_with_offset(
                    &self.entity,
                    self.get_facing(),
                    item_stack,
                    y_item_offset,
                );
            }
        }
    }
}

impl EntityBase for ItemFrameEntity {
    fn write_custom_nbt(&self, nbt: &mut NbtCompound) {
        let item = self
            .item_stack
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !item.is_empty() {
            let mut item_compound = NbtCompound::new();
            item.write_item_stack(&mut item_compound);
            nbt.put_compound("Item", item_compound);
        }
        nbt.put_float("ItemDropChance", self.item_drop_chance.load());
        nbt.put_byte("ItemRotation", self.rotation.load(Ordering::Relaxed) as i8);
        nbt.put_byte("Facing", self.facing.load(Ordering::Relaxed) as i8);
        nbt.put_bool("Invisible", self.invisible.load(Ordering::Relaxed));
        nbt.put_bool("Fixed", self.fixed.load(Ordering::Relaxed));
        // vanilla `HangingEntity` saves its block position; a vanilla server cannot load a frame without it
        let pos = self.entity.block_pos.load();
        nbt.put(
            "block_pos",
            pumpkin_nbt::tag::NbtTag::IntArray(vec![pos.0.x, pos.0.y, pos.0.z]),
        );
    }

    fn kill(&self, caller: &dyn EntityBase) {
        // vanilla `BlockAttachedEntity.kill` -> `ItemFrame.onKilled`
        self.remove_framed_map(&self.get_item());
        self.entity.remove();
        self.entity.world.load().emit_game_event_with_context(
            pumpkin_data::game_event::GameEvent::EntityDie.name(),
            self.entity.pos.load(),
            &crate::world::game_event::GameEventContext {
                source_entity: Some(caller),
            },
        );
    }

    fn read_custom_nbt(&self, nbt: &NbtCompound) {
        // vanilla `readAdditionalSaveData`: a different item replacing a framed map drops its marker
        let old = self.get_item();
        let new = nbt
            .get_compound("Item")
            .and_then(ItemStack::read_item_stack);
        if !old.is_empty()
            && !new
                .as_ref()
                .is_some_and(|n| n.are_items_and_components_equal(&old))
        {
            self.remove_framed_map(&old);
        }
        if let Some(mut stack) = new {
            // Vanilla `ItemFrame.setItem` keeps a single item whatever the saved count.
            if !stack.is_empty() {
                stack.item_count = 1;
            }
            *self
                .item_stack
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = stack;
        }
        self.rotation.store(
            (nbt.get_byte("ItemRotation").unwrap_or(0) as u8) % 8,
            Ordering::Relaxed,
        );
        let facing = nbt.get_byte("Facing").unwrap_or(0) as u8 % 6;
        self.facing.store(facing, Ordering::Relaxed);
        // The spawn packet's data field carries the frame's direction.
        self.entity.data.store(i32::from(facing), Ordering::Relaxed);
        // vanilla `HangingEntity.readAdditionalSaveData`: the saved `block_pos` is the block the entity hangs on (the position
        // is derived from it)
        if let Some(&[x, y, z]) = nbt.get_int_array("block_pos") {
            self.entity
                .block_pos
                .store(pumpkin_util::math::position::BlockPos::new(x, y, z));
        }
        self.recalculate_hanging_position();
        self.item_drop_chance
            .store(nbt.get_float("ItemDropChance").unwrap_or(1.0));
        self.set_invisible(nbt.get_bool("Invisible").unwrap_or(false));
        self.fixed
            .store(nbt.get_bool("Fixed").unwrap_or(false), Ordering::Relaxed);
    }

    fn recalculate_hanging_position(&self) {
        let facing = self.facing.load(Ordering::Relaxed);
        // vanilla `HangingEntity.recalculateBoundingBox`: the frame sits 1/32 of a block off the wall it hangs on, and its
        // pitch is +-90 on the vertical axes (`Direction` indices: 0 down, 1 up, 2..5 horizontal)
        {
            let cell = self.entity.block_pos.load();
            let (nx, ny, nz) = match facing {
                0 => (0.0, -1.0, 0.0),
                1 => (0.0, 1.0, 0.0),
                2 => (0.0, 0.0, -1.0),
                3 => (0.0, 0.0, 1.0),
                4 => (-1.0, 0.0, 0.0),
                _ => (1.0, 0.0, 0.0),
            };
            self.entity.set_pos(Vector3::new(
                f64::from(cell.0.x) + 0.5 - nx * 0.46875,
                f64::from(cell.0.y) + 0.5 - ny * 0.46875,
                f64::from(cell.0.z) + 0.5 - nz * 0.46875,
            ));
            super::set_hanging_rotation(&self.entity, facing);
        }
    }

    fn get_entity(&self) -> &Entity {
        &self.entity
    }

    fn get_living_entity(&self) -> Option<&LivingEntity> {
        None
    }

    fn init_data_tracker(&self) {
        let item_serializer = ItemStackSerializer::from(
            self.item_stack
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone(),
        );
        let rotation = self.get_rotation() as i32;

        // Vanilla defines the item (empty) and the rotation (0) with these defaults, so values still at the default
        // are not sent as a dirty change after the spawn (debug19).
        let has_item = !self
            .item_stack
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_empty();
        if has_item {
            self.entity.set_synced_data(
                pumpkin_data::tracked_data::item_frame::ITEM,
                item_serializer,
            );
        }
        if rotation != 0 {
            self.entity
                .set_synced_data(pumpkin_data::tracked_data::item_frame::ROTATION, rotation);
        }
    }

    fn send_java_spawn_packet(&self, client: &crate::net::java::JavaClient) {
        let mut spawn_packet = self.entity.create_spawn_packet();
        // Vanilla `HangingEntity.getAddEntityPacket` sends the frame's block position (lower corner), not its
        // offset-from-the-wall position.
        let block_pos = self.entity.block_pos.load();
        spawn_packet.position = Vector3::new(
            f64::from(block_pos.0.x),
            f64::from(block_pos.0.y),
            f64::from(block_pos.0.z),
        );
        if let Ok(data) = client.serialize_packet(&spawn_packet) {
            client.try_enqueue_packet(data);
        }

        let ver = client.wire_version();
        let item = self
            .item_stack
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let rotation = self.get_rotation() as i32;

        // Vanilla only sends entity data that differs from the default (empty item, rotation 0).
        let mut data = Vec::new();
        let mut ok = true;
        if !item.is_empty() {
            let meta_item = Metadata::new(
                pumpkin_data::tracked_data::item_frame::ITEM,
                ItemStackSerializer::from(item),
            );
            ok &= meta_item.write(&mut data, &ver).is_ok();
        }
        if rotation != 0 {
            let meta_rot =
                Metadata::new(pumpkin_data::tracked_data::item_frame::ROTATION, rotation);
            ok &= meta_rot.write(&mut data, &ver).is_ok();
        }

        if ok && !data.is_empty() {
            data.push(255);
            let meta_packet = CSetEntityMetadata::new(self.entity.entity_id.into(), data.into());
            if let Ok(meta_data) = client.serialize_packet(&meta_packet) {
                client.try_enqueue_packet(meta_data);
            }
        }
    }

    fn interact(&self, player: &Arc<Player>, item_stack: &mut ItemStack) -> bool {
        if self.is_fixed() {
            return false;
        }

        let frame_has_item = !self.get_item().is_empty();
        let has_held_item = !item_stack.is_empty();

        if frame_has_item {
            let new_rot = self.get_rotation() + 1;
            self.set_rotation(new_rot, true);
            self.entity.play_sound(self.get_rotate_item_sound());
            self.block_change_event(Some(player.as_ref()));
            true
        } else if has_held_item && !self.entity.removed.load(Ordering::Relaxed) {
            let mut new_stack = item_stack.clone();
            new_stack.item_count = 1;
            self.set_item(new_stack, true);
            self.block_change_event(Some(player.as_ref()));

            if !player.is_creative() {
                item_stack.decrement(1);
            }
            true
        } else {
            false
        }
    }

    fn damage_with_context(
        &self,
        _caller: &dyn EntityBase,
        _amount: f32,
        damage_type: DamageType,
        _position: Option<Vector3<f64>>,
        source: Option<&dyn EntityBase>,
        _cause: Option<&dyn EntityBase>,
    ) -> bool {
        let fixed = self.is_fixed();
        let is_creative_player = source.is_some_and(|s| {
            s.cast_any()
                .downcast_ref::<Player>()
                .is_some_and(Player::is_creative)
        });
        let bypasses_invuln =
            damage_type == DamageType::OUT_OF_WORLD || damage_type == DamageType::GENERIC_KILL;

        if fixed {
            if !bypasses_invuln && !is_creative_player {
                return false;
            }
            // vanilla `kill` -> `onKilled` before the drops
            self.remove_framed_map(&self.get_item());
            self.drop_item(source, true);
            self.block_change_event(source);
            self.entity.remove();
            return true;
        }

        let has_item = !self.get_item().is_empty();
        let is_explosion =
            damage_type == DamageType::EXPLOSION || damage_type == DamageType::PLAYER_EXPLOSION;

        if !is_explosion && has_item {
            self.drop_item(source, false);
            self.block_change_event(source);
            self.entity.play_sound(self.get_remove_item_sound());
        } else {
            self.remove_framed_map(&self.get_item());
            self.drop_item(source, true);
            self.entity.play_sound(self.get_break_sound());
            self.block_change_event(source);
            self.entity.remove();
        }
        true
    }

    fn tick(&self, caller: &dyn EntityBase, server: &Server) {
        // vanilla `HangingEntity.tick` does not run `baseTick`, so a saved portal cooldown stays as it is
        let portal_cooldown = self
            .entity
            .portal_cooldown
            .load(std::sync::atomic::Ordering::Relaxed);
        self.entity.tick(caller, server);
        self.entity
            .portal_cooldown
            .store(portal_cooldown, std::sync::atomic::Ordering::Relaxed);
        // Vanilla `HangingEntity.tick`: re-check support on every 101st tick.
        if self.check.due() && self.entity.is_alive() && !self.survives() {
            self.drop_item(None, true);
            self.entity.remove();
        }
    }

    fn cast_any(&self) -> &dyn std::any::Any {
        self
    }
}
