use crate::entity::player::Player;
use crate::entity::player::advancement::PlayerAdvancement;
use crate::entity::player::advancement::context;
use crate::entity::player::advancement::predicate::{self, CriterionConditions};
use pumpkin_util::math::position::BlockPos;

/// The killed entity's head stack; `ItemStack` has no `Debug`, so this wrapper prints only its item id.
#[derive(Clone)]
pub struct HeadItem(pub pumpkin_data::item_stack::ItemStack);

impl std::fmt::Debug for HeadItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("HeadItem").field(&self.0.item.id).finish()
    }
}

#[derive(Debug, Clone)]
pub enum AdvancementTrigger {
    InventoryChanged,
    PlayerKilledEntity {
        entity_type_resource: String,
        /// The killed entity's head stack (`None` for a non-living entity), for `equipment.head`.
        head_item: Option<HeadItem>,
    },
    SniperDuel,
    /// Vanilla `KilledByArrowTrigger`: the registry names of the victims (entity types) and the weapon item id.
    KilledByArrow {
        victims: Vec<&'static str>,
        weapon: Option<String>,
    },
    /// Vanilla `TargetBlockTrigger`: redstone power of the hit and the horizontal distance between the shooter and the
    /// projectile.
    TargetBlockHit {
        signal: i32,
        horizontal_distance: f64,
    },
    /// Vanilla `AnyBlockInteractionTrigger`: a consumed right click on a block.
    AnyBlockUse,
    /// Vanilla `DefaultBlockInteractionTrigger`: a consumed block use without an item.
    DefaultBlockUse,
    EnterDimension {
        from: String,
        dimension: String,
    },
    SleptInBed,
    ConsumeItem {
        item_id: String,
    },
    PlacedBlock {
        block_id: String,
    },
    EnterBlock {
        block_id: String,
    },
    FishedItem {
        item_id: String,
    },
    DeflectedDamage,
    /// A player took damage (`minecraft:entity_hurt_player`): the damage before armor / effects reduce it.
    EntityHurtPlayer {
        amount: f64,
        context: Option<predicate::DamageContext>,
    },
    /// Vanilla `Entity.awardKillScore` of the kill credit: `entity_killed_player`, the killer and the killing blow.
    PlayerKilled {
        context: Option<predicate::DamageContext>,
    },
    BredAnimal {
        parent_type: String,
    },
    /// Vanilla `UsedEnderEyeTrigger.trigger(player, pos)`: `target` is the block the eye flies to.
    LaunchedEyeOfEnder {
        target: BlockPos,
    },
    GlowedSign,
    DealtOverkillDamage,
    /// vanilla `PlayerHurtEntityTrigger`: the damage the player dealt (before armor) to an entity
    PlayerHurtEntity {
        dealt: f64,
    },
    /// vanilla `PlayerHurtEntityTrigger` for a damage source the player causes without being its direct entity
    /// (projectiles, ...): matched against the source's type, tags and entities
    PlayerHurtEntityBy {
        dealt: f64,
        context: predicate::DamageContext,
    },
    CuredZombieVillager,
    AllayDropItemOnBlock {
        block_id: String,
        item_id: String,
    },
    ThrownItemPickedUpByPlayer {
        thrower_type: String,
    },
    Location,
    ItemUsedOnBlock {
        block_id: String,
        item_id: String,
        state: Option<(String, String)>,
        smokey: Option<bool>,
        biome: Option<String>,
    },
    TameAnimal {
        entity_type: String,
    },
    FilledBucket {
        item_id: String,
    },
    UsingItem {
        item_id: String,
        looking_at: Option<String>,
    },
    ConstructBeacon {
        level: i32,
    },
    SlideDownBlock {
        block_id: String,
    },
    RecipeCrafted {
        recipe_id: String,
    },
    RecipeUnlocked {
        recipe_id: String,
    },
    PlayerGeneratesContainerLoot {
        loot_table_id: String,
    },
    EnchantedItem {
        levels: i32,
    },
    BrewedPotion,
    ItemDurabilityChanged {
        item_id: String,
        vehicle_type: Option<String>,
        /// Vanilla `max_damage - new_damage`.
        durability: i64,
        /// Vanilla `old_damage - new_damage`.
        delta: i64,
    },
    Levitation {
        distance_y: f64,
    },
    FallFromHeight {
        distance_y: f64,
        from_y: f64,
        to_y: f64,
    },
    FallAfterExplosion {
        distance_y: f64,
        cause: String,
    },
    NetherTravel {
        distance_horizontal: f64,
    },
    RideEntityInLava {
        distance_horizontal: f64,
        dimension: String,
        vehicle_type: Option<String>,
    },
    ShotCrossbow {
        item_id: String,
    },
    AvoidVibration,
    BeeNestDestroyed {
        block_id: String,
        num_bees_inside: i32,
    },
    ChanneledLightning {
        victim_types: Vec<String>,
    },
    LightningStrike {
        bystander_type: Option<String>,
        blocks_set_on_fire: i32,
        distance: f64,
    },
    KillMobNearSculkCatalyst,
    HeroOfTheVillage,
    PlayerInteractedWithEntity {
        entity_type: String,
        item_id: String,
        is_baby: bool,
        player_wearing_safe_armor: bool,
    },
    ThrownItemPickedUpByEntity {
        entity_type: String,
        item_id: String,
        is_baby: bool,
        player_wearing_safe_armor: bool,
    },
    PlayerShearedEquipment {
        entity_type: String,
        item_id: String,
    },
    StartedRiding {
        vehicle_type: Option<String>,
        passenger_type: Option<String>,
    },
    SummonedEntity {
        entity_type: String,
    },
    CrafterRecipeCrafted {
        recipe_id: String,
    },
    EffectsChanged {
        /// The entity type that gave the effect, when one did.
        source: Option<&'static str>,
    },
    SpearMobs {
        count: i32,
    },
    UsedTotem {
        item_id: String,
    },
    Tick,
}

