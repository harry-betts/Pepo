//! Vanilla `BaseContainerBlockEntity` / `RandomizableContainerBlockEntity` metadata shared by container block
//! entities: the `lock` item predicate (`LockCode`) and the deferred `LootTable` / `LootTableSeed` pair.

use std::sync::Mutex;
use std::sync::atomic::{AtomicI64, Ordering};

use pumpkin_data::item_stack::ItemStack;
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_nbt::tag::NbtTag;
use pumpkin_util::math::vector3::Vector3;
use pumpkin_util::text::TextComponent;
use serde_json::Value;

use crate::entity::player::Player;

/// Vanilla `LockCode`: an `ItemPredicate` the player's main-hand stack has to match. `NO_LOCK` (an empty
/// predicate) matches everything and is not written back.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LockCode(Option<Value>);

impl LockCode {
    pub const NO_LOCK: Self = Self(None);

    /// Decodes a lock predicate (`LockCode.CODEC`). Anything that is not a compound is rejected (`LockCode.fromTag`
    /// uses `orElse(NO_LOCK)`). Within a compound the codec is lenient per field: an invalid or unknown field is
    /// dropped, so a predicate such as `{count: "x"}` decodes to an empty predicate that matches everything but is
    /// still a lock object (it is written back as `lock:{}`, `isLocked` is true).
    #[must_use]
    pub fn from_predicate(predicate: &Value) -> Self {
        let Some(object) = predicate.as_object() else {
            return Self::NO_LOCK;
        };
        let mut known = serde_json::Map::new();
        for key in ["items", "count", "components", "predicates"] {
            let Some(value) = object.get(key) else {
                continue;
            };
            let mut single = serde_json::Map::new();
            single.insert(key.to_string(), value.clone());
            if !crate::world::loot::item_predicate_is_valid(&Value::Object(single)) {
                continue;
            }
            known.insert(key.to_string(), Self::normalise(key, value));
        }
        Self(Some(Value::Object(known)))
    }

    /// The canonical encoding of a decoded field (what vanilla writes back).
    fn normalise(key: &str, value: &Value) -> Value {
        let id = |v: &Value| {
            v.as_str().map_or_else(
                || v.clone(),
                |s| {
                    if s.contains(':') {
                        Value::String(s.to_string())
                    } else {
                        Value::String(format!("minecraft:{s}"))
                    }
                },
            )
        };
        match key {
            "items" => match value {
                Value::Array(list) if list.len() == 1 => id(&list[0]),
                Value::Array(list) => Value::Array(list.iter().map(id).collect()),
                other if other.as_str().is_some_and(|s| s.starts_with('#')) => other.clone(),
                other => id(other),
            },
            "count" => match value {
                Value::Object(bounds) => Value::Object(
                    bounds
                        .iter()
                        .filter(|(k, _)| k.as_str() == "min" || k.as_str() == "max")
                        .map(|(k, v)| (k.clone(), v.clone()))
                        .collect(),
                ),
                other => other.clone(),
            },
            _ => value.clone(),
        }
    }

    /// `true` when the decoded predicate has no field (equal to vanilla's `NO_LOCK` by value).
    #[must_use]
    pub fn is_empty_predicate(&self) -> bool {
        self.0
            .as_ref()
            .is_none_or(|v| v.as_object().is_none_or(serde_json::Map::is_empty))
    }

    /// `LockCode.fromTag`: reads the `lock` compound of a block entity tag.
    #[must_use]
    pub fn from_nbt(nbt: &NbtCompound) -> Self {
        match nbt.get("lock") {
            Some(tag @ NbtTag::Compound(_)) => {
                Self::from_predicate(&pumpkin_protocol::ser::nbt_tag_to_json_ext(tag, true))
            }
            _ => Self::NO_LOCK,
        }
    }

    /// `LockCode.addToTag`.
    pub fn write_nbt(&self, nbt: &mut NbtCompound) {
        if let Some(predicate) = &self.0
            && let NbtTag::Compound(compound) = json_to_nbt(predicate)
        {
            nbt.put_compound("lock", compound);
        }
    }

    #[must_use]
    pub const fn is_locked(&self) -> bool {
        self.0.is_some()
    }

    /// `LockCode.unlocksWith`.
    #[must_use]
    pub fn unlocks_with(&self, stack: &ItemStack) -> bool {
        self.0
            .as_ref()
            .is_none_or(|predicate| crate::world::loot::item_predicate_matches(stack, predicate))
    }

    /// `LockCode.canUnlock`: spectators always can, everyone else needs the key in the main hand.
    #[must_use]
    pub fn can_unlock(&self, player: &Player) -> bool {
        if !self.is_locked() {
            return true;
        }
        if player.gamemode.load() == pumpkin_util::GameMode::Spectator {
            return true;
        }
        self.unlocks_with(&player.inventory().held_item())
    }

