import net.minecraft.server.level.ServerPlayer;
import net.minecraft.util.Prediction;
import net.minecraft.world.entity.item.ItemEntity;
import net.minecraft.world.item.ItemStack;

import java.util.ArrayList;
import java.util.List;

/** ServerPlayer (allocated without a constructor, see GameFixtures) that records drops instead of spawning item entities. */
public class ClickPlayer extends ServerPlayer {
    public List<ItemStack> dropped;
    public boolean creative;
    public List<Integer> orbs = new ArrayList<>();

    private ClickPlayer() { super(null, null, null, null); }

    public static ClickPlayer create(boolean creative) {
        ServerPlayer base = GameFixtures.playerWithInventory();
        ClickPlayer p = GameFixtures.alloc(ClickPlayer.class);
        // copy the prepared state of the fixture player onto the subclass instance
        Class<?> c = ServerPlayer.class;
        while (c != null) {
            for (var f : c.getDeclaredFields()) {
                if (java.lang.reflect.Modifier.isStatic(f.getModifiers())) continue;
                f.setAccessible(true);
                try { f.set(p, f.get(base)); } catch (Exception e) { throw new RuntimeException(e); }
            }
            c = c.getSuperclass();
        }
        p.dropped = new ArrayList<>();
        p.connection = GameFixtures.alloc(StubConnection.class);
        p.stats = new ArrayList<>();
        p.orbs = new ArrayList<>();
        FakeLevel lvl = GameFixtures.alloc(FakeLevel.class);
        lvl.events = new ArrayList<>();
        lvl.blocks = new java.util.HashMap<>();
        GameFixtures.set(lvl, net.minecraft.world.level.Level.class, "random", net.minecraft.util.RandomSource.create(1));
        GameFixtures.set(lvl, net.minecraft.world.level.Level.class, "soundSeedGenerator", net.minecraft.util.RandomSource.create(1));
        GameFixtures.set(p, net.minecraft.world.entity.Entity.class, "position", net.minecraft.world.phys.Vec3.ZERO);
        GameFixtures.set(p, net.minecraft.world.entity.Entity.class, "type", net.minecraft.world.entity.EntityTypes.PLAYER);
        GameFixtures.set(p, net.minecraft.world.entity.Entity.class, "level", lvl);
        p.creative = creative;
        p.connection = GameFixtures.alloc(StubConnection.class);
        net.minecraft.world.entity.player.Abilities ab = new net.minecraft.world.entity.player.Abilities();
        ab.instabuild = creative;
        GameFixtures.set(p, net.minecraft.world.entity.player.Player.class, "abilities", ab);
        // the inventory keeps a reference to its owner
        GameFixtures.set(p.getInventory(), net.minecraft.world.entity.player.Inventory.class, "player", p);
        return p;
    }

    /** Empties the inventory and drop list and sets the creative flag, so one player serves many cases. */
    public void reset(boolean creative) {
        dropped.clear();
        stats.clear();
        FakeLevel l = (FakeLevel) level();
        l.events.clear();
        l.time = 1;
        l.custom = 0;
        l.pack = null;
        l.blocks.clear();
        this.creative = creative;
        net.minecraft.world.entity.player.Abilities ab = getAbilities();
        ab.instabuild = creative;
        getInventory().clearContent();
    }

    /** Crafted-stat style records ("item*count"), in call order. */
    public List<String> stats;
    @Override public void awardStat(net.minecraft.stats.Stat<?> stat, int n) { stats.add((stat.getType() == net.minecraft.stats.Stats.ITEM_CRAFTED ? "crafted:" + net.minecraft.core.registries.BuiltInRegistries.ITEM.getKey((net.minecraft.world.item.Item) stat.getValue()) : stat.getType() == net.minecraft.stats.Stats.CUSTOM ? "custom:" + stat.getValue() : stat.getName()) + "*" + n); }
    @Override public net.minecraft.server.PlayerAdvancements getAdvancements() { return ADV; }
    private static final net.minecraft.server.PlayerAdvancements ADV = GameFixtures.alloc(net.minecraft.server.PlayerAdvancements.class);
    static { GameFixtures.set(ADV, net.minecraft.server.PlayerAdvancements.class, "activeTriggers", new java.util.HashMap<>()); }
    @Override public String getPlainTextName() { return "Player"; }
    @Override public int awardRecipes(java.util.Collection<net.minecraft.world.item.crafting.RecipeHolder<?>> r) { return 0; }
    @Override public void triggerRecipeCrafted(net.minecraft.world.item.crafting.RecipeHolder<?> r, java.util.List<ItemStack> items) { }

    @Override public ItemEntity drop(ItemStack stack, boolean thrownFromHand, Prediction prediction) {
        if (!stack.isEmpty()) dropped.add(stack.copy());
        return null;
    }
    @Override public void playSound(net.minecraft.sounds.SoundEvent e, float v, float p) { }
    @Override public net.minecraft.server.network.TextFilter getTextFilter() { return net.minecraft.server.network.TextFilter.DUMMY; }
    @Override public boolean isSpectator() { return false; }
    @Override public boolean isCreative() { return creative; }
    @Override public boolean canDropItems() { return true; }
    @Override public void handleCreativeModeItemDrop(ItemStack stack) { }