/// Triggers whose only condition is the `player` predicate (vanilla `PlayerTrigger`): a data pack criterion of these is
/// decided by that predicate alone.
const PLAYER_ONLY_TRIGGERS: &[&str] = &[
    "minecraft:location",
    "minecraft:tick",
    "minecraft:slept_in_bed",
    "minecraft:hero_of_the_village",
    "minecraft:avoid_vibration",
    "minecraft:started_riding",
    "minecraft:impossible",
];

impl Player {
    /// True when some advancement criterion of the player listens to `trigger_type` (lets a per-tick caller skip building
    /// the trigger context).
    pub fn has_criterion_listeners(&self, trigger_type: &str) -> bool {
        self.lock_advancements().is_some_and(|adv| {
            adv.active_listeners
                .get(trigger_type)
                .is_some_and(|listeners| !listeners.is_empty())
        })
    }

    /// Evaluates any active criteria listeners for the given trigger type against the provided predicate.
    ///
    /// A data pack criterion also has its `conditions` JSON tested against the live objects the trigger handed over
    /// (`trigger_advancement_with`), always including its `player` predicate. That runs without the advancement lock,
    /// because a `player` predicate may read the player's advancements itself.
    pub fn trigger_criterion_event(
        &self,
        trigger_type: &str,
        predicate_matcher: impl Fn(&CriterionConditions) -> bool,
    ) -> bool {
        let listeners = {
            // bounded wait: a busy lock used to drop the trigger to the next tick (game07 / prog01 one-tick grant lag)
            let Some(adv) = self.lock_advancements() else {
                return false;
            };
            match adv.active_listeners.get(trigger_type) {
                Some(listeners) if !listeners.is_empty() => listeners.clone(),
                _ => return true,
            }
        };
        let context = context::current();

        let mut matched = Vec::new();
        for listener in &listeners {
            let raw_ok = listener
                .raw
                .as_ref()
                .is_none_or(|raw| context::raw_matches(self, raw, context.as_ref()));
            if !raw_ok {
                continue;
            }
            // a trigger that handed over every field decides a data pack criterion through `raw_matches` alone
            let decided_by_raw = listener.raw.is_some()
                && (context.as_ref().is_some_and(|c| c.complete)
                    || PLAYER_ONLY_TRIGGERS.contains(&trigger_type));
            // A criterion without conditions (`AdvancementCondition::Empty`, converted to `Tick`) matches every firing
            // of its trigger (husbandry/root: any consumed item).
            if decided_by_raw
                || (trigger_type != "minecraft:tick"
                    && matches!(*listener.conditions, CriterionConditions::Tick))
                || predicate_matcher(&listener.conditions)
            {
                matched.push((listener.advancement, listener.criterion));
            }
        }

        if crate::parity_trace() {
            crate::trace_line(format_args!(
                "[PARITY_TRACE adv] {} {trigger_type} listeners={} matched={:?}",
                self.gameprofile.name,
                listeners.len(),
                matched
                    .iter()
                    .map(|(a, c)| format!("{}/{c}", a.id))
                    .collect::<Vec<_>>()
            ));
        }
        if matched.is_empty() {
            return true;
        }

        let to_finish = {
            let Some(mut adv) = self.lock_advancements() else {
                return false;
            };
            let Some(player) = adv.player.upgrade() else {
                return true;
            };
            let mut awards = Vec::with_capacity(matched.len());
            for (advancement, criterion) in matched {
                // the criterion may have been revoked or completed while the predicates ran
                let still_listening = adv.active_listeners.get(trigger_type).is_some_and(|l| {
                    l.iter()
                        .any(|l| l.advancement == advancement && l.criterion == criterion)
                });
                if !still_listening {
                    continue;
                }
                let award = adv.award(advancement, criterion);
                if award.completed {
                    awards.push((player.clone(), advancement, award));
                }
            }
            awards
        };

        for (player, advancement, award) in to_finish {
            PlayerAdvancement::finish_award(&player, advancement, award);
        }
        true
    }

    /// [`Self::trigger_advancement`] with the live objects of the trigger (see `advancement::context`).
    pub fn trigger_advancement_with(
        &self,
        trigger: AdvancementTrigger,
        context: context::TriggerContext,
    ) {
        context::with_context(context, || self.trigger_advancement(trigger));
    }

    /// Vanilla `TradeTrigger.trigger(player, villager, result)`: the `villager` predicate is evaluated in
    /// `EntityPredicate.createContext(player, villager)` (this = the trader, origin = the player's position).
    pub fn trigger_villager_trade(
        &self,
        villager: &dyn crate::entity::EntityBase,
        result: &pumpkin_data::item_stack::ItemStack,
    ) {
        let pos = self.living_entity.entity.pos.load();
        let world = self.world();
        let params = crate::world::loot::LootContextParameters {
            world: Some(&*world),
            this_entity: Some(villager),
            position: Some(pos),
            world_time: world.get_time_of_day().max(0) as u64,
            ..crate::world::loot::LootContextParameters::default()
        };
        // vanilla `TradeTrigger`: the `villager` and the traded `item`
        let context = context::TriggerContext::complete()
            .item("item", result.clone())
            .entity_of("villager", villager);
        context::with_context(context, || {
            self.trigger_criterion_event("minecraft:villager_trade", |cond| match cond {
                CriterionConditions::VillagerTrade {
                    player_min_y,
                    item,
                    villager: villager_predicate,
                } => {
                    player_min_y.is_none_or(|min| pos.y >= min)
                        && item.as_ref().is_none_or(|p| p.matches_stack(result))
                        && villager_predicate.as_ref().is_none_or(|p| {
                            crate::world::loot::evaluate_predicate_value(p, &params)
                        })
                }
                CriterionConditions::Custom { .. } => true,
                _ => false,
            })
        });
    }

