import java.io.*;
import java.nio.file.*;
import java.util.*;
import java.util.stream.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.HolderSet;
import net.minecraft.core.component.DataComponents;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.Identifier;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.component.*;

/**
 * Gameplay-relevant item components. "list" -> item names (registry order, comma separated).
 * "item <name>" -> maxStack|maxDamage|food|consume|enchantable|tool|attributes|equippable slot|use cooldown
 * (empty field when the component is absent; floats as raw bits).
 */
public class ItemDataOracle {
    static String f(float v) { return GameFixtures.f(v); }
    static String strip(String s) { return s.replace("minecraft:", ""); }

    public static void main(String[] a) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        GameFixtures.bindComponents();
        PrintStream out = new PrintStream(new BufferedOutputStream(System.out, 1 << 16), false, "UTF-8");
        for (String line : Files.readAllLines(Path.of(a[0]))) {
            if (line.isBlank()) continue;
            String[] t = line.split(" ");
            if (t[0].equals("list")) {
                List<String> names = new ArrayList<>();
                for (Item i : BuiltInRegistries.ITEM) names.add(BuiltInRegistries.ITEM.getKey(i).getPath());
                out.println(String.join(",", names));
                continue;
            }
            Item item = BuiltInRegistries.ITEM.getValue(Identifier.withDefaultNamespace(t[1]));
            var c = item.components();
            List<String> f = new ArrayList<>();
            Integer ms = c.get(DataComponents.MAX_STACK_SIZE);
            f.add(ms == null ? "" : "" + ms);
            Integer md = c.get(DataComponents.MAX_DAMAGE);
            f.add(md == null ? "" : "" + md);
            var food = c.get(DataComponents.FOOD);
            f.add(food == null ? "" : food.nutrition() + "," + f(food.saturation()) + "," + food.canAlwaysEat());
            var cons = c.get(DataComponents.CONSUMABLE);
            f.add(cons == null ? "" : f(cons.consumeSeconds()) + "," + cons.animation().getSerializedName() + "," + cons.hasConsumeParticles());
            var ench = c.get(DataComponents.ENCHANTABLE);
            f.add(ench == null ? "" : "" + ench.value());
            var tool = c.get(DataComponents.TOOL);
            if (tool == null) f.add("");
            else {
                StringBuilder sb = new StringBuilder(f(tool.defaultMiningSpeed()) + "," + tool.damagePerBlock() + "," + tool.canDestroyBlocksInCreative());
                for (var r : tool.rules()) {
                    String blocks = r.blocks().unwrap().map(k -> "#" + strip(k.location().toString()),
                        l -> l.stream().map(h -> strip(h.unwrapKey().get().identifier().toString())).collect(Collectors.joining("+")));
                    sb.append(";").append(blocks).append(",").append(r.speed().map(ItemDataOracle::f).orElse("-"))
                      .append(",").append(r.correctForDrops().map(String::valueOf).orElse("-"));
                }
                f.add(sb.toString());
            }
            var attrs = c.get(DataComponents.ATTRIBUTE_MODIFIERS);
            if (attrs == null) f.add("");
            else f.add(attrs.modifiers().stream().map(e -> strip(e.attribute().getRegisteredName()) + "," + strip(e.modifier().id().toString()) + ","
                + GameFixtures.d(e.modifier().amount()) + "," + e.modifier().operation().name() + "," + e.slot().getSerializedName()).collect(Collectors.joining(";")));
            var eq = c.get(DataComponents.EQUIPPABLE);
            f.add(eq == null ? "" : eq.slot().getName());
            var cd = c.get(DataComponents.USE_COOLDOWN);
            f.add(cd == null ? "" : f(cd.seconds()) + "," + cd.cooldownGroup().map(Identifier::toString).orElse("-"));
            out.println(String.join("|", f));
        }
        out.flush();
    }
}