    /** Swallows the slot-update packets Inventory.placeItemBackInInventory sends. */
    public static class StubConnection extends net.minecraft.server.network.ServerGamePacketListenerImpl {
        private StubConnection() { super(null, null, null, null); }
        @Override public void send(net.minecraft.network.protocol.Packet<?> packet) { }
    }

    /** Only enabledFeatures() is answered (item enabled checks in the click code). */
    public static class FakeLevel extends net.minecraft.server.level.ServerLevel {
        private FakeLevel() { super(null, null, null, null, null, null, false, 0L, null, false); }
        @Override public void playSeededSound(net.minecraft.world.entity.Entity a, double x, double y, double z, net.minecraft.core.Holder<net.minecraft.sounds.SoundEvent> h, net.minecraft.sounds.SoundSource c, float v, float pt, long seed) { events.add("snd:" + h.getRegisteredName()); }
        @Override public void playSeededSound(net.minecraft.world.entity.Entity a, net.minecraft.world.entity.Entity b, net.minecraft.core.Holder<net.minecraft.sounds.SoundEvent> h, net.minecraft.sounds.SoundSource c, float v, float pt, long seed) { }
        @Override public void gameEvent(net.minecraft.core.Holder<net.minecraft.world.level.gameevent.GameEvent> e, net.minecraft.world.phys.Vec3 p, net.minecraft.world.level.gameevent.GameEvent.Context c) { }
        public List<String> events;
        /** enchanting table surroundings: offset from the table at BlockPos.ZERO -> block state (default air) */
        public java.util.Map<net.minecraft.core.BlockPos, net.minecraft.world.level.block.state.BlockState> blocks = new java.util.HashMap<>();
        @Override public net.minecraft.world.level.block.state.BlockState getBlockState(net.minecraft.core.BlockPos pos) {
            var b = blocks.get(pos.immutable());
            return b != null ? b : net.minecraft.world.level.block.Blocks.AIR.defaultBlockState();
        }
        public long time = 1;
        /** Villager.shouldRestock reads the overworld day clock: every clock reports these total ticks. */
        public long clockTicks;
        private net.minecraft.world.clock.ServerClockManager clocks;
        @Override public net.minecraft.world.clock.ServerClockManager clockManager() {
            if (clocks == null) {
                clocks = GameFixtures.alloc(net.minecraft.world.clock.ServerClockManager.class);
                GameFixtures.set(clocks, net.minecraft.world.clock.ServerClockManager.class, "clocks", new java.util.HashMap<Object, net.minecraft.world.clock.ServerClockManager.ServerClockInstance>() {
                    @Override public net.minecraft.world.clock.ServerClockManager.ServerClockInstance get(Object k) {
                        return new net.minecraft.world.clock.ServerClockManager.ServerClockInstance() { @Override public long totalTicks() { return clockTicks; } };
                    }
                });
            }
            return clocks;
        }
        public int custom;
        public String pack;
        @Override public long getGameTime() { return time; }
        @Override public net.minecraft.core.RegistryAccess registryAccess() { return StationFixtures.access; }
        @Override public net.minecraft.world.item.crafting.RecipeManager recipeAccess() {
            try { return pack != null ? StationFixtures.packManager(pack) : StationFixtures.recipeManager(custom); } catch (Exception e) { throw new RuntimeException(e); }
        }
        @Override public void levelEvent(net.minecraft.world.entity.Entity e, int id, net.minecraft.core.BlockPos pos, int data) { events.add("ev:" + id); }
        @Override public boolean noCollision(net.minecraft.world.entity.Entity e, net.minecraft.world.phys.AABB b) { return true; }
        private int nextId = 1000;
        @Override public int getNextEntityId() { return nextId++; }
        @Override public boolean addFreshEntity(net.minecraft.world.entity.Entity e) { return true; }
        @Override public <T extends net.minecraft.world.entity.Entity> java.util.List<T> getEntities(net.minecraft.world.level.entity.EntityTypeTest<net.minecraft.world.entity.Entity, T> t, net.minecraft.world.phys.AABB b, java.util.function.Predicate<? super T> f) { return new java.util.ArrayList<>(); }
        private net.minecraft.world.level.gamerules.GameRules rules;
        /** Default game rules (doLimitedCrafting = false: RecipeCraftingHolder.setRecipeUsed). */
        @Override public net.minecraft.world.level.gamerules.GameRules getGameRules() {
            if (rules == null) rules = new net.minecraft.world.level.gamerules.GameRules(net.minecraft.world.flag.FeatureFlags.VANILLA_SET);
            return rules;
        }
        private FakeServer server;
        /** CraftingMenu.slotChangedCraftingGrid asks the server for the recipe manager. */
        @Override public net.minecraft.server.MinecraftServer getServer() {
            if (server == null) server = GameFixtures.alloc(FakeServer.class);
            server.recipes = recipeAccess();
            return server;
        }
        @Override public net.minecraft.world.flag.FeatureFlagSet enabledFeatures() { return net.minecraft.world.flag.FeatureFlags.VANILLA_SET; }
    }
}
