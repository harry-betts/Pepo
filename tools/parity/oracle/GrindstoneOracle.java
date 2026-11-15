import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import net.minecraft.world.inventory.ContainerLevelAccess;
import net.minecraft.world.inventory.GrindstoneMenu;
import net.minecraft.world.item.ItemStack;

import java.io.BufferedOutputStream;
import java.io.PrintStream;
import java.lang.reflect.Method;

/**
 * Vanilla GrindstoneMenu.computeResult + result-slot experience. Line = {"a":stack|null,"b":stack|null}.
 * Prints {"r":view|null,"xp":sum of getExperienceFromItem over both inputs}. The orb amount is
 * ceil(xp/2)+random.nextInt(ceil(xp/2)) (Level.getRandom), so the harness compares the deterministic sum;
 * the probe checks its own draw lies in [ceil(xp/2), 2*ceil(xp/2)-1].
 */
public class GrindstoneOracle {
    public static void main(String[] args) throws Exception {
        PrintStream realOut = System.out;
        System.setOut(System.err);
        StationFixtures.init();
        PrintStream out = new PrintStream(new BufferedOutputStream(realOut, 1 << 16), false, "UTF-8");
        Method compute = GrindstoneMenu.class.getDeclaredMethod("computeResult", ItemStack.class, ItemStack.class);
        compute.setAccessible(true);
        for (String line : StationFixtures.lines(args[0])) {
            JsonObject c = JsonParser.parseString(line).getAsJsonObject();
            var p = GameFixtures.playerWithInventory();
            GrindstoneMenu menu = new GrindstoneMenu(1, p.getInventory(), ContainerLevelAccess.NULL);
            Object slot = menu.slots.get(2);
            Method xp = slot.getClass().getDeclaredMethod("getExperienceFromItem", ItemStack.class);
            xp.setAccessible(true);
            ItemStack a = StationFixtures.stack(c.get("a")), b = StationFixtures.stack(c.get("b"));
            JsonObject r = new JsonObject();
            ItemStack res = (ItemStack) compute.invoke(menu, a, b);
            r.add("r", StationFixtures.view(res));
            r.addProperty("xp", (Integer) xp.invoke(slot, a) + (Integer) xp.invoke(slot, b));
            out.println(StationFixtures.canon(r));
        }
        out.flush();
    }
}
