import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import net.minecraft.core.component.DataComponents;
import net.minecraft.world.item.BundleItem;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import net.minecraft.world.item.component.BundleContents;

import java.io.BufferedOutputStream;
import java.io.PrintStream;

/**
 * Vanilla BundleContents.Mutable arithmetic. Line = {"start":[stack,..],"sel":int,"ops":[["ins",stack]|["rem"]|["tog",i],..]}.
 * Prints {"r":[per-op result],"items":[stacks, newest first],"sel":int,"w":"num/den","bar":int,"full":float bits}.
 */
public class BundleOracle {
    public static void main(String[] args) throws Exception {
        PrintStream realOut = System.out;
        System.setOut(System.err);
        StationFixtures.init();
        PrintStream out = new PrintStream(new BufferedOutputStream(realOut, 1 << 16), false, "UTF-8");
        BundleItem item = (BundleItem) Items.BUNDLE;
        for (String line : StationFixtures.lines(args[0])) {
            JsonObject c = JsonParser.parseString(line).getAsJsonObject();
            JsonArray start = c.getAsJsonArray("start");
            java.util.List<ItemStack> list = new java.util.ArrayList<>();
            for (JsonElement e : start) list.add(StationFixtures.stack(e));
            BundleContents.Mutable m = new BundleContents(list.stream().map(net.minecraft.world.item.ItemStackTemplate::fromNonEmptyStack).toList()).asMutable();
            JsonArray rs = new JsonArray();
            for (JsonElement e : c.getAsJsonArray("ops")) {
                JsonArray op = e.getAsJsonArray();
                JsonObject r = new JsonObject();
                switch (op.get(0).getAsString()) {
                    case "ins" -> {
                        ItemStack s = StationFixtures.stack(op.get(1));
                        r.addProperty("n", m.tryInsert(s));
                        r.add("rest", ClickOracle.enc(s));
                    }
                    case "rem" -> r.add("out", ClickOracle.enc(java.util.Objects.requireNonNullElse(m.removeOne(), ItemStack.EMPTY)));
                    case "tog" -> m.toggleSelectedItem(op.get(1).getAsInt());
                    default -> throw new IllegalStateException(op.get(0).getAsString());
                }
                rs.add(r);
            }
            BundleContents fin = m.toImmutable();
            JsonObject o = new JsonObject();
            o.add("r", rs);
            JsonArray items = new JsonArray();
            fin.itemCopies().forEach(s -> items.add(ClickOracle.enc(s)));
            o.add("items", items);
            o.addProperty("sel", fin.getSelectedItemIndex());
            var w = fin.weight().getOrThrow();
            o.addProperty("w", w.getNumerator() + "/" + w.getDenominator());
            ItemStack b = new ItemStack(Items.BUNDLE);
            b.set(DataComponents.BUNDLE_CONTENTS, fin);
            o.addProperty("bar", item.getBarWidth(b));
            o.addProperty("full", GameFixtures.f(BundleItem.getFullnessDisplay(b)));
            out.println(StationFixtures.canon(o));
        }
        out.flush();
    }
}