    /// Evaluates data-driven advancement triggers for the player.
    #[expect(
        clippy::too_many_lines,
        reason = "dispatching all advancement triggers"
    )]
    pub fn trigger_advancement(&self, trigger: AdvancementTrigger) {
        match trigger {
            AdvancementTrigger::InventoryChanged => {
                // one entry per non-empty slot: registry key, count, enchantments (vanilla `ItemPredicate` input)
                struct Snap {
                    key: &'static str,
                    count: u32,
                    enchants: Vec<(&'static str, u32)>,
                    damage: Option<(i32, i32)>,
                    custom_name: Option<String>,
                    /// the stack, kept only while a loaded criterion has item component checks
                    stack: Option<pumpkin_data::item_stack::ItemStack>,
                }
                fn snap_of(stack: &pumpkin_data::item_stack::ItemStack) -> Snap {
                    let mut enchants = Vec::new();
                    if let Some(e) = stack
                        .get_data_component::<pumpkin_data::data_component_impl::EnchantmentsImpl>()
                    {
                        for (enchantment, level) in e.enchantment.iter() {
                            enchants.push((enchantment.registry_key, (*level).max(0) as u32));
                        }
                    }
                    Snap {
                        key: stack.item.registry_key,
                        count: u32::from(stack.item_count),
                        enchants,
                        damage: stack
                            .get_max_damage()
                            .map(|max| (stack.get_damage(), max)),
                        custom_name: stack
                            .get_data_component::<pumpkin_data::data_component_impl::CustomNameImpl>()
                            .map(|n| n.name.clone().get_text()),
                        stack: predicate::COMPONENT_CHECKS_PARSED
                            .load(std::sync::atomic::Ordering::Relaxed)
                            .then(|| stack.clone()),
                    }
                }
                let mut snaps: Vec<Snap> = Vec::new();
                let mut slots_full = 0;
                let mut slots_empty = 0;
                let mut slots_occupied = 0;

                let inventory_readable = true;
                {
                    let main_inv = {
                        let mut guard = None;
                        for attempt in 0..400u32 {
                            match self.inventory.main_inventory.try_read() {
                                Ok(g) => {
                                    guard = Some(g);
                                    break;
                                }
                                Err(std::sync::TryLockError::Poisoned(p)) => {
                                    guard = Some(p.into_inner());
                                    break;
                                }
                                Err(std::sync::TryLockError::WouldBlock) => {
                                    if attempt < 50 {
                                        std::thread::yield_now();
                                    } else {
                                        std::thread::sleep(std::time::Duration::from_micros(50));
                                    }
                                }
                            }
                        }
                        guard
                    };
                    let main_inv: Vec<_> = main_inv
                        .map(|g| g.iter().cloned().collect())
                        .unwrap_or_default();
                    for stack in &main_inv {
                        if stack.is_empty() {
                            slots_empty += 1;
                        } else {
                            slots_occupied += 1;
                            // vanilla `InventoryChangeTrigger`: a slot is full at its maximum stack size
                            if stack.item_count >= stack.get_max_stack_size() {
                                slots_full += 1;
                            }
                            snaps.push(snap_of(stack));
                        }
                    }
                }
                {
                    // vanilla `Inventory.getContainerSize()` is the 36 main slots plus feet, legs, chest, head and offhand
                    use pumpkin_data::data_component_impl::EquipmentSlot;
                    let equipment = self
                        .inventory
                        .entity_equipment
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    let mut present = 0;
                    for (slot, stack) in &equipment.equipment {
                        let counted = *slot == EquipmentSlot::FEET
                            || *slot == EquipmentSlot::LEGS
                            || *slot == EquipmentSlot::CHEST
                            || *slot == EquipmentSlot::HEAD
                            || *slot == EquipmentSlot::OFF_HAND;
                        if counted && !stack.is_empty() {
                            present += 1;
                            slots_occupied += 1;
                            if stack.item_count >= stack.get_max_stack_size() {
                                slots_full += 1;
                            }
                            snaps.push(snap_of(stack));
                        }
                    }
                    slots_empty += 5 - present;
                };
                let facts: Vec<predicate::ItemFacts<'_>> = snaps
                    .iter()
                    .map(|s| predicate::ItemFacts {
                        key: s.key,
                        count: s.count,
                        enchants: s.enchants.as_slice(),
                        damage: s.damage,
                        custom_name: s.custom_name.clone(),
                        stack: s.stack.as_ref(),
                    })
                    .collect();

                let delivered = self.trigger_criterion_event(
                    "minecraft:inventory_changed",
                    |cond| match cond {
                        CriterionConditions::InventoryChanged(pred) => {
                            pred.matches_facts(&facts, slots_full, slots_empty, slots_occupied)
                        }
                        CriterionConditions::Custom { .. } => true,
                        _ => false,
                    },
                );
                // a busy lock must not swallow the trigger: evaluate again next tick
                if !delivered || !inventory_readable {
                    self.inventory_changed
                        .store(true, std::sync::atomic::Ordering::Relaxed);
                }
            }

            AdvancementTrigger::Location => {
                let pos = self.position();
                let block_pos = BlockPos::new(
                    pos.x.floor() as i32,
                    pos.y.floor() as i32,
                    pos.z.floor() as i32,
                );
                let world = self.world();
                let biome = world.get_biome(&block_pos).registry_id;
                let dimension = world.dimension.minecraft_name;
                let step_pos = BlockPos::new(block_pos.0.x, block_pos.0.y - 1, block_pos.0.z);
                let step_block = Some(
                    pumpkin_data::Block::from_state_id(world.get_block_state(&step_pos).id).name,
                );
                let current_block =
                    pumpkin_data::Block::from_state_id(world.get_block_state(&block_pos).id).name;
                let stepping_block = if current_block == "powder_snow" {
                    Some("powder_snow")
                } else {
                    step_block
                };
                let feet_item = self
                    .living_entity
                    .entity_equipment
                    .lock()
                    .ok()
                    .and_then(|guard| {
                        guard
                            .equipment
                            .get(&pumpkin_data::data_component_impl::EquipmentSlot::FEET)
                            .filter(|stack| !stack.is_empty())
                            .map(|stack| stack.item.registry_key.to_string())
                    });

                self.trigger_criterion_event("minecraft:location", |cond| match cond {
                    CriterionConditions::Location(pred) => pred.matches(
                        (pos.x, pos.y, pos.z),
                        Some(biome),
                        Some(dimension),
                        step_block,
                        None,
                        None,
                        stepping_block,
                        feet_item.as_deref(),
                    ),
                    CriterionConditions::Custom { .. } => true,
                    _ => false,
                });
            }

            AdvancementTrigger::PlayerKilledEntity {
                entity_type_resource,
                head_item,
            } => {
                self.trigger_criterion_event("minecraft:player_killed_entity", |cond| match cond {
                    CriterionConditions::PlayerKilledEntity(pred) => {
                        pred.matches(&entity_type_resource, None, None)
                            && pred.matches_head_item(head_item.as_ref().map(|h| &h.0))
                    }
                    CriterionConditions::Custom { .. } => true,
                    _ => false,
                });
            }

            AdvancementTrigger::SniperDuel => {
                self.trigger_criterion_event("minecraft:player_killed_entity", |cond| match cond {
                    CriterionConditions::PlayerKilledEntity(pred) => {
                        pred.matches("minecraft:skeleton", Some(50.0), None)
                    }
                    CriterionConditions::Custom { .. } => true,
                    _ => false,
                });
            }

            AdvancementTrigger::KilledByArrow { victims, weapon } => {
                self.trigger_criterion_event("minecraft:killed_by_arrow", |cond| match cond {
                    CriterionConditions::KilledByArrow {
                        victims: victims_pred,
                        unique_types,
                        weapon: weapon_pred,
                    } => predicate::killed_by_arrow_matches(
                        victims_pred,
                        unique_types.as_ref(),
                        weapon_pred.as_ref(),
                        &victims,
                        weapon.as_deref(),
                    ),
                    CriterionConditions::Custom { .. } => true,
                    _ => false,
                });
            }

            AdvancementTrigger::AnyBlockUse => {
                self.trigger_criterion_event("minecraft:any_block_use", |cond| {
                    matches!(
                        cond,
                        CriterionConditions::AnyBlockUse | CriterionConditions::Custom { .. }
                    )
                });
            }

            AdvancementTrigger::DefaultBlockUse => {
                self.trigger_criterion_event("minecraft:default_block_use", |cond| {
                    matches!(
                        cond,
                        CriterionConditions::DefaultBlockUse | CriterionConditions::Custom { .. }
                    )
                });
            }

            AdvancementTrigger::EnterDimension { from, dimension } => {
                self.trigger_criterion_event("minecraft:changed_dimension", |cond| match cond {
                    CriterionConditions::ChangedDimension(pred) => {
                        pred.matches(Some(&from), &dimension)
                    }
                    CriterionConditions::Custom { .. } => true,
                    _ => false,
                });
            }

            AdvancementTrigger::SleptInBed => {
                self.trigger_criterion_event("minecraft:slept_in_bed", |_cond| true);
            }

            AdvancementTrigger::ConsumeItem { item_id } => {
                self.trigger_criterion_event("minecraft:consume_item", |cond| match cond {
                    CriterionConditions::ConsumeItem(pred) => pred.matches(&item_id, 1, &[]),
                    CriterionConditions::Custom { .. } => true,
                    _ => false,
                });
            }

            AdvancementTrigger::PlacedBlock { block_id } => {
                self.trigger_criterion_event("minecraft:placed_block", |cond| match cond {
                    CriterionConditions::PlacedBlock(pred) => pred.matches(&block_id, None),
                    CriterionConditions::Custom { .. } => true,
                    _ => false,
                });
            }

            AdvancementTrigger::EnterBlock { block_id } => {
                self.trigger_criterion_event("minecraft:enter_block", |cond| match cond {
                    CriterionConditions::EnterBlock(pred) => {
                        pred.matches(pumpkin_data::tag::RegistryKey::Block, &block_id)
                    }
                    CriterionConditions::Custom { .. } => true,
                    _ => false,
                });
            }

            AdvancementTrigger::FishedItem { item_id } => {
                self.trigger_criterion_event("minecraft:fishing_rod_hooked", |cond| match cond {
                    CriterionConditions::FishingRodHooked(pred) => pred.matches(&item_id, 1, &[]),
                    CriterionConditions::Custom { .. } => true,
                    _ => false,
                });
            }

            AdvancementTrigger::DeflectedDamage => {
                self.trigger_criterion_event("minecraft:entity_hurt_player", |cond| match cond {
                    CriterionConditions::EntityHurtPlayer(pred) => pred.matches(true, true, None),
                    CriterionConditions::Custom { .. } => true,
                    _ => false,
                });
            }

            AdvancementTrigger::EntityHurtPlayer { amount, context } => {
                self.trigger_criterion_event("minecraft:entity_hurt_player", |cond| match cond {
                    CriterionConditions::EntityHurtPlayer(pred) => {
                        pred.matches_in(context.as_ref(), false, false, Some(amount))
                    }
                    CriterionConditions::Custom { .. } => true,
                    _ => false,
                });
            }

            AdvancementTrigger::PlayerKilled { context } => {
                self.trigger_criterion_event("minecraft:entity_killed_player", |cond| match cond {
                    CriterionConditions::EntityKilledPlayer {
                        entity,
                        killing_blow,
                    } => {
                        let killer_ok = entity.as_ref().is_none_or(|m| {
                            context
                                .as_ref()
                                .and_then(|c| c.source_entity)
                                .is_some_and(|(t, _)| {
                                    m.matches(pumpkin_data::tag::RegistryKey::EntityType, t)
                                })
                        });
                        killer_ok && killing_blow.matches_in(context.as_ref(), false, false, None)
                    }
                    CriterionConditions::Custom { .. } => true,
                    _ => false,
                });
            }

            AdvancementTrigger::BredAnimal { parent_type } => {
                self.trigger_criterion_event("minecraft:bred_animals", |cond| match cond {
                    CriterionConditions::BredAnimals(pred) => pred.matches(&parent_type),
                    CriterionConditions::Custom { .. } => true,
                    _ => false,
                });
            }

            AdvancementTrigger::LaunchedEyeOfEnder { target } => {
                // Vanilla `UsedEnderEyeTrigger.trigger`: squared horizontal distance from the player to the
                // target block, `distance.matchesSqr`.
                let pos = self.living_entity.entity.pos.load();
                let dx = pos.x - f64::from(target.0.x);
                let dz = pos.z - f64::from(target.0.z);
                let dist_sqr = dx * dx + dz * dz;
                self.trigger_criterion_event("minecraft:used_ender_eye", |cond| match cond {
                    CriterionConditions::UsedEnderEye { distance } => {
                        distance.as_ref().is_none_or(|b| b.matches_sqr(dist_sqr))
                    }
                    CriterionConditions::Custom { .. } => true,
                    _ => false,
                });
            }

            AdvancementTrigger::GlowedSign => {
                self.trigger_criterion_event("minecraft:item_used_on_block", |_cond| true);
            }

            AdvancementTrigger::PlayerHurtEntity { dealt } => {
                self.trigger_criterion_event("minecraft:player_hurt_entity", |cond| match cond {
                    CriterionConditions::PlayerHurtEntity(pred) => {
                        pred.matches(false, false, Some(dealt))
                    }
                    CriterionConditions::Custom { .. } => true,
                    _ => false,
                });
            }

            AdvancementTrigger::PlayerHurtEntityBy { dealt, context } => {
                use pumpkin_data::tag::Taggable;
                // Pumpkin's `DamagePredicate.deflector` stands for the `is_projectile` type tag
                let projectile = context
                    .damage_type
                    .and_then(|t| t.is_tagged_with("minecraft:is_projectile"))
                    .unwrap_or(false);
                self.trigger_criterion_event("minecraft:player_hurt_entity", |cond| match cond {
                    CriterionConditions::PlayerHurtEntity(pred) => {
                        pred.matches_in(Some(&context), false, projectile, Some(dealt))
                    }
                    CriterionConditions::Custom { .. } => true,
                    _ => false,
                });
            }

            AdvancementTrigger::DealtOverkillDamage => {
                self.trigger_criterion_event("minecraft:player_hurt_entity", |cond| match cond {
                    CriterionConditions::PlayerHurtEntity(pred) => {
                        pred.matches(false, false, Some(100.0))
                    }
                    CriterionConditions::Custom { .. } => true,
                    _ => false,
                });
            }

            AdvancementTrigger::TargetBlockHit {
                signal,
                horizontal_distance,
            } => {
                self.trigger_criterion_event("minecraft:target_hit", |cond| match cond {
                    CriterionConditions::TargetHit(pred) => {
                        pred.matches(signal, Some(horizontal_distance))
                    }
                    CriterionConditions::Custom { .. } => true,
                    _ => false,
                });
            }

            AdvancementTrigger::CuredZombieVillager => {
                self.trigger_criterion_event("minecraft:cured_zombie_villager", |_cond| true);
            }

            AdvancementTrigger::AllayDropItemOnBlock { block_id, item_id } => {
                self.trigger_criterion_event(
                    "minecraft:allay_drop_item_on_block",
                    |cond| match cond {
                        CriterionConditions::AllayDropItemOnBlock(pred) => {
                            pred.matches(&block_id, &item_id, None, None, None)
                        }
                        CriterionConditions::Custom { .. } => true,
                        _ => false,
                    },
                );
            }

            AdvancementTrigger::ThrownItemPickedUpByPlayer { thrower_type } => {
                self.trigger_criterion_event("minecraft:thrown_item_picked_up_by_player", |cond| {
                    match cond {
                        CriterionConditions::ThrownItemPickedUpByPlayer(pred) => {
                            pred.matches(&thrower_type, None, None)
                        }
                        CriterionConditions::Custom { .. } => true,
                        _ => false,
                    }
                });
            }

            AdvancementTrigger::ItemUsedOnBlock {
                block_id,
                item_id,
                state,
                smokey,
                biome,
            } => {
                self.trigger_criterion_event("minecraft:item_used_on_block", |cond| match cond {
                    CriterionConditions::ItemUsedOnBlock(pred) => pred.matches(
                        &block_id,
                        &item_id,
                        state.as_ref().map(|(k, v)| (k.as_str(), v.as_str())),
                        smokey,
                        biome.as_deref(),
                    ),
                    CriterionConditions::Custom { .. } => true,
                    _ => false,
                });
            }

            AdvancementTrigger::TameAnimal { entity_type } => {
                self.trigger_criterion_event("minecraft:tame_animal", |cond| match cond {
                    CriterionConditions::TameAnimal(pred) => pred.matches(&entity_type, None, None),
                    CriterionConditions::Custom { .. } => true,
                    _ => false,
                });
            }

            AdvancementTrigger::FilledBucket { item_id } => {
                self.trigger_criterion_event("minecraft:filled_bucket", |cond| match cond {
                    CriterionConditions::FilledBucket(pred) => pred.matches(&item_id, 1, &[]),
                    CriterionConditions::Custom { .. } => true,
                    _ => false,
                });
            }

            AdvancementTrigger::UsingItem {
                item_id,
                looking_at,
            } => {
                self.trigger_criterion_event("minecraft:using_item", |cond| match cond {
                    CriterionConditions::UsingItem {
                        item,
                        looking_at: exp_look,
                    } => {
                        if !item.matches(&item_id, 1, &[]) {
                            return false;
                        }
                        if let Some(expected) = exp_look {
                            let Some(actual) = looking_at.as_deref() else {
                                return false;
                            };
                            if !expected.matches(pumpkin_data::tag::RegistryKey::EntityType, actual)
                            {
                                return false;
                            }
                        }
                        true
                    }
                    CriterionConditions::Custom { .. } => true,
                    _ => false,
                });
            }

            AdvancementTrigger::ConstructBeacon { level } => {
                self.trigger_criterion_event("minecraft:construct_beacon", |cond| match cond {
                    CriterionConditions::ConstructBeacon(pred) => pred.matches(level),
                    CriterionConditions::Custom { .. } => true,
                    _ => false,
                });
            }

            AdvancementTrigger::SlideDownBlock { block_id } => {
                self.trigger_criterion_event("minecraft:slide_down_block", |cond| match cond {
                    CriterionConditions::SlideDownBlock(pred) => {
                        pred.matches(pumpkin_data::tag::RegistryKey::Block, &block_id)
                    }
                    CriterionConditions::Custom { .. } => true,
                    _ => false,
                });
            }

            AdvancementTrigger::RecipeCrafted { recipe_id } => {
                self.trigger_criterion_event("minecraft:recipe_crafted", |cond| match cond {
                    CriterionConditions::RecipeCrafted(pred) => pred.matches(&recipe_id),
                    CriterionConditions::Custom { .. } => true,
                    _ => false,
                });
            }

            AdvancementTrigger::RecipeUnlocked { recipe_id } => {
                self.trigger_criterion_event("minecraft:recipe_unlocked", |cond| match cond {
                    CriterionConditions::RecipeUnlocked(pred) => pred.matches(&recipe_id),
                    CriterionConditions::Custom { .. } => true,
                    _ => false,
                });
            }

            AdvancementTrigger::PlayerGeneratesContainerLoot { loot_table_id } => {
                self.trigger_criterion_event("minecraft:player_generates_container_loot", |cond| {
                    match cond {
                        CriterionConditions::PlayerGeneratesContainerLoot(lt) => {
                            predicate::matches_id(lt, &loot_table_id)
                        }
                        CriterionConditions::Custom { .. } => true,
                        _ => false,
                    }
                });
            }

            AdvancementTrigger::EnchantedItem { .. } => {
                self.trigger_criterion_event("minecraft:enchanted_item", |_cond| true);
            }

            AdvancementTrigger::BrewedPotion => {
                self.trigger_criterion_event("minecraft:brewed_potion", |_cond| true);
            }

            AdvancementTrigger::ItemDurabilityChanged {
                item_id,
                vehicle_type,
                durability,
                delta,
            } => {
                self.trigger_criterion_event(
                    "minecraft:item_durability_changed",
                    |cond| match cond {
                        CriterionConditions::ItemDurabilityChanged {
                            item,
                            vehicle_type: exp_vt,
                            durability: exp_durability,
                            delta: exp_delta,
                        } => {
                            if !item.matches(&item_id, 1, &[]) {
                                return false;
                            }
                            if exp_durability
                                .as_ref()
                                .is_some_and(|b| !b.matches(durability))
                                || exp_delta.as_ref().is_some_and(|b| !b.matches(delta))
                            {
                                return false;
                            }
                            if let Some(expected) = exp_vt {
                                let Some(actual) = vehicle_type.as_deref() else {
                                    return false;
                                };
                                if !expected
                                    .matches(pumpkin_data::tag::RegistryKey::EntityType, actual)
                                {
                                    return false;
                                }
                            }
                            true
                        }
                        CriterionConditions::Custom { .. } => true,
                        _ => false,
                    },
                );
            }

            AdvancementTrigger::Levitation { distance_y } => {
                self.trigger_criterion_event("minecraft:levitation", |cond| match cond {
                    CriterionConditions::Levitation {
                        distance_y: Some(bounds),
                    } => bounds.matches(distance_y),
                    CriterionConditions::Levitation { distance_y: None }
                    | CriterionConditions::Custom { .. } => true,
                    _ => false,
                });
            }

            AdvancementTrigger::FallFromHeight {
                distance_y,
                from_y,
                to_y,
            } => {
                let fall = distance_y;
                self.trigger_criterion_event("minecraft:fall_from_height", |cond| match cond {
                    CriterionConditions::FallFromHeight {
                        distance_y,
                        start_y_min,
                        player_y_max,
                    } => {
                        distance_y_bounds_ok(distance_y.as_ref(), fall)
                            && start_y_min.is_none_or(|m| from_y >= m)
                            && player_y_max.is_none_or(|m| to_y <= m)
                    }
                    CriterionConditions::Custom { .. } => true,
                    _ => false,
                });
            }

            AdvancementTrigger::FallAfterExplosion { distance_y, cause } => {
                self.trigger_criterion_event("minecraft:fall_after_explosion", |cond| match cond {
                    CriterionConditions::FallAfterExplosion {
                        distance_y: Some(bounds),
                        cause_entity,
                    } => {
                        bounds.matches(distance_y)
                            && cause_entity
                                .as_ref()
                                .is_none_or(|c| predicate::matches_id(c, &cause))
                    }
                    CriterionConditions::FallAfterExplosion {
                        distance_y: None,
                        cause_entity,
                    } => cause_entity
                        .as_ref()
                        .is_none_or(|c| predicate::matches_id(c, &cause)),
                    CriterionConditions::Custom { .. } => true,
                    _ => false,
                });
            }

            AdvancementTrigger::NetherTravel {
                distance_horizontal,
            } => {
                self.trigger_criterion_event("minecraft:nether_travel", |cond| match cond {
                    CriterionConditions::NetherTravel {
                        distance_horizontal: Some(bounds),
                    } => bounds.matches(distance_horizontal),
                    CriterionConditions::NetherTravel {
                        distance_horizontal: None,
                    }
                    | CriterionConditions::Custom { .. } => true,
                    _ => false,
                });
            }

            AdvancementTrigger::RideEntityInLava {
                distance_horizontal,
                dimension,
                vehicle_type,
            } => {
                self.trigger_criterion_event("minecraft:ride_entity_in_lava", |cond| match cond {
                    CriterionConditions::RideEntityInLava {
                        distance_horizontal: exp_d,
                        dimension: exp_dim,
                        vehicle_type: exp_vt,
                    } => {
                        if let Some(d) = exp_d
                            && !d.matches(distance_horizontal)
                        {
                            return false;
                        }
                        if let Some(dim) = exp_dim
                            && !predicate::matches_id(dim, &dimension)
                        {
                            return false;
                        }
                        if let Some(vt) = exp_vt {
                            let Some(actual) = vehicle_type.as_deref() else {
                                return false;
                            };
                            if !vt.matches(pumpkin_data::tag::RegistryKey::EntityType, actual) {
                                return false;
                            }
                        }
                        true
                    }
                    CriterionConditions::Custom { .. } => true,
                    _ => false,
                });
            }

            AdvancementTrigger::ShotCrossbow { item_id } => {
                self.trigger_criterion_event("minecraft:shot_crossbow", |cond| match cond {
                    CriterionConditions::ShotCrossbow(pred) => pred.matches(&item_id, 1, &[]),
                    CriterionConditions::Custom { .. } => true,
                    _ => false,
                });
            }

            AdvancementTrigger::AvoidVibration => {
                self.trigger_criterion_event("minecraft:avoid_vibration", |_cond| true);
            }

            AdvancementTrigger::BeeNestDestroyed {
                block_id,
                num_bees_inside,
            } => {
                self.trigger_criterion_event("minecraft:bee_nest_destroyed", |cond| match cond {
                    CriterionConditions::BeeNestDestroyed {
                        block,
                        num_bees_inside: req_bees,
                    } => {
                        block
                            .as_ref()
                            .is_none_or(|b| predicate::matches_id(b, &block_id))
                            && req_bees.is_none_or(|r| num_bees_inside >= r)
                    }
                    CriterionConditions::Custom { .. } => true,
                    _ => false,
                });
            }

            AdvancementTrigger::ChanneledLightning { victim_types } => {
                self.trigger_criterion_event("minecraft:channeled_lightning", |cond| match cond {
                    // vanilla `ChanneledLightningTrigger.matches`: every predicate needs some victim that passes it
                    CriterionConditions::ChanneledLightning { victims: req } => {
                        req.iter().all(|r| {
                            victim_types
                                .iter()
                                .any(|v| r.as_ref().is_none_or(|r| predicate::matches_id(r, v)))
                        })
                    }
                    CriterionConditions::Custom { .. } => true,
                    _ => false,
                });
            }

            AdvancementTrigger::LightningStrike {
                bystander_type,
                blocks_set_on_fire,
                distance,
            } => {
                self.trigger_criterion_event("minecraft:lightning_strike", |cond| match cond {
                    CriterionConditions::LightningStrike {
                        bystander_type: req_b,
                        blocks_set_on_fire: req_fire,
                        distance_max,
                    } => {
                        if let Some(r) = req_b {
                            let Some(b) = bystander_type.as_deref() else {
                                return false;
                            };
                            if !predicate::matches_id(r, b) {
                                return false;
                            }
                        }
                        if let Some(f) = req_fire
                            && blocks_set_on_fire != *f
                        {
                            return false;
                        }
                        if let Some(max_d) = distance_max
                            && distance > *max_d
                        {
                            return false;
                        }
                        true
                    }
                    CriterionConditions::Custom { .. } => true,
                    _ => false,
                });
            }

            AdvancementTrigger::KillMobNearSculkCatalyst => {
                self.trigger_criterion_event("minecraft:kill_mob_near_sculk_catalyst", |_cond| {
                    let pos = self.position().to_block_pos();
                    let world = self.world();
                    for dx in -8..=8 {
                        for dy in -8..=8 {
                            for dz in -8..=8 {
                                let check = BlockPos::new(pos.0.x + dx, pos.0.y + dy, pos.0.z + dz);
                                if world.get_block(&check) == &pumpkin_data::Block::SCULK_CATALYST {
                                    return true;
                                }
                            }
                        }
                    }
                    false
                });
            }

            AdvancementTrigger::HeroOfTheVillage => {
                self.trigger_criterion_event("minecraft:hero_of_the_village", |_cond| true);
            }

            AdvancementTrigger::PlayerInteractedWithEntity {
                entity_type,
                item_id,
                is_baby,
                player_wearing_safe_armor,
            } => {
                self.trigger_criterion_event("minecraft:player_interacted_with_entity", |cond| {
                    match cond {
                        CriterionConditions::PlayerInteractedWithEntity {
                            entity,
                            item,
                            player,
                        } => {
                            if let Some(e) = entity
                                && !e.matches(&entity_type, None, Some(is_baby))
                            {
                                return false;
                            }
                            if let Some(i) = item
                                && !i.matches(&item_id, 1, &[])
                            {
                                return false;
                            }
                            if let Some(p) = player
                                && p.safe_armor_disallowed == Some(true)
                                && player_wearing_safe_armor
                            {
                                return false;
                            }
                            true
                        }
                        CriterionConditions::Custom { .. } => true,
                        _ => false,
                    }
                });
            }

            AdvancementTrigger::ThrownItemPickedUpByEntity {
                entity_type,
                item_id,
                is_baby,
                player_wearing_safe_armor,
            } => {
                self.trigger_criterion_event("minecraft:thrown_item_picked_up_by_entity", |cond| {
                    match cond {
                        CriterionConditions::ThrownItemPickedUpByEntity {
                            entity,
                            item,
                            player,
                        } => {
                            if let Some(e) = entity
                                && !e.matches(&entity_type, None, Some(is_baby))
                            {
                                return false;
                            }
                            if let Some(i) = item
                                && !i.matches(&item_id, 1, &[])
                            {
                                return false;
                            }
                            if let Some(p) = player
                                && p.safe_armor_disallowed == Some(true)
                                && player_wearing_safe_armor
                            {
                                return false;
                            }
                            true
                        }
                        CriterionConditions::Custom { .. } => true,
                        _ => false,
                    }
                });
            }

            AdvancementTrigger::PlayerShearedEquipment {
                entity_type,
                item_id,
            } => {
                self.trigger_criterion_event(
                    "minecraft:player_sheared_equipment",
                    |cond| match cond {
                        CriterionConditions::PlayerShearedEquipment { entity, item } => {
                            entity
                                .as_ref()
                                .is_none_or(|e| e.matches(&entity_type, None, None))
                                && item.as_ref().is_none_or(|i| i.matches(&item_id, 1, &[]))
                        }
                        CriterionConditions::Custom { .. } => true,
                        _ => false,
                    },
                );
            }

            AdvancementTrigger::StartedRiding {
                vehicle_type,
                passenger_type,
            } => {
                self.trigger_criterion_event("minecraft:started_riding", |cond| match cond {
                    CriterionConditions::StartedRiding(Some(pred)) => {
                        if let Some(vt) = &pred.vehicle_type {
                            let Some(actual_v) = vehicle_type.as_deref() else {
                                return false;
                            };
                            if !vt.matches(pumpkin_data::tag::RegistryKey::EntityType, actual_v) {
                                return false;
                            }
                        }
                        if let Some(pt) = &pred.passenger_type {
                            let Some(actual_p) = passenger_type.as_deref() else {
                                return false;
                            };
                            if !pt.matches(pumpkin_data::tag::RegistryKey::EntityType, actual_p) {
                                return false;
                            }
                        }
                        true
                    }
                    CriterionConditions::StartedRiding(None)
                    | CriterionConditions::Custom { .. } => true,
                    _ => false,
                });
            }

            AdvancementTrigger::SummonedEntity { entity_type } => {
                self.trigger_criterion_event("minecraft:summoned_entity", |cond| match cond {
                    CriterionConditions::SummonedEntity(pred) => {
                        pred.matches(&entity_type, None, None)
                    }
                    CriterionConditions::Custom { .. } => true,
                    _ => false,
                });
            }

            AdvancementTrigger::CrafterRecipeCrafted { recipe_id } => {
                self.trigger_criterion_event(
                    "minecraft:crafter_recipe_crafted",
                    |cond| match cond {
                        CriterionConditions::CrafterRecipeCrafted(r) => {
                            predicate::matches_id(r, &recipe_id)
                        }
                        CriterionConditions::Custom { .. } => true,
                        _ => false,
                    },
                );
            }

            AdvancementTrigger::EffectsChanged { source } => {
                // Vanilla `EffectsChangedTrigger`: every listed effect must be active, and a `source` condition needs
                // the entity that gave the effect.
                let active = self.get_active_effects();
                self.trigger_criterion_event("minecraft:effects_changed", |cond| match cond {
                    CriterionConditions::EffectsChanged {
                        effects,
                        source: wanted,
                    } => {
                        let source_holds = wanted.as_ref().is_none_or(|wanted| {
                            source.is_some_and(|source| {
                                wanted
                                    .as_ref()
                                    .is_none_or(|w| predicate::matches_id(w, source))
                            })
                        });
                        source_holds
                            && (wanted.is_some() || !effects.is_empty())
                            && effects.iter().all(|req| {
                                active.iter().any(|e| {
                                    predicate::matches_id(&req.id, e.effect_type.minecraft_name)
                                        && req.matches(
                                            i32::from(e.amplifier),
                                            e.duration,
                                            e.ambient,
                                            e.show_particles,
                                        )
                                })
                            })
                    }
                    CriterionConditions::Custom { .. } => true,
                    _ => false,
                });
            }

            AdvancementTrigger::SpearMobs { count } => {
                self.trigger_criterion_event("minecraft:spear_mobs", |cond| match cond {
                    CriterionConditions::SpearMobs { count: req } => req.is_none_or(|r| count >= r),
                    CriterionConditions::Custom { .. } => true,
                    _ => false,
                });
            }

            AdvancementTrigger::UsedTotem { item_id } => {
                self.trigger_criterion_event("minecraft:used_totem", |cond| match cond {
                    CriterionConditions::UsedTotem(pred) => pred.matches(&item_id, 1, &[]),
                    CriterionConditions::Custom { .. } => true,
                    _ => false,
                });
            }

            AdvancementTrigger::Tick => {
                self.trigger_criterion_event("minecraft:tick", |_cond| true);
            }
        }
    }
}

fn distance_y_bounds_ok(bounds: Option<&predicate::FloatBounds>, value: f64) -> bool {
    bounds.is_none_or(|b| b.matches(value))
}
