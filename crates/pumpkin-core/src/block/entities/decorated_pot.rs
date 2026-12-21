use super::BlockEntity;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_nbt::tag::NbtTag;
use pumpkin_util::math::position::BlockPos;
use std::sync::Mutex;

const SHERD_SIDES: [&str; 4] = ["back", "left", "right", "front"];

/// The four sides of a `PotDecorations` tag in vanilla order (back, left, right, front) as item-id strings, an
/// absent side as an empty string. `None` when the tag holds no decoration at all (vanilla `PotDecorations.EMPTY`).
fn sherds_from_tag(tag: &NbtTag) -> Option<Vec<NbtTag>> {
    let sides: Vec<String> = match tag {
        NbtTag::Compound(c) => SHERD_SIDES
            .iter()
            .map(|side| match c.get(side) {
                Some(NbtTag::String(id)) => id.to_string(),
                Some(NbtTag::Compound(t)) => t
                    .get_string("id")
                    .map(ToString::to_string)
                    .unwrap_or_default(),
                _ => String::new(),
            })
            .collect(),
        NbtTag::List(list) => list
            .iter()
            .map(|t| {
                t.extract_string()
                    .map(ToString::to_string)
                    .unwrap_or_default()
            })
            .collect(),
        _ => return None,
    };
    if sides.iter().all(String::is_empty) {
        return None;
    }
    Some(
        sides
            .into_iter()
            .map(|s| NbtTag::String(s.into()))
            .collect(),
    )
}

/// Writes the vanilla 26.x `sherds` object (`{back:{id:..},left:{id:..},..}`, absent sides omitted).
fn put_sherds(nbt: &mut NbtCompound, sherds: &[NbtTag]) {
    let mut out = NbtCompound::new();
    for (side, tag) in SHERD_SIDES.iter().zip(sherds) {
        if let Some(id) = tag.extract_string()
            && !id.is_empty()
        {
            let mut item = NbtCompound::new();
            item.put_string("id", id.to_string());
            out.put_compound(side, item);
        }
    }
    nbt.put_compound("sherds", out);
}

pub struct DecoratedPotBlockEntity {
    pub position: BlockPos,
    pub sherds: Mutex<Option<Vec<NbtTag>>>,
    pub item: Mutex<Option<ItemStack>>,
    /// The `components` map the block entity was loaded with. Vanilla `BlockEntity.loadWithComponents` keeps it as
    /// it is (implicit components such as `pot_decorations` are only applied when an item is placed) and saves it back.
    pub(crate) components: Option<NbtCompound>,
}

