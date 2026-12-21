use crate::entity::projectile::owner::ProjectileOwner;
use rand::{Rng, RngExt, rng};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use uuid::Uuid;

use crate::block::blocks::carved_pumpkin::can_spawn_golem;
use crate::block::blocks::redstone::block_receives_redstone_power;
use crate::block::blocks::tnt::TNTBlock;
use crate::block::blocks::wither_skull::find_wither_pattern;
use crate::block::registry::BlockActionResult;
use crate::block::{
    BlockBehaviour, GetComparatorOutputArgs, GetScreenHandlerFactoryArgs, NormalUseArgs,
    OnNeighborUpdateArgs, OnPlaceArgs, OnScheduledTickArgs, PlacedArgs,
};
use crate::entity::decoration::armor_stand::ArmorStandEntity;
use crate::entity::item::ItemEntity;
use crate::entity::mob::sulfur_cube::SulfurCubeEntity;
use crate::entity::passive::armadillo::ArmadilloEntity;
use crate::entity::projectile::ThrownItemEntity;
use crate::entity::projectile::arrow::{ArrowEntity, ArrowPickup};
use crate::entity::projectile::egg::EggEntity;
use crate::entity::projectile::experience_bottle::ExperienceBottleEntity;
use crate::entity::projectile::firework_rocket::FireworkRocketEntity;
use crate::entity::projectile::ice_ball::IceBallEntity;
use crate::entity::projectile::lingering_potion::LingeringPotionEntity;
use crate::entity::projectile::small_fireball::SmallFireballEntity;
use crate::entity::projectile::snowball::SnowballEntity;
use crate::entity::projectile::splash_potion::SplashPotionEntity;
use crate::entity::projectile::wind_charge::{WIND_CHARGE_GRAVITY, WindChargeEntity};
use crate::entity::tnt::TNTEntity;
use crate::entity::r#type::from_type;
use crate::entity::vehicle::boat::BoatEntity;
use crate::entity::vehicle::minecart::MinecartEntity;
use crate::entity::{Entity, EntityBase};
use crate::item::ItemMetadata;
use crate::item::items::boat::BoatItem;
use crate::item::items::bucket::{
    FilledBucketItem, play_bucket_evaporation, should_evaporate_in_nether, try_pickup_fluid_at,
    try_place_filled_bucket,
};
use crate::item::items::honeycomb::try_wax_block;
use crate::item::items::ignite::ignition::Ignition;
use crate::item::items::minecart::MinecartItem;
use crate::item::items::shears::{shear_off_all_leashes, shear_shearable};
use crate::item::items::spawn_egg::prepare_egg_mob;
use crate::plugin::api::events::entity::creature_spawn::CreatureSpawnReason;
use crate::world::World;

use crate::block::entities::dispenser::DispenserBlockEntity;
use pumpkin_data::block_properties::{
    BeeNestLikeProperties, BlockProperties, EndRodLikeProperties, Facing,
    PoweredRailLikeProperties, RailLikeProperties, RespawnAnchorLikeProperties,
    SkeletonSkullLikeProperties,
};
use pumpkin_data::data_component::DataComponent;
use pumpkin_data::data_component_impl::{EquippableImpl, IDSet, PotionContentsImpl};
use pumpkin_data::dispense_behavior::{DEFAULT_PROJECTILE, ShootProjectile, shoot_projectile};
use pumpkin_data::entity::{EntityType, entity_from_egg};
use pumpkin_data::fluid::Fluid;
use pumpkin_data::game_event::GameEvent;
use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::particle::Particle;
use pumpkin_data::potion::Potion;
use pumpkin_data::sound::{Sound, SoundCategory};
use pumpkin_data::tag::{self, Taggable};
use pumpkin_data::translation;
use pumpkin_data::world::WorldEvent;
use pumpkin_data::{Block, BlockStateId, FacingExt};
use pumpkin_inventory::Inventory;
use pumpkin_inventory::generic_container_screen_handler::create_generic_3x3;
use pumpkin_inventory::player::player_inventory::PlayerInventory;
use pumpkin_inventory::screen_handler::{
    InventoryPlayer, ScreenHandlerFactory, SharedScreenHandler,
};
use pumpkin_macros::pumpkin_block;
use pumpkin_util::math::boundingbox::{BoundingBox, EntityDimensions};
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector3::Vector3;
use pumpkin_util::math::wrap_degrees;
use pumpkin_util::random::{RandomGenerator, get_seed, xoroshiro128::Xoroshiro};
use pumpkin_util::text::TextComponent;
use pumpkin_world::tick::TickPriority;
use pumpkin_world::world::BlockFlags;

struct DispenserScreenFactory(Arc<dyn Inventory>);

impl ScreenHandlerFactory for DispenserScreenFactory {
    fn create_screen_handler(
        &self,
        sync_id: u8,
        player_inventory: &Arc<PlayerInventory>,
        player: &dyn InventoryPlayer,
    ) -> Option<SharedScreenHandler> {
        let handler = create_generic_3x3(sync_id, player_inventory, self.0.clone(), player);
        let screen_handler_arc = Arc::new(Mutex::new(handler));

        Some(screen_handler_arc as SharedScreenHandler)
    }

    fn get_display_name(&self) -> TextComponent {
        pumpkin_macros::translate_cross!(
            translation::java::CONTAINER_DISPENSER,
            translation::bedrock::CONTAINER_DISPENSER
        )
    }
}

#[pumpkin_block("minecraft:dispenser")]
pub struct DispenserBlock;

type DispenserLikeProperties = pumpkin_data::block_properties::DispenserLikeProperties;

/// Vanilla `DefaultDispenseItemBehavior.spawnItem(level, stack, speed, Direction.UP, position)`.
///
/// An item entity at `position` lowered by 0.125 with the random dispenser velocity (`triangle(0.2, 0.0172275 * speed)` upwards).
///
pub fn spawn_item_like_dispenser(
    world: &Arc<World>,
    stack: ItemStack,
    speed: f64,
    position: Vector3<f64>,
) {
    let mut position = position;
    position.y -= 0.125;
    let entity = Entity::new(world.clone(), position, &EntityType::ITEM);
    let velocity = Vector3::new(
        triangle(&mut rng(), 0.0, 0.017_227_5 * speed),
        triangle(&mut rng(), 0.2, 0.017_227_5 * speed),
        triangle(&mut rng(), 0.0, 0.017_227_5 * speed),
    );
    world.spawn_entity(Arc::new(ItemEntity::new_with_velocity(
        entity, stack, velocity, 0,
    )));
}

