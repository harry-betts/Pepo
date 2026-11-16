import java.io.*;
import java.util.*;
import net.minecraft.SharedConstants;
import net.minecraft.nbt.*;
import net.minecraft.resources.Identifier;
import net.minecraft.server.Bootstrap;
import net.minecraft.util.RandomSource;
import net.minecraft.world.RandomSequences;

/** Vanilla RandomSequences (the loot table / `/random` streams). Corpus line: "<worldSeed> <op> <op> ...", ops:
 *  `draw:<id>:<kind>` (kind l|i|z|f|d|g|b<bound>|r<min>_<max> (`Mth.randomBetweenInclusive`)), `reset:<id>`,
 *  `reseto:<id>:<salt>:<ws 0|1>:<sid 0|1>`, `clear` (prints the count), `defaults:<salt>:<ws>:<sid>`, `keys` (sorted ids),
 *  `save` (canonical SNBT of RandomSequences.CODEC), `load` (save + decode, continue with the decoded instance),
 *  `decode:<salt>:<ws 0|1|_>:<sid 0|1|_>:<id>=<lo>,<hi>;...` (CODEC.parse of that data compound, `_` = field absent,
 *  replaces the instance; prints ok|err). Output "<line>|<results space separated>". */
public class RandomSequencesOracle {
    static String canon(Tag t) {
        if (t instanceof CompoundTag c) {
            List<String> keys = new ArrayList<>(c.keySet());
            Collections.sort(keys);
            StringBuilder sb = new StringBuilder("{");
            for (int i = 0; i < keys.size(); i++) {
                if (i > 0) sb.append(',');
                sb.append(keys.get(i)).append(':').append(canon(c.get(keys.get(i))));
            }
            return sb.append('}').toString();
        }
        if (t instanceof LongArrayTag a) {
            StringBuilder sb = new StringBuilder("[L;");
            long[] v = a.getAsLongArray();
            for (int i = 0; i < v.length; i++) { if (i > 0) sb.append(','); sb.append(v[i]); }
            return sb.append(']').toString();
        }
        if (t instanceof ByteTag b) return b.byteValue() + "b";
        if (t instanceof IntTag i) return Integer.toString(i.intValue());
        if (t instanceof LongTag l) return l.longValue() + "L";
        if (t instanceof StringTag s) return "\"" + s.value() + "\"";
        if (t instanceof ListTag l) {
            StringBuilder sb = new StringBuilder("[");
            for (int i = 0; i < l.size(); i++) { if (i > 0) sb.append(','); sb.append(canon(l.get(i))); }
            return sb.append(']').toString();
        }
        return t.toString();
    }

    public static void main(String[] a) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        PrintStream out = new PrintStream(new BufferedOutputStream(System.out, 1 << 16), false, "UTF-8");
        for (String line : java.nio.file.Files.readAllLines(java.nio.file.Path.of(a[0]))) {
            if (line.isBlank()) continue;
            String[] p = line.trim().split(" ");
            long ws = Long.parseLong(p[0]);
            RandomSequences seqs = new RandomSequences();
            StringBuilder res = new StringBuilder();
            try {
                for (int k = 1; k < p.length; k++) {
                    String op = p[k];
                    String r;
                    if (op.startsWith("draw:")) {
                        int last = op.lastIndexOf(':');
                        String id = op.substring(5, last), kind = op.substring(last + 1);
                        RandomSource rs = seqs.get(Identifier.parse(id), ws);
                        r = switch (kind.charAt(0)) {
                            case 'l' -> Long.toString(rs.nextLong());
                            case 'i' -> Integer.toString(rs.nextInt());
                            case 'z' -> Boolean.toString(rs.nextBoolean());
                            case 'f' -> Integer.toHexString(Float.floatToRawIntBits(rs.nextFloat()));
                            case 'd' -> Long.toHexString(Double.doubleToRawLongBits(rs.nextDouble()));
                            case 'g' -> Long.toHexString(Double.doubleToRawLongBits(rs.nextGaussian()));
                            case 'b' -> Integer.toString(rs.nextInt(Integer.parseInt(kind.substring(1))));
                            case 'r' -> {
                                String[] mm = kind.substring(1).split("_");
                                yield Integer.toString(net.minecraft.util.Mth.randomBetweenInclusive(rs, Integer.parseInt(mm[0]), Integer.parseInt(mm[1])));
                            }
                            default -> throw new IllegalArgumentException(kind);
                        };
                    } else if (op.startsWith("reset:")) {
                        seqs.reset(Identifier.parse(op.substring(6)), ws);
                        r = "r";
                    } else if (op.startsWith("reseto:")) {
                        String[] q = op.substring(7).split(":");
                        int n = q.length;
                        String id = String.join(":", Arrays.copyOfRange(q, 0, n - 3));
                        seqs.reset(Identifier.parse(id), ws, Integer.parseInt(q[n - 3]), q[n - 2].equals("1"), q[n - 1].equals("1"));
                        r = "r";
                    } else if (op.equals("clear")) {
                        r = Integer.toString(seqs.clear());
                    } else if (op.startsWith("defaults:")) {
                        String[] q = op.substring(9).split(":");
                        seqs.setSeedDefaults(Integer.parseInt(q[0]), q[1].equals("1"), q[2].equals("1"));
                        r = "d";
                    } else if (op.equals("keys")) {
                        List<String> keys = new ArrayList<>();
                        seqs.forAllSequences((id, s) -> keys.add(id.toString()));
                        Collections.sort(keys);
                        r = "[" + String.join(",", keys) + "]";
                    } else if (op.equals("save")) {
                        r = canon(RandomSequences.CODEC.encodeStart(NbtOps.INSTANCE, seqs).getOrThrow());
                    } else if (op.equals("load")) {
                        Tag t = RandomSequences.CODEC.encodeStart(NbtOps.INSTANCE, seqs).getOrThrow();
                        seqs = RandomSequences.CODEC.parse(NbtOps.INSTANCE, t).getOrThrow();
                        r = "l";
                    } else if (op.startsWith("decode:")) {
                        String[] q = op.substring(7).split(":", 4);
                        CompoundTag t = new CompoundTag();
                        t.putInt("salt", Integer.parseInt(q[0]));
                        if (!q[1].equals("_")) t.putBoolean("include_world_seed", q[1].equals("1"));
                        if (!q[2].equals("_")) t.putBoolean("include_sequence_id", q[2].equals("1"));
                        CompoundTag sq = new CompoundTag();
                        if (!q[3].isEmpty()) for (String e : q[3].split(";")) {
                            String[] kv = e.split("=");
                            String[] lh = kv[1].split(",");
                            CompoundTag en = new CompoundTag();
                            en.putLongArray("source", new long[]{Long.parseLong(lh[0]), Long.parseLong(lh[1])});
                            sq.put(kv[0], en);
                        }
                        t.put("sequences", sq);
                        var parsed = RandomSequences.CODEC.parse(NbtOps.INSTANCE, t);
                        if (parsed.result().isPresent()) { seqs = parsed.result().get(); r = "ok"; } else r = "err";
                    } else throw new IllegalArgumentException(op);
                    if (res.length() > 0) res.append(' ');
                    res.append(r);
                }
                out.println(line.trim() + "|" + res);
            } catch (Throwable t) {
                out.println(line.trim() + "|ERR " + t.getClass().getSimpleName() + " " + String.valueOf(t.getMessage()).replace('\n', ' '));
            }
        }
        out.flush();
    }
}
