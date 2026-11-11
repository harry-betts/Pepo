import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import com.mojang.serialization.JsonOps;
import net.minecraft.SharedConstants;
import net.minecraft.core.HolderLookup;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.crafting.CraftingInput;
import net.minecraft.world.item.crafting.Recipe;

import java.io.File;
import java.io.InputStreamReader;
import java.io.BufferedOutputStream;
import java.io.PrintStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Map;
import java.util.TreeMap;
import java.util.concurrent.ConcurrentHashMap;
import java.util.zip.ZipFile;

public class CraftingOracle {
    private static HolderLookup.Provider provider;
    private static com.mojang.serialization.DynamicOps<JsonElement> ops;
    private static ZipFile jar;
    private static final Map<String, Recipe<CraftingInput>> RECIPES = new ConcurrentHashMap<>();

    private static JsonElement sort(JsonElement value) {
        if (value.isJsonArray()) {
            JsonArray out = new JsonArray();
            for (JsonElement element : value.getAsJsonArray()) out.add(sort(element));
            return out;
        }
        if (value.isJsonObject()) {
            JsonObject out = new JsonObject();
            Map<String, JsonElement> sorted = new TreeMap<>();
            value.getAsJsonObject().entrySet().forEach(e -> sorted.put(e.getKey(), e.getValue()));
            sorted.forEach((key, element) -> out.add(key, sort(element)));
            return out;
        }
        return value;
    }

    private static JsonObject normalizeNestedStack(JsonObject stack, boolean nested) {
        if (nested && !stack.has("count")) stack.addProperty("count", 1);
        if (nested && !stack.has("components")) stack.add("components", new JsonObject());
        JsonObject components = stack.getAsJsonObject("components");
        if (components != null) {
            JsonArray contents = components.getAsJsonArray("minecraft:bundle_contents");
            if (contents != null) {
                for (int i = 0; i < contents.size(); i++) {
                    contents.set(i, normalizeNestedStack(contents.get(i).getAsJsonObject(), true));
                }
            }
            JsonArray container = components.getAsJsonArray("minecraft:container");
            if (container != null) {
                for (JsonElement entry : container) {
                    JsonObject item = entry.getAsJsonObject().getAsJsonObject("item");
                    if (item != null) normalizeNestedStack(item, true);
                }
            }
        }
        return stack;
    }

    @SuppressWarnings("unchecked")
    private static Recipe<CraftingInput> recipe(String recipeId) {
        String id = recipeId.startsWith("minecraft:") ? recipeId.substring("minecraft:".length()) : recipeId;
        return RECIPES.computeIfAbsent(id, key -> {
            try {
                var entry = jar.getEntry("data/minecraft/recipe/" + key + ".json");
                if (entry == null) throw new IllegalArgumentException("missing recipe " + key);
                JsonElement json = JsonParser.parseReader(new InputStreamReader(jar.getInputStream(entry)));
                return (Recipe<CraftingInput>) Recipe.DIRECT_CODEC.parse(ops, json).getOrThrow();
            } catch (Exception e) {
                throw new RuntimeException(e);
            }
        });
    }

    private static ItemStack stack(JsonElement json) {
        if (json == null || json.isJsonNull()) return ItemStack.EMPTY;
        return ItemStack.CODEC.parse(ops, json).getOrThrow();
    }

    private static String output(String recipeId, int width, int height, JsonElement grid) {
        JsonArray slots = grid.getAsJsonArray();
        if (slots.size() != width * height) throw new IllegalArgumentException("grid-size");
        ArrayList<ItemStack> items = new ArrayList<>(slots.size());
        for (JsonElement slot : slots) items.add(stack(slot));
        CraftingInput input = CraftingInput.of(width, height, items);
        Recipe<CraftingInput> target = recipe(recipeId);
        if (!target.matches(input, null)) return "none";
        ItemStack result = target.assemble(input);
        JsonObject encoded = ItemStack.CODEC.encodeStart(ops, result).getOrThrow().getAsJsonObject();
        normalizeNestedStack(encoded, false);
        return sort(encoded).toString();
    }

    public static void main(String[] args) throws Exception {
        PrintStream realOut = System.out;
        System.setOut(System.err);
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        provider = GameFixtures.bindComponents();
        GameFixtures.bindTags();
        ops = provider.createSerializationContext(JsonOps.INSTANCE);
        var location = SharedConstants.class.getProtectionDomain().getCodeSource().getLocation();
        jar = new ZipFile(new File(location.toURI()));
        PrintStream out = new PrintStream(new BufferedOutputStream(realOut, 1 << 16), false, "UTF-8");
        try {
            int caseIndex = 0;
            for (String line : Files.readAllLines(Path.of(args[0]))) {
                if (line.isBlank()) continue;
                try {
                    String[] fields = line.split(" ", 4);
                    String id = fields[0];
                    int width = Integer.parseInt(fields[1]);
                    int height = Integer.parseInt(fields[2]);
                    JsonElement grid = JsonParser.parseString(fields[3]);
                    out.println(output(id, width, height, grid));
                } catch (Throwable t) {
                    System.err.println("crafting corpus case " + caseIndex + ": " + line);
                    t.printStackTrace(System.err);
                    if (t instanceof Error e) throw e;
                    if (t instanceof RuntimeException e) throw e;
                    throw new RuntimeException(t);
                }
                caseIndex++;
            }
        } finally {
            out.flush();
            jar.close();
        }
    }
}
