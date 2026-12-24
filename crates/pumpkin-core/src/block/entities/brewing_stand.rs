use std::any::Any;
use std::sync::{
    Arc, Mutex as StdMutex, RwLock,
    atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering},
};

use crate::block::container_meta::LockCode;
use crate::block::entities::PropertyDelegate;
use pumpkin_data::data_component_impl::{BrewingFuelImpl, PotionContentsImpl};
use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::potion::Potion;
use pumpkin_data::world::WorldEvent;
use pumpkin_inventory::{Inventory, sync_read_items_from_nbt, sync_write_items_to_nbt};
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_nbt::tag::NbtTag;
use pumpkin_protocol::codec::recipe::DynamicRecipe;
use pumpkin_util::math::position::BlockPos;

pub struct BrewingStandBlockEntity {
    pub position: BlockPos,
    pub items: RwLock<[ItemStack; Self::INVENTORY_SIZE]>,
    pub dirty: AtomicBool,
    pub comparator_dirty: AtomicBool,
    pub brew_time: AtomicI32,
    pub total_brew_time: AtomicI32,
    pub fuel: AtomicI32,
    pub total_fuel: AtomicI32,
    /// `f32` bits of vanilla's `speedMultiplier`.
    pub speed_multiplier: AtomicU32,
    pub last_potion_count: StdMutex<Option<[bool; 3]>>,
    /// Vanilla `BaseContainerBlockEntity.lockKey`.
    pub lock: LockCode,
    /// Raw `CustomName` and `components` tags (vanilla `BaseContainerBlockEntity` / `BlockEntity`), kept so they survive save/load.
    custom_name: StdMutex<Option<NbtTag>>,
    components: StdMutex<Option<NbtCompound>>,
    pub ingredient_item: StdMutex<Option<&'static pumpkin_data::item::Item>>,
}

/// The result of one brewing recipe (vanilla `BrewingRecipe.assemble`): a fresh stack holding only `potion_contents`.
struct BrewOutput {
    item: &'static Item,
    potion: Option<i32>,
}

impl BrewOutput {
    fn assemble(&self) -> ItemStack {
        let mut stack = ItemStack::new(1, self.item);
        stack.set_data_component(PotionContentsImpl {
            potion_id: self.potion,
            custom_color: None,
            custom_effects: Vec::new(),
            custom_name: None,
        });
        stack
    }
}

impl BrewingStandBlockEntity {
    fn write_brew_state(&self, nbt: &mut NbtCompound) {
        nbt.put_int("BrewTime", self.brew_time.load(Ordering::Relaxed));
        nbt.put_int(
            "total_brew_time",
            self.total_brew_time.load(Ordering::Relaxed),
        );
        nbt.put_int("Fuel", self.fuel.load(Ordering::Relaxed));
        nbt.put_int("total_fuel", self.total_fuel.load(Ordering::Relaxed));
        nbt.put_float("speed_multiplier", self.speed_multiplier());
    }

    pub const INVENTORY_SIZE: usize = 5; // 3 potion slots + 1 ingredient + 1 fuel
    pub const ID: &'static str = "minecraft:brewing_stand";
    const INGREDIENT_SLOT: usize = 3;
    const FUEL_SLOT: usize = 4;
    const DEFAULT_BREW_TIME: i32 = 400;
    const DEFAULT_FUEL_USES: i32 = 20;

    #[must_use]
    pub fn new(position: BlockPos) -> Self {
        use std::array::from_fn;
        Self {
            position,
            items: RwLock::new(from_fn(|_| ItemStack::EMPTY.clone())),
            dirty: AtomicBool::new(false),
            comparator_dirty: AtomicBool::new(false),
            brew_time: AtomicI32::new(0),
            total_brew_time: AtomicI32::new(0),
            fuel: AtomicI32::new(0),
            total_fuel: AtomicI32::new(0),
            speed_multiplier: AtomicU32::new(1.0f32.to_bits()),
            last_potion_count: StdMutex::new(None),
            lock: LockCode::NO_LOCK,
            custom_name: StdMutex::new(None),
            components: StdMutex::new(None),
            ingredient_item: StdMutex::new(None),
        }
    }

