import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.inventory.AbstractContainerMenu;
import net.minecraft.world.inventory.ChestMenu;
import net.minecraft.world.inventory.ContainerInput;
import net.minecraft.world.inventory.InventoryMenu;
import net.minecraft.world.item.ItemStack;

import java.io.BufferedOutputStream;
import java.io.PrintStream;

/**
 * Vanilla AbstractContainerMenu.doClick on InventoryMenu / ChestMenu.
 * Line = {"menu":"player"|"table"|"chest3"|"chest6","creative":bool,"setup":[{"m":menuSlot|"i":invSlot,"s":stack}],
 *         "cursor":stack|null,"clicks":[[slot,button,"PICKUP"],...]}.
 * Prints {"m":[menu slots],"i":[inventory 0..40],"c":carried,"d":[dropped stacks]} (stacks as ItemStack.CODEC JSON).
 * InventoryMenu.slotsChanged is a no-op in the oracle (crafting recipe lookup needs a level: result slot content is set directly).
 */
public class ClickOracle {
    static final class PlayerMenu extends InventoryMenu {
        PlayerMenu(Inventory inv, net.minecraft.world.entity.player.Player p) { super(inv, true, p); }
        @Override public void slotsChanged(net.minecraft.world.Container c) { }
    }

    /** StationFixtures.view plus the maximum stack size and recursive bundle contents (mirrors clicks.rs cview). */
    static final class TableMenu extends net.minecraft.world.inventory.CraftingMenu {
        TableMenu(Inventory inv) { super(1, inv, net.minecraft.world.inventory.ContainerLevelAccess.NULL); }
        @Override public void slotsChanged(net.minecraft.world.Container c) { }
    }


    /** Mount stand-ins (real Horse/Donkey/Llama/Nautilus classes allocated without a constructor, as ClickPlayer): alive/baby/tamed come
     *  from the case instead of synched entity data, equipment sounds are dropped. canUseSlot, isEquippableInSlot (Equippable
     *  component slot + allowed entities), createEquipmentSlotContainer and the menus are the unmodified vanilla code. */
    interface MountFlags { }
    static final class StubHorse extends net.minecraft.world.entity.animal.equine.Horse implements MountFlags {
        boolean alive = true, baby, tamed;
        private StubHorse() { super(null, null); }
        @Override public boolean isAlive() { return alive; }
        @Override public int getAge() { return baby ? -1 : 0; }
        @Override public boolean isTamed() { return tamed; }
        @Override public void onEquipItem(net.minecraft.world.entity.EquipmentSlot s, ItemStack a, ItemStack b) { }
        @Override public void setGuaranteedDrop(net.minecraft.world.entity.EquipmentSlot s) { }
        @Override public void setPersistenceRequired() { }
    }
    static final class StubDonkey extends net.minecraft.world.entity.animal.equine.Donkey implements MountFlags {
        boolean alive = true, baby, tamed;
        private StubDonkey() { super(null, null); }
        @Override public boolean isAlive() { return alive; }
        @Override public int getAge() { return baby ? -1 : 0; }
        @Override public boolean isTamed() { return tamed; }
        @Override public void onEquipItem(net.minecraft.world.entity.EquipmentSlot s, ItemStack a, ItemStack b) { }
        @Override public void setGuaranteedDrop(net.minecraft.world.entity.EquipmentSlot s) { }
        @Override public void setPersistenceRequired() { }
    }
    static final class StubLlama extends net.minecraft.world.entity.animal.equine.Llama implements MountFlags {
        boolean alive = true, baby, tamed;
        private StubLlama() { super(null, null); }
        @Override public boolean isAlive() { return alive; }
        @Override public int getAge() { return baby ? -1 : 0; }
        @Override public boolean isTamed() { return tamed; }
        @Override public void onEquipItem(net.minecraft.world.entity.EquipmentSlot s, ItemStack a, ItemStack b) { }
        @Override public void setGuaranteedDrop(net.minecraft.world.entity.EquipmentSlot s) { }
        @Override public void setPersistenceRequired() { }
    }
    static final class StubNautilus extends net.minecraft.world.entity.animal.nautilus.Nautilus implements MountFlags {
        boolean alive = true, baby, tamed;
        private StubNautilus() { super(null, null); }
        @Override public boolean isAlive() { return alive; }
        @Override public int getAge() { return baby ? -1 : 0; }
        @Override public boolean isTame() { return tamed; }
        @Override public void onEquipItem(net.minecraft.world.entity.EquipmentSlot s, ItemStack a, ItemStack b) { }
        @Override public void setGuaranteedDrop(net.minecraft.world.entity.EquipmentSlot s) { }
        @Override public void setPersistenceRequired() { }
    }

