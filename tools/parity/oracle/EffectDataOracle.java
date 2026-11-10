import java.io.*;
import java.nio.file.*;
import java.util.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.Identifier;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.effect.MobEffect;

/**
 * Mob effect static data and periodic-tick predicate.
 *  "list"                      -> registry names in id order, one per line... (printed as a single comma separated line)
 *  "data <name>"               -> id|category|color|instant|beneficial|modifiers for amplifiers 0,1,4 (attr,modifier id,amount bits,op)
 *  "tick <name> <dur> <amp>"   -> shouldApplyEffectTickThisTick as 0/1
 */
public class EffectDataOracle {
    public static void main(String[] a) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        PrintStream out = new PrintStream(new BufferedOutputStream(System.out, 1 << 16), false, "UTF-8");
        for (String line : Files.readAllLines(Path.of(a[0]))) {
            if (line.isBlank()) continue;
            String[] t = line.split(" ");
            if (t[0].equals("list")) {
                List<String> names = new ArrayList<>();
                for (MobEffect e : BuiltInRegistries.MOB_EFFECT)
                    names.add(BuiltInRegistries.MOB_EFFECT.getKey(e).getPath());
                out.println(String.join(",", names));
                continue;
            }
            MobEffect e = BuiltInRegistries.MOB_EFFECT.getValue(Identifier.withDefaultNamespace(t[1]));
            if (t[0].equals("tick")) {
                out.println(e.shouldApplyEffectTickThisTick(Integer.parseInt(t[2]), Integer.parseInt(t[3])) ? 1 : 0);
            } else {
                StringBuilder sb = new StringBuilder();
                sb.append(BuiltInRegistries.MOB_EFFECT.getId(e)).append('|').append(e.getCategory().name()).append('|')
                    .append(e.getColor()).append('|').append(e.isInstantaneous() ? 1 : 0).append('|').append(e.isBeneficial() ? 1 : 0);
                for (int amp : new int[] {0, 1, 4}) {
                    sb.append('|');
                    List<String> mods = new ArrayList<>();
                    e.createModifiers(amp, (attr, m) -> mods.add(attr.getRegisteredName() + "," + m.id() + ","
                        + String.format("0x%016x", Double.doubleToLongBits(m.amount())) + "," + m.operation().name()));
                    sb.append(String.join(";", mods));
                }
                out.println(sb);
            }
        }
        out.flush();
    }
}
