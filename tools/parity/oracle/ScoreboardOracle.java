import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import com.google.gson.JsonNull;
import com.google.gson.JsonObject;
import net.minecraft.SharedConstants;
import net.minecraft.server.Bootstrap;
import net.minecraft.network.chat.Component;
import net.minecraft.world.scores.Objective;
import net.minecraft.world.scores.ScoreAccess;
import net.minecraft.world.scores.ScoreHolder;
import net.minecraft.world.scores.Scoreboard;
import net.minecraft.world.scores.criteria.ObjectiveCriteria;

import java.io.BufferedOutputStream;
import java.io.PrintStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;

/** Socket-free vanilla objective score display auto-update behavior. */
public class ScoreboardOracle {
    static final Gson GSON = new GsonBuilder().serializeNulls().create();

    static final class MutableHolder implements ScoreHolder {
        private final String name;
        private Component displayName;

        MutableHolder(String name) {
            this.name = name;
        }

        @Override
        public String getScoreboardName() {
            return name;
        }

        @Override
        public Component getDisplayName() {
            return displayName;
        }
    }

    static String snapshot(ScoreAccess score, Objective objective) {
        JsonObject out = new JsonObject();
        out.addProperty("value", score.get());
        Component display = score.display();
        out.add("display", display == null ? JsonNull.INSTANCE : GSON.toJsonTree(display.getString()));
        out.addProperty("auto", objective.displayAutoUpdate());
        return GSON.toJson(out);
    }

    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        PrintStream out = new PrintStream(new BufferedOutputStream(System.out, 1 << 16), false, "UTF-8");
        for (String line : Files.readAllLines(Path.of(args[0]))) {
            if (line.isBlank()) continue;
            String[] p = line.trim().split(" ");
            if ((p.length & 1) != 0) throw new IllegalArgumentException("expected operation/value pairs");

            Scoreboard scoreboard = new Scoreboard();
            Objective objective = scoreboard.addObjective(
                "objective",
                ObjectiveCriteria.DUMMY,
                Component.literal("Objective"),
                ObjectiveCriteria.RenderType.INTEGER,
                false,
                null
            );
            MutableHolder holder = new MutableHolder("holder");
            ScoreAccess score = scoreboard.getOrCreatePlayerScore(holder, objective);
            List<String> snapshots = new ArrayList<>(p.length / 2);
            for (int i = 0; i < p.length; i += 2) {
                String operation = p[i];
                String value = p[i + 1];
                switch (operation) {
                    case "auto" -> objective.setDisplayAutoUpdate(Boolean.parseBoolean(value));
                    case "holder" -> holder.displayName = value.equals("-") ? null : Component.literal(value);
                    case "set" -> score.set(Integer.parseInt(value));
                    case "add" -> score.add(Integer.parseInt(value));
                    case "display" -> score.display(value.equals("-") ? null : Component.literal(value));
                    case "read" -> score.get();
                    default -> throw new IllegalArgumentException("unknown operation " + operation);
                }
                snapshots.add(snapshot(score, objective));
            }
            out.println(String.join(";", snapshots));
        }
        out.flush();
    }
}