/// Vanilla `OminousItemSpawner.spawnProjectile`.
///
/// Vanilla `OminousItemSpawner.spawnProjectile` (`ProjectileItem.asProjectile` at `position`, then `Projectile.spawnProjectileUsingShoot` straight down with the item's `shoot_projectile` power and uncertainty): shoots a projectile item owned by `owner`, playing the behaviour's own launch sound at `position` (the default sound belongs to dispensers only).
///
/// Returns false when the item is no projectile item.
#[expect(
    clippy::too_many_lines,
    reason = "one flat sequence that follows vanilla's source"
)]
pub fn shoot_projectile_item_down(
    world: &Arc<World>,
    item: &ItemStack,
    position: Vector3<f64>,
    owner: &Entity,
) -> bool {
    let down = Vector3::new(0.0, -1.0, 0.0);
    let id = item.item.id;
    let one = item.copy_with_count(1);
    let new_entity =
        |entity_type: &'static EntityType| Entity::new(world.clone(), position, entity_type);
    let fire_direction = || {
        Vector3::new(
            triangle(&mut rng(), down.x, 0.114_850_000_000_000_01),
            triangle(&mut rng(), down.y, 0.114_850_000_000_000_01),
            triangle(&mut rng(), down.z, 0.114_850_000_000_000_01),
        )
        .normalize()
    };
    let behavior;

    let config = |name: &str| shoot_projectile(name).unwrap_or(&DEFAULT_PROJECTILE);
    let projectile: Arc<dyn EntityBase> = if [
        Item::ARROW.id,
        Item::TIPPED_ARROW.id,
        Item::SPECTRAL_ARROW.id,
    ]
    .contains(&id)
    {
        behavior = "default_projectile";
        let arrow = ArrowEntity::new_with_item(
            new_entity(ArrowEntity::entity_type_for_item(one.item)),
            Some(owner),
            &one,
            ArrowPickup::Allowed,
        );
        let c = config(behavior);
        arrow.set_velocity(
            down.x,
            down.y,
            down.z,
            f64::from(c.power),
            f64::from(c.uncertainty),
        );
        Arc::new(arrow)
    } else if id == Item::SNOWBALL.id {
        behavior = "default_projectile";
        let snowball = SnowballEntity::new(new_entity(&EntityType::SNOWBALL));
        snowball.thrown.owner.set_owner(Some(owner));
        let c = config(behavior);
        snowball.thrown.set_velocity(
            down.x,
            down.y,
            down.z,
            f64::from(c.power),
            f64::from(c.uncertainty),
        );
        Arc::new(snowball)
    } else if id == Item::ICE_BALL.id {
        behavior = "default_projectile";
        let ice_ball = IceBallEntity::new(new_entity(&EntityType::ICE_BALL));
        ice_ball.set_item_stack(one);
        ice_ball.thrown.owner.set_owner(Some(owner));
        let c = config(behavior);
        ice_ball.thrown.set_velocity(
            down.x,
            down.y,
            down.z,
            f64::from(c.power),
            f64::from(c.uncertainty),
        );
        Arc::new(ice_ball)
    } else if [Item::EGG.id, Item::BLUE_EGG.id, Item::BROWN_EGG.id].contains(&id) {
        behavior = "default_projectile";
        let egg = EggEntity::new(new_entity(&EntityType::EGG));
        egg.set_item_stack(one);
        egg.thrown.owner.set_owner(Some(owner));
        let c = config(behavior);
        egg.thrown.set_velocity(
            down.x,
            down.y,
            down.z,
            f64::from(c.power),
            f64::from(c.uncertainty),
        );
        Arc::new(egg)
    } else if id == Item::SPLASH_POTION.id {
        behavior = "thrown_potion";
        let potion = SplashPotionEntity::new(new_entity(&EntityType::SPLASH_POTION));
        potion.set_item_stack(one);
        potion.thrown.owner.set_owner(Some(owner));
        let c = config(behavior);
        potion.thrown.set_velocity(
            down.x,
            down.y,
            down.z,
            f64::from(c.power),
            f64::from(c.uncertainty),
        );
        Arc::new(potion)
    } else if id == Item::LINGERING_POTION.id {
        behavior = "thrown_potion";
        let potion = LingeringPotionEntity::new(new_entity(&EntityType::LINGERING_POTION));
        potion.set_item_stack(one);
        potion.thrown.owner.set_owner(Some(owner));
        let c = config(behavior);
        potion.thrown.set_velocity(
            down.x,
            down.y,
            down.z,
            f64::from(c.power),
            f64::from(c.uncertainty),
        );
        Arc::new(potion)
    } else if id == Item::EXPERIENCE_BOTTLE.id {
        behavior = "thrown_potion";
        let bottle = ExperienceBottleEntity::new(new_entity(&EntityType::EXPERIENCE_BOTTLE));
        bottle.set_item_stack(one);
        bottle.thrown.owner.set_owner(Some(owner));
        let c = config(behavior);
        bottle.thrown.set_velocity(
            down.x,
            down.y,
            down.z,
            f64::from(c.power),
            f64::from(c.uncertainty),
        );
        Arc::new(bottle)
    } else if id == Item::FIRE_CHARGE.id {
        behavior = "fire_charge";
        let fireball = SmallFireballEntity::new(new_entity(&EntityType::SMALL_FIREBALL));
        fireball.thrown.owner.set_owner(Some(owner));
        let dir = fire_direction();
        fireball.get_entity().set_velocity(dir);
        fireball.get_entity().set_rotation(
            dir.x.atan2(dir.z) as f32 * 57.295_776,
            dir.y.atan2(dir.horizontal_length()) as f32 * 57.295_776,
        );
        Arc::new(fireball)
    } else if id == Item::WIND_CHARGE.id {
        behavior = "wind_charge";
        let thrown = ThrownItemEntity {
            entity: new_entity(&EntityType::WIND_CHARGE),
            owner: ProjectileOwner::new(Some(owner)),
            collides_with_projectiles: false,
            has_hit: AtomicBool::new(false),
            gravity: WIND_CHARGE_GRAVITY,
        };
        let c = config(behavior);
        thrown.set_velocity(
            down.x,
            down.y,
            down.z,
            f64::from(c.power),
            f64::from(c.uncertainty),
        );
        Arc::new(WindChargeEntity::new_normal(thrown))
    } else if id == Item::FIREWORK_ROCKET.id {
        behavior = "firework_rocket";
        let rocket =
            FireworkRocketEntity::new_with_stack(new_entity(&EntityType::FIREWORK_ROCKET), one);
        rocket.set_shot_at_angle(true);
        rocket.entity.owner.set_owner(Some(owner));
        let c = config(behavior);
        let deviation = 0.017_227_5 * f64::from(c.uncertainty);
        let velocity = down
            .normalize()
            .add_raw(
                triangle(&mut rng(), 0.0, deviation),
                triangle(&mut rng(), 0.0, deviation),
                triangle(&mut rng(), 0.0, deviation),
            )
            .multiply(f64::from(c.power), f64::from(c.power), f64::from(c.power));
        rocket.get_entity().set_velocity(velocity);
        rocket.get_entity().set_rotation(
            velocity.x.atan2(velocity.z) as f32 * 57.295_776,
            velocity.y.atan2(velocity.horizontal_length()) as f32 * 57.295_776,
        );
        Arc::new(rocket)
    } else if id == Item::TRIDENT.id {
        behavior = "default_projectile";
        let trident = crate::entity::projectile::trident::TridentEntity::new(
            new_entity(&EntityType::TRIDENT),
            Some(owner),
        );
        *trident
            .item_stack
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = one;
        trident.pickup.store(
            ArrowPickup::Allowed.to_byte(),
            std::sync::atomic::Ordering::Relaxed,
        );
        let c = config(behavior);
        trident.set_velocity(
            down.x,
            down.y,
            down.z,
            f64::from(c.power),
            f64::from(c.uncertainty),
        );
        Arc::new(trident)
    } else {
        return false;
    };
    if let Some(sound) = config(behavior).sound.as_ref() {
        let mut random = RandomGenerator::Xoroshiro(Xoroshiro::from_seed(get_seed()));
        world.play_sound_fine(
            sound.sound,
            SoundCategory::Neutral,
            &position,
            sound.volume.get(&mut random),
            sound.pitch.get(&mut random),
        );
    }
    world.spawn_entity(projectile);
    true
}

struct DispenseContext<'a> {
    world: &'a Arc<World>,
    position: &'a BlockPos,
    facing: Facing,
}

fn triangle<R: Rng>(rng: &mut R, min: f64, max: f64) -> f64 {
    (rng.random::<f64>() - rng.random::<f64>()).mul_add(max, min)
}

const fn to_normal(facing: Facing) -> Vector3<f64> {
    match facing {
        Facing::North => Vector3::new(0., 0., -1.),
        Facing::East => Vector3::new(1., 0., 0.),
        Facing::South => Vector3::new(0., 0., 1.),
        Facing::West => Vector3::new(-1., 0., 0.),
        Facing::Up => Vector3::new(0., 1., 0.),
        Facing::Down => Vector3::new(0., -1., 0.),
    }
}

const fn to_data3d(facing: Facing) -> i32 {
    match facing {
        Facing::North => 2,
        Facing::East => 5,
        Facing::South => 3,
        Facing::West => 4,
        Facing::Up => 1,
        Facing::Down => 0,
    }
}

const fn to_rotation16(facing: Facing) -> u8 {
    match facing {
        Facing::South | Facing::Up | Facing::Down => 0,
        Facing::West => 4,
        Facing::North => 8,
        Facing::East => 12,
    }
}

fn is_allowed_entity(
    allowed: Option<&IDSet<EntityType>>,
    entity_type: &'static EntityType,
) -> bool {
    match allowed {
        None => true,
        Some(IDSet::Tag(tag)) => entity_type.is_tagged_with(tag).unwrap_or(false),
        Some(IDSet::IDs(types)) => types.contains(&entity_type),
    }
}

fn water_bottle() -> ItemStack {
    ItemStack::new_with_component(
        1,
        &Item::POTION,
        vec![(
            DataComponent::PotionContents,
            Some(Box::new(PotionContentsImpl {
                potion_id: Some(i32::from(Potion::WATER.id)),
                custom_color: None,
                custom_effects: Vec::new(),
                custom_name: None,
            }) as Box<_>),
        )],
    )
}

fn is_water_bottle(stack: &ItemStack) -> bool {
    stack.item.id == Item::POTION.id
        && stack
            .get_data_component::<PotionContentsImpl>()
            .and_then(|contents| contents.potion_id)
            == Some(i32::from(Potion::WATER.id))
}

impl BlockBehaviour for DispenserBlock {
    fn normal_use(&self, args: NormalUseArgs<'_>) -> BlockActionResult {
        if let Some(factory) = self.get_screen_handler_factory(GetScreenHandlerFactoryArgs {
            server: args.server,
            world: args.world,
            block: args.block,
            position: args.position,
            player: args.player,
        }) {
            args.player.increment_stat(
                pumpkin_data::statistic::StatisticCategory::Custom,
                pumpkin_data::statistic::CustomStatistic::InspectDispenser as i32,
                1,
            );
            args.player
                .open_handled_screen(factory.as_ref(), Some(*args.position));
        }
        BlockActionResult::Success
    }

