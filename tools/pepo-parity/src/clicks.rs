//! Inventory click probe: AbstractContainerMenu.doClick on the player inventory menu and chest menus
//! (see tools/parity/oracle/ClickOracle.java and tools/parity/harnesses/clicks.py).
use crate::crafting::stack_from_json;
use crate::stations::view;
use pepo_data::data_component_impl::{BundleContentsImpl, EquipmentSlot};
use pepo_data::item_stack::ItemStack;
use pepo_data::screen::WindowType;
use pepo_inventory::entity_equipment::EntityEquipment;
use pepo_inventory::generic_container_screen_handler::{create_generic_9x3, create_generic_9x6};
use pepo_inventory::inventory::{Inventory, SimpleInventory};
use pepo_inventory::player::player_inventory::PlayerInventory;
use pepo_inventory::player::player_screen_handler::PlayerScreenHandler;
use pepo_inventory::screen_handler::{InventoryPlayer, ScreenHandler};
use pepo_protocol::java::client::play::{
    CSetContainerContent, CSetContainerProperty, CSetContainerSlot, CSetCursorItem,
    CSetPlayerInventory, CSetSelectedSlot,
};
use pepo_protocol::java::server::play::SlotActionType;
use serde_json::{Value, json};
use std::any::Any;
use std::io::Write;
use std::sync::{Arc, Mutex};

struct ClickPlayer {
    creative: bool,
    inventory: Arc<PlayerInventory>,
    dropped: Mutex<Vec<ItemStack>>,
    time: std::sync::atomic::AtomicI64,
    events: Mutex<Vec<String>>,
    stats: Mutex<Vec<String>>,
    /// grindstone orb amounts rolled by `use_grindstone` (LegacyRandomSource(12345) like the oracle's RecRandom)
    orbs: Mutex<Vec<i32>>,
    rng: Mutex<pepo_util::random::legacy_rand::LegacyRand>,
    /// enchanting: player xp level / enchantment seed, and the `Player.random` stand-in (LegacyRandomSource(777))
    xp: std::sync::atomic::AtomicI32,
    seed: std::sync::atomic::AtomicI32,
    prng: Mutex<pepo_util::random::legacy_rand::LegacyRand>,
}

impl InventoryPlayer for ClickPlayer {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn drop_item(&self, item: ItemStack, _retain_ownership: bool) {
        if !item.is_empty() {
            self.dropped.lock().unwrap().push(item);
        }
    }
    fn is_creative(&self) -> bool {
        self.creative
    }
    fn has_infinite_materials(&self) -> bool {
        self.creative
    }
    fn experience_level(&self) -> i32 {
        self.xp.load(std::sync::atomic::Ordering::Relaxed)
    }
    fn add_experience_levels(&self, levels: i32) {
        let v = self
            .xp
            .load(std::sync::atomic::Ordering::Relaxed)
            .saturating_add(levels)
            .max(0);
        self.xp.store(v, std::sync::atomic::Ordering::Relaxed);
    }
    fn enchantment_seed(&self) -> i32 {
        self.seed.load(std::sync::atomic::Ordering::Relaxed)
    }
    fn set_enchantment_seed(&self, seed: i32) {
        self.seed.store(seed, std::sync::atomic::Ordering::Relaxed);
    }
    fn on_enchantment_performed(&self, levels: i32) {
        use pepo_util::random::RandomImpl;
        self.add_experience_levels(-levels);
        // Player.random.nextInt()
        let v = self.prng.lock().unwrap().next_i32();
        self.set_enchantment_seed(v);
    }

