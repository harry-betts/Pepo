import java.io.*;
import java.nio.file.*;
import java.util.*;
import net.minecraft.SharedConstants;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.level.ServerPlayer;

/**
 * Player experience state machine. One line = ops separated by ';':
 *   pts N (giveExperiencePoints) | lvl N (giveExperienceLevels) | setpts N (/xp set points: ignored when N >= needed) |
 *   setlvl N (/xp set levels) | ench N (onEnchantmentPerformed cost)
 * After each op prints "level:progressbits:total:needed".
 */
public class XpOracle {
    public static void main(String[] a) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        PrintStream out = new PrintStream(new BufferedOutputStream(System.out, 1 << 16), false, "UTF-8");
        for (String line : Files.readAllLines(Path.of(a[0]))) {
            if (line.isBlank()) continue;
            ServerPlayer p = GameFixtures.player();
            List<String> states = new ArrayList<>();
            for (String op : line.split(";")) {
                String[] t = op.trim().split(" ");
                int n = Integer.parseInt(t[1]);
                switch (t[0]) {
                    case "pts" -> p.giveExperiencePoints(n);
                    case "lvl" -> p.giveExperienceLevels(n);
                    case "setpts" -> { if (n < p.getXpNeededForNextLevel()) p.setExperiencePoints(n); }
                    case "setlvl" -> p.setExperienceLevels(n);
                    case "ench" -> p.onEnchantmentPerformed(null, n);
                    default -> throw new IllegalStateException(op);
                }
                states.add(p.experienceLevel + ":" + GameFixtures.f(p.experienceProgress) + ":" + p.totalExperience + ":" + p.getXpNeededForNextLevel());
            }
            out.println(String.join("|", states));
        }
        out.flush();
    }
}