    fn speed_multiplier(&self) -> f32 {
        f32::from_bits(self.speed_multiplier.load(Ordering::Relaxed))
    }

    /// Vanilla `setChanged` only persists the entity, comparators react to slot changes instead.
    fn mark_timer_dirty(&self) {
        self.dirty.store(true, Ordering::Relaxed);
    }

    /// Vanilla `ItemStack.is(this.ingredient)` for the remembered ingredient item.
    fn ingredient_matches(&self, ingredient: &ItemStack) -> bool {
        self.ingredient_item
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_some_and(|stored| !ingredient.is_empty() && ingredient.get_item().id == stored.id)
    }

    /// Vanilla `RecipeManager.getRecipeFor(BrewingInput(input, reagent))`: the built-in 26.3 recipes first, then data pack ones.
    fn find_recipe(
        world: &Arc<crate::world::World>,
        input: &ItemStack,
        reagent: &ItemStack,
    ) -> Option<BrewOutput> {
        if input.is_empty() || reagent.is_empty() {
            return None;
        }
        let potion_id = input
            .get_data_component::<PotionContentsImpl>()
            .and_then(|pc| pc.potion_id);
        for recipe in pumpkin_inventory::brewing::recipes::built_in_recipes() {
            if input.get_item().id == recipe.from_item().id
                && reagent.get_item().id == recipe.ingredient().id
                && potion_id == Some(recipe.from_potion().id as i32)
            {
                return Some(BrewOutput {
                    item: recipe.to_item(),
                    potion: Some(recipe.to_potion().id as i32),
                });
            }
        }
        // Data pack recipes
        let server = world.server.upgrade()?;
        let input_key = format!("minecraft:{}", input.get_item().registry_key);
        let reagent_key = format!("minecraft:{}", reagent.get_item().registry_key);
        for dyn_recipe in &server.recipe_manager.get_dynamic_recipes_internal() {
            let DynamicRecipe::Brewing(r) = dyn_recipe else {
                continue;
            };
            if r.input_item != input_key || r.reagent != reagent_key {
                continue;
            }
            if let Some(required) = &r.input_potion {
                let current = potion_id
                    .and_then(|id| Potion::from_id(id as u8))
                    .map(|p| format!("minecraft:{}", p.name));
                if current.as_deref() != Some(required.as_str()) {
                    continue;
                }
            }
            let Some(item) = Item::from_registry_key(
                r.output_item
                    .strip_prefix("minecraft:")
                    .unwrap_or(&r.output_item),
            ) else {
                continue;
            };
            let potion = r.output_potion.as_ref().and_then(|name| {
                Potion::from_name(name.strip_prefix("minecraft:").unwrap_or(name))
                    .map(|p| p.id as i32)
            });
            return Some(BrewOutput { item, potion });
        }
        None
    }

    /// Vanilla `isBrewable`: some potion slot has a recipe with the ingredient.
    fn is_brewable(&self, world: &Arc<crate::world::World>) -> bool {
        let Ok(items) = self.items.read() else {
            return false;
        };
        let reagent = &items[Self::INGREDIENT_SLOT];
        if reagent.is_empty() {
            return false;
        }
        items[..Self::INGREDIENT_SLOT]
            .iter()
            .any(|slot| Self::find_recipe(world, slot, reagent).is_some())
    }

