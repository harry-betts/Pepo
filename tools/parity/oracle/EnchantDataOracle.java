import java.io.*;
import java.nio.file.*;
import java.util.*;
import java.util.stream.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.Holder;
import net.minecraft.core.HolderLookup;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.item.enchantment.Enchantment;

/** Enchantment definition data. "list" -> names; "ench <name>" -> weight|maxLevel|anvil|min/max cost per level|supported items|primary items|exclusive set. */
public class EnchantDataOracle {
    static String supported(Enchantment e, boolean primary) {
        List<String> out = new ArrayList<>();
        for (var i : net.minecraft.core.registries.BuiltInRegistries.ITEM) {
            var st = new net.minecraft.world.item.ItemStack(i);
            if (primary ? e.isPrimaryItem(st) : e.isSupportedItem(st))
                out.add(net.minecraft.core.registries.BuiltInRegistries.ITEM.getKey(i).getPath());
        }
        Collections.sort(out);
        return String.join("+", out);
    }
    public static void main(String[] a) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        HolderLookup.Provider lookup = GameFixtures.bindComponents();
        GameFixtures.bindTags();
        var reg = lookup.lookupOrThrow(Registries.ENCHANTMENT);
        GameFixtures.bindReferenceTags(reg, "enchantment");
        PrintStream out = new PrintStream(new BufferedOutputStream(System.out, 1 << 16), false, "UTF-8");
        for (String line : Files.readAllLines(Path.of(a[0]))) {
            if (line.isBlank()) continue;
            String[] t = line.split(" ");
            if (t[0].equals("list")) {
                List<String> names = new ArrayList<>();
                reg.listElementIds().forEach(k -> names.add(k.identifier().getPath()));
                Collections.sort(names);
                out.println(String.join(",", names));
                continue;
            }
            Enchantment e = reg.getOrThrow(ResourceKey.create(Registries.ENCHANTMENT, Identifier.withDefaultNamespace(t[1]))).value();
            StringBuilder sb = new StringBuilder();
            sb.append(e.getWeight()).append('|').append(e.getMaxLevel()).append('|').append(e.getAnvilCost()).append('|');
            for (int l = 1; l <= e.getMaxLevel(); l++) sb.append(l > 1 ? "," : "").append(e.getMinCost(l)).append(':').append(e.getMaxCost(l));
            sb.append('|').append(supported(e, false));
            sb.append('|').append(supported(e, true));
            List<String> incompatible = new ArrayList<>();
            var self = reg.getOrThrow(ResourceKey.create(Registries.ENCHANTMENT, Identifier.withDefaultNamespace(t[1])));
            reg.listElements().forEach(o -> { if (o != self && !Enchantment.areCompatible(self, o)) incompatible.add(o.unwrapKey().get().identifier().getPath()); });
            Collections.sort(incompatible);
            sb.append('|').append(String.join("+", incompatible));
            out.println(sb);
        }
        out.flush();
    }
}