    /// `BaseContainerBlockEntity.sendChestLockedNotifications`: overlay message plus the locked sound.
    pub fn send_locked_notifications(player: &Player, center: Vector3<f64>, name: TextComponent) {
        player.send_system_message_raw(
            &TextComponent::translate(pumpkin_data::translation::java::CONTAINER_ISLOCKED, [name]),
            true,
        );
        player.world().play_sound_fine(
            pumpkin_data::sound::Sound::BlockChestLocked,
            pumpkin_data::sound::SoundCategory::Blocks,
            &center,
            1.0,
            1.0,
        );
    }
}

/// JSON to NBT with integers as `Int` (`Long` when too large), as the codec output of a decoded predicate.
fn json_to_nbt(value: &Value) -> NbtTag {
    match value {
        Value::Null => NbtTag::End,
        Value::Bool(b) => NbtTag::Byte(i8::from(*b)),
        Value::Number(n) => n.as_i64().map_or_else(
            || NbtTag::Double(n.as_f64().unwrap_or(0.0)),
            |i| i32::try_from(i).map_or(NbtTag::Long(i), NbtTag::Int),
        ),
        Value::String(s) => NbtTag::String(s.clone().into()),
        Value::Array(list) => NbtTag::List(list.iter().map(json_to_nbt).collect()),
        Value::Object(map) => {
            let mut compound = NbtCompound::new();
            for (k, v) in map {
                compound.put(k, json_to_nbt(v));
            }
            NbtTag::Compound(compound)
        }
    }
}

/// Lock plus the deferred loot table of a container block entity.
pub struct ContainerMeta {
    pub lock: LockCode,
    loot_table: Mutex<Option<String>>,
    loot_table_seed: AtomicI64,
    /// Raw `CustomName` tag (vanilla `BaseContainerBlockEntity.name`), kept so it survives save/load.
    custom_name: Mutex<Option<NbtTag>>,
}

impl Default for ContainerMeta {
    fn default() -> Self {
        Self {
            lock: LockCode::NO_LOCK,
            loot_table: Mutex::new(None),
            loot_table_seed: AtomicI64::new(0),
            custom_name: Mutex::new(None),
        }
    }
}

impl ContainerMeta {
    /// `RandomizableContainer.tryLoadLootTable` plus `LockCode.fromTag`. Returns the metadata and whether a
    /// loot table is pending (then the saved items must be ignored).
    #[must_use]
    pub fn from_nbt(nbt: &NbtCompound) -> (Self, bool) {
        let table = nbt.get_string("LootTable").map(ToString::to_string);
        let pending = table.is_some();
        (
            Self {
                lock: LockCode::from_nbt(nbt),
                loot_table: Mutex::new(table),
                loot_table_seed: AtomicI64::new(nbt.get_long("LootTableSeed").unwrap_or(0)),
                custom_name: Mutex::new(nbt.get("CustomName").cloned()),
            },
            pending,
        )
    }

    /// `trySaveLootTable` / `addToTag`: writes the lock and, when loot is pending, the loot table and seed.
    /// Returns `true` when the loot table was written (the items are then not saved).
    pub fn write_nbt(&self, nbt: &mut NbtCompound) -> bool {
        self.lock.write_nbt(nbt);
        if let Some(name) = self.custom_name() {
            nbt.put("CustomName", name);
        }
        let table = self
            .loot_table
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        table.as_ref().is_some_and(|key| {
            nbt.put_string("LootTable", key.clone());
            let seed = self.loot_table_seed.load(Ordering::Relaxed);
            if seed != 0 {
                nbt.put_long("LootTableSeed", seed);
            }
            true
        })
    }