impl BlockEntity for DecoratedPotBlockEntity {
    fn resource_location(&self) -> &'static str {
        Self::ID
    }

    fn get_position(&self) -> BlockPos {
        self.position
    }

    fn from_nbt(nbt: &pumpkin_nbt::compound::NbtCompound, position: BlockPos) -> Self
    where
        Self: Sized,
    {
        // 26.x `PotDecorations.CODEC`: `{back,left,right,front}` item templates (a bare item id is accepted too).
        // The pre-26 list form is still read. A `pot_decorations` entry of `components` is not the block entity's
        // decoration: vanilla `loadAdditional` reads `sherds` only.
        let sherds = nbt.get("sherds").and_then(sherds_from_tag);
        let components = nbt
            .get_compound("components")
            .filter(|c| !c.is_empty())
            .cloned();
        let item = nbt
            .get_compound("item")
            .and_then(ItemStack::read_item_stack);
        Self {
            position,
            sherds: Mutex::new(sherds),
            item: Mutex::new(item),
            components,
        }
    }

    fn write_nbt(&self, nbt: &mut NbtCompound) {
        if let Ok(sherds) = self.sherds.lock()
            && let Some(sh) = sherds.as_ref()
        {
            // vanilla `DecoratedPotBlockEntity.saveAdditional` stores `sherds` (the data component only exists on the item)
            put_sherds(nbt, sh);
        }
        if let Ok(item) = self.item.lock()
            && let Some(it) = item.as_ref()
        {
            let mut it_nbt = NbtCompound::new();
            it.write_item_stack(&mut it_nbt);
            nbt.put_compound("item", it_nbt);
        }
        if let Some(components) = &self.components {
            nbt.put_compound("components", components.clone());
        }
    }

    fn chunk_data_nbt(&self) -> Option<NbtCompound> {
        let mut nbt = NbtCompound::new();
        if let Ok(sherds) = self.sherds.try_lock()
            && let Some(ref sh) = *sherds
        {
            put_sherds(&mut nbt, sh);
        }
        if let Ok(item) = self.item.try_lock()
            && let Some(ref it) = *item
        {
            let mut it_nbt = NbtCompound::new();
            it.write_item_stack(&mut it_nbt);
            nbt.put_compound("item", it_nbt);
        }
        Some(nbt)
    }

    fn bedrock_block_actor_data(
        &self,
        _state_id: pumpkin_data::BlockStateId,
    ) -> Option<NbtCompound> {
        let sherds_guard = self.sherds.lock().ok();
        let sherds = sherds_guard.as_ref().and_then(|s| s.as_deref());
        Some(build_decorated_pot_actor(self.position, sherds))
    }

    fn collect_item_components(&self, stack: &mut ItemStack) {
        if let Ok(sherds) = self.sherds.lock()
            && let Some(sh) = sherds.as_ref()
        {
            let sherds_vec: Vec<std::borrow::Cow<'static, str>> = sh
                .iter()
                .map(|t| std::borrow::Cow::Owned(t.extract_string().unwrap_or("").to_string()))
                .collect();
            if sherds_vec.iter().any(|s| !s.is_empty()) {
                stack.set_data_component(pumpkin_data::data_component_impl::PotDecorationsImpl {
                    sherds: sherds_vec,
                });
            }
        }
        if let Ok(item) = self.item.lock()
            && let Some(it) = item.as_ref()
            && !it.is_empty()
        {
            stack.set_data_component(pumpkin_data::data_component_impl::ContainerImpl {
                items: vec![(0, it.clone())],
            });
        }
    }

    fn apply_item_components(&self, stack: &ItemStack) {
        if let Some(decorations) =
            stack.get_data_component::<pumpkin_data::data_component_impl::PotDecorationsImpl>()
            && !decorations.sherds.is_empty()
        {
            let tags: Vec<NbtTag> = decorations
                .sherds
                .iter()
                .map(|s| NbtTag::String(s.to_string().into()))
                .collect();
            if tags
                .iter()
                .any(|t| t.extract_string().is_some_and(|s| !s.is_empty()))
            {
                *self
                    .sherds
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(tags);
            }
        }
        if let Some(container) =
            stack.get_data_component::<pumpkin_data::data_component_impl::ContainerImpl>()
            && let Some((_, it)) = container.items.first()
            && !it.is_empty()
        {
            *self
                .item
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(it.clone());
        }
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn get_inventory(
        self: std::sync::Arc<Self>,
    ) -> Option<std::sync::Arc<dyn pumpkin_inventory::Inventory>> {
        Some(self)
    }
}

/// Vanilla `ContainerSingleItem`: one slot holding a single (stackable) item, so hoppers can fill it.
impl pumpkin_inventory::Inventory for DecoratedPotBlockEntity {
    fn size(&self) -> usize {
        1
    }

    fn is_empty(&self) -> bool {
        self.item
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .is_none_or(ItemStack::is_empty)
    }

    fn get_stack(&self, _slot: usize) -> ItemStack {
        self.item
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
            .unwrap_or_else(|| ItemStack::EMPTY.clone())
    }

    fn remove_stack(&self, _slot: usize) -> ItemStack {
        self.item
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
            .unwrap_or_else(|| ItemStack::EMPTY.clone())
    }

    fn remove_stack_specific(&self, _slot: usize, amount: u8) -> ItemStack {
        let mut guard = self
            .item
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let taken = guard
            .as_mut()
            .map_or_else(|| ItemStack::EMPTY.clone(), |stack| stack.split(amount));
        if guard.as_ref().is_some_and(ItemStack::is_empty) {
            *guard = None;
        }
        taken
    }