    fn get_screen_handler_factory(
        &self,
        args: GetScreenHandlerFactoryArgs<'_>,
    ) -> Option<Box<dyn ScreenHandlerFactory>> {
        let block_entity = args.world.get_block_entity(args.position)?;
        let inventory = block_entity.get_inventory()?;
        Some(Box::new(DispenserScreenFactory(inventory)))
    }

    fn on_place(&self, args: OnPlaceArgs<'_>) -> BlockStateId {
        let mut props = DispenserLikeProperties::default(args.block);
        props.facing = args.player.get_entity().get_facing().opposite();
        props.to_state_id(args.block)
    }

    fn placed(&self, args: PlacedArgs<'_>) {
        let dispenser_block_entity = DispenserBlockEntity::new(*args.position);
        args.world
            .add_block_entity(Arc::new(dispenser_block_entity));
    }

    fn on_neighbor_update(&self, args: OnNeighborUpdateArgs<'_>) {
        let powered = block_receives_redstone_power(args.world, args.position)
            || block_receives_redstone_power(args.world, &args.position.up());

        let mut props =
            DispenserLikeProperties::from_state_id(args.world.get_block_state(args.position).id);

        if powered && !props.triggered {
            args.world
                .schedule_block_tick(args.block, *args.position, 4, TickPriority::Normal);
            props.triggered = true;
            args.world.set_block_state(
                args.position,
                props.to_state_id(args.block),
                BlockFlags::NOTIFY_LISTENERS,
            );
        } else if !powered && props.triggered {
            props.triggered = false;
            args.world.set_block_state(
                args.position,
                props.to_state_id(args.block),
                BlockFlags::NOTIFY_LISTENERS,
            );
        }
    }

    fn on_scheduled_tick(&self, args: OnScheduledTickArgs<'_>) {
        let (_block, state) = args.world.get_block_and_state(args.position);
        if let Some(block_entity) = args.world.get_block_entity(args.position) {
            block_entity.unpack_loot_for_access(args.world);
            let Some(dispenser) = block_entity.as_any().downcast_ref::<DispenserBlockEntity>()
            else {
                return;
            };

            if let Some((slot_index, mut item)) = dispenser.get_random_slot() {
                let props = DispenserLikeProperties::from_state_id(state.id);
                let ctx = DispenseContext {
                    world: args.world,
                    position: args.position,
                    facing: props.facing,
                };
                Self::dispense(&ctx, dispenser, &mut item);
                dispenser.set_stack(slot_index, item);
            } else {
                args.world
                    .sync_world_event(WorldEvent::SoundDispenserFail, *args.position, 0);
                args.world.emit_game_event(
                    GameEvent::BlockActivate.name(),
                    args.position.to_centered_f64(),
                );
            }
        }
    }

    fn get_comparator_output(&self, args: GetComparatorOutputArgs<'_>) -> Option<u8> {
        crate::block::container_comparator_output(&args)
    }
}

impl DispenserBlock {
    // Velocity values match the vanilla dispenser projectile settings.
    const DEFAULT_PROJECTILE_POWER: f64 = 1.1;
    const DEFAULT_PROJECTILE_UNCERTAINTY: f64 = 6.0;
    const POTION_PROJECTILE_POWER: f64 = 1.375;
    const POTION_PROJECTILE_UNCERTAINTY: f64 = 3.0;
    // Fire charges and wind charges share these values.
    const FIREBALL_PROJECTILE_POWER: f64 = 1.0;
    const FIREBALL_PROJECTILE_UNCERTAINTY: f64 = 6.666_666_5;
    const FIREWORK_PROJECTILE_POWER: f64 = 0.5;
    const FIREWORK_PROJECTILE_UNCERTAINTY: f64 = 1.0;

    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    fn dispense(ctx: &DispenseContext<'_>, dispenser: &DispenserBlockEntity, item: &mut ItemStack) {
        let mut event = crate::plugin::api::events::block::block_dispense::BlockDispenseEvent::new(
            *ctx.position,
            item.item.registry_key.to_string(),
        );
        if let Some(server) = ctx.world.server.upgrade() {
            server.plugin_manager.fire_blocking(&server, &mut event);
        }
        if event.cancelled {
            ctx.world
                .sync_world_event(WorldEvent::SoundDispenserFail, *ctx.position, 0);
            return;
        }

        // Still missing some specific dispenser behavior that you can find here:
        // https://minecraft.wiki/w/Dispenser#Usage
        let arrows = [
            Item::ARROW.id,
            Item::TIPPED_ARROW.id,
            Item::SPECTRAL_ARROW.id,
        ];
        let boats = BoatItem::ids();

        if arrows.contains(&item.item.id) {
            // Arrows
            Self::fire_arrow(ctx, item);
        } else if boats.contains(&item.item.id) {
            // Boats
            if !Self::dispense_boat(ctx, item) {
                Self::drop_item(ctx, item);
            }
        } else if MinecartItem::ids().contains(&item.item.id) {
            // Minecarts
            if !Self::dispense_minecart(ctx, item) {
                Self::drop_item(ctx, item);
            }
        } else if item.item.id == Item::ARMOR_STAND.id {
            // Armor stands
            if !Self::dispense_armor_stand(ctx, item) {
                Self::drop_item(ctx, item);
            }
        } else if item.item.id == Item::TNT.id {
            // TNT
            Self::dispense_tnt(ctx, item);
        } else if item.item.id == Item::SNOWBALL.id {
            Self::dispense_snowball(ctx, item);
        } else if item.item.id == Item::ICE_BALL.id {
            Self::dispense_ice_ball(ctx, item);
        } else if [Item::EGG.id, Item::BLUE_EGG.id, Item::BROWN_EGG.id].contains(&item.item.id) {
            Self::dispense_egg(ctx, item);
        } else if item.item.id == Item::SPLASH_POTION.id {
            Self::dispense_splash_potion(ctx, item);
        } else if item.item.id == Item::LINGERING_POTION.id {
            Self::dispense_lingering_potion(ctx, item);
        } else if item.item.id == Item::FIRE_CHARGE.id {
            Self::dispense_fire_charge(ctx, item);
        } else if item.item.id == Item::WIND_CHARGE.id {
            Self::dispense_wind_charge(ctx, item);
        } else if item.item.id == Item::FIREWORK_ROCKET.id {
            Self::dispense_firework_rocket(ctx, item);
        } else if item.item.id == Item::BUCKET.id {
            // Empty buckets pick up the fluid in front of the dispenser
            Self::dispense_empty_bucket(ctx, dispenser, item);
        } else if FilledBucketItem::ids().contains(&item.item.id) {
            // Filled buckets place their fluid in front of the dispenser
            Self::dispense_filled_bucket(ctx, item);
        } else if item.item.id == Item::FLINT_AND_STEEL.id {
            // Flint and steel light fires and prime TNT
            Self::dispense_flint_and_steel(ctx, item);
        } else if item.item.id == Item::HONEYCOMB.id {
            // Honeycombs wax copper blocks
            Self::dispense_honeycomb(ctx, item);
        } else if entity_from_egg(item.item.id).is_some() {
            // Spawn eggs
            Self::dispense_spawn_egg(ctx, item);
        } else if item.item.id == Item::SHEARS.id {
            // Shears harvest full beehives and shear sheep
            Self::dispense_shears(ctx, item);
        } else if item.item.id == Item::GLASS_BOTTLE.id {
            // Glass bottles fill from water and full beehives
            if !Self::dispense_glass_bottle(ctx, dispenser, item) {
                // 26.4 `glass_bottle.json`: a failed fill falls back to `drop_item`
                Self::drop_item(ctx, item);
            }
        } else if is_water_bottle(item) {
            // Water bottles convert dirt-likes into mud
            if !Self::dispense_water_bottle(ctx, item) {
                Self::drop_item(ctx, item);
            }
        } else if item.item.id == Item::GLOWSTONE.id {
            match Self::dispense_glowstone(ctx, item) {
                Some(true) => Self::play_dispense_effects(ctx, WorldEvent::SoundDispenserDispense),
                Some(false) => Self::play_dispense_effects(ctx, WorldEvent::SoundDispenserFail),
                None => Self::drop_item(ctx, item),
            }
        } else if item.item.id == Item::WITHER_SKELETON_SKULL.id {
            // Placed only when it completes a wither, otherwise worn as a helmet
            Self::dispense_mob_head(ctx, item, &Block::WITHER_SKELETON_SKULL);
        } else if item.item.id == Item::CARVED_PUMPKIN.id {
            // Placed only when it completes a golem, otherwise worn as a helmet
            Self::dispense_mob_head(ctx, item, &Block::CARVED_PUMPKIN);
        } else if Block::from_item_id(item.item.id)
            .is_some_and(|block| block.has_tag(&tag::Block::MINECRAFT_SHULKER_BOXES))
        {
            // Shulker boxes place themselves
            if !Self::dispense_shulker_box(ctx, item) {
                Self::play_dispense_effects(ctx, WorldEvent::SoundDispenserFail);
            }
        } else if Self::dispense_equipment(ctx, item) {
            // Armor, elytra, heads, saddles, horse/wolf armor and llama carpets
            Self::play_dispense_effects(ctx, WorldEvent::SoundDispenserDispense);
        } else if item.item.id == Item::EXPERIENCE_BOTTLE.id {
            // Experience bottles (bottles o' enchanting) are thrown like splash potions
            Self::dispense_experience_bottle(ctx, item);
        } else if item.item.id == Item::BONE_MEAL.id {
            // `DispenseItemBehavior` bone meal: grow the block in front, else water plants there
            let front = Self::target_position(ctx);
            if crate::item::items::bone_meal::BoneMealItem::grow_crop(item, ctx.world, &front)
                || crate::item::items::bone_meal::BoneMealItem::grow_water_plant(
                    item,
                    ctx.world,
                    &front,
                    ctx.facing.to_block_direction(),
                )
            {
                ctx.world
                    .sync_world_event(WorldEvent::ParticlesAndSoundPlantGrowth, front, 15);
                Self::play_dispense_effects(ctx, WorldEvent::SoundDispenserDispense);
            } else {
                Self::play_dispense_effects(ctx, WorldEvent::SoundDispenserFail);
            }
        } else if item.item.id == Item::CHEST.id && Self::dispense_chest(ctx, item) {
            // Chests go onto tamed donkeys, mules and llamas
            Self::play_dispense_effects(ctx, WorldEvent::SoundDispenserDispense);
        } else if item.item.id == Item::BRUSH.id {
            // Brushes brush armadillos, and are never dropped
            let event = if Self::dispense_brush(ctx, item) {
                WorldEvent::SoundDispenserDispense
            } else {
                WorldEvent::SoundDispenserFail
            };
            Self::play_dispense_effects(ctx, event);
        } else if Self::dispense_to_sulfur_cube(ctx, item) {
            // Blocks a sulfur cube can swallow
            Self::play_dispense_effects(ctx, WorldEvent::SoundDispenserDispense);
        } else {
            // Default / Drop
            Self::drop_item(ctx, item);
        }
    }

