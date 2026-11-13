import java.io.*;
import java.lang.reflect.Method;
import java.nio.file.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.HolderLookup;
import net.minecraft.core.registries.Registries;
import net.minecraft.data.registries.VanillaRegistries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.biome.Biome;

/** Height/noise adjusted biome temperature. Line: "<biome> <x> <y> <z> <seaLevel>"; prints float bits. */
public class BiomeTemperatureOracle {
    public static void main(String[] a) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        HolderLookup.RegistryLookup<Biome> biomes = VanillaRegistries.createWorldLookup().lookupOrThrow(Registries.BIOME);
        Method m = Biome.class.getDeclaredMethod("getHeightAdjustedTemperature", BlockPos.class, int.class);
        m.setAccessible(true);
        PrintStream out = new PrintStream(new BufferedOutputStream(System.out, 1 << 16), false, "UTF-8");
        for (String line : Files.readAllLines(Path.of(a[0]))) {
            if (line.isBlank()) continue;
            String[] t = line.split(" ");
            Biome b = biomes.getOrThrow(ResourceKey.create(Registries.BIOME, Identifier.withDefaultNamespace(t[0]))).value();
            float v = (Float) m.invoke(b, new BlockPos(Integer.parseInt(t[1]), Integer.parseInt(t[2]), Integer.parseInt(t[3])), Integer.parseInt(t[4]));
            out.println(String.format("0x%08x", Float.floatToIntBits(v)));
        }
        out.flush();
    }
}
