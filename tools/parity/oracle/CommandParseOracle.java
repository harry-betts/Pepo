import java.lang.reflect.Field;
import java.io.*;
import java.nio.file.*;
import java.util.*;
import java.util.stream.*;
import com.mojang.brigadier.*;
import com.mojang.brigadier.context.*;
import com.mojang.brigadier.exceptions.CommandSyntaxException;
import com.mojang.brigadier.tree.*;
import net.minecraft.SharedConstants;
import net.minecraft.commands.*;
import net.minecraft.network.chat.*;
import net.minecraft.network.chat.contents.TranslatableContents;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.permissions.PermissionSet;
import net.minecraft.world.flag.FeatureFlags;
import net.minecraft.world.phys.*;

/**
 * Brigadier PARSE result of one command string per corpus line, with an all-permission console-like source:
 *   nodes(a/b/c chain incl. redirect children) | remaining-chars | errors (node@cursor:key sorted)
 * The error key is the translation key of the exception message (or "lit:<text>" for a literal message).
 */
public class CommandParseOracle {
    static String name(CommandNode<?> n) { return n instanceof ArgumentCommandNode ? "<" + n.getName() + ">" : n.getName(); }

    static String key(CommandSyntaxException e) {
        Component c = ComponentUtils.fromMessage(e.getRawMessage());
        if (c.getContents() instanceof TranslatableContents t) return t.getKey();
        return "lit:" + c.getString();
    }

    static void walk(CommandNode<CommandSourceStack> n, String path, PrintStream out) {
        for (var c : n.getChildren()) {
            String p = path.equals("/") ? "/" + name(c) : path + "/" + name(c);
            if (c instanceof ArgumentCommandNode<CommandSourceStack, ?> ac) {
                var t = ac.getType();
                String extra = "";
                if (t instanceof com.mojang.brigadier.arguments.IntegerArgumentType i) extra = "[" + i.getMinimum() + "," + i.getMaximum() + "]";
                if (t instanceof com.mojang.brigadier.arguments.LongArgumentType i) extra = "[" + i.getMinimum() + "," + i.getMaximum() + "]";
                if (t instanceof com.mojang.brigadier.arguments.DoubleArgumentType i) extra = "[" + i.getMinimum() + "," + i.getMaximum() + "]";
                if (t instanceof com.mojang.brigadier.arguments.FloatArgumentType i) extra = "[" + i.getMinimum() + "," + i.getMaximum() + "]";
                if (t instanceof com.mojang.brigadier.arguments.StringArgumentType i) extra = i.getType().name();
                out.println(p + "\t" + t.getClass().getSimpleName() + extra + "\t" + (c.getCommand() != null ? 1 : 0));
            } else if (c.getCommand() != null) out.println(p + "\t-\t1");
            if (c.getRedirect() == null) walk(c, p, out);
        }
    }

    public static void main(String[] a) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        var lookup = GameFixtures.bindComponents();
        var ctx = CommandBuildContext.simple(FeatureFlags.REGISTRY.allFlags());
        CommandDispatcher<CommandSourceStack> d = new CommandDispatcher<>();
        Commands.registerVanillaCommands(d, Commands.CommandSelection.DEDICATED, ctx);
        ParseBox box = ParseBox.fromFullTree(d);
        ParseContext pctx = new ParseContext() {
            public PermissionSet permissions() { return PermissionSet.ALL_PERMISSIONS; }
            // loot tables, predicates, slot sources... resolve at parse time in 26.4
            final net.minecraft.core.HolderLookup.Provider full = net.minecraft.core.HolderLookup.Provider.create(java.util.stream.Stream.concat(
                lookup.listRegistries(), net.minecraft.data.registries.VanillaRegistries.createReloadableLookup(lookup).listRegistries()
                    .filter(r -> lookup.lookup(r.key()).isEmpty())).map(r -> (net.minecraft.core.HolderLookup.RegistryLookup<?>) r));
            public net.minecraft.core.HolderGetter.Provider holderGetters() { return full; }
            public net.minecraft.world.flag.FeatureFlagSet enabledFeatures() { return FeatureFlags.REGISTRY.allFlags(); }
            public <T extends net.minecraft.world.level.storage.loot.Validatable> net.minecraft.commands.arguments.ValidationWrapper<T> getOrCreateValidationWrapper(net.minecraft.core.Holder<T> h, net.minecraft.util.context.ContextKeySet k) throws com.mojang.brigadier.exceptions.CommandSyntaxException {
                return net.minecraft.commands.arguments.ValidationWrapper.Provider.IMMEDIATE.getOrCreate(h, k);
            }
        };
        Field prf = ParseBox.Result.class.getDeclaredField("parseResults");
        prf.setAccessible(true);
        var src = new CommandSourceStack(CommandSource.NULL, Vec3.ZERO, Vec2.ZERO, null, PermissionSet.ALL_PERMISSIONS,
            Component.literal("Server"), null);
        PrintStream out = new PrintStream(new BufferedOutputStream(System.out, 1 << 16), false, "UTF-8");
        if (a.length > 1 && a[1].equals("types")) {
            // every argument node: path <TAB> argument type class (+ numeric bounds); used to build the corpus
            walk(d.getRoot(), "/", out);
            out.flush();
            return;
        }
        for (String line : Files.readAllLines(Path.of(a[0]))) {
            if (line.isEmpty()) { out.println("<empty>"); continue; }
            try {
                com.mojang.brigadier.StringReader r = new com.mojang.brigadier.StringReader(line);
                @SuppressWarnings("unchecked")
                ParseResults<ParseContext> pr = (ParseResults<ParseContext>) prf.get(box.parse(line, pctx));
                List<String> nodes = new ArrayList<>();
                for (CommandContextBuilder<ParseContext> b = pr.getContext(); b != null; b = b.getChild())
                    for (var pn : b.getNodes()) nodes.add(name(pn.getNode()));
                List<String> errs = new ArrayList<>();
                for (var en : pr.getExceptions().entrySet())
                    errs.add(name(en.getKey()) + "@" + en.getValue().getCursor() + ":" + key(en.getValue()));
                Collections.sort(errs);
                out.println(String.join("/", nodes) + "|" + pr.getReader().getRemainingLength() + "|" + String.join(";", errs));
            } catch (Throwable t) {
                out.println("<throw " + t.getClass().getSimpleName() + ">");
            }
        }
        out.flush();
    }
}
