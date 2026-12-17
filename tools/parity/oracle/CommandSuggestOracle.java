import java.util.stream.Stream;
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

    static void set(Object o, String field, Object v) throws Exception {
        Class<?> k = o.getClass(); java.lang.reflect.Field f = null;
        while (f == null) { try { f = k.getDeclaredField(field); } catch (NoSuchFieldException e) { k = k.getSuperclass(); } }
        f.setAccessible(true);
        f.set(o, v);
    }

    public static void main(String[] a) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        if (System.getenv("CS_TRACE") == null) org.apache.logging.log4j.core.config.Configurator.setRootLevel(org.apache.logging.log4j.Level.OFF);   // server loaders log to stdout, which carries the results
        var lookup = GameFixtures.bindComponents();
        SuggestServer server = GameFixtures.alloc(SuggestServer.class);
        {   // registry access of a vanilla server: static + world + dimension registries from the jar data pack
            var rm = new net.minecraft.server.packs.resources.MultiPackResourceManager(net.minecraft.server.packs.PackType.SERVER_DATA,
                List.<net.minecraft.server.packs.PackResources>of(net.minecraft.server.packs.repository.ServerPacksSource.createVanillaPackSource().fullResources()));
            var layers = net.minecraft.server.RegistryLayer.createRegistryAccess();
            java.util.concurrent.Executor ex = Runnable::run;
            var pending = net.minecraft.tags.TagLoader.loadTagsForExistingRegistries(rm, layers.getLayer(net.minecraft.server.RegistryLayer.STATIC));
            var lookups = net.minecraft.tags.TagLoader.buildUpdatedLookups(layers.getAccessForLoading(net.minecraft.server.RegistryLayer.WORLD), pending);
            var world = net.minecraft.resources.RegistryDataLoader.load(rm, lookups, net.minecraft.resources.RegistryDataLoader.WORLD_REGISTRIES, ex).join();
            layers = layers.replaceFrom(net.minecraft.server.RegistryLayer.WORLD, world);
            var l2 = net.minecraft.tags.TagLoader.buildUpdatedLookups(layers.getAccessForLoading(net.minecraft.server.RegistryLayer.DIMENSIONS), pending);
            var dims = net.minecraft.resources.RegistryDataLoader.load(rm, l2, net.minecraft.resources.RegistryDataLoader.DIMENSION_REGISTRIES, ex).join();
            layers = layers.replaceFrom(net.minecraft.server.RegistryLayer.DIMENSIONS, dims);
            var loaded = net.minecraft.server.ReloadableServerRegistries.reload(layers, pending, rm, ex).join();   // loot tables, predicates, item modifiers
            layers = loaded.layers();
            for (var pt : pending) pt.apply();
            server.registryAccess = layers.compositeAccess();
            server.reloadable = new net.minecraft.server.ReloadableServerRegistries.Holder(loaded.lookupWithUpdatedTags());
            server.advancements = new net.minecraft.server.ServerAdvancementManager(loaded.lookupWithUpdatedTags());
            server.commandStorage = new net.minecraft.world.level.storage.CommandStorage(new net.minecraft.world.level.storage.SavedDataStorage(
                Files.createTempDirectory("suggest-data"), net.minecraft.util.datafix.DataFixers.getDataFixer(), loaded.lookupWithUpdatedTags()));
        }
        // the data pack registries (with their tags) of a running server back the argument types, as in the dedicated server
        var ctx = CommandBuildContext.simple(FeatureFlags.REGISTRY.allFlags());
        CommandDispatcher<CommandSourceStack> d = new CommandDispatcher<>();
        Commands.registerVanillaCommands(d, Commands.CommandSelection.DEDICATED, ctx);
        SuggestionBox box = SuggestionBox.fromFullTree(d);
        {   // the rest of a fresh dedicated server: empty player/ban/op/whitelist lists, no stopwatches, no timers, no functions
            java.io.File dir = Files.createTempDirectory("suggest-server").toFile();
            net.minecraft.server.players.PlayerList pl = GameFixtures.alloc(SuggestPlayerList.class);
            set(pl, "players", new ArrayList<>());
            set(pl, "bans", new net.minecraft.server.players.UserBanList(new java.io.File(dir, "banned-players.json"), null));
            set(pl, "ipBans", new net.minecraft.server.players.IpBanList(new java.io.File(dir, "banned-ips.json"), null));
            set(pl, "ops", new net.minecraft.server.players.ServerOpList(new java.io.File(dir, "ops.json"), null));
            set(pl, "whitelist", new net.minecraft.server.players.UserWhiteList(new java.io.File(dir, "whitelist.json"), null));
            server.playerList = pl;
            server.packs = net.minecraft.server.packs.repository.ServerPacksSource.createPackRepository(Files.createTempDirectory("suggest-packs"), new net.minecraft.world.level.validation.DirectoryValidator(p -> false));
            server.packs.reload();
            server.packs.setSelected(List.of("vanilla"));
            server.stopwatches = GameFixtures.alloc(net.minecraft.world.Stopwatches.class);
            set(server.stopwatches, "stopwatches", new HashMap<>());
            server.randomSequences = new net.minecraft.world.RandomSequences();
            server.scheduled = new net.minecraft.world.level.timers.TimerQueue<>();
            var lib = new net.minecraft.server.ServerFunctionLibrary(PermissionSet.ALL_PERMISSIONS, server.reloadable.lookup(), FeatureFlags.REGISTRY.allFlags(), ParseBox.fromFullTree(d));
            server.functions = new net.minecraft.server.ServerFunctionManager(server, lib);
            server.levelKeys = new LinkedHashSet<>(List.of(net.minecraft.world.level.Level.OVERWORLD, net.minecraft.world.level.Level.NETHER, net.minecraft.world.level.Level.END));
        }
        server.scoreboard = new net.minecraft.server.ServerScoreboard(server);
        server.bossEvents = new net.minecraft.server.bossevents.CustomBossEvents();
        SuggestLevel level = GameFixtures.alloc(SuggestLevel.class);
        level.dimensionType = server.registryAccess.lookupOrThrow(net.minecraft.core.registries.Registries.DIMENSION_TYPE).getOrThrow(net.minecraft.world.level.dimension.BuiltinDimensionTypes.OVERWORLD);
        final var srv = server;
        final var lookups = server.reloadable.lookup();
        var src = new net.minecraft.commands.suggestions.SuggestionContext() {
            public PermissionSet permissions() { return PermissionSet.ALL_PERMISSIONS; }
            public net.minecraft.world.flag.FeatureFlagSet enabledFeatures() { return FeatureFlags.REGISTRY.allFlags(); }
            public Collection<String> onlinePlayerNames() { return List.of(); }
            public Collection<String> allTeams() { return srv.getScoreboard().getTeamNames(); }
            public Stream<net.minecraft.resources.Identifier> availableSounds() { return net.minecraft.core.registries.BuiltInRegistries.SOUND_EVENT.stream().map(e -> e.location()); }
            public Stream<net.minecraft.resources.Identifier> availablePostEffects() { return Stream.empty(); }
            public net.minecraft.server.MinecraftServer server() { return srv; }
            public net.minecraft.world.level.Level level() { return level; }
            public Set<net.minecraft.resources.ResourceKey<net.minecraft.world.level.Level>> levels() { return srv.levelKeys(); }
            public net.minecraft.world.entity.Entity entity() { return null; }
            public Vec3 position() { return Vec3.ZERO; }
            public net.minecraft.core.HolderLookup.Provider holderLookups() { return lookups; }
            public java.util.concurrent.CompletableFuture<Suggestions> suggestObjectiveNames(com.mojang.brigadier.context.CommandContext<?> c, com.mojang.brigadier.suggestion.SuggestionsBuilder b) {
                return net.minecraft.commands.suggestions.SuggestionContext.suggest(srv.getScoreboard().getObjectiveNames(), b);
            }
            public java.util.concurrent.CompletableFuture<Suggestions> customSuggestion(com.mojang.brigadier.context.CommandContext<?> c) { return Suggestions.empty(); }
            public <E> java.util.concurrent.CompletableFuture<Suggestions> suggestRegistryElements(com.mojang.brigadier.context.CommandContext<?> c, net.minecraft.resources.ResourceKey<? extends net.minecraft.core.Registry<? extends E>> key, net.minecraft.commands.suggestions.SuggestionContext.ElementSuggestionType type, com.mojang.brigadier.suggestion.SuggestionsBuilder b, java.util.function.Predicate<E> p) {
                var reg = lookups.<E>lookup(key);
                if (reg.isEmpty()) return Suggestions.empty();
                suggestRegistryElements((net.minecraft.core.HolderLookup<E>) reg.get(), type, b, p);
                return b.buildFuture();
            }
        };
        PrintStream out = new PrintStream(new BufferedOutputStream(System.out, 1 << 16), false, "UTF-8");
        for (String line : Files.readAllLines(Path.of(a[0]))) {
            try {
                Suggestions s = box.parse(new com.mojang.brigadier.StringReader(line), src).computeSuggestions().get();
                List<String> t = new ArrayList<>();
                for (Suggestion x : s.getList()) t.add(x.getText().replace("\t", "\\t").replace("\n", "\\n"));
                String head = String.join("\t", t.subList(0, System.getenv("CS_FULL") != null ? t.size() : Math.min(12, t.size())));
                out.println(s.getRange().getStart() + "-" + s.getRange().getEnd() + "|" + t.size() + "|" + sha1(String.join("\n", t)) + "|" + head);
            } catch (Throwable t) {
                Throwable c = t; while (c.getCause() != null) c = c.getCause();
                out.println("<throw " + c.getClass().getSimpleName() + ">");
                if (System.getenv("CS_TRACE") != null) { StackTraceElement[] st = c.getStackTrace(); StringBuilder sb = new StringBuilder("   at"); for (int i = 0; i < Math.min(4, st.length); i++) sb.append(' ').append(st[i].getClassName().replace("net.minecraft.", "")).append('.').append(st[i].getMethodName()); System.err.println(line + "\t" + c.getMessage() + sb); }
            }
        }
        out.flush();
    }
}
