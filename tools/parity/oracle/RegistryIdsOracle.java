import java.io.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.Registry;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.Bootstrap;

/** "<registry>|<numeric id>|<key>" for every built-in registry (ids are the protocol ids). */
public class RegistryIdsOracle {
    @SuppressWarnings({"unchecked", "rawtypes"})
    public static void main(String[] a) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        PrintStream out = new PrintStream(new BufferedOutputStream(System.out, 1 << 16), false, "UTF-8");
        for (Object ro : BuiltInRegistries.REGISTRY) {
            Registry r = (Registry) ro;
            String name = ((net.minecraft.core.Registry) BuiltInRegistries.REGISTRY).getKey(r).toString().replace("minecraft:", "");
            for (Object o : r) out.println(name + "|" + ((Registry) r).getId(o) + "|" + ((Registry) r).getKey(o));
        }
        out.flush();
    }
}
