import java.lang.reflect.*;
import net.minecraft.network.syncher.SynchedEntityData;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.player.Player;

/**
 * Helpers to call vanilla instance methods without a running server: objects are allocated with
 * {@code Unsafe.allocateInstance} (no constructor, all fields zero/null) and only the fields a tested method
 * touches are filled in. Only usable for methods whose code path is known to stay inside that state.
 */
public final class GameFixtures {
    public static final sun.misc.Unsafe U;
    static {
        try {
            var f = sun.misc.Unsafe.class.getDeclaredField("theUnsafe");
            f.setAccessible(true);
            U = (sun.misc.Unsafe) f.get(null);
        } catch (Exception e) { throw new RuntimeException(e); }
    }

    @SuppressWarnings("unchecked")
    public static <T> T alloc(Class<T> c) {
        try { return (T) U.allocateInstance(c); } catch (Exception e) { throw new RuntimeException(e); }
    }

    public static void set(Object o, Class<?> declaring, String field, Object value) {
        try {
            Field f = declaring.getDeclaredField(field);
            f.setAccessible(true);
            f.set(o, value);
        } catch (Exception e) { throw new RuntimeException(e); }
    }

    public static Object get(Object o, Class<?> declaring, String field) {
        try {
            Field f = declaring.getDeclaredField(field);
            f.setAccessible(true);
            return f.get(o);
        } catch (Exception e) { throw new RuntimeException(e); }
    }

    @SuppressWarnings({"unchecked", "rawtypes"})
    private static void def(SynchedEntityData.Builder b, String accessor, Object value) throws Exception {
        Field f = Entity.class.getDeclaredField(accessor);
        f.setAccessible(true);
        b.define((net.minecraft.network.syncher.EntityDataAccessor) f.get(null), value);
    }

    /** A ServerPlayer with working synched entity data and a seeded RNG; no level, no attributes, no inventory. */
    public static ServerPlayer player() {
        try {
            ServerPlayer p = alloc(ServerPlayer.class);
            var b = new SynchedEntityData.Builder(p);
            def(b, "DATA_SHARED_FLAGS_ID", (byte) 0);
            def(b, "DATA_AIR_SUPPLY_ID", 300);
            def(b, "DATA_CUSTOM_NAME_VISIBLE", false);
            def(b, "DATA_CUSTOM_NAME", java.util.Optional.empty());
            def(b, "DATA_SILENT", false);
            def(b, "DATA_NO_GRAVITY", false);
            def(b, "DATA_POSE", net.minecraft.world.entity.Pose.STANDING);
            def(b, "DATA_TICKS_FROZEN", 0);
            Method m = Player.class.getDeclaredMethod("defineSynchedData", SynchedEntityData.Builder.class);
            m.setAccessible(true);
            m.invoke(p, b);
            set(p, Entity.class, "entityData", b.build());
            set(p, Entity.class, "random", net.minecraft.util.RandomSource.create(0));
            return p;
        } catch (Exception e) { throw new RuntimeException(e); }
    }

    public static String f(float v) { return String.format("0x%08x", v != v ? 0x7fc00000 : Float.floatToIntBits(v)); }
    public static String d(double v) { return String.format("0x%016x", v != v ? 0x7ff8000000000000L : Double.doubleToLongBits(v)); }
    public static float F(String s) { return Float.intBitsToFloat((int) Long.parseLong(s.substring(2), 16)); }
    public static double D(String s) { return Double.longBitsToDouble(Long.parseUnsignedLong(s.substring(2), 16)); }
}
