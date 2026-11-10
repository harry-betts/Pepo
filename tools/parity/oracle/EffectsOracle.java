import java.io.*;
import java.nio.file.*;
import java.util.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.Holder;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.effect.MobEffect;
import net.minecraft.world.effect.MobEffectInstance;
import net.minecraft.world.effect.MobEffects;

/**
 * Active-effect state machine. One line = one sequence of ops separated by ';':
 *   add <type> <duration> <amplifier> <ambient> <visible> <icon>   (LivingEntity.addEffect semantics: put, or update())
 *   tick                                                           (one LivingEntity.tickEffects pass; expired effects removed)
 * After every op the full state is printed: effects sorted by type, each "type:dur:amp:ambient:visible:icon" followed by its
 * hidden-effect chain ('>'), joined with ','. Only tick-less effects (speed, slowness, strength, jump_boost) are used so
 * no entity/level is needed.
 */
public class EffectsOracle {
    static Holder<MobEffect> eff(String n) {
        return switch (n) {
            case "speed" -> MobEffects.SPEED;
            case "slowness" -> MobEffects.SLOWNESS;
            case "strength" -> MobEffects.STRENGTH;
            case "jump_boost" -> MobEffects.JUMP_BOOST;
            default -> throw new IllegalStateException(n);
        };
    }
    static String key(MobEffectInstance i) { return i.getEffect().getRegisteredName().replace("minecraft:", ""); }

    static String chain(MobEffectInstance i) throws Exception {
        StringBuilder sb = new StringBuilder();
        var f = MobEffectInstance.class.getDeclaredField("hiddenEffect");
        f.setAccessible(true);
        for (MobEffectInstance c = i; c != null; c = (MobEffectInstance) f.get(c)) {
            if (c != i) sb.append('>');
            sb.append(key(c)).append(':').append(c.getDuration()).append(':').append(c.getAmplifier()).append(':')
                .append(c.isAmbient() ? 1 : 0).append(':').append(c.isVisible() ? 1 : 0).append(':').append(c.showIcon() ? 1 : 0);
        }
        return sb.toString();
    }

    public static void main(String[] a) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        var uf = sun.misc.Unsafe.class.getDeclaredField("theUnsafe");
        uf.setAccessible(true);
        var unsafe = (sun.misc.Unsafe) uf.get(null);
        var entity = (net.minecraft.world.entity.monster.zombie.Zombie) unsafe.allocateInstance(net.minecraft.world.entity.monster.zombie.Zombie.class);
        PrintStream out = new PrintStream(new BufferedOutputStream(System.out, 1 << 16), false, "UTF-8");
        for (String line : Files.readAllLines(Path.of(a[0]))) {
            if (line.isBlank()) continue;
            TreeMap<String, MobEffectInstance> map = new TreeMap<>();
            List<String> states = new ArrayList<>();
            for (String op : line.split(";")) {
                String[] t = op.trim().split(" ");
                if (t[0].equals("add")) {
                    MobEffectInstance n = new MobEffectInstance(eff(t[1]), Integer.parseInt(t[2]), Integer.parseInt(t[3]),
                        t[4].equals("1"), t[5].equals("1"), t[6].equals("1"));
                    MobEffectInstance old = map.get(t[1]);
                    if (old == null) map.put(t[1], n); else old.update(n);
                } else if (t[0].equals("tick")) {
                    for (var it = map.entrySet().iterator(); it.hasNext();) {
                        var e = it.next();
                        if (!e.getValue().tickServer(null, entity, () -> {})) it.remove();
                    }
                } else throw new IllegalStateException(op);
                StringBuilder sb = new StringBuilder();
                for (var e : map.values()) { if (sb.length() > 0) sb.append(','); sb.append(chain(e)); }
                states.add(sb.length() == 0 ? "-" : sb.toString());
            }
            out.println(String.join("|", states));
        }
        out.flush();
    }
}
