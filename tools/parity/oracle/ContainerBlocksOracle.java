import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import java.io.BufferedOutputStream;
import java.io.PrintStream;
import net.minecraft.world.LockCode;
import net.minecraft.world.SimpleContainer;
import net.minecraft.world.inventory.AbstractContainerMenu;
import net.minecraft.world.item.ItemStack;

/**
 * Block-entity container behaviour that is pure logic (MENU-06). One JSON object per corpus line, kind in "k":
 *  signal: {"k":"signal","size":N,"slots":[[slot,stack],..]} -> comparator output of AbstractContainerMenu.getRedstoneSignalFromContainer
 *  lock:   {"k":"lock","lock":<ItemPredicate json>,"stack":<stack|null>} -> "none" (LockCode decode failed / NO_LOCK, always unlocks)
 *          or "locked:<unlocksWith>"; the real LockCode.CODEC, isLocked comparison and LockCode.unlocksWith.
 */
public class ContainerBlocksOracle {
    public static void main(String[] a) throws Exception {
        StationFixtures.init();
        PrintStream out = new PrintStream(new BufferedOutputStream(System.out, 1 << 16), false, "UTF-8");
        for (String l : StationFixtures.lines(a[0])) {
            if (l.isBlank()) continue;
            String r;
            try {
                JsonObject c = JsonParser.parseString(l).getAsJsonObject();
                switch (c.get("k").getAsString()) {
                    case "signal" -> {
                        var cont = new SimpleContainer(c.get("size").getAsInt());
                        for (JsonElement e : c.getAsJsonArray("slots")) {
                            JsonArray p = e.getAsJsonArray();
                            cont.setItem(p.get(0).getAsInt(), StationFixtures.stack(p.get(1)));
                        }
                        r = Integer.toString(AbstractContainerMenu.getRedstoneSignalFromContainer(cont));
                    }
                    case "lock" -> {
                        var res = LockCode.CODEC.parse(StationFixtures.ops, c.get("lock"));
                        if (res.result().isEmpty()) r = "none";
                        else {
                            LockCode lc = res.result().get();
                            if (lc.equals(LockCode.NO_LOCK)) r = "none";
                            else r = "locked:" + lc.unlocksWith(StationFixtures.stack(c.get("stack")));
                        }
                    }
                    default -> r = "ERR kind";
                }
            } catch (Throwable t) {
                r = "ERR " + t.getClass().getSimpleName() + " " + String.valueOf(t.getMessage()).replace('\n', ' ');
            }
            out.println(r);
        }
        out.flush();
    }
}