    static net.minecraft.world.inventory.AbstractContainerMenu mountMenu(JsonObject c, Inventory inv) {
        String kind = c.get("kind").getAsString();
        int cols = c.has("cols") ? c.get("cols").getAsInt() : 0;
        boolean alive = !c.has("alive") || c.get("alive").getAsBoolean(), baby = c.has("baby") && c.get("baby").getAsBoolean(), tamed = c.has("tamed") && c.get("tamed").getAsBoolean();
        net.minecraft.world.SimpleContainer cont = new net.minecraft.world.SimpleContainer(net.minecraft.world.inventory.AbstractMountInventoryMenu.getInventorySize(cols));
        net.minecraft.world.entity.LivingEntity m;
        net.minecraft.world.entity.EntityType<?> type;
        switch (kind) {
            case "horse" -> { var h = GameFixtures.alloc(StubHorse.class); h.alive = alive; h.baby = baby; h.tamed = tamed; m = h; type = net.minecraft.world.entity.EntityTypes.HORSE; }
            case "donkey" -> { var h = GameFixtures.alloc(StubDonkey.class); h.alive = alive; h.baby = baby; h.tamed = tamed; m = h; type = net.minecraft.world.entity.EntityTypes.DONKEY; }
            case "llama" -> { var h = GameFixtures.alloc(StubLlama.class); h.alive = alive; h.baby = baby; h.tamed = tamed; m = h; type = net.minecraft.world.entity.EntityTypes.LLAMA; }
            default -> { var h = GameFixtures.alloc(StubNautilus.class); h.alive = alive; h.baby = baby; h.tamed = tamed; m = h; type = net.minecraft.world.entity.EntityTypes.NAUTILUS; }
        }
        GameFixtures.set(m, net.minecraft.world.entity.Entity.class, "type", type);
        GameFixtures.set(m, net.minecraft.world.entity.LivingEntity.class, "equipment", new net.minecraft.world.entity.EntityEquipment());
        if (kind.equals("nautilus")) return new net.minecraft.world.inventory.NautilusInventoryMenu(1, inv, cont, (net.minecraft.world.entity.animal.nautilus.AbstractNautilus) m, 0);
        return new net.minecraft.world.inventory.HorseInventoryMenu(1, inv, cont, (net.minecraft.world.entity.animal.equine.AbstractHorse) m, cols);
    }

    static JsonElement enc(ItemStack s) {
        JsonElement v = StationFixtures.view(s);
        if (!v.isJsonObject()) return v;
        JsonObject o = v.getAsJsonObject();
        o.addProperty("max", s.getMaxStackSize());
        var b = s.get(net.minecraft.core.component.DataComponents.BUNDLE_CONTENTS);
        if (b != null) {
            o.addProperty("sel", b.getSelectedItemIndex());
            JsonArray a = new JsonArray();
            for (var t : b.items()) a.add(enc(t.create()));
            o.add("bundle", a);
        }
        return o;
    }

    /** Level.getRandom() stand-in: LegacyRandomSource(12345) that records bound+draw of every nextInt(bound) (= grindstone orb amount). */
    static final class RecRandom extends net.minecraft.world.level.levelgen.LegacyRandomSource {
        final java.util.List<Integer> rec;
        RecRandom(java.util.List<Integer> rec) { super(12345L); this.rec = rec; }
        @Override public int nextInt(int bound) {
            int v = super.nextInt(bound);
            if (System.getenv("CLICK_TRACE") != null) System.err.println("DRAW " + bound + " -> " + v);
            // only the draw made by GrindstoneMenu$4.getExperienceAmount; ExperienceOrb.award's own draws (tryMergeToExisting
            // nextInt(40), orb motion) belong to the orb entity and are excluded
            if (StackWalker.getInstance().walk(f -> f.anyMatch(x -> x.getMethodName().equals("getExperienceAmount")))) rec.add(bound + v);
            return v;
        }
    }

