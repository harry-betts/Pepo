import java.io.*;
import java.nio.file.*;
import java.util.*;
import java.util.stream.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.Holder;
import net.minecraft.core.HolderLookup;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.Bootstrap;
import net.minecraft.util.RandomSource;
import net.minecraft.world.item.*;
import net.minecraft.world.item.enchantment.*;

/**
 * Enchanting table offers (EnchantmentMenu.slotsChanged flow built from the vanilla helpers).
 *  "list"                             -> enchantable item names (comma separated)
 *  "offer <item> <seed> <bookshelves>" -> per slot "cost,clue:level,[ench:level+...]" joined by '|'
 * The candidate stream is the in_enchanting_table tag in its listed order, as the menu does.
 */
public class EnchantingOracle {
    static List<String> tagValues(String tag, java.util.Set<String> seen) throws Exception {
        var loc = SharedConstants.class.getProtectionDomain().getCodeSource().getLocation();
        try (var zip = new java.util.zip.ZipFile(new File(loc.toURI()))) {
            var e = zip.getEntry("data/minecraft/tags/enchantment/" + tag + ".json");
            var obj = com.google.gson.JsonParser.parseReader(new InputStreamReader(zip.getInputStream(e))).getAsJsonObject();
            List<String> out = new ArrayList<>();
            for (var v : obj.getAsJsonArray("values")) {
                String s = v.getAsString();
                if (s.startsWith("#")) out.addAll(tagValues(s.substring(1).replace("minecraft:", ""), seen));
                else out.add(s.replace("minecraft:", ""));
            }
            return out;
        }
    }

    static String name(Holder<Enchantment> h) { return h.unwrapKey().get().identifier().getPath(); }

    public static void main(String[] a) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        HolderLookup.Provider lookup = GameFixtures.bindComponents();
        GameFixtures.bindTags();
        var reg = lookup.lookupOrThrow(Registries.ENCHANTMENT);
        GameFixtures.bindReferenceTags(reg, "enchantment");
        List<Holder<Enchantment>> table = new ArrayList<>();
        for (String n : tagValues("in_enchanting_table", new HashSet<>()))
            table.add(reg.getOrThrow(ResourceKey.create(Registries.ENCHANTMENT, Identifier.withDefaultNamespace(n))));
        PrintStream out = new PrintStream(new BufferedOutputStream(System.out, 1 << 16), false, "UTF-8");
        for (String line : Files.readAllLines(Path.of(a[0]))) {
            if (line.isBlank()) continue;
            String[] t = line.split(" ");
            if (t[0].equals("list")) {
                List<String> names = new ArrayList<>();
                for (Item i : BuiltInRegistries.ITEM)
                    if (i.components().has(net.minecraft.core.component.DataComponents.ENCHANTABLE)) names.add(BuiltInRegistries.ITEM.getKey(i).getPath());
                out.println(String.join(",", names));
                continue;
            }
            ItemStack stack = new ItemStack(BuiltInRegistries.ITEM.getValue(Identifier.withDefaultNamespace(t[1])));
            if (t[0].equals("avail")) {   // avail <item> <seed> <slot> <cost>: modified level + available (enchantment:level) list
                RandomSource r = RandomSource.create();
                r.setSeed(Integer.parseInt(t[2]) + Integer.parseInt(t[3]));
                int cost = Integer.parseInt(t[4]);
                int ev = stack.get(net.minecraft.core.component.DataComponents.ENCHANTABLE).value();
                int level = cost + 1 + r.nextInt(ev / 4 + 1) + r.nextInt(ev / 4 + 1);
                float bonus = (r.nextFloat() + r.nextFloat() - 1.0F) * 0.15F;
                level = net.minecraft.util.Mth.clamp(Math.round((float) level + (float) level * bonus), 1, Integer.MAX_VALUE);
                out.println(level + ":" + EnchantmentHelper.getAvailableEnchantmentResults(level, stack, table.stream()).stream().map(e -> name(e.enchantment()) + ":" + e.level()).collect(Collectors.joining("+")));
                continue;
            }
            int seed = Integer.parseInt(t[2]), books = Integer.parseInt(t[3]);
            RandomSource random = RandomSource.create();
            random.setSeed(seed);
            int[] costs = new int[3];
            for (int j = 0; j < 3; j++) {
                costs[j] = EnchantmentHelper.getEnchantmentCost(random, j, books, stack);
                if (costs[j] < j + 1) costs[j] = 0;
            }
            List<String> slots = new ArrayList<>();
            for (int j = 0; j < 3; j++) {
                String clue = "-", full = "";
                if (costs[j] > 0) {
                    random.setSeed(seed + j);
                    List<EnchantmentInstance> list = EnchantmentHelper.selectEnchantment(random, stack, costs[j], table.stream());
                    if (stack.is(Items.BOOK) && list.size() > 1) list.remove(random.nextInt(list.size()));
                    full = list.stream().map(e -> name(e.enchantment()) + ":" + e.level()).collect(Collectors.joining("+"));
                    if (!list.isEmpty()) {
                        var c = list.get(random.nextInt(list.size()));
                        clue = name(c.enchantment()) + ":" + c.level();
                    }
                }
                slots.add(costs[j] + "," + clue + ",[" + full + "]");
            }
            out.println(String.join("|", slots));
        }
        out.flush();
    }
}