    /// Vanilla `doBrew`: every slot with a recipe is replaced by the recipe output, then one ingredient is used up.
    fn do_brew(&self, world: &Arc<crate::world::World>) {
        // Fire BrewEvent before mutating items
        if let Some(server) = world.server.upgrade() {
            let mut brew_event = crate::plugin::api::events::inventory::brew::BrewEvent::new(
                self.position,
                self.fuel.load(Ordering::Relaxed) as u8,
            );
            server
                .plugin_manager
                .fire_blocking(&server, &mut brew_event);
            if brew_event.cancelled {
                return;
            }
        }

        let mut dropped = None;
        {
            let Ok(mut items) = self.items.write() else {
                return;
            };
            let reagent = items[Self::INGREDIENT_SLOT].clone();
            for slot in &mut items[..Self::INGREDIENT_SLOT] {
                if let Some(output) = Self::find_recipe(world, slot, &reagent) {
                    *slot = output.assemble();
                }
            }
            let remainder = reagent.item.crafting_remainder;
            let slot = &mut items[Self::INGREDIENT_SLOT];
            slot.decrement(1);
            if let Some(remainder) = remainder {
                let remainder = ItemStack::new(1, remainder);
                if slot.is_empty() {
                    *slot = remainder;
                } else {
                    dropped = Some(remainder);
                }
            }
        }
        if let Some(stack) = dropped {
            self.drop_item(world, stack);
        }

        world.sync_world_event(WorldEvent::SoundBrewingStandBrew, self.position, 0);
    }

    fn drop_item(&self, world: &Arc<crate::world::World>, stack: ItemStack) {
        let entity = crate::entity::Entity::new(
            world.clone(),
            self.position.to_centered_f64(),
            &pumpkin_data::entity::EntityType::ITEM,
        );
        world.spawn_entity(Arc::new(crate::entity::item::ItemEntity::new(
            entity, stack,
        )));
    }

    /// Vanilla `serverTick` fuel refill: a fuel item in the fuel slot is used up when no charges are left.
    fn try_refill_fuel(&self, world: &Arc<crate::world::World>) -> bool {
        if self.fuel.load(Ordering::Relaxed) > 0 {
            return false;
        }
        let has_fuel = self.items.read().is_ok_and(|items| {
            items[Self::FUEL_SLOT]
                .get_data_component::<BrewingFuelImpl>()
                .is_some()
        });
        if !has_fuel {
            return false;
        }

        // Vanilla `getUses` / `getSpeedMultiplier`: the fuel stack's `brewing_fuel` component, its references
        // resolved through the data pack's context providers (defaults: 20 uses, speed 1.0).
        let (uses, speed) = {
            let fuel = self.items.read().ok().and_then(|items| {
                items[Self::FUEL_SLOT]
                    .get_data_component::<BrewingFuelImpl>()
                    .cloned()
            });
            match (fuel, world.server.upgrade()) {
                (Some(fuel), Some(server)) => (
                    crate::data::datapack::context_number::resolve_int(
                        &server.datapack_manager,
                        &fuel.uses,
                        world,
                        self.position.to_centered_f64(),
                    )
                    .unwrap_or(Self::DEFAULT_FUEL_USES),
                    crate::data::datapack::context_number::resolve_float(
                        &server.datapack_manager,
                        &fuel.speed_multiplier,
                        world,
                        self.position.to_centered_f64(),
                    )
                    .unwrap_or(1.0),
                ),
                _ => (Self::DEFAULT_FUEL_USES, 1.0),
            }
        };
        let fuel_power = if let Some(server) = world.server.upgrade() {
            let mut fuel_event = crate::plugin::api::events::inventory::brewing_stand_fuel::BrewingStandFuelEvent::new(
                self.position,
                uses.clamp(0, i32::from(u16::MAX)) as u16,
            );
            server
                .plugin_manager
                .fire_blocking(&server, &mut fuel_event);

            if fuel_event.cancelled {
                return false;
            }

            i32::from(fuel_event.fuel_power)
        } else {
            Self::DEFAULT_FUEL_USES
        };

        let mut dropped = None;
        {
            let Ok(mut items) = self.items.write() else {
                return false;
            };
            let slot = &mut items[Self::FUEL_SLOT];
            if slot.is_empty() || slot.get_data_component::<BrewingFuelImpl>().is_none() {
                return false;
            }
            self.fuel.store(fuel_power, Ordering::Relaxed);
            self.total_fuel.store(fuel_power, Ordering::Relaxed);
            self.speed_multiplier
                .store(speed.to_bits(), Ordering::Relaxed);
            let remainder = slot.item.crafting_remainder;
            slot.decrement(1);
            if let Some(remainder) = remainder {
                let remainder = ItemStack::new(1, remainder);
                if slot.is_empty() {
                    *slot = remainder;
                } else {
                    dropped = Some(remainder);
                }
            }
        }
        if let Some(stack) = dropped {
            self.drop_item(world, stack);
        }
        // The fuel slot shrank, comparators need an update.
        self.mark_dirty();
        true
    }
}

