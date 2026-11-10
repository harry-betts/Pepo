import java.io.*;
import java.nio.file.*;
import java.util.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.HolderLookup;
import net.minecraft.core.registries.Registries;
import net.minecraft.data.registries.VanillaRegistries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.damagesource.DamageType;

/** Damage type registry data. "list" -> comma separated names; "dt <name>" -> msgId|exhaustion bits|scaling|effects|deathMessageType. */
public class DamageDataOracle {
    public static void main(String[] a) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        HolderLookup.Provider lookup = VanillaRegistries.createWorldLookup();
        var reg = lookup.lookupOrThrow(Registries.DAMAGE_TYPE);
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
            DamageType d = reg.getOrThrow(ResourceKey.create(Registries.DAMAGE_TYPE, Identifier.withDefaultNamespace(t[1]))).value();
            out.println(d.msgId() + "|" + GameFixtures.f(d.exhaustion()) + "|" + d.scaling().name() + "|" + d.effects().name() + "|" + d.deathMessageType().name());
        }
        out.flush();
    }
}
