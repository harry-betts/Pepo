import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.crafting.SingleRecipeInput;
import net.minecraft.world.item.crafting.StonecutterRecipe;

import java.io.BufferedOutputStream;
import java.io.PrintStream;

/**
 * Stonecutter recipes offered for an input item, in vanilla order (data pack recipe registry order = identifier order).
 * Line = item id. Prints a JSON array of "result_id*count" strings, one per offered recipe, in offered order.
 */
public class StonecutterOracle {
    public static void main(String[] args) throws Exception {
        PrintStream realOut = System.out;
        System.setOut(System.err);
        StationFixtures.init();
        PrintStream out = new PrintStream(new BufferedOutputStream(realOut, 1 << 16), false, "UTF-8");
        java.util.List<StonecutterRecipe> recipes = StationFixtures.recipes("minecraft:stonecutting");
        for (String line : StationFixtures.lines(args[0])) {
            if (line.equals("list")) {
                JsonArray all = new JsonArray();
                for (var item : net.minecraft.core.registries.BuiltInRegistries.ITEM)
                    all.add(net.minecraft.core.registries.BuiltInRegistries.ITEM.getKey(item).toString());
                out.println(all);
                continue;
            }
            ItemStack in = new ItemStack(net.minecraft.core.registries.BuiltInRegistries.ITEM.getValue(net.minecraft.resources.Identifier.parse(line)));
            JsonArray offered = new JsonArray();
            for (StonecutterRecipe r : recipes) {
                if (!r.input().test(in)) continue;
                ItemStack res = r.assemble(new SingleRecipeInput(in));
                offered.add(StationFixtures.itemId(res) + "*" + res.getCount());
            }
            out.println(offered);
        }
        out.flush();
    }
}