    // Vanilla default `DispenseConfig` position: 0.7 blocks out, 0.1 up.
    fn projectile_spawn_position(ctx: &DispenseContext<'_>) -> Vector3<f64> {
        ctx.position
            .to_centered_f64()
            .add(&(to_normal(ctx.facing) * 0.7))
            .add(&Vector3::new(0.0, 0.1, 0.0))
    }

    // Fire charge and wind charge `DispenseConfig` position: 1 block out.
    fn charge_spawn_position(ctx: &DispenseContext<'_>) -> Vector3<f64> {
        ctx.position.to_centered_f64().add(&to_normal(ctx.facing))
    }

    fn launch_thrown(
        ctx: &DispenseContext<'_>,
        thrown: &ThrownItemEntity,
        power: f64,
        uncertainty: f64,
    ) {
        let facing = to_normal(ctx.facing);
        thrown.set_velocity(facing.x, facing.y, facing.z, power, uncertainty);
    }

    /// Spawns a dispensed projectile and plays the 26.4 `shoot_projectile` success effects:
    /// the behaviour's launch sound (or `block.dispenser.launch`) plus the shoot-smoke animation.
    /// `behavior` names the `dispense_behavior` entry the projectile uses (`default_projectile`,
    /// `thrown_potion`, `fire_charge`, `wind_charge`, `firework_rocket`).
    fn finish_projectile_launch(
        ctx: &DispenseContext<'_>,
        projectile: Arc<dyn EntityBase>,
        behavior: &str,
    ) {
        ctx.world.spawn_entity(projectile);
        let config = shoot_projectile(behavior).unwrap_or(&DEFAULT_PROJECTILE);
        Self::play_launch_sound(ctx, config);
        ctx.world.sync_world_event(
            WorldEvent::ParticlesShootSmoke,
            *ctx.position,
            to_data3d(ctx.facing),
        );
    }

    fn play_launch_sound(ctx: &DispenseContext<'_>, config: &ShootProjectile) {
        const DEFAULT_LAUNCH_VOLUME: f32 = 1.0;
        const DEFAULT_LAUNCH_PITCH: f32 = 1.2;
        let position = ctx
            .position
            .to_centered_f64()
            .add(&(to_normal(ctx.facing) * 0.5));
        let mut random = RandomGenerator::Xoroshiro(Xoroshiro::from_seed(get_seed()));
        let (sound, volume, pitch) = config.sound.as_ref().map_or(
            (
                Sound::BlockDispenserLaunch,
                DEFAULT_LAUNCH_VOLUME,
                DEFAULT_LAUNCH_PITCH,
            ),
            |sound| {
                (
                    sound.sound,
                    sound.volume.get(&mut random),
                    sound.pitch.get(&mut random),
                )
            },
        );
        ctx.world
            .play_sound_fine(sound, SoundCategory::Blocks, &position, volume, pitch);
    }

    fn play_dispense_effects(ctx: &DispenseContext<'_>, sound_event: WorldEvent) {
        ctx.world.sync_world_event(sound_event, *ctx.position, 0);
        Self::play_dispense_animation(ctx);
    }

    fn play_dispense_animation(ctx: &DispenseContext<'_>) {
        ctx.world.sync_world_event(
            WorldEvent::ParticlesShootSmoke,
            *ctx.position,
            to_data3d(ctx.facing),
        );
    }

    fn fire_arrow(ctx: &DispenseContext<'_>, item: &mut ItemStack) {
        let projectile = item.split(1);

        let facing = to_normal(ctx.facing);
        let arrow_entity = Entity::new(
            ctx.world.clone(),
            Self::projectile_spawn_position(ctx),
            ArrowEntity::entity_type_for_item(projectile.item),
        );
        let arrow =
            ArrowEntity::new_with_item(arrow_entity, None, &projectile, ArrowPickup::Allowed);
        arrow.apply_on_projectile_spawned(&projectile);

        arrow.set_velocity(
            facing.x,
            facing.y,
            facing.z,
            Self::DEFAULT_PROJECTILE_POWER,
            Self::DEFAULT_PROJECTILE_UNCERTAINTY,
        );

        Self::finish_projectile_launch(ctx, Arc::new(arrow), "default_projectile");
    }

    fn target_position(ctx: &DispenseContext<'_>) -> BlockPos {
        let facing = to_normal(ctx.facing);
        ctx.position.offset(Vector3::new(
            facing.x as i32,
            facing.y as i32,
            facing.z as i32,
        ))
    }

    fn has_room_for(
        ctx: &DispenseContext<'_>,
        spawn_pos: Vector3<f64>,
        size: &EntityDimensions,
    ) -> bool {
        let bounding_box = BoundingBox::new_from_pos(spawn_pos.x, spawn_pos.y, spawn_pos.z, size);
        ctx.world.is_space_empty(bounding_box)
            && ctx.world.get_entities_at_box(&bounding_box).is_empty()
    }

    /// Vanilla `BoatDispenseItemBehavior.execute`: no room check, the boat is placed relative to the dispenser centre.
    fn dispense_boat(ctx: &DispenseContext<'_>, item: &mut ItemStack) -> bool {
        let target = Self::target_position(ctx);
        let is_water = |id: u16| id == Fluid::WATER.id || id == Fluid::FLOWING_WATER.id;

        let y_offset = if is_water(ctx.world.get_fluid(&target).id) {
            1.0
        } else if ctx.world.get_block_state(&target).is_air()
            && is_water(ctx.world.get_fluid(&target.down()).id)
        {
            0.0
        } else {
            return false;
        };

        let entity_type = BoatItem::item_to_entity(item.item);
        let step = to_normal(ctx.facing);
        let distance = 0.5625 + f64::from(entity_type.dimension[0]) / 2.0;
        let center = ctx.position.to_centered_f64();
        let spawn_pos = Vector3::new(
            step.x.mul_add(distance, center.x),
            step.y.mul_add(1.125, center.y) + y_offset,
            step.z.mul_add(distance, center.z),
        );

        let _ = item.split(1);
        let entity = Entity::new(ctx.world.clone(), spawn_pos, entity_type);
        // `Direction.toYRot`: south 0, west 90, north 180, east 270
        let yaw = match ctx.facing {
            Facing::West => 90.0,
            Facing::North => 180.0,
            Facing::East => 270.0,
            _ => 0.0,
        };
        entity.set_rotation(yaw, 0.0);
        ctx.world.spawn_entity(Arc::new(BoatEntity::new(entity)));

        // vanilla `DefaultDispenseItemBehavior.dispense`: the click sound and the smoke particles
        Self::play_dispense_effects(ctx, WorldEvent::SoundDispenserDispense);
        true
    }

