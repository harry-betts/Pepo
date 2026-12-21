use std::sync::{
    Arc, Weak,
    atomic::{AtomicI32, AtomicI64, Ordering},
};

use pumpkin_data::BlockState;
use pumpkin_data::data_component_impl::EquipmentSlot;
use pumpkin_data::entity::EntityType;
use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::sound::{Sound, SoundCategory};
use pumpkin_data::tag::{self, Taggable};
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_protocol::codec::var_int::VarInt;
use pumpkin_util::math::position::BlockPos;

use crate::entity::{
    Entity, EntityBase,
    ai::goal::{
        escape_danger::EscapeDangerGoal, look_around::RandomLookAroundGoal,
        look_at_entity::LookAtEntityGoal, swim::SwimGoal,
        transport_items_between_containers::TransportItemsBetweenContainersGoal,
        wander_around::WanderAroundGoal,
    },
    custom_sound::CustomSound,
    mob::{Mob, MobEntity},
    player::Player,
};

pub const EQUIPMENT_SLOT_ANTENNA: EquipmentSlot = EquipmentSlot::SADDLE;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(i32)]
pub enum WeatherState {
    #[default]
    Unaffected = 0,
    Exposed = 1,
    Weathered = 2,
    Oxidized = 3,
}

impl WeatherState {
    #[must_use]
    pub const fn from_id(id: i32) -> Self {
        match id {
            1 => Self::Exposed,
            2 => Self::Weathered,
            3 => Self::Oxidized,
            _ => Self::Unaffected,
        }
    }

    #[must_use]
    pub const fn id(self) -> i32 {
        self as i32
    }

