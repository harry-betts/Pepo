use super::{Controls, Goal, GoalReach, to_goal_ticks, wander_around::WanderAroundGoal};
use crate::entity::mob::Mob;
use pumpkin_data::block_properties::PaleOakWoodLikeProperties;
use pumpkin_data::entity_status::EntityStatus;
use pumpkin_data::{Block, BlockDirection, BlockStateId};
use pumpkin_protocol::bedrock::server::ActorEventID;
use pumpkin_util::math::position::BlockPos;
use pumpkin_world::world::BlockFlags;
use rand::RngExt;

/// Vanilla `Silverfish.SilverfishMergeWithStoneGoal` (a `RandomStrollGoal` with interval 10).
///
/// An idle silverfish with no target, with `mobGriefing` on, picks a random direction one time in ten; if that neighbour is a host block (`InfestedBlock.isCompatibleHostBlock`) the block becomes infested and the silverfish disappears, otherwise the goal is a plain stroll.
///
pub struct SilverfishMergeWithStoneGoal {
    stroll: WanderAroundGoal,
    selected: BlockDirection,
    do_merge: bool,
}

impl SilverfishMergeWithStoneGoal {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            stroll: WanderAroundGoal::with_interval(1.0, 10),
            selected: BlockDirection::Down,
            do_merge: false,
        }
    }
}

impl Default for SilverfishMergeWithStoneGoal {
    fn default() -> Self {
        Self::new()
    }
}

/// `InfestedBlock.infestedStateByHost`: the infested block of a host block (an axis is kept), `None` for any other block.
fn infested_state_by_host(block: &'static Block, state: BlockStateId) -> Option<BlockStateId> {
    let infested = if block == &Block::STONE {
        &Block::INFESTED_STONE
    } else if block == &Block::COBBLESTONE {
        &Block::INFESTED_COBBLESTONE
    } else if block == &Block::STONE_BRICKS {
        &Block::INFESTED_STONE_BRICKS
    } else if block == &Block::MOSSY_STONE_BRICKS {
        &Block::INFESTED_MOSSY_STONE_BRICKS
    } else if block == &Block::CRACKED_STONE_BRICKS {
        &Block::INFESTED_CRACKED_STONE_BRICKS
    } else if block == &Block::CHISELED_STONE_BRICKS {
        &Block::INFESTED_CHISELED_STONE_BRICKS
    } else if block == &Block::DEEPSLATE {
        let axis = PaleOakWoodLikeProperties::from_state_id(state).axis;
        let mut props = PaleOakWoodLikeProperties::default(&Block::INFESTED_DEEPSLATE);
        props.axis = axis;
        return Some(props.to_state_id(&Block::INFESTED_DEEPSLATE));
    } else {
        return None;
    };
    Some(infested.default_state.id)
}

impl Goal for SilverfishMergeWithStoneGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        if mob.get_mob_entity().get_target().is_some() || !mob.is_navigator_idle() {
            return false;
        }
        let entity = &mob.get_mob_entity().living_entity.entity;
        let world = entity.world.load();
        if world.level_info.load().game_rules.mob_griefing
            && mob.get_random().random_range(0..to_goal_ticks(10)) == 0
        {
            let dir = BlockDirection::all()[mob.get_random().random_range(0..6)];
            let off = dir.to_offset();
            let pos = BlockPos::new(
                entity.block_pos.load().0.x + off.x,
                entity.block_pos.load().0.y + off.y,
                entity.block_pos.load().0.z + off.z,
            );
            let (block, state) = world.get_block_and_state_id(&pos);
            if infested_state_by_host(block, state).is_some() {
                self.selected = dir;
                self.do_merge = true;
                return true;
            }
        }
        self.do_merge = false;
        self.stroll.can_start(mob)
    }

    fn should_continue(&mut self, mob: &dyn Mob) -> bool {
        !self.do_merge && self.stroll.should_continue(mob)
    }

    fn start(&mut self, mob: &dyn Mob) {
        if !self.do_merge {
            self.stroll.start(mob);
            return;
        }
        let entity = &mob.get_mob_entity().living_entity.entity;
        let world = entity.world.load_full();
        let off = self.selected.to_offset();
        let bp = entity.block_pos.load();
        let pos = BlockPos::new(bp.0.x + off.x, bp.0.y + off.y, bp.0.z + off.z);
        let (block, state) = world.get_block_and_state_id(&pos);
        if let Some(infested) = infested_state_by_host(block, state) {
            world.set_block_state(&pos, infested, BlockFlags::NOTIFY_ALL);
            // `Mob.spawnAnim` on the server: entity event 20, then `discard`
            world.send_entity_status(
                entity,
                EntityStatus::SilverfishMergeAnim,
                ActorEventID::None,
            );
            entity.remove();
        }
    }

    fn stop(&mut self, mob: &dyn Mob) {
        self.stroll.stop(mob);
    }

    fn controls(&self) -> Controls {
        Controls::MOVE
    }

    fn tick_reach(&self, mob: &dyn Mob, running: bool) -> Option<GoalReach> {
        let mut reach = self.stroll.tick_reach(mob, running)?;
        reach.changes_blocks = true;
        Some(reach)
    }
}