    fn dispense_armor_stand(ctx: &DispenseContext<'_>, item: &mut ItemStack) -> bool {
        let target = Self::target_position(ctx);
        let spawn_pos = target.to_f64();
        let dimensions = EntityDimensions::new(
            EntityType::ARMOR_STAND.dimension[0],
            EntityType::ARMOR_STAND.dimension[1],
            EntityType::ARMOR_STAND.eye_height,
        );
        if !Self::has_room_for(ctx, spawn_pos, &dimensions) {
            return false;
        }

        let _ = item.split(1);
        let facing = to_normal(ctx.facing);
        let entity = Entity::new(ctx.world.clone(), spawn_pos, &EntityType::ARMOR_STAND);
        entity.set_rotation(facing.x.atan2(facing.z) as f32 * 57.295_776, 0.0);

        ctx.world.play_sound(
            Sound::EntityArmorStandPlace,
            SoundCategory::Blocks,
            &spawn_pos,
        );
        ctx.world
            .spawn_entity(Arc::new(ArmorStandEntity::new(entity)));

        // vanilla `DefaultDispenseItemBehavior.dispense`: the click sound and the smoke particles
        Self::play_dispense_effects(ctx, WorldEvent::SoundDispenserDispense);
        true
    }

    fn dispense_tnt(ctx: &DispenseContext<'_>, item: &mut ItemStack) {
        // Vanilla keeps the item and plays the fail click when TNT is disabled.
        if !ctx.world.level_info.load().game_rules.tnt_explodes {
            Self::play_dispense_effects(ctx, WorldEvent::SoundDispenserFail);
            return;
        }

        let _ = item.split(1);
        let target = Self::target_position(ctx);

        let tnt = TNTEntity::primed(ctx.world, &target, TNTEntity::DEFAULT_FUSE);
        let spawn_pos = tnt.get_entity().pos.load();
        ctx.world.spawn_entity(tnt);
        ctx.world
            .play_sound(Sound::EntityTntPrimed, SoundCategory::Blocks, &spawn_pos);
        ctx.world
            .emit_game_event(GameEvent::EntityPlace.name(), target.to_centered_f64());

        Self::play_dispense_effects(ctx, WorldEvent::SoundDispenserDispense);
    }

    fn dispense_spawn_egg(ctx: &DispenseContext<'_>, item: &mut ItemStack) {
        let Some(entity_type) = entity_from_egg(item.item.id) else {
            return;
        };

        let spawn_pos = Self::target_position(ctx).to_f64();

        let mob = from_type(entity_type, spawn_pos, ctx.world, Uuid::new_v4());
        let yaw = wrap_degrees(rng().random::<f32>() * 360.0) % 360.0;
        mob.get_entity().set_rotation(yaw, 0.0);
        // A dispenser has no acting player, matching vanilla's null `user` for this source.
        prepare_egg_mob(
            item,
            &mob,
            ctx.world,
            crate::entity::mob::spawn::EntitySpawnReason::Dispenser,
            None,
        );

        // Vanilla SpawnEggItemBehavior keeps the egg when nothing spawned.
        if ctx
            .world
            .spawn_creature(mob, CreatureSpawnReason::DispenseEgg, None)
        {
            item.decrement(1);
        }

        // vanilla `DefaultDispenseItemBehavior.dispense`: the click sound and the smoke particles
        Self::play_dispense_effects(ctx, WorldEvent::SoundDispenserDispense);
    }

    fn dispense_snowball(ctx: &DispenseContext<'_>, item: &mut ItemStack) {
        let _ = item.split(1);
        let entity = Entity::new(
            ctx.world.clone(),
            Self::projectile_spawn_position(ctx),
            &EntityType::SNOWBALL,
        );
        let snowball = SnowballEntity::new(entity);
        Self::launch_thrown(
            ctx,
            &snowball.thrown,
            Self::DEFAULT_PROJECTILE_POWER,
            Self::DEFAULT_PROJECTILE_UNCERTAINTY,
        );
        Self::finish_projectile_launch(ctx, Arc::new(snowball), "default_projectile");
    }

    fn dispense_ice_ball(ctx: &DispenseContext<'_>, item: &mut ItemStack) {
        let projectile = item.split(1);
        let entity = Entity::new(
            ctx.world.clone(),
            Self::projectile_spawn_position(ctx),
            &EntityType::ICE_BALL,
        );
        let ice_ball = IceBallEntity::new(entity);
        ice_ball.set_item_stack(projectile);
        Self::launch_thrown(
            ctx,
            &ice_ball.thrown,
            Self::DEFAULT_PROJECTILE_POWER,
            Self::DEFAULT_PROJECTILE_UNCERTAINTY,
        );
        Self::finish_projectile_launch(ctx, Arc::new(ice_ball), "default_projectile");
    }

    fn dispense_egg(ctx: &DispenseContext<'_>, item: &mut ItemStack) {
        let projectile = item.split(1);
        let entity = Entity::new(
            ctx.world.clone(),
            Self::projectile_spawn_position(ctx),
            &EntityType::EGG,
        );
        let egg = EggEntity::new(entity);
        egg.set_item_stack(projectile);
        Self::launch_thrown(
            ctx,
            &egg.thrown,
            Self::DEFAULT_PROJECTILE_POWER,
            Self::DEFAULT_PROJECTILE_UNCERTAINTY,
        );
        Self::finish_projectile_launch(ctx, Arc::new(egg), "default_projectile");
    }

    fn dispense_splash_potion(ctx: &DispenseContext<'_>, item: &mut ItemStack) {
        let projectile = item.split(1);
        let entity = Entity::new(
            ctx.world.clone(),
            Self::projectile_spawn_position(ctx),
            &EntityType::SPLASH_POTION,
        );
        let potion = SplashPotionEntity::new(entity);
        potion.set_item_stack(projectile);
        Self::launch_thrown(
            ctx,
            &potion.thrown,
            Self::POTION_PROJECTILE_POWER,
            Self::POTION_PROJECTILE_UNCERTAINTY,
        );
        Self::finish_projectile_launch(ctx, Arc::new(potion), "thrown_potion");
    }

    fn dispense_lingering_potion(ctx: &DispenseContext<'_>, item: &mut ItemStack) {
        let projectile = item.split(1);
        let entity = Entity::new(
            ctx.world.clone(),
            Self::projectile_spawn_position(ctx),
            &EntityType::LINGERING_POTION,
        );
        let potion = LingeringPotionEntity::new(entity);
        potion.set_item_stack(projectile);
        Self::launch_thrown(
            ctx,
            &potion.thrown,
            Self::POTION_PROJECTILE_POWER,
            Self::POTION_PROJECTILE_UNCERTAINTY,
        );
        Self::finish_projectile_launch(ctx, Arc::new(potion), "thrown_potion");
    }

    fn dispense_fire_charge(ctx: &DispenseContext<'_>, item: &mut ItemStack) {
        let _ = item.split(1);
        let entity = Entity::new(
            ctx.world.clone(),
            Self::charge_spawn_position(ctx),
            &EntityType::SMALL_FIREBALL,
        );
        let fireball = SmallFireballEntity::new(entity);
        let facing = to_normal(ctx.facing);
        let dir = Vector3::new(
            triangle(&mut rng(), facing.x, 0.114_850_000_000_000_01),
            triangle(&mut rng(), facing.y, 0.114_850_000_000_000_01),
            triangle(&mut rng(), facing.z, 0.114_850_000_000_000_01),
        )
        .normalize();
        fireball.get_entity().set_velocity(dir);
        let len = dir.horizontal_length();
        fireball.get_entity().set_rotation(
            dir.x.atan2(dir.z) as f32 * 57.295_776,
            dir.y.atan2(len) as f32 * 57.295_776,
        );
        Self::finish_projectile_launch(ctx, Arc::new(fireball), "fire_charge");
    }

    fn dispense_wind_charge(ctx: &DispenseContext<'_>, item: &mut ItemStack) {
        let _ = item.split(1);
        let entity = Entity::new(
            ctx.world.clone(),
            Self::charge_spawn_position(ctx),
            &EntityType::WIND_CHARGE,
        );
        let thrown = ThrownItemEntity {
            entity,
            owner: ProjectileOwner::none(),
            collides_with_projectiles: false,
            has_hit: AtomicBool::new(false),
            gravity: WIND_CHARGE_GRAVITY,
        };
        Self::launch_thrown(
            ctx,
            &thrown,
            Self::FIREBALL_PROJECTILE_POWER,
            Self::FIREBALL_PROJECTILE_UNCERTAINTY,
        );
        Self::finish_projectile_launch(
            ctx,
            Arc::new(WindChargeEntity::new_normal(thrown)),
            "wind_charge",
        );
    }

