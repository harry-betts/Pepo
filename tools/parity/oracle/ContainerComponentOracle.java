import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import com.mojang.serialization.JsonOps;
import net.minecraft.SharedConstants;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.item.component.ItemContainerContents;

import java.io.BufferedOutputStream;
import java.io.PrintStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Map;
import java.util.TreeMap;

/** Parses and re-encodes vanilla item container component records. */
public final class ContainerComponentOracle {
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

    private static JsonElement canonical(JsonElement encoded) {
        for (JsonElement slot : encoded.getAsJsonArray()) {
            JsonObject item = slot.getAsJsonObject().getAsJsonObject("item");
            if (!item.has("count")) item.addProperty("count", 1);
            if (!item.has("components")) item.add("components", new JsonObject());
        }
        return sort(encoded);
    }

    public static void main(String[] args) throws Exception {
        PrintStream realOut = System.out;
        System.setOut(System.err);
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        var provider = GameFixtures.bindComponents();
        var ops = provider.createSerializationContext(JsonOps.INSTANCE);
        PrintStream out = new PrintStream(new BufferedOutputStream(realOut, 1 << 16), false, "UTF-8");
        int index = 0;
        for (String line : Files.readAllLines(Path.of(args[0]))) {
            if (line.isBlank()) continue;
            try {
                JsonElement input = JsonParser.parseString(line);
                var parsed = ItemContainerContents.CODEC.parse(ops, input);
                var contents = parsed.result().orElse(null);
                if (contents == null) {
                    out.println("ERR");
                } else {
                    JsonElement encoded = ItemContainerContents.CODEC.encodeStart(ops, contents).getOrThrow();
                    out.println("OK " + canonical(encoded));
                }
            } catch (Throwable t) {
                System.err.println("container component corpus case " + index + ": " + line);
                t.printStackTrace(System.err);
                if (t instanceof Error e) throw e;
                if (t instanceof RuntimeException e) throw e;
                throw new RuntimeException(t);
            }
            index++;
        }
        out.flush();
    }
}
