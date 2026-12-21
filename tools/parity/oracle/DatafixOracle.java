import com.mojang.datafixers.DSL;
import com.mojang.serialization.Dynamic;
import net.minecraft.SharedConstants;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.NbtOps;
import net.minecraft.nbt.Tag;
import net.minecraft.nbt.TagParser;
import net.minecraft.server.Bootstrap;
import net.minecraft.util.datafix.DataFixers;
import net.minecraft.util.datafix.fixes.References;

import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.io.PrintStream;
import java.nio.charset.StandardCharsets;

/**
 * Vanilla's DataFixer chain as an oracle. One input line = `TYPE<TAB>fromDataVersion<TAB>SNBT`
 * (TYPE = a field of `References`, e.g. ITEM_STACK, ENTITY, CHUNK); one output line = the SNBT vanilla produces
 * for the current version, or `ERROR message`.
 */
public class DatafixOracle {
    public static void main(String[] args) throws Exception {
        // the game logs to stdout: keep the real one for the results and send the log to stderr
        PrintStream out = new PrintStream(new java.io.FileOutputStream(java.io.FileDescriptor.out), false, StandardCharsets.UTF_8);
        System.setOut(System.err);
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        int current = SharedConstants.getCurrentVersion().dataVersion().version();
        BufferedReader in = new BufferedReader(new InputStreamReader(System.in, StandardCharsets.UTF_8));
        for (String line = in.readLine(); line != null; line = in.readLine()) {
            if (line.isEmpty()) continue;
            String[] parts = line.split("\t", 3);
            try {
                DSL.TypeReference type = (DSL.TypeReference) References.class.getField(parts[0]).get(null);
                CompoundTag tag = TagParser.parseCompoundFully(parts[2]);
                Dynamic<Tag> fixed = DataFixers.getDataFixer()
                        .update(type, new Dynamic<>(NbtOps.INSTANCE, (Tag) tag), Integer.parseInt(parts[1]), current);
                out.println("OK " + fixed.getValue().toString().replace("\n", "\\n"));
            } catch (Throwable t) {
                out.println("ERROR " + String.valueOf(t).replace("\n", " "));
            }
        }
        out.flush();
    }
}