    fn dispense_firework_rocket(ctx: &DispenseContext<'_>, item: &mut ItemStack) {
        let launched_stack = item.split(1);
        let facing = to_normal(ctx.facing);
        // Vanilla `getEntityJustOutsideOfBlockPos`.
        let position = ctx
            .position
            .to_centered_f64()
            .add(&(facing * 0.500_009_999_999_747_4));
        let entity = Entity::new(ctx.world.clone(), position, &EntityType::FIREWORK_ROCKET);
        let rocket = FireworkRocketEntity::new_with_stack(entity, launched_stack);
        rocket.set_shot_at_angle(true);

        // `FireworkRocketEntity` does not expose its inner projectile, so replicate
        // `ThrownItemEntity::set_velocity` here.
        let deviation = 0.017_227_5 * Self::FIREWORK_PROJECTILE_UNCERTAINTY;
        let velocity = Vector3::new(facing.x, facing.y, facing.z)
            .normalize()
            .add_raw(
                triangle(&mut rng(), 0.0, deviation),
                triangle(&mut rng(), 0.0, deviation),
                triangle(&mut rng(), 0.0, deviation),
            )
            .multiply(
                Self::FIREWORK_PROJECTILE_POWER,
                Self::FIREWORK_PROJECTILE_POWER,
                Self::FIREWORK_PROJECTILE_POWER,
            );
        let rocket_entity = rocket.get_entity();
        rocket_entity.set_velocity(velocity);
        rocket_entity.set_rotation(
            velocity.x.atan2(velocity.z) as f32 * 57.295_776,
            velocity.y.atan2(velocity.horizontal_length()) as f32 * 57.295_776,
        );

        Self::finish_projectile_launch(ctx, Arc::new(rocket), "firework_rocket");
    }

    fn dispense_empty_bucket(
        ctx: &DispenseContext<'_>,
        dispenser: &DispenserBlockEntity,
        item: &mut ItemStack,
    ) {
        let front = Self::target_position(ctx);
        let Some(filled) = try_pickup_fluid_at(ctx.world, front) else {
            Self::drop_item(ctx, item);
            return;
        };

        let sound = if filled == &Item::LAVA_BUCKET {
            Sound::ItemBucketFillLava
        } else if filled == &Item::POWDER_SNOW_BUCKET {
            Sound::ItemBucketFillPowderSnow
        } else {
            Sound::ItemBucketFill
        };
        ctx.world
            .play_block_sound(sound, SoundCategory::Blocks, front);
        Self::consume_with_remainder(ctx, dispenser, item, ItemStack::new(1, filled));
        Self::play_dispense_effects(ctx, WorldEvent::SoundDispenserDispense);
    }

    /// Places `stack` into the first empty slot, returning it back if every slot is occupied.
    /// The slot currently being dispensed from still holds its pre-dispense stack, so it is
    /// never considered free.
    fn add_to_first_free_slot(
        dispenser: &DispenserBlockEntity,
        stack: ItemStack,
    ) -> Option<ItemStack> {
        let mut items = dispenser
            .items
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for slot in items.iter_mut() {
            if slot.is_empty() {
                *slot = stack;
                dispenser.mark_dirty();
                return None;
            }
        }
        Some(stack)
    }

    fn dispense_filled_bucket(ctx: &DispenseContext<'_>, item: &mut ItemStack) {
        let front = Self::target_position(ctx);

        let emptied = if should_evaporate_in_nether(item.item, ctx.world) {
            play_bucket_evaporation(ctx.world, &front.to_f64());
            true
        } else {
            try_place_filled_bucket(
                ctx.world,
                item.item,
                *ctx.position,
                ctx.facing.to_block_direction(),
            )
        };

        if emptied {
            // Vanilla `BucketItem.emptyContents` -> `playEmptySound(null, ..)` (neutral for mob buckets)
            if !should_evaporate_in_nether(item.item, ctx.world) {
                crate::item::items::bucket::play_dispense_empty_sound(ctx.world, item.item, &front);
            }
            crate::item::items::bucket::spawn_bucket_mob(ctx.world, item.item, item, front, None);
            *item = ItemStack::new(1, &Item::BUCKET);
            Self::play_dispense_effects(ctx, WorldEvent::SoundDispenserDispense);
        } else {
            Self::drop_item(ctx, item);
        }
    }

    fn dispense_flint_and_steel(ctx: &DispenseContext<'_>, item: &mut ItemStack) {
        let front = Self::target_position(ctx);
        let front_block = ctx.world.get_block(&front);

        let ignited = if front_block == &Block::TNT {
            TNTBlock::prime(ctx.world, &front)
        } else {
            Ignition::ignite_block(
                |world: Arc<World>, pos: BlockPos, new_state_id: BlockStateId| {
                    world.set_block_state(&pos, new_state_id, BlockFlags::NOTIFY_ALL);
                },
                ctx.world,
                front,
                front,
                front_block,
            )
        };

        if ignited {
            ctx.world.play_sound_fine(
                Sound::ItemFlintandsteelUse,
                SoundCategory::Blocks,
                &front.to_centered_f64(),
                1.0,
                rand::rng().random::<f32>().mul_add(0.4, 0.8),
            );
            // `damage_item` already consumes the tool from the stack when it breaks.
            let _ = item.damage_item(1);
            // 26.4 `IgniteDispenseBehavior.playSuccessSound`: the flint sound replaces the 1000 click
            Self::play_dispense_animation(ctx);
        } else {
            Self::play_dispense_effects(ctx, WorldEvent::SoundDispenserFail);
        }
    }

    fn dispense_honeycomb(ctx: &DispenseContext<'_>, item: &mut ItemStack) {
        let front = Self::target_position(ctx);
        let front_block = ctx.world.get_block(&front);

        if try_wax_block(ctx.world, front, front_block) {
            item.decrement(1);
            Self::play_dispense_effects(ctx, WorldEvent::SoundDispenserDispense);
        } else {
            // vanilla falls back to the default behaviour: the honeycomb is dropped
            Self::drop_item(ctx, item);
        }
    }

    fn dispense_minecart(ctx: &DispenseContext<'_>, item: &mut ItemStack) -> bool {
        fn rail_is_ascending(world: &Arc<World>, pos: &BlockPos) -> Option<bool> {
            let (block, state_id) = world.get_block_and_state_id(pos);
            if !block.has_tag(&tag::Block::MINECRAFT_RAILS) {
                return None;
            }
            Some(if PoweredRailLikeProperties::handles_block_id(block.id) {
                PoweredRailLikeProperties::from_state_id(state_id)
                    .shape
                    .is_ascending()
            } else {
                RailLikeProperties::from_state_id(state_id)
                    .shape
                    .is_ascending()
            })
        }

        let target = Self::target_position(ctx);
        let height = if let Some(ascending) = rail_is_ascending(ctx.world, &target) {
            if ascending { 0.6 } else { 0.1 }
        } else if ctx.world.get_block_state(&target).is_air()
            && let Some(ascending) = rail_is_ascending(ctx.world, &target.down())
        {
            if ascending && ctx.facing != Facing::Down {
                -0.4
            } else {
                -0.9
            }
        } else {
            return false;
        };

        let entity_type = MinecartItem::item_to_entity(item.item);
        let _ = item.split(1);

        let normal = to_normal(ctx.facing);
        let center = ctx.position.to_centered_f64();
        let spawn_pos = Vector3::new(
            normal.x.mul_add(1.125, center.x),
            f64::from(ctx.position.0.y) + normal.y + height,
            normal.z.mul_add(1.125, center.z),
        );

        let entity = Entity::new(ctx.world.clone(), spawn_pos, entity_type);
        ctx.world
            .spawn_entity(Arc::new(MinecartEntity::new(entity)));

        // vanilla `DefaultDispenseItemBehavior.dispense`: the click sound and the smoke particles
        Self::play_dispense_effects(ctx, WorldEvent::SoundDispenserDispense);
        true
    }

    fn dispense_shears(ctx: &DispenseContext<'_>, item: &mut ItemStack) {
        if Self::shear_beehive(ctx, item) || Self::shear_entity_in_front(ctx, item) {
            // `damage_item` already consumes the tool from the stack when it breaks.
            let _ = item.damage_item(1);
            Self::play_dispense_effects(ctx, WorldEvent::SoundDispenserDispense);
        } else {
            Self::play_dispense_effects(ctx, WorldEvent::SoundDispenserFail);
        }
    }

