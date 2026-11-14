import java.io.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.gamerules.GameRule;

/** Built-in game-rule identifiers, value classes, and default values. */
public class GameRulesOracle {
    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        PrintStream out = new PrintStream(new BufferedOutputStream(System.out, 1 << 16), false, "UTF-8");
        for (GameRule<?> rule : BuiltInRegistries.GAME_RULE) {
            String kind = rule.valueClass() == Boolean.class ? "bool" : "int";
            out.println(rule.id() + "|" + kind + "|" + rule.defaultValue());
        }
        out.flush();
    }
}
