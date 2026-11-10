import java.io.*;
import java.nio.file.*;
import net.minecraft.world.damagesource.CombatRules;
import net.minecraft.world.damagesource.DamageSource;

/**
 * CombatRules (armor / toughness / magic absorb). Line: "abs <dmg> <armor> <toughness>" or "magic <dmg> <enchantArmor>";
 * floats are 0x raw bits. The vanilla signature takes the victim and the DamageSource only for the breach
 * (weapon enchantment) branch, which is skipped when the source has no weapon item: pass null / an unconstructed
 * DamageSource (weaponItem == null).
 */
public class CombatOracle {
    static float F(String s) { return Float.intBitsToFloat((int) Long.parseLong(s.substring(2), 16)); }
    static String f(float v) { return String.format("0x%08x", v != v ? 0x7fc00000 : Float.floatToIntBits(v)); }

    public static void main(String[] a) throws Exception {
        var uf = sun.misc.Unsafe.class.getDeclaredField("theUnsafe");
        uf.setAccessible(true);
        var unsafe = (sun.misc.Unsafe) uf.get(null);
        DamageSource src = (DamageSource) unsafe.allocateInstance(DamageSource.class);
        PrintStream out = new PrintStream(new BufferedOutputStream(System.out, 1 << 16), false, "UTF-8");
        for (String line : Files.readAllLines(Path.of(a[0]))) {
            if (line.isBlank()) continue;
            String[] t = line.split(" ");
            String r;
            switch (t[0]) {
                case "abs" -> r = f(CombatRules.getDamageAfterAbsorb(null, F(t[1]), src, F(t[2]), F(t[3])));
                case "magic" -> r = f(CombatRules.getDamageAfterMagicAbsorb(F(t[1]), F(t[2])));
                default -> throw new IllegalStateException(line);
            }
            out.println(r);
        }
        out.flush();
    }
}