    fn dispense_chest(ctx: &DispenseContext<'_>, item: &mut ItemStack) -> bool {
        let target_box = BoundingBox::from_block(&Self::target_position(ctx));
        for entity in ctx.world.get_entities_at_box(&target_box) {
            let Some(mob) = entity.get_mob() else {
                continue;
            };
            let Some(horse) = mob.as_abstract_horse() else {
                continue;
            };
            if !entity.get_entity().is_alive()
                || !horse.can_carry_chest()
                || horse.has_chest()
                || !mob.is_tamed()
            {
                continue;
            }
            horse.set_chest(true);
            horse.create_inventory();
            let kind = entity.get_entity().entity_type;
            let sound = if kind == &EntityType::MULE {
                Sound::EntityMuleChest
            } else if kind == &EntityType::LLAMA || kind == &EntityType::TRADER_LLAMA {
                Sound::EntityLlamaChest
            } else {
                Sound::EntityDonkeyChest
            };
            let pitch =
                (rand::rng().random::<f32>() - rand::rng().random::<f32>()).mul_add(0.2, 1.0);
            ctx.world.play_sound_fine(
                sound,
                SoundCategory::Blocks,
                &Self::target_position(ctx).to_centered_f64(),
                1.0,
                pitch,
            );
            item.decrement(1);
            return true;
        }
        false
    }

    /// Vanilla `SulfurCubeBlockDispenseItemBehavior`, the default for swallowable items that are not equippable.
    fn dispense_to_sulfur_cube(ctx: &DispenseContext<'_>, item: &mut ItemStack) -> bool {
        // chests have their own registered behaviour, equippables the equipment one
        if item.item.id == Item::CHEST.id
            || item.get_data_component::<EquippableImpl>().is_some()
            || !item
                .item
                .has_tag(&tag::Item::MINECRAFT_SULFUR_CUBE_SWALLOWABLE)
        {
            return false;
        }
        let target_box = BoundingBox::from_block(&Self::target_position(ctx));
        for entity in ctx.world.get_entities_at_box(&target_box) {
            if let Some(cube) = entity.cast_any().downcast_ref::<SulfurCubeEntity>()
                && cube.equip_item(item)
            {
                item.decrement(1);
                return true;
            }
        }
        false
    }

    fn dispense_brush(ctx: &DispenseContext<'_>, item: &mut ItemStack) -> bool {
        let target_box = BoundingBox::from_block(&Self::target_position(ctx));
        for entity in ctx.world.get_entities_at_box(&target_box) {
            if let Some(armadillo) = entity.cast_any().downcast_ref::<ArmadilloEntity>()
                && armadillo.shed_brushed_scute(item)
            {
                let _ = item.damage_item(16);
                return true;
            }
        }
        false
    }

    fn shear_beehive(ctx: &DispenseContext<'_>, tool: &ItemStack) -> bool {
        const FULL_HONEY_LEVEL: u8 = 5;

        let target = Self::target_position(ctx);
        let (block, state_id) = ctx.world.get_block_and_state_id(&target);
        if !block.has_tag(&tag::Block::MINECRAFT_BEEHIVES) {
            return false;
        }

        let mut props = BeeNestLikeProperties::from_state_id(state_id);
        if props.honey_level < FULL_HONEY_LEVEL {
            return false;
        }

        ctx.world
            .play_block_sound(Sound::BlockBeehiveShear, SoundCategory::Blocks, target);
        if let Some(table) = ctx.world.get_loot_table("minecraft:harvest/beehive") {
            let params = crate::world::loot::LootContextParameters {
                world: Some(ctx.world),
                position: Some(target.to_f64()),
                block_state: Some(pumpkin_data::BlockState::from_id(state_id)),
                tool: Some(tool.clone()),
                ..Default::default()
            };
            for stack in crate::world::loot::generate_loot_from_handle(&table, 0, &params) {
                Self::drop_at(ctx.world, target.to_centered_f64(), stack);
            }
        }

        props.honey_level = 0;
        ctx.world
            .set_block_state(&target, props.to_state_id(block), BlockFlags::NOTIFY_ALL);
        if let Some(entity) = ctx.world.get_block_entity(&target)
            && let Some(hive) = entity
                .as_any()
                .downcast_ref::<crate::block::entities::beehive::BeehiveBlockEntity>()
        {
            hive.release_all(
                ctx.world,
                crate::block::entities::beehive::BeeReleaseStatus::BeeReleased,
                None,
            );
        }

        true
    }

    fn shear_entity_in_front(ctx: &DispenseContext<'_>, tool: &ItemStack) -> bool {
        let target = Self::target_position(ctx);
        let target_box = BoundingBox::from_block(&target);

        for entity in ctx.world.get_entities_at_box(&target_box) {
            if shear_off_all_leashes(entity.as_ref(), entity.sound_source()) {
                return true;
            }
            if shear_shearable(entity.as_ref(), SoundCategory::Blocks, tool) {
                ctx.world
                    .emit_game_event(GameEvent::Shear.name(), target.to_centered_f64());
                return true;
            }
        }

        false
    }

    fn dispense_glass_bottle(
        ctx: &DispenseContext<'_>,
        dispenser: &DispenserBlockEntity,
        item: &mut ItemStack,
    ) -> bool {
        const FULL_HONEY_LEVEL: u8 = 5;

        let target = Self::target_position(ctx);
        let (block, state_id) = ctx.world.get_block_and_state_id(&target);

        if block.has_tag(&tag::Block::MINECRAFT_BEEHIVES) {
            let mut props = BeeNestLikeProperties::from_state_id(state_id);
            if props.honey_level < FULL_HONEY_LEVEL {
                return false;
            }

            Self::play_bottle_fill_sound(ctx);
            props.honey_level = 0;
            ctx.world
                .set_block_state(&target, props.to_state_id(block), BlockFlags::NOTIFY_ALL);
            Self::consume_with_remainder(
                ctx,
                dispenser,
                item,
                ItemStack::new(1, &Item::HONEY_BOTTLE),
            );
            Self::play_dispense_animation(ctx);
            return true;
        }

        let fluid = ctx.world.get_fluid(&target);
        if fluid.id == Fluid::WATER.id || fluid.id == Fluid::FLOWING_WATER.id {
            Self::play_bottle_fill_sound(ctx);
            Self::consume_with_remainder(ctx, dispenser, item, water_bottle());
            Self::play_dispense_animation(ctx);
            return true;
        }

        false
    }

    /// 26.4 `FillBottleDispenseBehavior.playSuccessSound`: at the dispenser's front face.
    fn play_bottle_fill_sound(ctx: &DispenseContext<'_>) {
        let offset = ctx.facing.to_block_direction().to_offset();
        let mut position = ctx.position.to_centered_f64();
        position.x += f64::from(offset.x) * 0.5;
        position.y += f64::from(offset.y) * 0.5;
        position.z += f64::from(offset.z) * 0.5;
        ctx.world.play_sound_fine(
            Sound::ItemBottleFill,
            SoundCategory::Blocks,
            &position,
            1.0,
            1.0,
        );
    }

    fn dispense_water_bottle(ctx: &DispenseContext<'_>, item: &mut ItemStack) -> bool {
        let target = Self::target_position(ctx);
        if !ctx
            .world
            .get_block(&target)
            .has_tag(&tag::Block::MINECRAFT_CONVERTIBLE_TO_MUD)
        {
            return false;
        }

        ctx.world.spawn_particle(
            target.to_centered_f64(),
            Vector3::new(0.5, 0.5, 0.5),
            1.0,
            5,
            Particle::Splash,
        );
        ctx.world
            .play_block_sound(Sound::ItemBottleEmpty, SoundCategory::Blocks, target);
        ctx.world
            .set_block_state(&target, Block::MUD.default_state.id, BlockFlags::NOTIFY_ALL);

        *item = ItemStack::new(1, &Item::GLASS_BOTTLE);
        Self::play_dispense_effects(ctx, WorldEvent::SoundDispenserDispense);
        true
    }

    fn dispense_glowstone(ctx: &DispenseContext<'_>, item: &mut ItemStack) -> Option<bool> {
        const MAX_CHARGES: u8 = 4;

        let target = Self::target_position(ctx);
        let (block, state_id) = ctx.world.get_block_and_state_id(&target);
        if block != &Block::RESPAWN_ANCHOR {
            return None;
        }

        let mut props = RespawnAnchorLikeProperties::from_state_id(state_id);
        if props.charges >= MAX_CHARGES {
            return Some(false);
        }

        props.charges += 1;
        let _ = item.split(1);
        ctx.world
            .set_block_state(&target, props.to_state_id(block), BlockFlags::NOTIFY_ALL);
        ctx.world.play_block_sound(
            Sound::BlockRespawnAnchorCharge,
            SoundCategory::Blocks,
            target,
        );

        Some(true)
    }