impl pumpkin_inventory::Inventory for BrewingStandBlockEntity {
    fn size(&self) -> usize {
        Self::INVENTORY_SIZE
    }

    fn is_empty(&self) -> bool {
        let items = self
            .items
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for slot in items.iter() {
            if !slot.is_empty() {
                return false;
            }
        }
        true
    }

    fn get_stack(&self, slot: usize) -> ItemStack {
        let items = self
            .items
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        items[slot].clone()
    }

    fn remove_stack(&self, slot: usize) -> ItemStack {
        let mut items = self
            .items
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let removed = std::mem::replace(&mut items[slot], ItemStack::EMPTY.clone());
        self.mark_dirty();
        removed
    }

    fn remove_stack_specific(&self, slot: usize, amount: u8) -> ItemStack {
        let mut items = self
            .items
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let taken = if items[slot].item_count <= amount {
            std::mem::replace(&mut items[slot], ItemStack::EMPTY.clone())
        } else {
            let mut taken = items[slot].clone();
            taken.item_count = amount;
            items[slot].item_count -= amount;
            taken
        };
        self.mark_dirty();
        taken
    }

    fn set_stack(&self, slot: usize, stack: ItemStack) {
        let mut items = self
            .items
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        items[slot] = stack;
        self.mark_dirty();
    }

    fn on_open(&self) {}

    fn on_close(&self) {}

    fn mark_dirty(&self) {
        self.dirty.store(true, Ordering::Relaxed);
        self.comparator_dirty.store(true, Ordering::Relaxed);
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    /// Vanilla `BrewingStandBlockEntity`: up -> ingredient, down -> bottles + ingredient, sides -> bottles + fuel.
    fn slots_for_face(&self, face: pumpkin_data::BlockDirection) -> Option<Vec<usize>> {
        Some(match face {
            pumpkin_data::BlockDirection::Up => vec![3],
            pumpkin_data::BlockDirection::Down => vec![0, 1, 2, 3],
            _ => vec![0, 1, 2, 4],
        })
    }

    /// Vanilla `canPlaceItem`: fuel in slot 4, a brewing reagent in slot 3, a potion input in an empty bottle slot.
    fn can_place_through_face(
        &self,
        slot: usize,
        stack: &ItemStack,
        _face: pumpkin_data::BlockDirection,
    ) -> bool {
        match slot {
            4 => stack.get_data_component::<BrewingFuelImpl>().is_some(),
            3 => pumpkin_inventory::brewing::is_ingredient(stack.item),
            0..=2 => {
                pumpkin_inventory::brewing::is_potion_input(stack.item)
                    && self.get_stack(slot).is_empty()
            }
            _ => false,
        }
    }

    /// Only a glass bottle may be taken out of the ingredient slot from below.
    fn can_take_through_face(
        &self,
        slot: usize,
        stack: &ItemStack,
        _face: pumpkin_data::BlockDirection,
    ) -> bool {
        slot != 3 || stack.item == &pumpkin_data::item::Item::GLASS_BOTTLE
    }

    fn is_valid_slot_for(&self, slot: usize, stack: &ItemStack) -> bool {
        if stack.is_empty() {
            return true;
        }
        self.can_place_through_face(slot, stack, pumpkin_data::BlockDirection::Up)
    }
}

impl pumpkin_inventory::Clearable for BrewingStandBlockEntity {
    fn clear(&self) {
        let mut items = self
            .items
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        items.fill_with(|| ItemStack::EMPTY.clone());
        self.mark_dirty();
    }
}

impl crate::block::entities::BlockEntity for BrewingStandBlockEntity {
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
        let mut entity = Self::new(position);

