import java.io.*;
import java.nio.file.*;
import java.util.*;
import net.minecraft.world.clock.ClockTimeMarker;

/** ClockTimeMarker arithmetic. "<op> <ticks> <period|-> <total>" with op = repetitions | resolve | occurs. */
public class ClockMarkerOracle {
    public static void main(String[] a) throws Exception {
        PrintStream out = new PrintStream(new BufferedOutputStream(System.out, 1 << 16), false, "UTF-8");
        for (String line : Files.readAllLines(Path.of(a[0]))) {
            if (line.isBlank()) continue;
            String[] t = line.split(" ");
            Optional<Integer> period = t[2].equals("-") ? Optional.empty() : Optional.of(Integer.parseInt(t[2]));
            ClockTimeMarker m = new ClockTimeMarker(null, Integer.parseInt(t[1]), period, true);
            long total = Long.parseLong(t[3]);
            switch (t[0]) {
                case "repetitions" -> out.println(m.getRepetitionCount(total));
                case "resolve" -> out.println(m.resolveTimeToMoveTo(total));
                case "occurs" -> out.println(m.occursAt(total));
                default -> throw new IllegalStateException(line);
            }
        }
        out.flush();
    }
}
