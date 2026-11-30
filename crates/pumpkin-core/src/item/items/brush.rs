use std::any::Any;
use std::sync::Arc;

use crate::block::entities::brushable_block::BrushableBlockBlockEntity;
use crate::block::registry::BlockActionResult;
use crate::entity::Entity;
use crate::entity::item::ItemEntity;
use crate::entity::player::Player;
use crate::item::{ItemBehaviour, ItemMetadata};
use crate::server::Server;
use crate::world::World;
use pumpkin_data::block_properties::SuspiciousSandLikeProperties;
use pumpkin_data::entity::EntityType;
use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::sound::{Sound, SoundCategory};
use pumpkin_data::world::WorldEvent;
use pumpkin_data::{Block, BlockDirection, BlockId};
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector3::Vector3;
use pumpkin_world::world::BlockFlags;

pub struct BrushItem;

impl ItemMetadata for BrushItem {
    fn ids() -> Box<[u16]> {
        Box::new([Item::BRUSH.id])
    }
}
fn get_archaeology_loot(
    is_sand: bool,
    location: BlockPos,
    world: &World,
    player: Option<&Player>,
) -> ItemStack {
    if let Some(block_entity) = world.get_block_entity(&location)
        && let Some(brushable) = block_entity
            .as_any()
            .downcast_ref::<BrushableBlockBlockEntity>()
    {
        if let Ok(mut item_guard) = brushable.item.lock()
            && let Some(item) = item_guard.take()
            && !item.is_empty()
        {
            return item;
        }
        if let Ok(mut table_guard) = brushable.loot_table.lock()
            && let Some(loot_key) = table_guard.take()
        {
            if let Some(p) = player {
                p.trigger_advancement(
                    crate::entity::player::advancement::trigger::AdvancementTrigger::PlayerGeneratesContainerLoot {
                        loot_table_id: loot_key.clone(),
                    },
                );
            }
            let seed = brushable.loot_table_seed.lock().map_or(0, |g| *g);
            let stripped = loot_key.strip_prefix("minecraft:").unwrap_or(&loot_key);
            if let Some(table) = world
                .get_loot_table(&loot_key)
                .or_else(|| world.get_loot_table(stripped))
            {
                let items = table.generate_loot_with_context(
                    seed,
                    &crate::world::loot::LootContextParameters {
                        world: Some(world),
                        ..Default::default()
                    },
                );
                if let Some(first) = items.into_iter().next() {
                    return first;
                }
            }
        }
    }

    let loot_key = if is_sand {
        "minecraft:archaeology/desert_pyramid"
    } else {
        "minecraft:archaeology/trail_ruins_common"
    };

    if let Some(p) = player {
        p.trigger_advancement(
            crate::entity::player::advancement::trigger::AdvancementTrigger::PlayerGeneratesContainerLoot {
                loot_table_id: loot_key.to_string(),
            },
        );
    }

    if let Some(table) = world.get_loot_table(loot_key) {
        let items = table.generate_loot_with_context(
            0,
            &crate::world::loot::LootContextParameters {
                world: Some(world),
                ..Default::default()
            },
        );
        if let Some(first) = items.into_iter().next() {
            return first;
        }
    }

    ItemStack::new(1, &Item::SNORT_POTTERY_SHERD)
}

/// Vanilla `BrushableBlockEntity.unpackLootTable`: the first brush rolls the stored loot table (with the `player_generates_container_loot`
/// trigger) into the content item. A block entity with neither table nor item keeps Pumpkin's default archaeology table.
pub fn unpack_brush_loot(
    world: &Arc<World>,
    brush_be: &BrushableBlockBlockEntity,
    player: &Player,
) {
    let has_item = brush_be
        .item
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()
        .is_some_and(|i| !i.is_empty());
    if has_item {
        return;
    }
    let is_sand = world.get_block(&brush_be.position).id == BlockId::SUSPICIOUS_SAND;
    let loot = get_archaeology_loot(is_sand, brush_be.position, world, Some(player));
    if !loot.is_empty() {
        *brush_be
            .item
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(loot);
    }
}

impl BrushItem {
    /// Vanilla `BrushItem.getUseDuration`.
    const USE_DURATION: i32 = 200;

    /// Vanilla `BrushItem.calculateHitResult`: the block the player looks at within interaction range.
    fn hit_block(&self, player: &Player) -> Option<(BlockPos, BlockDirection)> {
        let (start, end) = self.get_start_and_end_pos(player);
        player.world().raycast(start, end, |pos, world| {
            !world.get_block_state(pos).is_air()
        })
    }
}

impl ItemBehaviour for BrushItem {
    /// Vanilla `BrushItem.useOn`: looking at a block starts the use (the brushing itself runs in `onUseTick`).
    fn use_on_block(
        &self,
        item: &mut ItemStack,
        player: &Player,
        _location: BlockPos,
        _face: BlockDirection,
        _cursor_pos: Vector3<f32>,
        _block: &Block,
        _server: &Server,
    ) -> BlockActionResult {
        if self.hit_block(player).is_none() {
            return BlockActionResult::Pass;
        }
        player.living_entity.set_active_hand(
            pumpkin_util::Hand::Right,
            item.clone(),
            Self::USE_DURATION,
        );
        BlockActionResult::Consume
    }

    /// Vanilla `BrushItem.onUseTick`: every 10th tick (the 5th, 15th, ...) the brush sounds and brushes the block it points at; a finished
    /// brushing costs one durability.
    fn on_use_tick(
        &self,
        _stack: &ItemStack,
        user: &dyn crate::entity::EntityBase,
        remaining_use_ticks: i32,
    ) {
        let Some(player) = user.get_player() else {
            return;
        };
        if remaining_use_ticks < 0 {
            player.living_entity.clear_active_hand();
            return;
        }
        let Some((pos, face)) = self.hit_block(player) else {
            player.living_entity.clear_active_hand();
            return;
        };
        let used = Self::USE_DURATION - remaining_use_ticks + 1;
        if used % 10 != 5 {
            return;
        }
        let world = player.world();
        let (block, _) = world.get_block_and_state(&pos);
        let sound = match block.id {
            BlockId::SUSPICIOUS_SAND => Sound::ItemBrushBrushingSand,
            BlockId::SUSPICIOUS_GRAVEL => Sound::ItemBrushBrushingGravel,
            _ => Sound::ItemBrushBrushingGeneric,
        };
        world.play_block_sound_expect(player, sound, SoundCategory::Blocks, pos);
        if (block.id == BlockId::SUSPICIOUS_SAND || block.id == BlockId::SUSPICIOUS_GRAVEL)
            && crate::block::blocks::brushable_block::BrushableBlock::brush(
                &world, &pos, player, face,
            )
        {
            // `hurtAndBreak` inside `onUseTick`: the slot reaches the client at the next tick's broadcast
            player.damage_held_item_in_entity_tick(1);
        }
    }

    fn get_use_duration(&self) -> i32 {
        Self::USE_DURATION
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