        // Vanilla `loadAdditional` (`getIntOr`: any numeric tag type is accepted)
        let numeric = |name: &str| match nbt.get(name)? {
            NbtTag::Byte(v) => Some(i32::from(*v)),
            NbtTag::Short(v) => Some(i32::from(*v)),
            NbtTag::Int(v) => Some(*v),
            NbtTag::Long(v) => Some(*v as i32),
            NbtTag::Float(v) => Some(v.floor() as i32),
            NbtTag::Double(v) => Some(v.floor() as i32),
            _ => None,
        };
        let brew_time = numeric("BrewTime").unwrap_or(0);
        entity.brew_time.store(brew_time, Ordering::Relaxed);
        entity.total_brew_time.store(
            numeric("total_brew_time").unwrap_or(Self::DEFAULT_BREW_TIME),
            Ordering::Relaxed,
        );
        entity
            .fuel
            .store(numeric("Fuel").unwrap_or(0), Ordering::Relaxed);
        entity.total_fuel.store(
            numeric("total_fuel").unwrap_or(Self::DEFAULT_FUEL_USES),
            Ordering::Relaxed,
        );
        entity.speed_multiplier.store(
            nbt.get_numeric_float("speed_multiplier")
                .unwrap_or(1.0)
                .to_bits(),
            Ordering::Relaxed,
        );

        entity.lock = LockCode::from_nbt(nbt);
        *entity
            .custom_name
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = nbt.get("CustomName").cloned();
        *entity
            .components
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner) =
            nbt.get_compound("components").cloned();

        // Load inventory items from NBT
        let items = entity
            .items
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        sync_read_items_from_nbt(nbt, items);