    fn set_stack(&self, _slot: usize, stack: ItemStack) {
        *self
            .item
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) =
            if stack.is_empty() { None } else { Some(stack) };
    }

    fn mark_dirty(&self) {}

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

impl pumpkin_inventory::Clearable for DecoratedPotBlockEntity {
    fn clear(&self) {
        *self
            .item
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
    }
}

impl DecoratedPotBlockEntity {
    pub const ID: &'static str = "minecraft:decorated_pot";

    #[must_use]
    pub const fn new(position: BlockPos) -> Self {
        Self {
            position,
            sherds: Mutex::new(None),
            item: Mutex::new(None),
            components: None,
        }
    }

    pub fn get_item(&self) -> Option<ItemStack> {
        self.item
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    pub fn take_item(&self) -> Option<ItemStack> {
        self.item
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
    }

    pub fn try_insert_item(&self, stack: &mut ItemStack, count: u8) -> bool {
        let mut item_guard = self
            .item
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(existing) = item_guard.as_mut() {
            if existing.item.id == stack.item.id {
                // Vanilla gates on the item's own max stack size, not a fixed 64.
                // Saturate so a count loaded from NBT above that limit cannot underflow.
                let space = existing
                    .get_max_stack_size()
                    .saturating_sub(existing.item_count);
                let add = count.min(space).min(stack.item_count);
                if add > 0 {
                    existing.item_count += add;
                    stack.item_count -= add;
                    return true;
                }
            }
            false
        } else {
            let insert_count = count.min(stack.item_count).min(stack.get_max_stack_size());
            let mut inserted = stack.clone();
            inserted.item_count = insert_count;
            *item_guard = Some(inserted);
            stack.item_count -= insert_count;
            true
        }
    }

    pub fn get_comparator_output(&self) -> u8 {
        self.item
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .map_or(0, |item| {
                if item.item_count == 0 {
                    0
                } else {
                    // Vanilla scales by the item's own stack size, not a fixed 64.
                    // `try_insert_item` may hold more than one stack, so cap the ratio if full.
                    let max_count = f32::from(item.get_max_stack_size());
                    let filled = (f32::from(item.item_count) / max_count).min(1.0);
                    1 + (filled * 14.0).floor() as u8
                }
            })
    }
}

/// Builds the Bedrock block-actor NBT for decorated pots.
#[must_use]
pub fn build_decorated_pot_actor(position: BlockPos, sherds: Option<&[NbtTag]>) -> NbtCompound {
    let default_brick = NbtTag::String("minecraft:brick".into());
    let sherd_tags = if let Some(tags) = sherds
        && tags.len() >= 4
    {
        tags.iter()
            .take(4)
            .map(|t| match t.extract_string() {
                Some("") | None => default_brick.clone(),
                Some(_) => t.clone(),
            })
            .collect()
    } else {
        vec![
            default_brick.clone(),
            default_brick.clone(),
            default_brick.clone(),
            default_brick,
        ]
    };

    super::bedrock::BedrockBlockActorBuilder::new("DecoratedPot", position)
        .put_list("sherds", sherd_tags)
        .finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decorated_pot_actor_builder() {
        let pos = BlockPos::new(2, 64, 2);
        let sherds = vec![
            NbtTag::String("minecraft:archer_pottery_sherd".into()),
            NbtTag::String("minecraft:brick".into()),
            NbtTag::String("minecraft:prize_pottery_sherd".into()),
            NbtTag::String("minecraft:miner_pottery_sherd".into()),
        ];
        let nbt = build_decorated_pot_actor(pos, Some(&sherds));
        assert_eq!(nbt.get_string("id"), Some("DecoratedPot"));
        let list = nbt.get_list("sherds").expect("sherds missing");
        assert_eq!(list.len(), 4);
        assert_eq!(
            list[0].extract_string(),
            Some("minecraft:archer_pottery_sherd")
        );
        assert_eq!(list[1].extract_string(), Some("minecraft:brick"));
    }
}
