import java.io.*;
import java.nio.file.*;
import java.security.MessageDigest;
import java.util.*;
import com.mojang.brigadier.*;
import com.mojang.brigadier.suggestion.*;
import net.minecraft.SharedConstants;
import net.minecraft.commands.*;
import net.minecraft.network.chat.*;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.permissions.PermissionSet;
import net.minecraft.world.flag.FeatureFlags;
import net.minecraft.world.phys.*;

/**
 * Brigadier getCompletionSuggestions (cursor at the end of the line) for one line per corpus entry, all-permission
 * source, same CommandBuildContext as CommandParseOracle. Output per line:
 *   start-end|count|fnv1a64-of-all-texts-joined-by-newline|first 12 texts joined by TAB (order exactly as Brigadier sorts them)
 */
public class CommandSuggestOracle {
    static String sha1(String s) throws Exception {   // FNV-1a 64 over the UTF-8 bytes (name kept for history)
        long h = 0xcbf29ce484222325L;
        for (byte x : s.getBytes("UTF-8")) { h ^= (x & 0xff); h *= 0x100000001b3L; }
        return String.format("%016x", h);
    }

    public static void main(String[] a) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        var lookup = GameFixtures.bindComponents();
        var ctx = CommandBuildContext.simple(lookup, FeatureFlags.REGISTRY.allFlags());
        var cmds = new Commands(Commands.CommandSelection.DEDICATED, ctx);
        CommandDispatcher<CommandSourceStack> d = cmds.getDispatcher();
        SuggestServer server = GameFixtures.alloc(SuggestServer.class);
        server.scoreboard = new net.minecraft.server.ServerScoreboard(server);
        server.bossEvents = new net.minecraft.server.bossevents.CustomBossEvents();
        var src = new CommandSourceStack(CommandSource.NULL, Vec3.ZERO, Vec2.ZERO, null, PermissionSet.ALL_PERMISSIONS,
            Component.literal("Server"), server);
        PrintStream out = new PrintStream(new BufferedOutputStream(System.out, 1 << 16), false, "UTF-8");
        for (String line : Files.readAllLines(Path.of(a[0]))) {
            try {
                ParseResults<CommandSourceStack> pr = d.parse(new com.mojang.brigadier.StringReader(line), src);
                Suggestions s = d.getCompletionSuggestions(pr).get();
                List<String> t = new ArrayList<>();
                for (Suggestion x : s.getList()) t.add(x.getText().replace("\t", "\\t").replace("\n", "\\n"));
                String head = String.join("\t", t.subList(0, Math.min(12, t.size())));
                out.println(s.getRange().getStart() + "-" + s.getRange().getEnd() + "|" + t.size() + "|" + sha1(String.join("\n", t)) + "|" + head);
            } catch (Throwable t) {
                Throwable c = t; while (c.getCause() != null) c = c.getCause();
                out.println("<throw " + c.getClass().getSimpleName() + ">");
            }
        }
        out.flush();
    }
}
