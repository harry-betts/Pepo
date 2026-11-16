import java.io.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.component.DataComponents;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.alchemy.Potion;

/** Enumerates the registries the brewing scenarios (tools/parity/scenarios/brewing.py) need from the real jar:
 *  `FUEL name`  every item carrying the `brewing_fuel` component,
 *  `POTION name` every registered potion (registry order),
 *  `ITEM name maxStack` every item (registry order). */
public class BrewingDataOracle {
    public static void main(String[] a) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        GameFixtures.bindComponents();
        PrintStream out = new PrintStream(new BufferedOutputStream(System.out, 1 << 16), false, "UTF-8");
        for (Item i : BuiltInRegistries.ITEM) {
            String n = BuiltInRegistries.ITEM.getKey(i).getPath();
            if (i.components().get(DataComponents.BREWING_FUEL) != null) out.println("FUEL " + n);
            Integer m = i.components().get(DataComponents.MAX_STACK_SIZE);
            out.println("ITEM " + n + " " + (m == null ? 64 : m));
        }
        for (Potion p : BuiltInRegistries.POTION) {
            out.println("POTION " + BuiltInRegistries.POTION.getKey(p).getPath());
        }
        out.flush();
    }
}
