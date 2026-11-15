import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import net.minecraft.world.entity.EquipmentSlot;
import net.minecraft.world.item.ItemStack;

import java.io.BufferedOutputStream;
import java.io.PrintStream;
import java.lang.reflect.Method;

/**
 * Vanilla ExperienceOrb.repairPlayerItems (Mending): getRandomItemWith(REPAIR_WITH_XP, player, isDamaged) over EquipmentSlot.VALUES, random pick with the
 * player's random (seeded LegacyRandomSource(seed)), modifyDurabilityToRepairFromXp, remaining = amount - repair*amount/modified, recursive.
 * Line = {"slots":[mainhand,offhand,feet,legs,chest,head] (stack|null),"amount":int,"seed":long}.
 * Prints {"left":int returned,"slots":[views]}.
 */
public class MendingOracle {
    public static void main(String[] args) throws Exception {
        PrintStream realOut = System.out;
        System.setOut(System.err);
        StationFixtures.init();
        PrintStream out = new PrintStream(new BufferedOutputStream(realOut, 1 << 16), false, "UTF-8");
        ClickPlayer p = ClickPlayer.create(false);
        // the player shares its EntityEquipment with the inventory (Player constructor); the allocated fixture only has the inventory's
        GameFixtures.set(p, net.minecraft.world.entity.LivingEntity.class, "equipment", GameFixtures.get(p.getInventory(), net.minecraft.world.entity.player.Inventory.class, "equipment"));
        var orb = GameFixtures.alloc(net.minecraft.world.entity.ExperienceOrb.class);
        Method repair = net.minecraft.world.entity.ExperienceOrb.class.getDeclaredMethod("repairPlayerItems", net.minecraft.server.level.ServerPlayer.class, int.class);
        repair.setAccessible(true);
        EquipmentSlot[] order = {EquipmentSlot.MAINHAND, EquipmentSlot.OFFHAND, EquipmentSlot.FEET, EquipmentSlot.LEGS, EquipmentSlot.CHEST, EquipmentSlot.HEAD};
        for (String line : StationFixtures.lines(args[0])) {
            JsonObject c = JsonParser.parseString(line).getAsJsonObject();
            p.reset(false);
            JsonArray in = c.getAsJsonArray("slots");
            for (int i = 0; i < 6; i++) p.setItemSlot(order[i], StationFixtures.stack(in.get(i)));
            // set after the equipment is placed: equipping may draw from the entity random
            GameFixtures.set(p, net.minecraft.world.entity.Entity.class, "random", new net.minecraft.world.level.levelgen.LegacyRandomSource(c.get("seed").getAsLong()));
            int left = (Integer) repair.invoke(orb, p, c.get("amount").getAsInt());
            JsonObject r = new JsonObject();
            r.addProperty("left", left);
            JsonArray a = new JsonArray();
            for (int i = 0; i < 6; i++) a.add(StationFixtures.view(p.getItemBySlot(order[i])));
            r.add("slots", a);
            out.println(StationFixtures.canon(r));
        }
        out.flush();
    }
}
