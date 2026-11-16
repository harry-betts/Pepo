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
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LockCode(Option<Value>);

impl LockCode {
    pub const NO_LOCK: Self = Self(None);

    /// Decodes a lock predicate (`LockCode.CODEC`). A predicate the codec rejects yields `NO_LOCK`
    /// (`LockCode.fromTag` uses `orElse(NO_LOCK)`), and so does an empty predicate (`equals(NO_LOCK)`).
    #[must_use]
    pub fn from_predicate(predicate: &Value) -> Self {
        let Some(object) = predicate.as_object() else {
            return Self::NO_LOCK;
        };
        if !crate::world::loot::item_predicate_is_valid(predicate) {
            return Self::NO_LOCK;
        }
        // The codec ignores unknown fields, so a predicate without a known field equals `NO_LOCK`.
        let known: serde_json::Map<String, Value> = object
            .iter()
            .filter(|(key, _)| matches!(key.as_str(), "items" | "count" | "components" | "predicates"))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        if known.is_empty() {
            return Self::NO_LOCK;
        }
        Self(Some(Value::Object(known)))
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
            && let NbtTag::Compound(compound) = pumpkin_protocol::ser::json_to_nbt_tag(predicate)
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
            &TextComponent::translate(
                pumpkin_data::translation::java::CONTAINER_ISLOCKED,
                [name],
            ),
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

/// Lock plus the deferred loot table of a container block entity.
pub struct ContainerMeta {
    pub lock: LockCode,
    loot_table: Mutex<Option<String>>,
    loot_table_seed: AtomicI64,
}

impl Default for ContainerMeta {
    fn default() -> Self {
        Self {
            lock: LockCode::NO_LOCK,
            loot_table: Mutex::new(None),
            loot_table_seed: AtomicI64::new(0),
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
            },
            pending,
        )
    }

    /// `trySaveLootTable` / `addToTag`: writes the lock and, when loot is pending, the loot table and seed.
    /// Returns `true` when the loot table was written (the items are then not saved).
    pub fn write_nbt(&self, nbt: &mut NbtCompound) -> bool {
        self.lock.write_nbt(nbt);
        let table = self.loot_table.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(key) = table.as_ref() {
            nbt.put_string("LootTable", key.clone());
            let seed = self.loot_table_seed.load(Ordering::Relaxed);
            if seed != 0 {
                nbt.put_long("LootTableSeed", seed);
            }
            true
        } else {
            false
        }
    }

    pub fn set_loot_table(&self, key: Option<String>, seed: i64) {
        *self.loot_table.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = key;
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

/// `RandomizableContainer.unpackLootTable(player)`: generates the pending loot of a block entity into its
/// inventory (loot origin is the block centre, luck is the opener's `LUCK`), fires the loot advancement trigger
/// and clears the table. Does nothing when no loot table is pending.
pub fn unpack_loot_table(
    player: Option<&Player>,
    world: &crate::world::World,
    position: &pumpkin_util::math::position::BlockPos,
    entity: &std::sync::Arc<dyn crate::block::entities::BlockEntity>,
) {
    use crate::world::loot::{LootContextParameters, LootTableHandle, fill_chest_inventory_handle};
    let Some((key, seed)) = entity.take_loot_table() else {
        return;
    };
    let Some(table) = pumpkin_data::loot_table::get_loot_table(&key) else {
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
    let origin = position.to_f64();
    fill_chest_inventory_handle(
        &inventory,
        &LootTableHandle::Static(table),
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

/// Vanilla `createMenu` gate of `RandomizableContainerBlockEntity` for the single-block containers (barrel,
/// shulker box, hopper, dispenser, dropper, furnaces, ...): the lock must accept the player, a spectator may not
/// open a container with pending loot, and the loot is generated before the menu is created. Returns `false` when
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
        let center = position.to_f64();
        LockCode::send_locked_notifications(
            player,
            Vector3::new(center.x + 0.5, center.y + 0.5, center.z + 0.5),
            name,
        );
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

/// Vanilla `RandomizableContainerBlockEntity.getItem / removeItem / isEmpty / ...` call `unpackLootTable(null)`, so any
/// non-player access (comparator read, hopper, dropper, dispenser) generates the pending loot (luck 0, no
/// advancement). Pumpkin block entities have no world handle, so the access sites call this explicitly.
pub fn unpack_loot_table_for_access(
    world: &crate::world::World,
    position: &pumpkin_util::math::position::BlockPos,
    entity: &std::sync::Arc<dyn crate::block::entities::BlockEntity>,
) {
    if entity.has_loot_table() {
        unpack_loot_table(None, world, position, entity);
    }
}
