import java.io.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.entity.EntityType;

/** One line per entity type: key|id|category|summonable|saveable|fireImmune|spawnFar|trackRange|updateInterval|trackDeltas|width|height|eye|fixed|allowedInPeaceful */
public class EntityTypesOracle {
    public static void main(String[] a) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        PrintStream out = new PrintStream(new BufferedOutputStream(System.out, 1 << 16), false, "UTF-8");
        for (EntityType<?> t : BuiltInRegistries.ENTITY_TYPE) {
            var d = t.getDimensions();
            out.println(BuiltInRegistries.ENTITY_TYPE.getKey(t).getPath() + "|" + BuiltInRegistries.ENTITY_TYPE.getId(t)
                + "|" + t.getCategory() + "|" + t.canSummon() + "|" + t.canSerialize() + "|" + t.fireImmune()
                + "|" + t.canSpawnFarFromPlayer() + "|" + t.clientTrackingRange() + "|" + t.updateInterval()
                + "|" + t.trackDeltas() + "|" + d.width() + "|" + d.height() + "|" + d.eyeHeight() + "|" + d.fixed()
                + "|" + t.isAllowedInPeaceful());
        }
        out.flush();
    }
}
