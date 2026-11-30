use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Weak};

use pumpkin_data::BlockState;
use pumpkin_data::damage::DamageType;
use pumpkin_data::entity::EntityType;
use pumpkin_data::sound::Sound;
use pumpkin_data::tag::Taggable;
use pumpkin_util::math::position::BlockPos;
use pumpkin_world::world::BlockFlags;
use rand::RngExt;
use pumpkin_data::Block;
use crate::block::blocks::infested::is_infested;

use crate::entity::ai::behavior::hunting::{self, Hunt};
use crate::entity::ai::target_match::TargetMatch;
use crate::entity::{
    Entity, EntityBase,
    ai::goal::{
        look_around::RandomLookAroundGoal, look_at_entity::LookAtEntityGoal,
        melee_attack::MeleeAttackGoal, revenge::RevengeGoal,
        silverfish_merge::SilverfishMergeWithStoneGoal, swim::SwimGoal,
    },
    mob::{Mob, MobEntity},
};

const SILVERFISH_HUNTS: &[Hunt] = &[Hunt::new(2, TargetMatch::Type(&EntityType::PLAYER), true)];

pub struct SilverfishEntity {
    pub entity: Arc<MobEntity>,
    wake_up_friends_ticks: AtomicI32,
}

impl SilverfishEntity {
    pub fn new(entity: Entity) -> Arc<Self> {
        let entity = Arc::new(MobEntity::new(entity));
        let silverfish = Self {
            entity,
            wake_up_friends_ticks: AtomicI32::new(0),
        };
        let mob_arc = Arc::new(silverfish);
        let mob_weak: Weak<dyn Mob> = {
            let mob_arc: Arc<dyn Mob> = mob_arc.clone();
            Arc::downgrade(&mob_arc)
        };

        {
            let goal_selector = &mob_arc.entity.goals_selector;
            let target_selector = &mob_arc.entity.target_selector;

            goal_selector.add_goal(0, Box::new(SwimGoal::default()));
            goal_selector.add_goal(4, Box::new(MeleeAttackGoal::new(1.0, false)));
            goal_selector.add_goal(5, Box::new(SilverfishMergeWithStoneGoal::new()));
            goal_selector.add_goal(
                8,
                LookAtEntityGoal::with_default(mob_weak, &EntityType::PLAYER, 8.0),
            );
            goal_selector.add_goal(8, Box::new(RandomLookAroundGoal::default()));

            target_selector.add_goal(1, Box::new(RevengeGoal::new(true).alerting_others()));
            hunting::apply(target_selector, &mob_arc.entity, SILVERFISH_HUNTS);
        };

        mob_arc
    }
}

impl Mob for SilverfishEntity {
    fn mob_play_step_sound(&self, _pos: &BlockPos, _state: &BlockState) {
        self.play_entity_sound(Sound::EntitySilverfishStep, 0.15, 1.0);
    }

    fn get_mob_entity(&self) -> &MobEntity {
        &self.entity
    }

    fn mob_tick(&self, _caller: &dyn EntityBase) {
        let entity = &self.entity.living_entity.entity;
        if !entity.is_alive() {
            return;
        }

        let yaw = entity.yaw.load();
        entity.body_yaw.store(yaw);
        entity.head_yaw.store(yaw);
    }

    /// Vanilla `SilverfishWakeUpFriendsGoal.tick`: 20 ticks after a hit, the infested blocks around it (within 10 x 5 x 10, nearest columns
    /// first as vanilla's alternating loops walk them) are destroyed (`mobGriefing`) or turned back into their host blocks, stopping after
    /// the first success once a coin flip says so.
    fn custom_server_ai_step(&self, _caller: &dyn EntityBase) {
        let ticks = self.wake_up_friends_ticks.load(Ordering::Relaxed);
        if ticks <= 0 {
            return;
        }
        self.wake_up_friends_ticks
            .store(ticks - 1, Ordering::Relaxed);
        if ticks - 1 > 0 {
            return;
        }
        let entity = &self.entity.living_entity.entity;
        let world = entity.world.load_full();
        let griefing = world.level_info.load().game_rules.mob_griefing;
        let origin = entity.block_pos.load();
        // vanilla: `for (y = 0; y <= 5 && y >= -5; y = (y <= 0 ? 1 : 0) - y)` and the same for x (limit 10) and z
        let walk = |limit: i32| {
            let mut v = Vec::new();
            let mut y = 0;
            while (-limit..=limit).contains(&y) {
                v.push(y);
                y = i32::from(y <= 0) - y;
            }
            v
        };
        for dy in walk(5) {
            for dx in walk(10) {
                for dz in walk(10) {
                    let pos = BlockPos::new(origin.0.x + dx, origin.0.y + dy, origin.0.z + dz);
                    let block = world.get_block(&pos);
                    if !is_infested(block) {
                        continue;
                    }
                    if griefing {
                        world.break_block(&pos, None, BlockFlags::NOTIFY_ALL);
                    } else if let Some(host) = host_block(block) {
                        world.set_block_state(&pos, host.default_state.id, BlockFlags::NOTIFY_ALL);
                    }
                    if self.get_random().random_bool(0.5) {
                        return;
                    }
                }
            }
        }
    }

    fn on_damage(&self, damage_type: DamageType, source: Option<&dyn EntityBase>) {
        // vanilla `Silverfish.hurtServer`: only a hit with a causing entity or `always_triggers_silverfish` (magic) calls for help
        if (source.is_some() || damage_type.has_tag(&pumpkin_data::tag::DamageType::MINECRAFT_ALWAYS_TRIGGERS_SILVERFISH))
            && self.wake_up_friends_ticks.load(Ordering::Relaxed) == 0
        {
            self.wake_up_friends_ticks.store(20, Ordering::Relaxed);
        }
    }
}

/// `InfestedBlock.hostStateByInfested` (the block a hidden silverfish block shows).
fn host_block(block: &Block) -> Option<&'static Block> {
    Some(if block == &Block::INFESTED_STONE {
        &Block::STONE
    } else if block == &Block::INFESTED_COBBLESTONE {
        &Block::COBBLESTONE
    } else if block == &Block::INFESTED_STONE_BRICKS {
        &Block::STONE_BRICKS
    } else if block == &Block::INFESTED_MOSSY_STONE_BRICKS {
        &Block::MOSSY_STONE_BRICKS
    } else if block == &Block::INFESTED_CRACKED_STONE_BRICKS {
        &Block::CRACKED_STONE_BRICKS
    } else if block == &Block::INFESTED_CHISELED_STONE_BRICKS {
        &Block::CHISELED_STONE_BRICKS
    } else if block == &Block::INFESTED_DEEPSLATE {
        &Block::DEEPSLATE
    } else {
        return None;
    })
}