    /** ContainerLevelAccess on the fake ServerLevel; the xp orb spawn itself cannot run (no real level), its amount is recorded by RecRandom. */
    static final class OrbAccess implements net.minecraft.world.inventory.ContainerLevelAccess {
        final ClickPlayer p;
        OrbAccess(ClickPlayer p) { this.p = p; }
        @Override public <T> java.util.Optional<T> evaluate(java.util.function.BiFunction<net.minecraft.world.level.Level, net.minecraft.core.BlockPos, T> f) {
            try { return java.util.Optional.ofNullable(f.apply(p.level(), net.minecraft.core.BlockPos.ZERO)); }
            catch (Throwable t) { if (System.getenv("CLICK_TRACE") != null) t.printStackTrace(); return java.util.Optional.empty(); }
        }
    }

    /** Merchant stand-in: records notifyTrade (AbstractVillager.notifyTrade + Villager.rewardTradeXp minus the random orb amount and
     *  the world side effects), notifyTradeUpdated and overrideXp. playTradeSound casts the merchant to Entity, so isClientSide
     *  answers true for that one caller (the sound itself is not part of the comparison). */
    static final class StubMerchant implements net.minecraft.world.item.trading.Merchant {
        net.minecraft.world.entity.player.Player trading;
        net.minecraft.world.item.trading.MerchantOffers offers = new net.minecraft.world.item.trading.MerchantOffers();
        int xp, level = 1;
        final JsonArray trades = new JsonArray();
        final java.util.List<Boolean> updated = new java.util.ArrayList<>();
        @Override public void setTradingPlayer(net.minecraft.world.entity.player.Player p) { trading = p; }
        @Override public net.minecraft.world.entity.player.Player getTradingPlayer() { return trading; }
        @Override public net.minecraft.world.item.trading.MerchantOffers getOffers() { return offers; }
        @Override public void overrideOffers(net.minecraft.world.item.trading.MerchantOffers o) { offers = o; }
        @Override public void notifyTrade(net.minecraft.world.item.trading.MerchantOffer o) {
            o.increaseUses();
            xp += o.getXp();
            boolean up = net.minecraft.world.entity.npc.villager.VillagerData.canLevelUp(level) && xp >= net.minecraft.world.entity.npc.villager.VillagerData.getMaxXpPerLevel(level);
            JsonArray t = new JsonArray();
            t.add(offers.indexOf(o)); t.add(o.shouldRewardExp() ? 1 : 0); t.add(up ? 1 : 0);
            trades.add(t);
        }
        @Override public void notifyTradeUpdated(ItemStack s) { updated.add(!s.isEmpty()); }
        @Override public int getVillagerXp() { return xp; }
        @Override public void overrideXp(int x) { }
        @Override public boolean showProgressBar() { return true; }
        @Override public net.minecraft.sounds.SoundEvent getNotifyTradeSound() { return null; }
        @Override public boolean isClientSide() { return StackWalker.getInstance().walk(f -> f.anyMatch(x -> x.getMethodName().equals("playTradeSound"))); }
        @Override public boolean stillValid(net.minecraft.world.entity.player.Player p) { return true; }
    }

    /** ItemCost as the trade data loads it: the "components" object decodes to the exact predicate (explicit values are kept
     *  even when equal to the item default, unlike an ItemStack patch). */
    static net.minecraft.world.item.trading.ItemCost cost(JsonElement j) {
        ItemStack s = StationFixtures.stack(j);
        JsonObject o = j.getAsJsonObject();
        var pred = o.has("components")
            ? net.minecraft.core.component.DataComponentExactPredicate.CODEC.parse(StationFixtures.ops, o.get("components")).getOrThrow()
            : net.minecraft.core.component.DataComponentExactPredicate.EMPTY;
        return new net.minecraft.world.item.trading.ItemCost(s.typeHolder(), s.getCount(), pred);
    }