    /// Vanilla `WeatheringCopper.WeatherState` serialized name (the `weather_state` NBT string).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Unaffected => "unaffected",
            Self::Exposed => "exposed",
            Self::Weathered => "weathered",
            Self::Oxidized => "oxidized",
        }
    }

    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        [
            Self::Unaffected,
            Self::Exposed,
            Self::Weathered,
            Self::Oxidized,
        ]
        .into_iter()
        .find(|state| state.name() == name)
    }

    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Unaffected => Self::Exposed,
            Self::Exposed => Self::Weathered,
            Self::Weathered | Self::Oxidized => Self::Oxidized,
        }
    }

    #[must_use]
    pub const fn previous(self) -> Self {
        match self {
            Self::Oxidized => Self::Weathered,
            Self::Weathered => Self::Exposed,
            Self::Exposed | Self::Unaffected => Self::Unaffected,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(i32)]
pub enum CopperGolemState {
    #[default]
    Idle = 0,
    GettingItem = 1,
    GettingNoItem = 2,
    DroppingItem = 3,
    DroppingNoItem = 4,
}

impl CopperGolemState {
    #[must_use]
    pub const fn from_id(id: i32) -> Self {
        match id {
            1 => Self::GettingItem,
            2 => Self::GettingNoItem,
            3 => Self::DroppingItem,
            4 => Self::DroppingNoItem,
            _ => Self::Idle,
        }
    }

    #[must_use]
    pub const fn id(self) -> i32 {
        self as i32
    }
}

/// Represents a Copper Golem, a passive creation mob made of copper blocks and lightning rod.
///
/// Wiki: <https://minecraft.wiki/w/Copper_Golem>
pub struct CopperGolemEntity {
    pub mob_entity: MobEntity,
    pub weather_state: AtomicI32,
    pub state: AtomicI32,
    pub next_weathering_tick: AtomicI64,
    /// 0 when the NBT carried a `Brain` tag (-1: none): the ticks before the first trip, else a draw of 60..100.
    pub saved_transport_cooldown: AtomicI32,
}

impl CopperGolemEntity {
    pub fn new(entity: Entity) -> Arc<Self> {
        let mob_entity = MobEntity::new(entity);
        let golem = Self {
            mob_entity,
            weather_state: AtomicI32::new(WeatherState::Unaffected.id()),
            state: AtomicI32::new(CopperGolemState::Idle.id()),
            next_weathering_tick: AtomicI64::new(-1),
            saved_transport_cooldown: AtomicI32::new(-1),
        };
        let mob_arc = Arc::new(golem);
        let mob_weak: Weak<dyn Mob> = {
            let mob_arc: Arc<dyn Mob> = mob_arc.clone();
            Arc::downgrade(&mob_arc)
        };

        {
            let goal_selector = &mob_arc.mob_entity.goals_selector;

            goal_selector.add_goal(0, Box::new(SwimGoal::default()));
            // Vanilla `CopperGolemAi` core activity: `AnimalPanic` 1.5.
            goal_selector.add_goal(0, EscapeDangerGoal::new(1.5));
            // Vanilla `CopperGolemAi` idle activity: item transport first, strolling only while it is cooling down.
            goal_selector.add_goal(
                1,
                Box::new(TransportItemsBetweenContainersGoal::new(Arc::downgrade(
                    &mob_arc,
                ))),
            );
            goal_selector.add_goal(2, Box::new(WanderAroundGoal::new(1.0)));
            goal_selector.add_goal(
                3,
                LookAtEntityGoal::with_default(mob_weak, &EntityType::PLAYER, 6.0),
            );
            goal_selector.add_goal(4, Box::new(RandomLookAroundGoal::default()));
        };

        mob_arc
    }

    fn turn_to_statue(&self, world: &Arc<crate::world::World>, pos: &BlockPos) {
        use pumpkin_data::Block;
        use pumpkin_data::block_properties::{
            CopperGolemPose, CopperGolemStatueLikeProperties, HorizontalFacing,
        };
        let entity = self.get_entity();
        let mut props =
            CopperGolemStatueLikeProperties::default(&Block::OXIDIZED_COPPER_GOLEM_STATUE);
        props.copper_golem_pose = match rand::random_range(0..4) {
            0 => CopperGolemPose::Standing,
            1 => CopperGolemPose::Sitting,
            2 => CopperGolemPose::Running,
            _ => CopperGolemPose::Star,
        };
        props.facing = match ((entity.yaw.load() / 90.0 + 0.5).floor() as i32).rem_euclid(4) {
            0 => HorizontalFacing::South,
            1 => HorizontalFacing::West,
            2 => HorizontalFacing::North,
            _ => HorizontalFacing::East,
        };
        world.set_block_state(
            pos,
            props.to_state_id(&Block::OXIDIZED_COPPER_GOLEM_STATUE),
            pumpkin_world::world::BlockFlags::NOTIFY_ALL,
        );
        if world.get_block_entity(pos).is_none() {
            world.add_block_entity(Arc::new(
                crate::block::entities::copper_golem_statue::CopperGolemStatueBlockEntity::new(
                    *pos,
                ),
            ));
        }
        entity.remove();
        world.play_sound(
            Sound::EntityCopperGolemBecomeStatue,
            SoundCategory::Neutral,
            &entity.pos.load(),
        );
    }

    fn antenna_item(&self) -> ItemStack {
        self.mob_entity
            .living_entity
            .entity_equipment
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&EQUIPMENT_SLOT_ANTENNA)
    }

    /// Vanilla `CopperGolem.readyForShearing`: a poppy on the antenna.
    pub(crate) fn ready_for_shearing(&self) -> bool {
        self.antenna_item()
            .item
            .has_tag(&tag::Item::MINECRAFT_SHEARABLE_FROM_COPPER_GOLEM)
    }

    /// Vanilla `CopperGolem.shear`.
    pub(crate) fn shear(&self, category: SoundCategory) {
        let entity = &self.mob_entity.living_entity.entity;
        let item = self.antenna_item();
        entity.world.load().play_sound_at_entity(
            Sound::EntityCopperGolemShear,
            category,
            entity,
            1.0,
            1.0,
        );
        self.mob_entity
            .set_item_slot(&EQUIPMENT_SLOT_ANTENNA, ItemStack::EMPTY.clone());
        entity.spawn_at_location(item);
    }

    #[must_use]
    pub fn get_weather_state(&self) -> WeatherState {
        WeatherState::from_id(self.weather_state.load(Ordering::Relaxed))
    }

    pub fn set_weather_state(&self, state: WeatherState) {
        self.weather_state.store(state.id(), Ordering::Relaxed);
        let entity = self.get_entity();
        entity.set_synced_data(
            pumpkin_data::tracked_data::copper_golem::WEATHER_STATE,
            VarInt(state.id()),
        );
    }

    #[must_use]
    pub fn get_state(&self) -> CopperGolemState {
        CopperGolemState::from_id(self.state.load(Ordering::Relaxed))
    }

    pub fn set_state(&self, state: CopperGolemState) {
        self.state.store(state.id(), Ordering::Relaxed);
        let entity = self.get_entity();
        entity.set_synced_data(
            pumpkin_data::tracked_data::copper_golem::COPPER_GOLEM_STATE,
            VarInt(state.id()),
        );
    }

    #[must_use]
    pub fn step_sound(&self) -> Sound {
        match self.get_weather_state() {
            WeatherState::Unaffected | WeatherState::Exposed => Sound::EntityCopperGolemStep,
            WeatherState::Weathered => Sound::EntityCopperGolemWeatheredStep,
            WeatherState::Oxidized => Sound::EntityCopperGolemOxidizedStep,
        }
    }
}

