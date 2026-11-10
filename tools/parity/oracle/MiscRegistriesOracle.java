import java.io.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.effect.MobEffectInstance;
import net.minecraft.world.entity.ai.attributes.Attribute;
import net.minecraft.world.entity.ai.attributes.RangedAttribute;

/** attribute|key|default ; effect|key|category|color|instantaneous ; game_event|key|radius ; potion|key|effects(;) */
public class MiscRegistriesOracle {
    public static void main(String[] a) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        PrintStream out = new PrintStream(new BufferedOutputStream(System.out, 1 << 16), false, "UTF-8");
        for (Attribute at : BuiltInRegistries.ATTRIBUTE)
            out.println("attribute|" + BuiltInRegistries.ATTRIBUTE.getKey(at).getPath() + "|" + at.getDefaultValue());
        for (var e : BuiltInRegistries.MOB_EFFECT)
            out.println("effect|" + BuiltInRegistries.MOB_EFFECT.getKey(e).getPath() + "|" + e.getCategory() + "|" + e.getColor() + "|" + e.isInstantaneous());
        for (var g : BuiltInRegistries.GAME_EVENT)
            out.println("game_event|" + BuiltInRegistries.GAME_EVENT.getKey(g).getPath() + "|" + g.notificationRadius());
        for (var p : BuiltInRegistries.POTION) {
            StringBuilder sb = new StringBuilder();
            for (MobEffectInstance i : p.getEffects())
                sb.append(i.getEffect().unwrapKey().get().identifier().getPath()).append(',').append(i.getDuration()).append(',')
                  .append(i.getAmplifier()).append(',').append(i.isAmbient()).append(',').append(i.isVisible()).append(',').append(i.showIcon()).append(';');
            out.println("potion|" + BuiltInRegistries.POTION.getKey(p).getPath() + "|" + sb);
        }
        out.flush();
    }
}