    static net.minecraft.world.item.trading.MerchantOffer offer(JsonObject o) throws Exception {
        var ctor = net.minecraft.world.item.trading.MerchantOffer.class.getDeclaredConstructor(net.minecraft.world.item.trading.ItemCost.class, java.util.Optional.class, ItemStack.class,
            int.class, int.class, boolean.class, int.class, int.class, float.class, int.class);
        ctor.setAccessible(true);
        return ctor.newInstance(cost(o.get("a")), o.has("b") && !o.get("b").isJsonNull() ? java.util.Optional.of(cost(o.get("b"))) : java.util.Optional.empty(), StationFixtures.stack(o.get("r")),
            o.get("uses").getAsInt(), o.get("max").getAsInt(), o.get("rew").getAsBoolean(), o.get("sp").getAsInt(), o.get("dem").getAsInt(), o.get("pm").getAsFloat(), o.get("xp").getAsInt());
    }

    static final ThreadLocal<ClickPlayer[]> PLAYERS = ThreadLocal.withInitial(() -> new ClickPlayer[2]);

    static String run(String line) {
        JsonObject c = JsonParser.parseString(line).getAsJsonObject();
            boolean creative = c.get("creative").getAsBoolean();
            ClickPlayer[] cache = PLAYERS.get();
            if (cache[0] == null) cache[0] = ClickPlayer.create(false);
            ClickPlayer p = cache[0];
            p.reset(creative);
            p.orbs.clear();
            GameFixtures.set(p.level(), net.minecraft.world.level.Level.class, "random", new RecRandom(p.orbs));
            Inventory inv = p.getInventory();
            AbstractContainerMenu menu;
            StubMerchant merchant = null;
            ((ClickPlayer.FakeLevel) p.level()).custom = c.has("custom") ? c.get("custom").getAsInt() : 0;
            if (c.has("pack")) ((ClickPlayer.FakeLevel) p.level()).pack = c.get("pack").toString();
            switch (c.get("menu").getAsString()) {
                case "player" -> menu = new PlayerMenu(inv, p);
                case "table" -> menu = new TableMenu(inv);
                // real recipe lookup (RecipeManager with every jar recipe): result slot recompute, onTake, remainders, quick craft
                case "craft2" -> { ((ClickPlayer.FakeLevel) p.level()).custom = 100; menu = new net.minecraft.world.inventory.InventoryMenu(inv, true, p); }
                case "craft3" -> { ((ClickPlayer.FakeLevel) p.level()).custom = 100; menu = new net.minecraft.world.inventory.CraftingMenu(1, inv, net.minecraft.world.inventory.ContainerLevelAccess.create(p.level(), net.minecraft.core.BlockPos.ZERO)); }
                case "stonecutter" -> menu = new net.minecraft.world.inventory.StonecutterMenu(1, inv, net.minecraft.world.inventory.ContainerLevelAccess.create(p.level(), net.minecraft.core.BlockPos.ZERO));
                case "loom" -> menu = new net.minecraft.world.inventory.LoomMenu(1, inv, net.minecraft.world.inventory.ContainerLevelAccess.create(p.level(), net.minecraft.core.BlockPos.ZERO));
                case "smithing" -> menu = new net.minecraft.world.inventory.SmithingMenu(1, inv, net.minecraft.world.inventory.ContainerLevelAccess.create(p.level(), net.minecraft.core.BlockPos.ZERO));
                case "grindstone" -> menu = new net.minecraft.world.inventory.GrindstoneMenu(1, inv, new OrbAccess(p));
                case "enchant" -> {
                    GameFixtures.set(p, net.minecraft.world.entity.Entity.class, "random", new net.minecraft.world.level.levelgen.LegacyRandomSource(777L));
                    GameFixtures.set(p, net.minecraft.world.entity.player.Player.class, "enchantmentSeed", c.has("seed") ? c.get("seed").getAsInt() : 0);
                    GameFixtures.set(p, net.minecraft.world.entity.player.Player.class, "experienceLevel", c.has("xp") ? c.get("xp").getAsInt() : 0);
                    for (JsonElement be : c.getAsJsonArray("blocks")) {
                        JsonArray b = be.getAsJsonArray();
                        ((ClickPlayer.FakeLevel) p.level()).blocks.put(new net.minecraft.core.BlockPos(b.get(0).getAsInt(), b.get(1).getAsInt(), b.get(2).getAsInt()),
                            net.minecraft.core.registries.BuiltInRegistries.BLOCK.getValue(net.minecraft.resources.Identifier.parse("minecraft:" + b.get(3).getAsString())).defaultBlockState());
                    }
                    menu = new net.minecraft.world.inventory.EnchantmentMenu(1, inv, net.minecraft.world.inventory.ContainerLevelAccess.create(p.level(), net.minecraft.core.BlockPos.ZERO));
                }
                case "merchant" -> {
                    merchant = new StubMerchant();
                    merchant.trading = p;
                    merchant.level = c.has("level") ? c.get("level").getAsInt() : 1;
                    merchant.xp = c.has("vxp") ? c.get("vxp").getAsInt() : 0;
                    try { for (JsonElement oe : c.getAsJsonArray("offers")) merchant.offers.add(offer(oe.getAsJsonObject())); } catch (Exception ex) { throw new RuntimeException(ex); }
                    menu = new net.minecraft.world.inventory.MerchantMenu(1, inv, merchant);
                }
                case "mount" -> menu = mountMenu(c, inv);
                case "chest3" -> menu = ChestMenu.threeRows(1, inv);
                case "ender" -> menu = ChestMenu.threeRows(1, inv, new net.minecraft.world.inventory.PlayerEnderChestContainer());
                case "shulker" -> menu = new net.minecraft.world.inventory.ShulkerBoxMenu(1, inv, new net.minecraft.world.SimpleContainer(27));
                case "brewing" -> menu = new net.minecraft.world.inventory.BrewingStandMenu(1, inv, new net.minecraft.world.SimpleContainer(5), new net.minecraft.world.inventory.SimpleContainerData(4));
                case "hopper" -> menu = new net.minecraft.world.inventory.HopperMenu(1, inv, new net.minecraft.world.SimpleContainer(5));
                case "dispenser" -> menu = new net.minecraft.world.inventory.DispenserMenu(1, inv, new net.minecraft.world.SimpleContainer(9));
                default -> menu = ChestMenu.sixRows(1, inv);
            }
            for (JsonElement e : c.getAsJsonArray("setup")) {
                JsonObject o = e.getAsJsonObject();
                ItemStack s = StationFixtures.stack(o.get("s"));
                if (o.has("m")) menu.slots.get(o.get("m").getAsInt()).set(s);
                else inv.setItem(o.get("i").getAsInt(), s);
            }
            menu.setCarried(StationFixtures.stack(c.get("cursor")));
            JsonObject r = new JsonObject();
            try {
                for (JsonElement e : c.getAsJsonArray("clicks")) {
                    JsonArray k = e.getAsJsonArray();
                    String kind = k.get(2).getAsString();
                    if (kind.equals("BUTTON")) { menu.clickMenuButton(p, k.get(0).getAsInt()); continue; }
                    if (kind.equals("CLOSE")) { menu.removed(p); continue; }
                    if (kind.equals("TRADE")) { var mm = (net.minecraft.world.inventory.MerchantMenu) menu; mm.setSelectionHint(k.get(0).getAsInt()); mm.tryMoveItems(k.get(0).getAsInt()); continue; }
                    if (kind.equals("TICK")) { ((ClickPlayer.FakeLevel) p.level()).time += k.get(0).getAsInt(); continue; }
                    if (kind.equals("SELECT")) { menu.setSelectedBundleItemIndex(k.get(0).getAsInt(), k.get(1).getAsInt()); continue; }
                    menu.clicked(k.get(0).getAsInt(), k.get(1).getAsInt(), ContainerInput.valueOf(k.get(2).getAsString()), p);
                }
            } catch (Throwable t) {
                Throwable u = t; while (u.getCause() != null) u = u.getCause();
                r.addProperty("err", u.getClass().getSimpleName());
                if (System.getenv("CLICK_TRACE") != null) u.printStackTrace();
            }
            JsonObject m = new JsonObject();
            for (var s : menu.slots) if (!s.getItem().isEmpty()) m.add(String.valueOf(s.index), enc(s.getItem()));
            JsonObject iv = new JsonObject();
            for (int i = 0; i <= 40; i++) if (!inv.getItem(i).isEmpty()) iv.add(String.valueOf(i), enc(inv.getItem(i)));
            JsonArray d = new JsonArray();
            for (var s : p.dropped) d.add(enc(s));
            r.add("m", m);
            r.add("i", iv);
            r.add("c", enc(menu.getCarried()));
            r.add("d", d);
            // station menus: extra observable state (selection, offered list, sounds/level events, crafted stats)
            JsonObject x = new JsonObject();
            if (menu instanceof net.minecraft.world.inventory.StonecutterMenu sc) {
                x.addProperty("sel", sc.getSelectedRecipeIndex());
                JsonArray vis = new JsonArray();
                for (var en : sc.getVisibleRecipes().entries())
                    en.recipe().recipe().ifPresent(h -> { var rs = h.value().assemble(new net.minecraft.world.item.crafting.SingleRecipeInput(new ItemStack(net.minecraft.core.registries.BuiltInRegistries.ITEM.getValue(net.minecraft.resources.Identifier.parse("minecraft:stone"))))); vis.add(StationFixtures.itemId(rs) + "*" + rs.getCount()); });
                x.add("vis", vis);
            } else if (menu instanceof net.minecraft.world.inventory.LoomMenu lm) {
                x.addProperty("sel", lm.getSelectedBannerPatternIndex());
                JsonArray pat = new JsonArray();
                for (var h : lm.getSelectablePatterns()) pat.add(h.getRegisteredName());
                x.add("pat", pat);
            } else if (menu instanceof net.minecraft.world.inventory.EnchantmentMenu em) {
                JsonArray co = new JsonArray(), cl = new JsonArray(), lv = new JsonArray();
                // costs / enchantClue / levelClue are private; read through the shared DataSlots
                int[] ca = (int[]) GameFixtures.get(em, net.minecraft.world.inventory.EnchantmentMenu.class, "costs"), cc = (int[]) GameFixtures.get(em, net.minecraft.world.inventory.EnchantmentMenu.class, "enchantClue"), cv = (int[]) GameFixtures.get(em, net.minecraft.world.inventory.EnchantmentMenu.class, "levelClue");
                for (int i = 0; i < 3; i++) { co.add(ca[i]); cl.add(cc[i] < 0 ? "none" : StationFixtures.enchantOrder.get(cc[i]).unwrapKey().get().identifier().getPath()); lv.add(cv[i]); }
                x.add("costs", co); x.add("clue", cl); x.add("lvl", lv);
                x.addProperty("seed", em.getEnchantmentSeed());
                x.addProperty("xp", p.experienceLevel);
                x.addProperty("pseed", p.getEnchantmentSeed());
            } else if (menu instanceof net.minecraft.world.inventory.SmithingMenu sm) {
                x.addProperty("err", sm.hasRecipeError());
            }
            if (merchant != null) {
                x.add("trades", merchant.trades);
                x.addProperty("vxp", merchant.xp);
                JsonArray us = new JsonArray();
                for (var of : merchant.offers) us.add(of.getUses());
                x.add("uses", us);
                x.addProperty("tp", merchant.trading == null);
                x.addProperty("tu", merchant.updated.isEmpty() ? "none" : String.valueOf(merchant.updated.get(merchant.updated.size() - 1)));
            }
            if (c.get("menu").getAsString().startsWith("craft")) x.addProperty("craft", true);
            if (x.size() > 0) { // station menus only (sounds of other menus, e.g. armor equip, are not compared here)
                JsonArray ev = new JsonArray();
                for (String e : ((ClickPlayer.FakeLevel) p.level()).events) ev.add(e);
                x.add("ev", ev);
                JsonArray st = new JsonArray();
                for (String e : p.stats) st.add(e);
                x.add("st", st);
                r.add("x", x);
            }
            if (c.get("menu").getAsString().equals("grindstone")) {
                JsonArray o = new JsonArray();
                for (int ov : p.orbs) o.add(ov);
                r.add("orbs", o);
            }
            return StationFixtures.canon(r).toString();
        
    }

    public static void main(String[] args) throws Exception {
        PrintStream realOut = System.out;
        System.setOut(System.err);
        StationFixtures.init();
        GameFixtures.bindTags(net.minecraft.core.registries.BuiltInRegistries.ENTITY_TYPE, "entity_type"); // Equippable.allowed_entities tags (mount slots)
        PrintStream out = new PrintStream(new BufferedOutputStream(realOut, 1 << 16), false, "UTF-8");
        java.util.List<String> lines = StationFixtures.lines(args[0]);
        String[] res = new String[lines.size()];
        java.util.stream.IntStream.range(0, lines.size()).parallel().forEach(i -> res[i] = run(lines.get(i)));
        for (String r : res) out.println(r);
        out.flush();
    }
}