    /// The raw `CustomName` tag (vanilla `BaseContainerBlockEntity.name`).
    #[must_use]
    pub fn custom_name(&self) -> Option<NbtTag> {
        self.custom_name
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// `applyImplicitComponents`: `setCustomName(components.get(CUSTOM_NAME))`, the name tag of the placed item's component.
    pub fn set_custom_name(&self, name: Option<NbtTag>) {
        *self
            .custom_name
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = name;
    }

    /// The pending loot table and its seed without taking it.
    #[must_use]
    pub fn pending_loot(&self) -> Option<(String, i64)> {
        self.loot_table
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
            .map(|key| (key, self.loot_table_seed.load(Ordering::Relaxed)))
    }

    /// Vanilla `BaseContainerBlockEntity.collectImplicitComponents`: the custom name and the pending loot table (or,
    /// without one, the contents) of the block entity.
    pub fn collect_components(
        &self,
        stack: &mut pumpkin_data::item_stack::ItemStack,
        items: &[pumpkin_data::item_stack::ItemStack],
    ) {
        if let Some(name) = self.custom_name()
            && let Some(component) =
                pumpkin_data::data_component_impl::CustomNameImpl::read_data(&name)
        {
            stack.set_data_component(component);
        }
        if let Some((loot_table, seed)) = self.pending_loot() {
            stack.set_data_component(pumpkin_data::data_component_impl::ContainerLootImpl {
                loot_table,
                seed,
            });
            return;
        }
        let contents: Vec<(u8, pumpkin_data::item_stack::ItemStack)> = items
            .iter()
            .enumerate()
            .filter(|(_, item)| !item.is_empty())
            .map(|(slot, item)| (slot as u8, item.clone()))
            .collect();
        if !contents.is_empty() {
            stack.set_data_component(pumpkin_data::data_component_impl::ContainerImpl {
                items: contents,
            });
        }
    }

    pub fn set_loot_table(&self, key: Option<String>, seed: i64) {
        *self
            .loot_table
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = key;
        self.loot_table_seed.store(seed, Ordering::Relaxed);
    }

    #[must_use]
    pub fn has_loot_table(&self) -> bool {
        self.loot_table
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_some()
    }

    pub fn take_loot_table(&self) -> Option<(String, i64)> {
        self.loot_table
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
            .map(|key| (key, self.loot_table_seed.load(Ordering::Relaxed)))
    }
}

/// `RandomizableContainer.unpackLootTable(player)`.
///
/// Generates the pending loot of a block entity into its inventory (loot origin is the block centre, luck is the opener's `LUCK`), fires the loot advancement trigger and clears the table.
///
/// Does nothing when no loot table is pending.
pub fn unpack_loot_table(
    player: Option<&Player>,
    world: &crate::world::World,
    position: &pumpkin_util::math::position::BlockPos,
    entity: &std::sync::Arc<dyn crate::block::entities::BlockEntity>,
) {
    use crate::world::loot::{LootContextParameters, fill_chest_inventory_handle};
    let Some((key, seed)) = entity.take_loot_table() else {
        return;
    };
    let Some(table) = world.get_loot_table(&key) else {
        return;
    };
    let Some(inventory) = entity.clone().get_inventory() else {
        return;
    };
    if let Some(player) = player {
        player.trigger_advancement(
            crate::entity::player::advancement::trigger::AdvancementTrigger::PlayerGeneratesContainerLoot {
                loot_table_id: key,
            },
        );
    }
    let origin = position.0.to_f64();
    fill_chest_inventory_handle(
        &inventory,
        &table,
        seed,
        &LootContextParameters {
            world: Some(world),
            position: Some(Vector3::new(origin.x + 0.5, origin.y + 0.5, origin.z + 0.5)),
            this_entity: player.map(|player| player as &dyn crate::entity::EntityBase),
            luck: player.map_or(0.0, |player| {
                player
                    .living_entity
                    .get_attribute_value(&pumpkin_data::attributes::Attributes::LUCK)
                    as f32
            }),
            ..Default::default()
        },
    );
    inventory.mark_dirty();
}

/// Vanilla `createMenu` gate of `RandomizableContainerBlockEntity` for the single-block containers (barrel, shulker box, hopper, dispenser, dropper, furnaces, ...).
///
/// The lock must accept the player, a spectator may not open a container with pending loot, and the loot is generated before the menu is created.
///
/// Returns `false` when
/// the menu must not open (the locked notification has been sent).
pub fn can_open_container_block(
    player: &Player,
    world: &std::sync::Arc<crate::world::World>,
    position: &pumpkin_util::math::position::BlockPos,
    name: TextComponent,
) -> bool {
    let Some(entity) = world.get_block_entity(position) else {
        return true;
    };
    if !entity.container_lock().can_unlock(player) {
        LockCode::send_locked_notifications(player, position.to_centered_f64(), name);
        return false;
    }
    if entity.has_loot_table() {
        if player.gamemode.load() == pumpkin_util::GameMode::Spectator {
            return false;
        }
        unpack_loot_table(Some(player), world, position, &entity);
    }
    true
}

/// Vanilla `RandomizableContainerBlockEntity.getItem / removeItem / isEmpty / ...` call `unpackLootTable(null)`.
///
/// So any non-player access (comparator read, hopper, dropper, dispenser) generates the pending loot (luck 0, no advancement).
///
/// Pumpkin block entities have no world handle, so the access sites call this explicitly.
pub fn unpack_loot_table_for_access(
    world: &crate::world::World,
    position: &pumpkin_util::math::position::BlockPos,
    entity: &std::sync::Arc<dyn crate::block::entities::BlockEntity>,
) {
    if entity.has_loot_table() {
        unpack_loot_table(None, world, position, entity);
    }
}