        // Vanilla remembers the ingredient item only for a running brew
        if brew_time > 0 {
            *entity
                .ingredient_item
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) =
                (!items[Self::INGREDIENT_SLOT].is_empty())
                    .then(|| items[Self::INGREDIENT_SLOT].get_item());
        }

        entity
    }

    fn write_nbt(&self, nbt: &mut NbtCompound) {
        self.write_brew_state(nbt);
        self.lock.write_nbt(nbt);
        if let Some(name) = self
            .custom_name
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
        {
            nbt.put("CustomName", name);
        }
        if let Some(components) = self
            .components
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
        {
            nbt.put_compound("components", components);
        }

        // Save inventory contents to NBT
        self.write_inventory_nbt(nbt, true);
    }

    fn container_lock(&self) -> LockCode {
        self.lock.clone()
    }

    fn get_inventory(self: Arc<Self>) -> Option<Arc<dyn Inventory>> {
        Some(self)
    }

    fn chunk_data_nbt(&self) -> Option<NbtCompound> {
        let mut nbt = NbtCompound::new();
        self.write_brew_state(&mut nbt);
        if let Ok(items) = self.items.try_read() {
            sync_write_items_to_nbt(&*items, &mut nbt);
        }
        Some(nbt)
    }

    fn bedrock_block_actor_data(
        &self,
        _state_id: pumpkin_data::BlockStateId,
    ) -> Option<NbtCompound> {
        Some(build_brewing_stand_actor(
            self.position,
            self.brew_time.load(Ordering::Relaxed),
            self.fuel.load(Ordering::Relaxed),
            None,
        ))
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

    fn clear_dirty(&self) {
        self.dirty.store(false, Ordering::Relaxed);
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn tick(&self, world: &Arc<crate::world::World>) {
        // Refill the fuel counter from the fuel item if needed
        let fuel_refilled = self.try_refill_fuel(world);

        let brewable = self.is_brewable(world);
        let is_brewing = self.brew_time.load(Ordering::Relaxed) > 0;
        let ingredient = self.items.read().map_or_else(
            |_| ItemStack::EMPTY.clone(),
            |items| items[Self::INGREDIENT_SLOT].clone(),
        );

        if is_brewing {
            let new_brew_time = self.brew_time.fetch_sub(1, Ordering::Relaxed) - 1;
            if new_brew_time == 0 && brewable {
                self.do_brew(world);
            } else if !brewable || !self.ingredient_matches(&ingredient) {
                self.brew_time.store(0, Ordering::Relaxed);
            }
            self.mark_dirty();
        } else if brewable && self.fuel.load(Ordering::Relaxed) > 0 {
            let speed = self.speed_multiplier();
            let speed = if speed > 0.0 { speed } else { 1.0 };
            let brew_time = (f64::from(400.0f32 / speed).ceil()) as i32;
            let brew_time = if let Some(server) = world.server.upgrade() {
                let mut start_event =
                    crate::plugin::api::events::block::brewing_start::BrewingStartEvent::new(
                        self.position,
                        world.clone(),
                        brew_time,
                    );
                server
                    .plugin_manager
                    .fire_blocking(&server, &mut start_event);
                if start_event.cancelled {
                    return;
                }
                start_event.brewing_time
            } else {
                brew_time
            };

            // Start new brewing cycle
            self.fuel.fetch_sub(1, Ordering::Relaxed);
            self.brew_time.store(brew_time, Ordering::Relaxed);
            self.total_brew_time.store(brew_time, Ordering::Relaxed);
            *self
                .ingredient_item
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(ingredient.get_item());
            self.mark_dirty();
        } else if fuel_refilled {
            self.mark_timer_dirty();
        }

        // Vanilla `getPotionBits`: a bottle is "present" when its slot holds any item.
        let mut current: [bool; 3] = [false; 3];
        if let Ok(items_guard) = self.items.read() {
            for (bit, slot) in current.iter_mut().zip(items_guard.iter()) {
                *bit = !slot.is_empty();
            }
        }

        let mut needs_update = false;
        {
            let mut last_guard = self
                .last_potion_count
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if last_guard.as_ref() != Some(&current) {
                *last_guard = Some(current);
                needs_update = true;
            }
        }

        if needs_update {
            let (block, state) = world.get_block_and_state(&self.position);
            if block != &pumpkin_data::Block::BREWING_STAND {
                return;
            }
            let mut props =
                pumpkin_data::block_properties::BrewingStandLikeProperties::from_state_id(state.id);
            props.r#has_bottle_0 = current[0];
            props.r#has_bottle_1 = current[1];
            props.r#has_bottle_2 = current[2];

            world.set_block_state(
                &self.position,
                props.to_state_id(block),
                crate::world::BlockFlags::NOTIFY_LISTENERS,
            );
        }
    }

    fn to_property_delegate(self: Arc<Self>) -> Option<Arc<dyn PropertyDelegate>> {
        Some(self as Arc<dyn PropertyDelegate>)
    }
}

impl PropertyDelegate for BrewingStandBlockEntity {
    fn get_property(&self, index: i32) -> i32 {
        match index {
            0 => self.brew_time.load(Ordering::Relaxed),
            1 => self.fuel.load(Ordering::Relaxed),
            2 => self.total_brew_time.load(Ordering::Relaxed),
            3 => self.total_fuel.load(Ordering::Relaxed),
            _ => 0,
        }
    }

    fn set_property(&self, _index: i32, _value: i32) {}

    fn get_properties_size(&self) -> i32 {
        4
    }
}

/// Builds the Bedrock block-actor NBT for brewing stands.
#[must_use]
pub fn build_brewing_stand_actor(
    position: BlockPos,
    cook_time: i32,
    fuel: i32,
    custom_name: Option<&str>,
) -> NbtCompound {
    super::bedrock::BedrockBlockActorBuilder::new("BrewingStand", position)
        .custom_name(custom_name)
        .put_short("CookTime", cook_time as i16)
        .put_short("FuelAmount", fuel as i16)
        .put_short("FuelTotal", 20)
        .finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brewing_stand_actor_builder() {
        let pos = BlockPos::new(9, 64, 9);
        let nbt = build_brewing_stand_actor(pos, 200, 15, Some("Brew"));
        assert_eq!(nbt.get_string("id"), Some("BrewingStand"));
        assert_eq!(nbt.get_short("CookTime"), Some(200));
        assert_eq!(nbt.get_short("FuelAmount"), Some(15));
        assert_eq!(nbt.get_short("FuelTotal"), Some(20));
        assert_eq!(nbt.get_string("CustomName"), Some("Brew"));
    }
}
