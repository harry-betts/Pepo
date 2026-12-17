import java.io.*;
import java.nio.file.*;
import java.util.*;
import java.util.stream.*;
import com.mojang.brigadier.tree.*;
import net.minecraft.SharedConstants;
import net.minecraft.commands.*;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.flag.FeatureFlags;

/**
 * Brigadier command tree structure of a dedicated server.
 *  "list"          -> every node path (children of the root first), ';' separated
 *  "node <path>"   -> kind|executable|redirect|sorted child names   (path: names joined by '/', argument nodes as <name>, "/" = root)
 */
public class CommandTreeOracle {
    static String name(CommandNode<?> n) { return n instanceof ArgumentCommandNode ? "<" + n.getName() + ">" : n.getName(); }

    static void walk(CommandNode<CommandSourceStack> n, String path, List<String> out) {
        for (var c : n.getChildren()) {
            String p = path.equals("/") ? "/" + name(c) : path + "/" + name(c);
            out.add(p);
            if (c.getRedirect() == null) walk(c, p, out);
        }
    }

    public static void main(String[] a) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        var lookup = GameFixtures.bindComponents();
        var ctx = CommandBuildContext.simple(FeatureFlags.REGISTRY.allFlags());
        var d = new com.mojang.brigadier.CommandDispatcher<CommandSourceStack>();
        Commands.registerVanillaCommands(d, Commands.CommandSelection.DEDICATED, ctx);
        var root = d.getRoot();
        PrintStream out = new PrintStream(new BufferedOutputStream(System.out, 1 << 16), false, "UTF-8");
        for (String line : Files.readAllLines(Path.of(a[0]))) {
            if (line.isBlank()) continue;
            String[] t = line.split(" ", 2);
            if (t[0].equals("list")) {
                List<String> paths = new ArrayList<>();
                walk(root, "/", paths);
                out.println(String.join(";", paths));
                continue;
            }
            CommandNode<CommandSourceStack> n = root;
            if (!t[1].equals("/")) for (String part : t[1].substring(1).split("/")) {
                CommandNode<CommandSourceStack> next = null;
                for (var c : n.getChildren()) if (name(c).equals(part)) next = c;
                if (next == null) { n = null; break; }
                n = next;
            }
            if (n == null) { out.println("<missing>"); continue; }
            String kind = n == root ? "root" : n instanceof ArgumentCommandNode ? "arg" : "lit";
            out.println(kind + "|" + (n.getCommand() != null ? 1 : 0) + "|" + (n.getRedirect() != null ? 1 : 0) + "|"
                + n.getChildren().stream().map(CommandTreeOracle::name).sorted().collect(Collectors.joining(",")));
        }
        out.flush();
    }
}
