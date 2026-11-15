import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonNull;
import com.google.gson.JsonObject;
import net.minecraft.world.item.crafting.Recipe;
import net.minecraft.world.item.crafting.ShapedRecipe;

import java.io.BufferedOutputStream;
import java.io.PrintStream;
import java.util.TreeMap;

/**
 * Data pack recipe parsing: the corpus line is {"text": "<recipe file content>"}; vanilla parses it the way the registry loader does
 * (StrictJsonParser + Recipe.DIRECT_CODEC against the full registry/tag context). Prints "reject" or the canonical form of the
 * accepted recipe (JSON, sorted keys): type, category, group, ingredients (single-element lists unwrapped, tags as #id), the shaped
 * pattern as width/height/grid, results as id/count/component-name list, cooking numbers, trim pattern. Error text is never compared.
 */
public class RecipeParseOracle {
    static JsonElement ing(JsonElement e) {
        if (e == null) return JsonNull.INSTANCE;
        if (e.isJsonArray() && e.getAsJsonArray().size() == 1) return e.getAsJsonArray().get(0);
        return e;
    }

    static JsonObject res(JsonElement e) {
        JsonObject o = new JsonObject();
        JsonObject r = e.getAsJsonObject();
        o.addProperty("id", r.has("id") ? r.get("id").getAsString() : "");
        o.addProperty("n", r.has("count") ? r.get("count").getAsInt() : 1);
        JsonArray names = new JsonArray();
        if (r.has("components")) {
            TreeMap<String, Boolean> m = new TreeMap<>();
            r.getAsJsonObject("components").keySet().forEach(k -> m.put(k, true));
            m.keySet().forEach(names::add);
        }
        o.add("c", names);
        return o;
    }

    static final String[] ING_FIELDS = {"ingredient", "input", "material", "template", "base", "addition", "target", "dye", "source", "banner", "map",
        "left", "right", "front", "back", "shell", "fuel", "star", "trail", "twinkle"};

    static JsonElement canon(Recipe<?> recipe, JsonObject e) {
        JsonObject o = new JsonObject();
        String type = e.get("type").getAsString();
        o.addProperty("t", type);
        // categories are only part of the shaped/shapeless/transmute/dye/imbue and cooking codecs
        boolean hasCat = type.equals("minecraft:crafting_shaped") || type.equals("minecraft:crafting_shapeless") || type.equals("minecraft:crafting_transmute")
            || type.equals("minecraft:crafting_dye") || type.equals("minecraft:crafting_imbue") || type.endsWith("smelting") || type.endsWith("blasting")
            || type.endsWith("smoking") || type.endsWith("campfire_cooking");
        o.addProperty("cat", hasCat && e.has("category") ? e.get("category").getAsString() : "misc");
        // special recipes: the data fields are validated but not modelled (runtime uses the built-in special table)
        if (type.contains("crafting_special_")) return o;
        o.addProperty("grp", e.has("group") ? e.get("group").getAsString() : "");
        if (type.equals("minecraft:stonecutting") || type.startsWith("minecraft:smithing") || type.equals("minecraft:crafting_decorated_pot")) o.addProperty("grp", "");
        boolean brewing = type.equals("minecraft:brewing");
        if (!brewing) for (String f : ING_FIELDS) if (e.has(f)) o.add(f, ing(e.get(f)));
        if (e.has("ingredients")) { JsonArray a = new JsonArray(); for (JsonElement x : e.getAsJsonArray("ingredients")) a.add(ing(x)); o.add("ingredients", a); }
        if (!brewing && e.has("result") && e.get("result").getAsJsonObject().has("id")) o.add("res", res(e.get("result")));
        if (type.endsWith("smelting") || type.endsWith("blasting") || type.endsWith("smoking") || type.endsWith("campfire_cooking"))
            o.addProperty("xp", e.has("experience") ? Float.floatToRawIntBits(e.get("experience").getAsFloat()) : 0);
        if (e.has("cookingtime")) o.add("time", e.get("cookingtime"));
        if (e.has("pattern") && e.get("pattern").isJsonPrimitive()) o.add("pattern", e.get("pattern"));
        if (e.has("show_notification")) o.add("notify", e.get("show_notification"));
        if (e.has("material_count")) {
            JsonElement mc = e.get("material_count");
            JsonObject b = new JsonObject();
            if (mc.isJsonObject()) { b.add("min", mc.getAsJsonObject().get("min")); b.add("max", mc.getAsJsonObject().get("max")); }
            else { b.add("min", mc); b.add("max", mc); }
            o.add("material_count", b);
        }
        if (e.has("add_material_count_to_result")) o.add("add_count", e.get("add_material_count_to_result"));
        if (e.has("shapes")) { JsonObject s = new JsonObject(); e.getAsJsonObject("shapes").entrySet().forEach(x -> s.add(x.getKey(), ing(x.getValue()))); o.add("shapes", s); }
        if (recipe instanceof ShapedRecipe sr) {
            o.addProperty("w", sr.getWidth());
            o.addProperty("h", sr.getHeight());
            JsonArray grid = new JsonArray();
            for (var cell : sr.getIngredients()) {
                if (cell.isEmpty()) { grid.add(JsonNull.INSTANCE); continue; }
                grid.add(ing(net.minecraft.world.item.crafting.Ingredient.CODEC.encodeStart(StationFixtures.ops, cell.get()).getOrThrow()));
            }
            o.add("grid", grid);
            if (!o.has("notify")) o.addProperty("notify", true);
        }
        if (type.equals("minecraft:brewing")) {
            JsonObject in = e.getAsJsonObject("input");
            JsonObject out = e.get("output").isJsonObject() ? e.getAsJsonObject("output") : new JsonObject();
            if (!e.get("output").isJsonObject()) out.addProperty("id", e.get("output").getAsString());
            o.addProperty("in_item", in.get("item").getAsString());
            o.add("in_potion", in.has("potion_contents") ? in.getAsJsonObject("potion_contents").get("potions") : JsonNull.INSTANCE);
            o.addProperty("reagent", e.getAsJsonObject("reagent").get("item").getAsString());
            o.addProperty("out_item", out.get("id").getAsString());
            JsonElement pot = JsonNull.INSTANCE;
            if (out.has("components") && out.getAsJsonObject("components").has("minecraft:potion_contents"))
                pot = out.getAsJsonObject("components").getAsJsonObject("minecraft:potion_contents").get("potion");
            o.add("out_potion", pot == null ? JsonNull.INSTANCE : pot);
            o.remove("grp");
            o.remove("cat");
        }
        return o;
    }

    public static void main(String[] args) throws Exception {
        PrintStream realOut = System.out;
        System.setOut(System.err);
        StationFixtures.init();
        PrintStream out = new PrintStream(new BufferedOutputStream(realOut, 1 << 16), false, "UTF-8");
        for (String line : StationFixtures.lines(args[0])) {
            String text = com.google.gson.JsonParser.parseString(line).getAsJsonObject().get("text").getAsString();
            String result;
            try {
                JsonElement json = net.minecraft.util.StrictJsonParser.parse(text);
                var r = Recipe.DIRECT_CODEC.parse(StationFixtures.ops, json);
                if (r.error().isPresent()) result = "reject";
                else {
                    var rec = r.result().get();
                    JsonObject enc = Recipe.DIRECT_CODEC.encodeStart(StationFixtures.ops, rec).getOrThrow().getAsJsonObject();
                    result = StationFixtures.canon(canon(rec, enc)).toString();
                }
            } catch (Throwable t) {
                result = "reject";
            }
            out.println(result);
        }
        out.flush();
    }
}
