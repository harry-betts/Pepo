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
        p.orbs = new ArrayList<>();
        FakeLevel lvl = GameFixtures.alloc(FakeLevel.class);
        GameFixtures.set(lvl, net.minecraft.world.level.Level.class, "random", net.minecraft.util.RandomSource.create(1));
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
        this.creative = creative;
        net.minecraft.world.entity.player.Abilities ab = getAbilities();
        ab.instabuild = creative;
        getInventory().clearContent();
    }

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
        @Override public void playSeededSound(net.minecraft.world.entity.Entity a, double x, double y, double z, net.minecraft.core.Holder<net.minecraft.sounds.SoundEvent> h, net.minecraft.sounds.SoundSource c, float v, float pt, long seed) { }
        @Override public void playSeededSound(net.minecraft.world.entity.Entity a, net.minecraft.world.entity.Entity b, net.minecraft.core.Holder<net.minecraft.sounds.SoundEvent> h, net.minecraft.sounds.SoundSource c, float v, float pt, long seed) { }
        @Override public void gameEvent(net.minecraft.core.Holder<net.minecraft.world.level.gameevent.GameEvent> e, net.minecraft.world.phys.Vec3 p, net.minecraft.world.level.gameevent.GameEvent.Context c) { }
        @Override public boolean noCollision(net.minecraft.world.entity.Entity e, net.minecraft.world.phys.AABB b) { return true; }
        @Override public void levelEvent(net.minecraft.world.entity.Entity e, int t, net.minecraft.core.BlockPos p, int d) { }
        private int nextId = 1000;
        @Override public int getNextEntityId() { return nextId++; }
        @Override public boolean addFreshEntity(net.minecraft.world.entity.Entity e) { return true; }
        @Override public <T extends net.minecraft.world.entity.Entity> java.util.List<T> getEntities(net.minecraft.world.level.entity.EntityTypeTest<net.minecraft.world.entity.Entity, T> t, net.minecraft.world.phys.AABB b, java.util.function.Predicate<? super T> f) { return new java.util.ArrayList<>(); }
        @Override public net.minecraft.world.flag.FeatureFlagSet enabledFeatures() { return net.minecraft.world.flag.FeatureFlags.VANILLA_SET; }
    }
}