    fn get_inventory(&self) -> Arc<PlayerInventory> {
        self.inventory.clone()
    }
    fn enqueue_inventory_packet(&self, _p: &CSetContainerContent, _w: Option<WindowType>) {}
    fn enqueue_slot_packet(&self, _p: &CSetContainerSlot, _w: Option<WindowType>, _t: usize) {}
    fn enqueue_cursor_packet(&self, _p: &CSetCursorItem) {}
    fn enqueue_property_packet(&self, _p: &CSetContainerProperty, _w: Option<WindowType>) {}
    fn enqueue_slot_set_packet(&self, _p: &CSetPlayerInventory) {}
    fn enqueue_set_held_item_packet(&self, _p: &CSetSelectedSlot) {}
    fn enqueue_equipment_change(&self, _slot: &EquipmentSlot, _stack: &ItemStack) {}
    fn award_experience(&self, _amount: i32) {}
    fn increment_stat(&self, c: pepo_data::statistic::StatisticCategory, id: i32, a: i32) {
        if matches!(c, pepo_data::statistic::StatisticCategory::Custom)
            && id == pepo_data::statistic::CustomStatistic::EnchantItem as i32
        {
            self.stats
                .lock()
                .unwrap()
                .push(format!("custom:minecraft:enchant_item*{a}"));
        }
        if matches!(c, pepo_data::statistic::StatisticCategory::Custom)
            && id == pepo_data::statistic::CustomStatistic::TradedWithVillager as i32
        {
            self.stats
                .lock()
                .unwrap()
                .push(format!("custom:minecraft:traded_with_villager*{a}"));
        }
        if matches!(c, pepo_data::statistic::StatisticCategory::Crafted) {
            let item = pepo_data::item::Item::from_id(id as u16).unwrap();
            self.stats
                .lock()
                .unwrap()
                .push(format!("crafted:minecraft:{}*{a}", item.registry_key));
        }
    }
    fn play_block_sound(&self, s: pepo_data::sound::Sound, _p: f32) {
        self.events
            .lock()
            .unwrap()
            .push(format!("snd:minecraft:{}", s.to_name()));
    }
    fn game_time(&self) -> i64 {
        self.time.load(std::sync::atomic::Ordering::Relaxed)
    }
    fn play_world_event(&self, e: pepo_data::world::WorldEvent) {
        self.events.lock().unwrap().push(format!("ev:{}", e as i32));
    }
    fn use_grindstone(&self, xp_sum: i32) {
        use pepo_util::random::RandomImpl;
        let mut rng = self.rng.lock().unwrap();
        let v = pepo_inventory::grindstone_screen_handler::GrindstoneScreenHandler::experience_amount_from_sum(
            xp_sum,
            |b| rng.next_bounded_i32(b),
        );
        if xp_sum > 0 {
            self.orbs.lock().unwrap().push(v);
            // ExperienceOrb.award follows with its own world-stream draws (not recorded by the oracle, but they advance it)
            pepo_core::entity::experience_orb::ExperienceOrbEntity::award_level_draws(
                v as u32,
                |b| rng.next_bounded_i32(b),
            );
        }
    }
}

struct MerchantRec {
    trades: Vec<Value>,
    xp: i32,
    level: i32,
    updated: Vec<bool>,
    closed: bool,
    offers: Vec<(bool, i32)>,
}

pub(crate) fn offer_from_json(o: &Value) -> pepo_protocol::java::client::play::MerchantOffer {
    use pepo_protocol::codec::item_stack_seralizer::ItemStackSerializer;
    let ser = |v: &Value| ItemStackSerializer(std::borrow::Cow::Owned(stack_from_json(v)));
    pepo_protocol::java::client::play::MerchantOffer {
        base_cost_a: ser(&o["a"]),
        output: ser(&o["r"]),
        cost_b: if o["b"].is_null() {
            None
        } else {
            Some(ser(&o["b"]))
        },
        reward_exp: o["rew"].as_bool().unwrap(),
        uses: o["uses"].as_i64().unwrap() as i32,
        max_uses: o["max"].as_i64().unwrap() as i32,
        xp: o["xp"].as_i64().unwrap() as i32,
        special_price: o["sp"].as_i64().unwrap() as i32,
        price_multiplier: o["pm"].as_f64().unwrap() as f32,
        demand: o["dem"].as_i64().unwrap() as i32,
    }
}

/// Recipes of a corpus line's `pack` ([[id, file text], ..]) parsed by the real data pack loader.
struct PackRecipes(Vec<pepo_protocol::codec::recipe::DynamicRecipe>);

impl pepo_inventory::crafting::recipe_provider::RecipeProvider for PackRecipes {
    fn get_dynamic_recipes(&self) -> Vec<pepo_protocol::codec::recipe::DynamicRecipe> {
        self.0.clone()
    }
}

/// The data pack style recipes of StationFixtures.customRecipes(level), as the server hands them to the menus.
struct CustomRecipes(u64);

