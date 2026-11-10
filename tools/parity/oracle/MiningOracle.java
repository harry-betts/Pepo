import java.io.*;
import java.nio.file.*;
import java.util.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.Identifier;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.world.effect.MobEffectInstance;
import net.minecraft.world.effect.MobEffects;
import net.minecraft.world.entity.ai.attributes.Attributes;
import net.minecraft.world.item.*;
import net.minecraft.world.level.block.state.BlockState;

/**
 * Block breaking. Lines:
 *  "list"                       -> "tools;blocks" comma lists (items that have a tool component or are tool-like, all blocks)
 *  "tool <item> <block>"        -> item speed bits | correct-for-drops | hardness bits | requires-correct-tool
 *  "player <item> <block> <efficiency f64> <haste|-1> <conduit|-1> <fatigue|-1> <block_break_speed f64> <ground 0|1>"
 *                               -> Player.getDestroySpeed bits (water is not covered: the eye-in-fluid state needs a level)
 */
public class MiningOracle {
    static BlockState state(String n) { return BuiltInRegistries.BLOCK.getValue(Identifier.withDefaultNamespace(n)).defaultBlockState(); }
    static ItemStack stack(String n) {
        Item i = BuiltInRegistries.ITEM.getValue(Identifier.withDefaultNamespace(n));
        return new ItemStack(i);
    }

    public static void main(String[] a) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        GameFixtures.bindComponents();
        GameFixtures.bindTags();
        PrintStream out = new PrintStream(new BufferedOutputStream(System.out, 1 << 16), false, "UTF-8");
        for (String line : Files.readAllLines(Path.of(a[0]))) {
            if (line.isBlank()) continue;
            String[] t = line.split(" ");
            switch (t[0]) {
                case "list" -> {
                    List<String> tools = new ArrayList<>(), blocks = new ArrayList<>();
                    for (Item i : BuiltInRegistries.ITEM)
                        if (i.components().has(net.minecraft.core.component.DataComponents.TOOL)) tools.add(BuiltInRegistries.ITEM.getKey(i).getPath());
                    for (var b : BuiltInRegistries.BLOCK) blocks.add(BuiltInRegistries.BLOCK.getKey(b).getPath());
                    out.println(String.join(",", tools) + ";" + String.join(",", blocks));
                }
                case "tool" -> {
                    ItemStack s = stack(t[1]);
                    BlockState st = state(t[2]);
                    out.println(GameFixtures.f(s.getDestroySpeed(st)) + "|" + s.isCorrectToolForDrops(st) + "|"
                        + GameFixtures.f(st.getDestroySpeed(null, null)) + "|" + st.requiresCorrectToolForDrops());
                }
                case "player" -> {
                    ServerPlayer p = GameFixtures.playerWithInventory();
                    p.getInventory().setSelectedItem(stack(t[1]));
                    p.getAttribute(Attributes.MINING_EFFICIENCY).setBaseValue(GameFixtures.D(t[3]));
                    p.getAttribute(Attributes.BLOCK_BREAK_SPEED).setBaseValue(GameFixtures.D(t[7]));
                    int haste = Integer.parseInt(t[4]), conduit = Integer.parseInt(t[5]), fatigue = Integer.parseInt(t[6]);
                    if (haste >= 0) p.getActiveEffectsMap().put(MobEffects.HASTE, new MobEffectInstance(MobEffects.HASTE, 100, haste));
                    if (conduit >= 0) p.getActiveEffectsMap().put(MobEffects.CONDUIT_POWER, new MobEffectInstance(MobEffects.CONDUIT_POWER, 100, conduit));
                    if (fatigue >= 0) p.getActiveEffectsMap().put(MobEffects.MINING_FATIGUE, new MobEffectInstance(MobEffects.MINING_FATIGUE, 100, fatigue));
                    GameFixtures.set(p, net.minecraft.world.entity.Entity.class, "onGround", t[8].equals("1"));
                    out.println(GameFixtures.f(p.getDestroySpeed(state(t[2]))));
                }
                default -> throw new IllegalStateException(line);
            }
        }
        out.flush();
    }
}