    fn dispense_experience_bottle(ctx: &DispenseContext<'_>, item: &mut ItemStack) {
        let projectile = item.split(1);
        let entity = Entity::new(
            ctx.world.clone(),
            Self::projectile_spawn_position(ctx),
            &EntityType::EXPERIENCE_BOTTLE,
        );
        let bottle = ExperienceBottleEntity::new(entity);
        bottle.set_item_stack(projectile);
        Self::launch_thrown(
            ctx,
            &bottle.thrown,
            Self::POTION_PROJECTILE_POWER,
            Self::POTION_PROJECTILE_UNCERTAINTY,
        );
        Self::finish_projectile_launch(ctx, Arc::new(bottle), "thrown_potion");
    }

    fn dispense_mob_head(ctx: &DispenseContext<'_>, item: &mut ItemStack, block: &'static Block) {
        let target = Self::target_position(ctx);

        let summons_mob = ctx.world.get_block_state(&target).is_air()
            && if block == &Block::WITHER_SKELETON_SKULL {
                find_wither_pattern(ctx.world, &target).is_some()
            } else {
                can_spawn_golem(ctx.world, &target)
            };

        if summons_mob {
            let state_id = if block == &Block::WITHER_SKELETON_SKULL {
                let mut props = SkeletonSkullLikeProperties::default(block);
                props.rotation = to_rotation16(ctx.facing);
                props.to_state_id(block)
            } else {
                block.default_state.id
            };

            let _ = item.split(1);
            ctx.world
                .set_block_state(&target, state_id, BlockFlags::NOTIFY_ALL);
            if block == &Block::WITHER_SKELETON_SKULL {
                crate::block::blocks::wither_skull::check_spawn(ctx.world, &target);
            }
            Self::play_dispense_effects(ctx, WorldEvent::SoundDispenserDispense);
        } else if Self::dispense_equipment(ctx, item) {
            Self::play_dispense_effects(ctx, WorldEvent::SoundDispenserDispense);
        } else {
            Self::play_dispense_effects(ctx, WorldEvent::SoundDispenserFail);
        }
    }

    #[expect(clippy::manual_midpoint, reason = "the rounding must match vanilla's")]
    fn dispense_shulker_box(ctx: &DispenseContext<'_>, item: &mut ItemStack) -> bool {
        let Some(block) = Block::from_item_id(item.item.id) else {
            return false;
        };

        let target = Self::target_position(ctx);
        if !ctx.world.get_block_state(&target).replaceable() {
            return false;
        }

        let mut props = EndRodLikeProperties::default(block);
        props.facing = if ctx.world.get_block_state(&target.down()).is_air() {
            ctx.facing
        } else {
            Facing::Up
        };

        let placed = item.split(1);
        ctx.world
            .set_block_state(&target, props.to_state_id(block), BlockFlags::NOTIFY_ALL);
        if let Some(block_entity) = ctx.world.get_block_entity(&target) {
            block_entity.apply_item_components(&placed);
        }
        // Vanilla `BlockItem.place` (via `DirectionalPlaceContext`): the place sound and the `BLOCK_PLACE` game event
        let sound_type = ctx.world.get_block_state(&target).get_sound_type();
        if let Some(place_sound) = sound_type.place_sound {
            ctx.world.play_sound_raw(
                place_sound as u16,
                pumpkin_data::sound::SoundCategory::Blocks,
                &target.to_centered_f64(),
                (sound_type.volume + 1.0) / 2.0,
                sound_type.pitch * 0.8,
            );
        }
        ctx.world.emit_game_event(
            pumpkin_data::game_event::GameEvent::BlockPlace.name(),
            target.to_centered_f64(),
        );
        Self::play_dispense_effects(ctx, WorldEvent::SoundDispenserDispense);

        true
    }

    fn dispense_equipment(ctx: &DispenseContext<'_>, item: &mut ItemStack) -> bool {
        let (slot, allowed_entities, equip_sound) = {
            let Some(equippable) = item.get_data_component::<EquippableImpl>() else {
                return false;
            };
            if !equippable.dispensable {
                return false;
            }
            (
                equippable.slot,
                equippable.allowed_entities.clone(),
                equippable.equip_sound.clone(),
            )
        };

        let target_box = BoundingBox::from_block(&Self::target_position(ctx));
        let players = ctx
            .world
            .get_players_at_box(&target_box)
            .into_iter()
            .map(|player| player as Arc<dyn EntityBase>);

        for entity in ctx
            .world
            .get_entities_at_box(&target_box)
            .into_iter()
            .chain(players)
        {
            let Some(living) = entity.get_living_entity() else {
                continue;
            };
            if !living.is_alive()
                || entity.is_spectator()
                || !is_allowed_entity(allowed_entities.as_ref(), entity.get_entity().entity_type)
                || entity.get_mob().is_some_and(|mob| {
                    !mob.can_use_slot(slot) || !mob.can_dispenser_equip_into_slot(slot)
                })
            {
                continue;
            }

            let mut equipment = living
                .entity_equipment
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if !equipment.get(slot).is_empty() {
                continue;
            }

            let stack = item.split(1);
            equipment.put(slot, stack.clone());
            drop(equipment);

            living.send_equipment_changes(&[(slot.clone(), stack)]);
            let pos = entity.get_entity().pos.load();
            ctx.world.emit_game_event(GameEvent::Equip.name(), pos);
            // Vanilla `LivingEntity.onEquipItem` plays the equip sound at the entity in its own sound source
            // (players: PLAYERS, mobs and armor stands: their entity type's source).
            // A silent entity plays no equip sound (`!this.isSilent()` in `onEquipItem`).
            let silent = entity.get_entity().is_silent();
            let category = entity.sound_source();
            if let Some(mob) = entity.get_mob() {
                let mob_entity = mob.get_mob_entity();
                mob_entity.set_guaranteed_drop(slot);
                mob_entity
                    .persistence_required
                    .store(true, std::sync::atomic::Ordering::Relaxed);
                if !silent {
                    match mob.get_equip_sound(slot) {
                        Some(sound) => ctx.world.play_sound(sound, category, &pos),
                        None => {
                            if let Some(equip_sound) = &equip_sound {
                                ctx.world.play_sound_event(equip_sound, category, &pos);
                            }
                        }
                    }
                }
            } else if !silent && let Some(equip_sound) = &equip_sound {
                ctx.world.play_sound_event(equip_sound, category, &pos);
            }

            return true;
        }

        false
    }

    fn consume_with_remainder(
        ctx: &DispenseContext<'_>,
        dispenser: &DispenserBlockEntity,
        item: &mut ItemStack,
        remainder: ItemStack,
    ) {
        item.decrement(1);
        if item.is_empty() {
            *item = remainder;
        } else if let Some(rest) = Self::add_to_first_free_slot(dispenser, remainder) {
            Self::eject_item(ctx, rest);
        }
    }

    fn drop_at(world: &Arc<World>, position: Vector3<f64>, stack: ItemStack) {
        let entity = Entity::new(world.clone(), position, &EntityType::ITEM);
        world.spawn_entity(Arc::new(ItemEntity::new(entity, stack)));
    }

    fn drop_item(ctx: &DispenseContext<'_>, item: &mut ItemStack) {
        Self::drop_item_with_sound(ctx, item, WorldEvent::SoundDispenserDispense);
    }

    fn drop_item_with_sound(ctx: &DispenseContext<'_>, item: &mut ItemStack, sound: WorldEvent) {
        let drop_item = item.split(1);
        Self::eject_item(ctx, drop_item);
        Self::play_dispense_effects(ctx, sound);
    }

    fn eject_item(ctx: &DispenseContext<'_>, stack: ItemStack) {
        let facing = to_normal(ctx.facing);
        let mut position = ctx.position.to_centered_f64().add(&(facing * 0.7));

        position.y -= match ctx.facing {
            Facing::Up | Facing::Down => 0.125,
            _ => 0.15625,
        };

        let entity = Entity::new(ctx.world.clone(), position, &EntityType::ITEM);
        let rd = rng().random::<f64>().mul_add(0.1, 0.2);

        let velocity = Vector3::new(
            triangle(&mut rng(), facing.x * rd, 0.017_227_5 * 6.),
            triangle(&mut rng(), 0.2, 0.017_227_5 * 6.),
            triangle(&mut rng(), facing.z * rd, 0.017_227_5 * 6.),
        );

        // vanilla `DefaultDispenseItemBehavior.spawnItem` never sets a pickup delay (0)
        let item_entity = Arc::new(ItemEntity::new_with_velocity(entity, stack, velocity, 0));
        ctx.world.spawn_entity(item_entity);
    }
}
