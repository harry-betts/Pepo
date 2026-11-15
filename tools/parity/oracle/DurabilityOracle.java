import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import net.minecraft.world.item.ItemStack;

import java.io.BufferedOutputStream;
import java.io.PrintStream;

/**
 * Vanilla ItemStack durability API. Line = {"stack":stack,"seed":long,"player":bool,"creative":bool,"ops":[op,...]},
 * op = {"o":"hurt","n":int} (hurtAndBreak(int, ServerLevel, ServerPlayer|null, Consumer): Unbreaking drawn from the level random,
 * seeded LegacyRandomSource(seed) at the start of each case), {"o":"nobreak","n":int} (hurtWithoutBreaking), {"o":"set","n":int}
 * (setDamageValue). Prints one array per case: after every op the stack view (id/count/damage/enchantments, "max" max damage) plus
 * flags {"dmgable","damaged","next","broken"} and "cb" = the stack handed to the break consumer (null when not called).
 */
public class DurabilityOracle {
    public static void main(String[] args) throws Exception {
        PrintStream realOut = System.out;
        System.setOut(System.err);
        StationFixtures.init();
        PrintStream out = new PrintStream(new BufferedOutputStream(realOut, 1 << 16), false, "UTF-8");
        ClickPlayer p = ClickPlayer.create(false);
        for (String line : StationFixtures.lines(args[0])) {
            JsonObject c = JsonParser.parseString(line).getAsJsonObject();
            p.reset(c.get("creative").getAsBoolean());
            GameFixtures.set(p.level(), net.minecraft.world.level.Level.class, "random",
                new net.minecraft.world.level.levelgen.LegacyRandomSource(c.get("seed").getAsLong()));
            boolean asPlayer = c.get("player").getAsBoolean();
            ItemStack s = StationFixtures.stack(c.get("stack"));
            JsonArray res = new JsonArray();
            for (var oe : c.getAsJsonArray("ops")) {
                JsonObject op = oe.getAsJsonObject();
                int n = op.get("n").getAsInt();
                ItemStack[] cb = new ItemStack[1];
                switch (op.get("o").getAsString()) {
                    case "hurt" -> s.hurtAndBreak(n, (net.minecraft.server.level.ServerLevel) p.level(), asPlayer ? p : null, x -> cb[0] = x);
                    case "nobreak" -> s.hurtWithoutBreaking(n, p);
                    case "set" -> s.setDamageValue(n);
                    default -> throw new IllegalStateException(op.toString());
                }
                JsonObject r = new JsonObject();
                r.add("s", StationFixtures.view(s));
                r.addProperty("max", s.getMaxDamage());
                r.addProperty("dmgable", s.isDamageableItem());
                r.addProperty("damaged", s.isDamaged());
                r.addProperty("next", s.nextDamageWillBreak());
                r.addProperty("broken", s.isBroken());
                r.addProperty("n", s.getCount());
                r.add("cb", cb[0] == null ? com.google.gson.JsonNull.INSTANCE : StationFixtures.view(cb[0]));
                res.add(r);
            }
            out.println(StationFixtures.canon(res));
        }
        out.flush();
    }
}
