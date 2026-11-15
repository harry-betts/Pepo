import java.io.*;
import java.nio.file.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.component.DataComponents;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.item.Item;

/** Lists every item carrying the vanilla `cooking_fuel` component (registry order, one name per line). Used by the
 *  furnace scenarios (tools/parity/scenarios/furnace.py) to enumerate the fuel corpus from the real jar. */
public class CookingFuelOracle {
    public static void main(String[] a) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        GameFixtures.bindComponents();
        PrintStream out = new PrintStream(new BufferedOutputStream(System.out, 1 << 16), false, "UTF-8");
        for (Item i : BuiltInRegistries.ITEM) {
            if (i.components().get(DataComponents.COOKING_FUEL) != null) {
                out.println(BuiltInRegistries.ITEM.getKey(i).getPath());
            }
        }
        out.flush();
    }
}
