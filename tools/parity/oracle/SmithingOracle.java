import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.crafting.Ingredient;
import net.minecraft.world.item.crafting.SmithingRecipe;
import net.minecraft.world.item.crafting.SmithingRecipeInput;

import java.io.BufferedOutputStream;
import java.io.PrintStream;
import java.util.ArrayList;
import java.util.List;

/**
 * Smithing table result: first matching smithing recipe (transform or trim, identifier order) applied to
 * {"t":stack|null,"b":stack|null,"a":stack|null}; prints the result view or null. Line "list" prints, per slot, the
 * items accepted by any recipe ingredient (corpus universe).
 */
public class SmithingOracle {
    public static void main(String[] args) throws Exception {
        PrintStream realOut = System.out;
        System.setOut(System.err);
        StationFixtures.init();
        PrintStream out = new PrintStream(new BufferedOutputStream(realOut, 1 << 16), false, "UTF-8");
        List<SmithingRecipe> recipes = new ArrayList<>();
        // identifier order across both serializers
        java.util.TreeMap<String, SmithingRecipe> byId = new java.util.TreeMap<>();
        var loc = net.minecraft.SharedConstants.class.getProtectionDomain().getCodeSource().getLocation();
        try (var zip = new java.util.zip.ZipFile(new java.io.File(loc.toURI()))) {
            for (var e : java.util.Collections.list(zip.entries())) {
                String n = e.getName();
                if (!n.startsWith("data/minecraft/recipe/") || !n.endsWith(".json")) continue;
                com.google.gson.JsonElement json;
                try (var r = new java.io.InputStreamReader(zip.getInputStream(e))) { json = JsonParser.parseReader(r); }
                String type = json.getAsJsonObject().get("type").getAsString();
                if (!type.equals("minecraft:smithing_transform") && !type.equals("minecraft:smithing_trim")) continue;
                byId.put(n, (SmithingRecipe) net.minecraft.world.item.crafting.Recipe.DIRECT_CODEC.parse(StationFixtures.ops, json).getOrThrow());
            }
        }
        recipes.addAll(byId.values());
        for (String line : StationFixtures.lines(args[0])) {
            if (line.equals("list")) {
                JsonObject o = new JsonObject();
                String[] roles = {"t", "b", "a"};
                for (int i = 0; i < 3; i++) {
                    JsonArray a = new JsonArray();
                    for (var item : net.minecraft.core.registries.BuiltInRegistries.ITEM) {
                        ItemStack st = new ItemStack(item);
                        if (st.isEmpty()) continue;
                        boolean any = false;
                        for (SmithingRecipe r : recipes) {
                            java.util.Optional<Ingredient> ing = i == 0 ? r.templateIngredient() : i == 1 ? java.util.Optional.of(r.baseIngredient()) : r.additionIngredient();
                            if (ing.isPresent() && ing.get().test(st)) { any = true; break; }
                        }
                        if (any) a.add(StationFixtures.itemId(st));
                    }
                    o.add(roles[i], a);
                }
                JsonArray optional = new JsonArray();
                for (SmithingRecipe r : recipes) {
                    optional.add((r.templateIngredient().isEmpty() ? "t" : "") + (r.additionIngredient().isEmpty() ? "a" : ""));
                }
                o.add("optional", optional);
                out.println(StationFixtures.canon(o));
                continue;
            }
            JsonObject c = JsonParser.parseString(line).getAsJsonObject();
            var input = new SmithingRecipeInput(StationFixtures.stack(c.get("t")), StationFixtures.stack(c.get("b")), StationFixtures.stack(c.get("a")));
            ItemStack res = ItemStack.EMPTY;
            for (SmithingRecipe r : recipes) {
                if (r.matches(input, null)) { res = r.assemble(input); break; }
            }
            out.println(StationFixtures.canon(StationFixtures.view(res)));
        }
        out.flush();
    }
}