impl CustomSound for CopperGolemEntity {
    fn hurt_sound(&self) -> Option<Sound> {
        Some(match self.get_weather_state() {
            WeatherState::Unaffected | WeatherState::Exposed => Sound::EntityCopperGolemHurt,
            WeatherState::Weathered => Sound::EntityCopperGolemWeatheredHurt,
            WeatherState::Oxidized => Sound::EntityCopperGolemOxidizedHurt,
        })
    }

    fn death_sound(&self) -> Option<Sound> {
        Some(match self.get_weather_state() {
            WeatherState::Unaffected | WeatherState::Exposed => Sound::EntityCopperGolemDeath,
            WeatherState::Weathered => Sound::EntityCopperGolemWeatheredDeath,
            WeatherState::Oxidized => Sound::EntityCopperGolemOxidizedDeath,
        })
    }
}

impl Mob for CopperGolemEntity {
    fn mob_play_step_sound(&self, _pos: &BlockPos, _state: &BlockState) {
        self.play_entity_sound(self.step_sound(), 1.0, 1.0);
    }

    fn as_custom_sound(&self) -> Option<&dyn crate::entity::custom_sound::CustomSound> {
        Some(self)
    }

    /// Vanilla `CopperGolem.updateWeathering`: -2 is waxed, -1 starts the timer, afterwards one oxidation stage per
    /// 504000..552000 ticks; an oxidized golem standing in air may turn into a statue (0.58% per tick).
    fn mob_tick(&self, _caller: &dyn EntityBase) {
        let next = self.next_weathering_tick.load(Ordering::Relaxed);
        if next == -2 {
            return;
        }
        let entity = self.get_entity();
        let world = entity.world.load();
        let now = world.get_world_age();
        if next == -1 {
            self.next_weathering_tick.store(
                now + i64::from(rand::random_range(504_000..=552_000)),
                Ordering::Relaxed,
            );
            return;
        }
        let state = self.get_weather_state();
        let oxidized = state == WeatherState::Oxidized;
        if now >= next && !oxidized {
            let new_state = state.next();
            self.set_weather_state(new_state);
            self.next_weathering_tick.store(
                if new_state == WeatherState::Oxidized {
                    0
                } else {
                    now + i64::from(rand::random_range(504_000..=552_000))
                },
                Ordering::Relaxed,
            );
        }
        if oxidized {
            let block_pos = entity.block_pos.load();
            if world.get_block_state(&block_pos).is_air() && rand::random::<f32>() <= 0.0058 {
                self.turn_to_statue(&world, &block_pos);
            }
        }
    }

    fn mob_write_nbt(&self, nbt: &mut NbtCompound) {
        nbt.put_long(
            "next_weather_age",
            self.next_weathering_tick.load(Ordering::Relaxed),
        );
        nbt.put_string("weather_state", self.get_weather_state().name().to_string());
    }

    fn mob_read_nbt(&self, nbt: &NbtCompound) {
        if nbt.get_compound("Brain").is_some() {
            // vanilla `TRANSPORT_ITEMS_COOLDOWN_TICKS` has no codec: loading a `Brain` replaces the brain the constructor gave a 60..100 tick
            // cooldown, so a saved golem (or a summon with a `Brain` tag) starts its first trip at once
            self.saved_transport_cooldown.store(0, Ordering::Relaxed);
        }
        if let Some(next) = nbt.get_long("next_weather_age") {
            self.next_weathering_tick.store(next, Ordering::Relaxed);
        }
        if let Some(state) = nbt
            .get_string("weather_state")
            .and_then(WeatherState::from_name)
        {
            self.set_weather_state(state);
        }
    }