impl pepo_inventory::crafting::recipe_provider::RecipeProvider for CustomRecipes {
    fn get_dynamic_recipes(&self) -> Vec<pepo_protocol::codec::recipe::DynamicRecipe> {
        use pepo_data::recipes::RecipeCategoryTypes;
        use pepo_protocol::codec::recipe::{
            DynamicRecipe, OwnedCraftingRecipe, OwnedRecipeIngredient as I, OwnedRecipeResult as R,
            OwnedSmithingTransformRecipe, OwnedSmithingTrimRecipe, OwnedStonecutterRecipe,
        };
        let s = |id: &str| I::Simple(format!("minecraft:{id}"));
        let t = |id: &str| I::Tagged(id.to_owned());
        let r = |id: &str, count: u8| R {
            item_id: format!("minecraft:{id}"),
            count,
            components: None,
            patch: Default::default(),
        };
        let sc = |n: &str, ingredient: I, result: R| {
            DynamicRecipe::Stonecutting(OwnedStonecutterRecipe {
                recipe_id: n.to_owned(),
                group: None,
                ingredient,
                result,
            })
        };
        let tf = |n: &str, template: I, base: I, addition: I, result: R| {
            DynamicRecipe::SmithingTransform(OwnedSmithingTransformRecipe {
                recipe_id: n.to_owned(),
                template: Some(template),
                base,
                addition: Some(addition),
                result,
            })
        };
        let tr = |n: &str, template: I, base: I, addition: I, pattern: &str| {
            DynamicRecipe::SmithingTrim(OwnedSmithingTrimRecipe {
                recipe_id: n.to_owned(),
                template: Some(template),
                base,
                addition: Some(addition),
                pattern: format!("minecraft:{pattern}"),
            })
        };
        if self.0 == 2 {
            return vec![
                sc("acme:andesite_slab_from_andesite_stonecutting", s("andesite"), r("emerald", 5)),
                sc("zzz:andesite_slab_from_andesite_stonecutting", s("andesite"), r("diamond", 1)),
                sc("minecraft:stone_slab_from_stone_stonecutting", s("stone"), r("gold_ingot", 7)),
                sc("minecraft:a_first", s("cobblestone"), r("stick", 1)),
                sc("acme:m_middle", t("#minecraft:planks"), r("bone", 2)),
                DynamicRecipe::Crafting(OwnedCraftingRecipe::Shapeless {
                    recipe_id: Some("minecraft:polished_andesite_from_andesite_stonecutting".into()),
                    category: RecipeCategoryTypes::Misc,
                    group: None,
                    ingredients: vec![s("dirt")],
                    result: r("stick", 1),
                }),
                tf("acme:netherite_sword_smithing", s("netherite_upgrade_smithing_template"), s("diamond_sword"), t("#minecraft:netherite_tool_materials"), r("golden_sword", 1)),
                tf("zzz:netherite_pickaxe_smithing", s("netherite_upgrade_smithing_template"), s("diamond_pickaxe"), s("netherite_ingot"), r("stick", 2)),
                tf("minecraft:netherite_axe_smithing", s("netherite_upgrade_smithing_template"), s("diamond_axe"), s("netherite_ingot"), r("stick", 2)),
                tf("acme:coast_armor_trim_smithing_template_smithing_trim", s("coast_armor_trim_smithing_template"), s("diamond_helmet"), t("#minecraft:trim_materials"), r("iron_helmet", 1)),
                tr("minecraft:a_trim_first", s("netherite_upgrade_smithing_template"), s("diamond_chestplate"), s("netherite_ingot"), "wild"),
                pepo_core::data::datapack::recipe_loader::parse_recipe("acme", "r_notemplate", r#"{"type":"minecraft:smithing_transform","base":"minecraft:iron_pickaxe","addition":"minecraft:gold_ingot","result":{"id":"minecraft:golden_pickaxe"}}"#).unwrap(),
                pepo_core::data::datapack::recipe_loader::parse_recipe("acme", "r_noadd", r#"{"type":"minecraft:smithing_transform","template":"minecraft:paper","base":"minecraft:iron_axe","result":{"id":"minecraft:golden_axe"}}"#).unwrap(),
                pepo_core::data::datapack::recipe_loader::parse_recipe("acme", "r_onlybase", r#"{"type":"minecraft:smithing_transform","base":"minecraft:iron_shovel","result":{"id":"minecraft:golden_shovel"}}"#).unwrap(),
                pepo_core::data::datapack::recipe_loader::parse_recipe("acme", "q_comp", r#"{"type":"minecraft:stonecutting","ingredient":"minecraft:granite","result":{"id":"minecraft:diamond_sword","count":1,"components":{"minecraft:custom_name":"Cut","minecraft:damage":7,"minecraft:enchantments":{"minecraft:sharpness":2}}}}"#).unwrap(),
                pepo_core::data::datapack::recipe_loader::parse_recipe("acme", "q_tf", r#"{"type":"minecraft:smithing_transform","template":"minecraft:paper","base":"minecraft:diamond_boots","addition":"minecraft:gold_ingot","result":{"id":"minecraft:golden_boots","components":{"minecraft:custom_name":"Smithed","minecraft:repair_cost":4}}}"#).unwrap(),
                tr("acme:zz_late_trim", s("netherite_upgrade_smithing_template"), s("diamond_leggings"), s("netherite_ingot"), "wild"),
            ];
        }
        vec![
            sc("acme:zz_s1", s("dirt"), r("diamond", 3)),
            sc("acme:zz_s2", t("#minecraft:logs"), r("stick", 4)),
            sc("acme:zz_s3", s("stone"), r("emerald", 2)),
            DynamicRecipe::SmithingTransform(OwnedSmithingTransformRecipe {
                recipe_id: "acme:zz_m1".into(),
                template: Some(s("paper")),
                base: s("dirt"),
                addition: Some(s("gold_nugget")),
                result: r("grass_block", 2),
            }),
            DynamicRecipe::SmithingTrim(OwnedSmithingTrimRecipe {
                recipe_id: "acme:zz_m2".into(),
                template: Some(s("book")),
                base: t("#minecraft:trimmable_armor"),
                addition: Some(t("#minecraft:trim_materials")),
                pattern: "minecraft:sentry".into(),
            }),
        ]
    }
}

/// `view` plus the maximum stack size and recursive bundle contents (same shape as ClickOracle.cview).
fn cview(s: &ItemStack) -> Value {
    let mut v = view(s);
    if let Value::Object(o) = &mut v {
        o.insert("max".into(), json!(s.get_max_stack_size()));
        if let Some(b) = s.get_data_component::<BundleContentsImpl>() {
            o.insert("sel".into(), json!(b.selected));
            o.insert(
                "bundle".into(),
                Value::Array(b.items.iter().map(cview).collect()),
            );
        }
    }
    v
}

fn action(t: &str) -> SlotActionType {
    match t {
        "PICKUP" => SlotActionType::Pickup,
        "QUICK_MOVE" => SlotActionType::QuickMove,
        "SWAP" => SlotActionType::Swap,
        "CLONE" => SlotActionType::Clone,
        "THROW" => SlotActionType::Throw,
        "QUICK_CRAFT" => SlotActionType::QuickCraft,
        "PICKUP_ALL" => SlotActionType::PickupAll,
        other => panic!("click type {other}"),
    }
}

pub fn bundle(corpus: &str, out: &mut impl Write) {
    for line in corpus.lines().filter(|l| !l.trim().is_empty()) {
        let c: Value = serde_json::from_str(line).unwrap();
        let mut b = BundleContentsImpl::new(
            c["start"]
                .as_array()
                .unwrap()
                .iter()
                .map(stack_from_json)
                .collect(),
        );
        b.selected = c["sel"].as_i64().unwrap_or(-1) as i32;
        let mut rs = Vec::new();
        for op in c["ops"].as_array().unwrap() {
            match op[0].as_str().unwrap() {
                "ins" => {
                    let mut s = stack_from_json(&op[1]);
                    let n = b.try_insert(&mut s);
                    rs.push(json!({"n": n, "rest": cview(&s)}));
                }
                "rem" => rs.push(json!({"out": cview(&b.remove_one().unwrap_or_else(|| ItemStack::EMPTY.clone()))})),
                "tog" => {
                    b.toggle_selected_item(op[1].as_i64().unwrap() as i32);
                    rs.push(json!({}));
                }
                other => panic!("op {other}"),
            }
        }
        let w = b.weight();
        let full = (w.num as f32) / (w.den as f32);
        let bar = (1 + (w.num * 12 / w.den)).min(13);
        let r = json!({
            "r": rs,
            "items": b.items.iter().map(cview).collect::<Vec<_>>(),
            "sel": b.selected,
            "w": format!("{}/{}", w.num, w.den),
            "bar": bar,
            "full": format!("0x{:08x}", full.to_bits()),
        });
        writeln!(out, "{r}").unwrap();
    }
}

/// One mount equipment slot (saddle / body armor) as a single-slot container, backed by a plain stack. The accepted items are
/// Pepo's own `Mob::is_equippable_in_slot` rule (Equippable slot + allowed entities) plus the mount's `can_use_slot` rule.
struct MountEquip {
    stack: Mutex<ItemStack>,
    slot: EquipmentSlot,
    entity: &'static pepo_data::entity::EntityType,
    /// `can_use_slot` of the slot: `true` when the mount may use it right now.
    usable: bool,
}

impl pepo_inventory::Clearable for MountEquip {
    fn clear(&self) {
        *self.stack.lock().unwrap() = ItemStack::EMPTY.clone();
    }
}

impl Inventory for MountEquip {
    fn size(&self) -> usize {
        1
    }
    fn is_empty(&self) -> bool {
        self.stack.lock().unwrap().is_empty()
    }
    fn get_stack(&self, _slot: usize) -> ItemStack {
        self.stack.lock().unwrap().clone()
    }
    fn remove_stack(&self, _slot: usize) -> ItemStack {
        std::mem::replace(&mut *self.stack.lock().unwrap(), ItemStack::EMPTY.clone())
    }
    fn remove_stack_specific(&self, _slot: usize, amount: u8) -> ItemStack {
        let mut s = self.stack.lock().unwrap();
        if s.is_empty() || amount == 0 {
            return ItemStack::EMPTY.clone();
        }
        s.split(amount)
    }
    fn set_stack(&self, _slot: usize, stack: ItemStack) {
        *self.stack.lock().unwrap() = stack;
    }
    fn get_max_count_per_stack(&self) -> u8 {
        1
    }
    fn is_valid_slot_for(&self, _slot: usize, stack: &ItemStack) -> bool {
        pepo_core::entity::mob::equipment::is_equippable_in_slot(self.entity, stack, &self.slot)
            && self.usable
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// Mount menu (HorseInventoryMenu / NautilusInventoryMenu). `kind` picks the entity type and its `can_use_slot` rule
/// (horse/llama: always; donkey/camel: saddle needs alive, adult, tamed; nautilus: saddle and body armor need it).
fn mount_handler(c: &Value, inv: &Arc<PlayerInventory>) -> Box<dyn ScreenHandler> {
    use pepo_data::entity::EntityType;
    let kind = c["kind"].as_str().unwrap();
    let cols = c["cols"].as_u64().unwrap_or(0) as usize;
    let ok = c.get("alive").is_none_or(|v| v.as_bool().unwrap())
        && !c["baby"].as_bool().unwrap_or(false)
        && c["tamed"].as_bool().unwrap_or(false);
    let (entity, saddle_gate, body_gate) = match kind {
        "horse" => (&EntityType::HORSE, false, false),
        "llama" => (&EntityType::LLAMA, false, false),
        "donkey" => (&EntityType::DONKEY, true, false),
        _ => (&EntityType::NAUTILUS, true, true),
    };
    let mk = |slot: EquipmentSlot, gate: bool| -> Arc<dyn Inventory> {
        Arc::new(MountEquip {
            stack: Mutex::new(ItemStack::EMPTY.clone()),
            slot,
            entity,
            usable: !gate || ok,
        })
    };
    let saddle = mk(EquipmentSlot::SADDLE, saddle_gate);
    let body = mk(EquipmentSlot::BODY, body_gate);
    let cont: Arc<dyn Inventory> = Arc::new(SimpleInventory::new(
        pepo_inventory::mount_screen_handler::MountScreenHandler::get_inventory_size(cols),
    ));
    if kind == "nautilus" {
        Box::new(
            pepo_inventory::mount_screen_handler::NautilusInventoryScreenHandler::new(
                1, inv, cont, saddle, body, cols,
            ),
        )
    } else {
        Box::new(
            pepo_inventory::mount_screen_handler::MountScreenHandler::new(
                1, inv, cont, saddle, body, cols,
            ),
        )
    }
}

pub fn run(corpus: &str, out: &mut impl Write) {
    if std::env::var_os("PARITY_PANIC").is_none() {
        std::panic::set_hook(Box::new(|_| {}));
    }
    for line in corpus.lines().filter(|l| !l.trim().is_empty()) {
        let line = line.to_owned();
        let r = std::panic::catch_unwind(|| one(&line));
        match r {
            Ok(v) => writeln!(out, "{v}").unwrap(),
            Err(_) => writeln!(out, "{{\"panic\":true}}").unwrap(),
        }
    }
}

fn one(line: &str) -> Value {
    {
        let c: Value = serde_json::from_str(line).unwrap();
        let inv = Arc::new(PlayerInventory::new(
            Arc::new(Mutex::new(EntityEquipment::new())),
            Arc::new(pepo_inventory::build_equipment_slots()),
        ));
        let player = ClickPlayer {
            creative: c["creative"].as_bool().unwrap(),
            inventory: inv.clone(),
            dropped: Mutex::new(Vec::new()),
            time: std::sync::atomic::AtomicI64::new(1),
            events: Mutex::new(Vec::new()),
            stats: Mutex::new(Vec::new()),
            orbs: Mutex::new(Vec::new()),
            rng: Mutex::new(pepo_util::random::legacy_rand::LegacyRand::from_seed(12345)),
            xp: std::sync::atomic::AtomicI32::new(c["xp"].as_i64().unwrap_or(0) as i32),
            seed: std::sync::atomic::AtomicI32::new(c["seed"].as_i64().unwrap_or(0) as i32),
            prng: Mutex::new(pepo_util::random::legacy_rand::LegacyRand::from_seed(777)),
        };
        let pack: Option<Arc<dyn pepo_inventory::crafting::recipe_provider::RecipeProvider>> =
            c.get("pack").map(|p| {
                let recipes = p
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|e| {
                        let id = e[0].as_str().unwrap();
                        let (ns, name) = id.split_once(':').unwrap();
                        pepo_core::data::datapack::recipe_loader::parse_recipe(
                            ns,
                            name,
                            e[1].as_str().unwrap(),
                        )
                        .unwrap_or_else(|| panic!("pack recipe {id} rejected"))
                    })
                    .collect();
                Arc::new(PackRecipes(recipes))
                    as Arc<dyn pepo_inventory::crafting::recipe_provider::RecipeProvider>
            });
        let custom: Option<Arc<dyn pepo_inventory::crafting::recipe_provider::RecipeProvider>> =
            c.get("custom").map(|v| {
                Arc::new(CustomRecipes(v.as_u64().unwrap_or(1)))
                    as Arc<dyn pepo_inventory::crafting::recipe_provider::RecipeProvider>
            });
        // merchant menu: the stub merchant's records (trade events, villager xp, notifications)
        let mrec: Arc<Mutex<MerchantRec>> = Arc::new(Mutex::new(MerchantRec {
            trades: Vec::new(),
            xp: c["vxp"].as_i64().unwrap_or(0) as i32,
            level: c["level"].as_i64().unwrap_or(1) as i32,
            updated: Vec::new(),
            closed: false,
            offers: Vec::new(),
        }));
        let mut handler: Box<dyn ScreenHandler> = match c["menu"].as_str().unwrap() {
            "merchant" => {
                let offers: Vec<pepo_protocol::java::client::play::MerchantOffer> = c["offers"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(offer_from_json)
                    .collect();
                mrec.lock().unwrap().offers = offers.iter().map(|o| (o.reward_exp, o.xp)).collect();
                let mut h =
                    pepo_inventory::merchant::merchant_screen_handler::MerchantScreenHandler::new(
                        1,
                        &inv,
                        Arc::new(SimpleInventory::new(3)),
                        offers,
                    );
                let r = mrec.clone();
                h.set_on_trade(move |idx| {
                    let mut m = r.lock().unwrap();
                    let (rew, xp) = m.offers[idx];
                    let (new_xp, up) =
                        pepo_core::entity::passive::villager::data::trade_xp(m.xp, m.level, xp);
                    m.xp = new_xp;
                    m.trades.push(json!([idx, i32::from(rew), i32::from(up)]));
                    None
                });
                let r = mrec.clone();
                h.set_on_trade_updated(move |has| r.lock().unwrap().updated.push(has));
                let r = mrec.clone();
                h.on_close = Some(Box::new(move || r.lock().unwrap().closed = true));
                Box::new(h)
            }
            "mount" => mount_handler(&c, &inv),
            "player" => Box::new(PlayerScreenHandler::new(&inv, None, 1, None)),
            "craft2" => Box::new(PlayerScreenHandler::new(&inv, None, 1, pack.clone())),
            "stonecutter" => Box::new(
                pepo_inventory::stonecutter_screen_handler::StonecutterScreenHandler::new(
                    1,
                    &inv,
                    custom.clone(),
                ),
            ),
            "loom" => Box::new(pepo_inventory::loom_screen_handler::LoomScreenHandler::new(
                1, &inv,
            )),
            "smithing" => Box::new(
                pepo_inventory::smithing_table_screen_handler::SmithingTableScreenHandler::new(
                    1,
                    &inv,
                    custom.clone(),
                ),
            ),
            "table" => Box::new(
                pepo_inventory::crafting::crafting_screen_handler::CraftingTableScreenHandler::new(
                    1, &inv, None,
                ),
            ),
            "craft3" => Box::new(
                pepo_inventory::crafting::crafting_screen_handler::CraftingTableScreenHandler::new(
                    1,
                    &inv,
                    pack.clone(),
                ),
            ),
            "grindstone" => Box::new(
                pepo_inventory::grindstone_screen_handler::GrindstoneScreenHandler::new(
                    1,
                    &inv,
                    Arc::new(SimpleInventory::new(3)),
                ),
            ),
            "enchant" => {
                let blocks: Vec<(i32, i32, i32, &'static pepo_data::Block)> = c["blocks"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|b| {
                        (
                            b[0].as_i64().unwrap() as i32,
                            b[1].as_i64().unwrap() as i32,
                            b[2].as_i64().unwrap() as i32,
                            pepo_data::Block::from_name(b[3].as_str().unwrap()).unwrap(),
                        )
                    })
                    .collect();
                let power: Arc<dyn Fn() -> i32 + Send + Sync> = Arc::new(move || {
                    pepo_inventory::enchanting::power::count_bookshelves(&|x, y, z| {
                        blocks
                            .iter()
                            .find(|b| (b.0, b.1, b.2) == (x, y, z))
                            .map_or(&pepo_data::Block::AIR, |b| b.3)
                    })
                });
                let ench_inv: Arc<dyn Inventory> = Arc::new(SimpleInventory::new(2));
                Box::new(pepo_inventory::enchanting::enchanting_screen_handler::EnchantingTableScreenHandler::new(
                    1,
                    &inv,
                    &ench_inv,
                    c["seed"].as_i64().unwrap_or(0) as i32,
                    power,
                ))
            }
            "ender" => Box::new(create_generic_9x3(
                1,
                &inv,
                Arc::new(pepo_inventory::player::ender_chest_inventory::EnderChestInventory::new()),
                &player,
            )),
            "shulker" => Box::new(
                pepo_inventory::generic_container_screen_handler::create_shulker_box(
                    1,
                    &inv,
                    Arc::new(SimpleInventory::new(27)),
                    &player,
                ),
            ),
            "brewing" => {
                let stand = Arc::new(
                    pepo_core::block::entities::brewing_stand::BrewingStandBlockEntity::new(
                        pepo_util::math::position::BlockPos::new(0, 0, 0),
                    ),
                );
                let delegate: Arc<dyn pepo_inventory::window_property::PropertyDelegate> =
                    stand.clone();
                Box::new(
                    pepo_inventory::brewing::create_brewing(1, &inv, stand, &delegate).unwrap(),
                )
            }
            "hopper" => Box::new(
                pepo_inventory::generic_container_screen_handler::create_hopper(
                    1,
                    &inv,
                    Arc::new(SimpleInventory::new(5)),
                    &player,
                ),
            ),
            "dispenser" => Box::new(
                pepo_inventory::generic_container_screen_handler::create_generic_3x3(
                    1,
                    &inv,
                    Arc::new(SimpleInventory::new(9)),
                    &player,
                ),
            ),
            "chest3" => Box::new(create_generic_9x3(
                1,
                &inv,
                Arc::new(SimpleInventory::new(27)),
                &player,
            )),
            _ => Box::new(create_generic_9x6(
                1,
                &inv,
                Arc::new(SimpleInventory::new(54)),
                &player,
            )),
        };
        for e in c["setup"].as_array().unwrap() {
            let s = stack_from_json(&e["s"]);
            if let Some(m) = e.get("m") {
                handler.get_behaviour().slots[m.as_u64().unwrap() as usize].set_stack(s);
            } else {
                inv.set_stack(e["i"].as_u64().unwrap() as usize, s);
            }
        }
        // vanilla calls slotsChanged only for the menu's own containers (input/result slots), not the player inventory
        let station_slots = match c["menu"].as_str().unwrap() {
            "stonecutter" => 2,
            "loom" | "smithing" => 4,
            _ => 0,
        };
        if c["setup"].as_array().unwrap().iter().any(|e| {
            e.get("m")
                .is_some_and(|m| m.as_u64().unwrap() < station_slots)
        }) {
            handler.on_slots_changed();
        }
        // vanilla: Slot.set -> setChanged -> slotsChanged recomputes the offers
        if c["menu"].as_str() == Some("enchant")
            && c["setup"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e.get("m").is_some_and(|m| m.as_u64().unwrap() < 2))
        {
            handler.as_any_mut().downcast_mut::<pepo_inventory::enchanting::enchanting_screen_handler::EnchantingTableScreenHandler>().unwrap().update_enchantments(&player);
        }
        // vanilla: Slot.set -> setChanged -> slotsChanged recomputes the result slot
        if let Some(g) = handler
            .as_any_mut()
            .downcast_mut::<pepo_inventory::grindstone_screen_handler::GrindstoneScreenHandler>(
        ) {
            g.create_result();
        }
        if let Some(m) = handler.as_any_mut().downcast_mut::<pepo_inventory::merchant::merchant_screen_handler::MerchantScreenHandler>()
            && c["setup"].as_array().unwrap().iter().any(|e| e.get("m").is_some_and(|m| m.as_u64().unwrap() < 2)) {
                m.update_result_slot();
            }
        let craft = matches!(c["menu"].as_str(), Some("craft2" | "craft3"));
        // the server calls send_content_updates after every click packet; it recomputes the crafting result slot
        // (vanilla recomputes it synchronously on every grid change)
        if craft {
            handler.send_content_updates();
        }
        *handler.get_behaviour().cursor_stack.lock().unwrap() = stack_from_json(&c["cursor"]);
        for k in c["clicks"].as_array().unwrap() {
            match k[2].as_str().unwrap() {
                "BUTTON" => {
                    handler.on_button_click(&player, k[0].as_i64().unwrap() as i32);
                    continue;
                }
                "TRADE" => {
                    let i = k[0].as_i64().unwrap() as i32;
                    let m = handler.as_any_mut().downcast_mut::<pepo_inventory::merchant::merchant_screen_handler::MerchantScreenHandler>().unwrap();
                    m.select_trade(i);
                    continue;
                }
                "CLOSE" => {
                    handler.on_closed(&player);
                    continue;
                }
                "TICK" => {
                    player
                        .time
                        .fetch_add(k[0].as_i64().unwrap(), std::sync::atomic::Ordering::Relaxed);
                    continue;
                }
                _ => {}
            }
            if k[2].as_str() == Some("SELECT") {
                handler.set_selected_bundle_item_index(
                    k[0].as_i64().unwrap() as i32,
                    k[1].as_i64().unwrap() as i32,
                );
                continue;
            }
            handler.on_slot_click(
                k[0].as_i64().unwrap() as i32,
                k[1].as_i64().unwrap() as i32,
                action(k[2].as_str().unwrap()),
                &player,
            );
            if craft {
                handler.send_content_updates();
            }
        }
        let m: serde_json::Map<String, Value> = handler
            .get_behaviour()
            .slots
            .iter()
            .enumerate()
            // the vanilla oracle has no level, so it never works out a crafting result: leave that slot out
            .filter(|(n, _)| !(*n == 0 && matches!(c["menu"].as_str(), Some("player" | "table"))))
            .filter(|(_, s)| !s.get_cloned_stack().is_empty())
            .map(|(n, s)| (n.to_string(), cview(&s.get_cloned_stack())))
            .collect();
        let i: serde_json::Map<String, Value> = (0..=40usize)
            .filter(|n| !inv.get_stack(*n).is_empty())
            .map(|n| (n.to_string(), cview(&inv.get_stack(n))))
            .collect();
        let cur = cview(&handler.get_behaviour().cursor_stack.lock().unwrap());
        let d: Vec<Value> = player.dropped.lock().unwrap().iter().map(cview).collect();
        let mut r = json!({"m": m, "i": i, "c": cur, "d": d});
        let mut x = serde_json::Map::new();
        let any = handler.as_any();
        if let Some(sc) = any.downcast_ref::<pepo_inventory::stonecutter_screen_handler::StonecutterScreenHandler>() {
            x.insert("sel".into(), json!(sc.selected_recipe_index()));
            let vis: Vec<String> = sc.visible_recipes().into_iter().map(|(id, n)| format!("{id}*{n}")).collect();
            x.insert("vis".into(), json!(vis));
        } else if let Some(lm) = any.downcast_ref::<pepo_inventory::loom_screen_handler::LoomScreenHandler>() {
            x.insert("sel".into(), json!(lm.selected_banner_pattern_index.load(std::sync::atomic::Ordering::Relaxed)));
            x.insert("pat".into(), json!(lm.selectable_patterns));
        } else if let Some(em) = any.downcast_ref::<pepo_inventory::enchanting::enchanting_screen_handler::EnchantingTableScreenHandler>() {
            x.insert("costs".into(), json!(em.level_requirements));
            x.insert("clue".into(), json!(em.enchantment_id.iter().map(|i| if *i < 0 { "none".to_string() } else { pepo_data::Enchantment::from_id(*i as u8).unwrap().name.trim_start_matches("minecraft:").to_string() }).collect::<Vec<_>>()));
            x.insert("lvl".into(), json!(em.enchantment_level));
            x.insert("seed".into(), json!(em.enchantment_seed));
            x.insert("xp".into(), json!(player.xp.load(std::sync::atomic::Ordering::Relaxed)));
            x.insert("pseed".into(), json!(player.seed.load(std::sync::atomic::Ordering::Relaxed)));
        } else if let Some(sm) = any.downcast_ref::<pepo_inventory::smithing_table_screen_handler::SmithingTableScreenHandler>() {
            x.insert("err".into(), json!(sm.has_recipe_error.load(std::sync::atomic::Ordering::Relaxed)));
        }
        if any.is::<pepo_inventory::merchant::merchant_screen_handler::MerchantScreenHandler>() {
            let m = mrec.lock().unwrap();
            let h = any.downcast_ref::<pepo_inventory::merchant::merchant_screen_handler::MerchantScreenHandler>().unwrap();
            x.insert("trades".into(), json!(m.trades));
            x.insert("vxp".into(), json!(m.xp));
            x.insert(
                "uses".into(),
                json!(h.offers().iter().map(|o| o.uses).collect::<Vec<_>>()),
            );
            x.insert("tp".into(), json!(m.closed));
            x.insert(
                "tu".into(),
                json!(
                    m.updated
                        .last()
                        .map_or("none".to_string(), |b| b.to_string())
                ),
            );
        }
        if craft {
            x.insert("craft".into(), json!(true));
        }
        let ev = player.events.lock().unwrap().clone();
        let st = player.stats.lock().unwrap().clone();
        if !x.is_empty() {
            x.insert("ev".into(), json!(ev));
            x.insert("st".into(), json!(st));
            r["x"] = Value::Object(x);
        }
        if c["menu"].as_str() == Some("grindstone") {
            r["orbs"] = json!(*player.orbs.lock().unwrap());
        }
        r
    }
}