    fn get_mob_entity(&self) -> &MobEntity {
        &self.mob_entity
    }

    fn mob_on_lightning_strike(
        &self,
        caller: &dyn EntityBase,
        lightning: &crate::entity::lightning::LightningBoltEntity,
    ) {
        self.set_weather_state(WeatherState::Unaffected);
        self.mob_entity
            .living_entity
            .on_lightning_strike(caller, lightning);
    }

    fn mob_init_data_tracker(&self) {
        let entity = self.get_entity();
        entity.set_synced_data(
            pumpkin_data::tracked_data::copper_golem::WEATHER_STATE,
            VarInt(self.get_weather_state().id()),
        );
        entity.set_synced_data(
            pumpkin_data::tracked_data::copper_golem::COPPER_GOLEM_STATE,
            VarInt(self.get_state().id()),
        );
    }

    fn mob_interact(&self, player: &Arc<Player>, item_stack: &mut ItemStack) -> bool {
        let entity = self.get_entity();
        let world = entity.world.load();
        let block_pos = entity.block_pos.load();

        // Vanilla `CopperGolem.mobInteract`: an empty hand takes the golem's held item, it throws it toward the player
        if item_stack.is_empty() {
            let held = self
                .mob_entity
                .living_entity
                .entity_equipment
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .get(&EquipmentSlot::MAIN_HAND);
            if !held.is_empty() {
                crate::entity::ai::brain::behavior::utils::throw_item(
                    self,
                    held,
                    player.position(),
                );
                self.mob_entity
                    .set_item_slot(&EquipmentSlot::MAIN_HAND, ItemStack::EMPTY.clone());
                return true;
            }
        }

        if item_stack.item.id == Item::SHEARS.id && self.ready_for_shearing() {
            self.shear(SoundCategory::Players);
            world.emit_game_event(
                pumpkin_data::game_event::GameEvent::Shear.name(),
                entity.pos.load(),
            );
            let _ = player.damage_item_stack(item_stack, 1);
            return true;
        }

        // Honeycomb waxing (`levelEvent` 3003, the wax sound for everyone, the comb is used up)
        if item_stack.item.id == Item::HONEYCOMB.id
            && self.next_weathering_tick.load(Ordering::Relaxed) != -2
        {
            world.sync_world_event(
                pumpkin_data::world::WorldEvent::ParticlesWaxOn,
                block_pos,
                0,
            );
            world.play_sound(
                Sound::ItemHoneycombWaxOn,
                SoundCategory::Blocks,
                &entity.pos.load(),
            );
            self.next_weathering_tick.store(-2, Ordering::Relaxed);
            item_stack.decrement_unless_creative(player.gamemode.load(), 1);
            return true;
        }

        // Axe: unwax (`levelEvent` 3004) or scrape one stage (3005); the scrape sound skips the player, the axe takes 1 damage
        if item_stack.item.has_tag(&tag::Item::MINECRAFT_AXES) {
            let current_next = self.next_weathering_tick.load(Ordering::Relaxed);
            let weather_state = self.get_weather_state();
            let event = if current_next == -2 {
                self.next_weathering_tick.store(-1, Ordering::Relaxed);
                Some(pumpkin_data::world::WorldEvent::ParticlesWaxOff)
            } else if weather_state != WeatherState::Unaffected {
                self.set_weather_state(weather_state.previous());
                self.next_weathering_tick.store(-1, Ordering::Relaxed);
                Some(pumpkin_data::world::WorldEvent::ParticlesScrape)
            } else {
                None
            };
            if let Some(event) = event {
                world.play_sound_at_entity_except(
                    Some(player),
                    Sound::ItemAxeScrape,
                    SoundCategory::Neutral,
                    entity,
                    1.0,
                    1.0,
                );
                world.sync_world_event(event, block_pos, 0);
                let _ = player.damage_item_stack(item_stack, 1);
                return true;
            }
        }

        false
    }
}
