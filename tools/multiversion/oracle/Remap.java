import java.io.*;
import java.nio.file.*;
import java.util.*;
import java.util.zip.*;
import org.objectweb.asm.*;
import org.objectweb.asm.commons.*;

/**
 * Minimal ProGuard-mapping remapper: Remap <mappings.txt> <in.jar> <out.jar>. Turns an obfuscated Mojang server jar
 * into one with Mojang names so the wire oracle can address classes by name. Run via tools/multiversion/remap.py;
 * the output stays in ~/.cache/pumpkin-mv and is never committed.
 */
public class Remap {
    static final Map<String, String> classes = new HashMap<>();          // obf internal -> mojang internal
    static final Map<String, String> mojangToObf = new HashMap<>();      // mojang internal -> obf internal
    static final Map<String, String> fields = new HashMap<>();           // obfOwner.obfName -> mojang name
    static final Map<String, String> methods = new HashMap<>();          // obfOwner.obfName+obfDesc -> mojang name
    static final Map<String, String[]> supers = new HashMap<>();         // obf internal -> {super, ifaces...}

    static String obfType(String t) {
        int dims = 0;
        while (t.endsWith("[]")) { dims++; t = t.substring(0, t.length() - 2); }
        String d = switch (t) {
            case "int" -> "I"; case "long" -> "J"; case "boolean" -> "Z"; case "byte" -> "B"; case "char" -> "C";
            case "short" -> "S"; case "float" -> "F"; case "double" -> "D"; case "void" -> "V";
            default -> {
                String in = t.replace('.', '/');
                yield "L" + mojangToObf.getOrDefault(in, in) + ";";
            }
        };
        return "[".repeat(dims) + d;
    }

    public static void main(String[] a) throws Exception {
        List<String> lines = Files.readAllLines(Path.of(a[0]));
        // pass 1: classes
        for (String l : lines) {
            if (l.startsWith("#") || l.startsWith(" ") || l.isBlank()) continue;
            String[] p = l.substring(0, l.length() - 1).split(" -> ");
            String moj = p[0].replace('.', '/'), obf = p[1].replace('.', '/');
            classes.put(obf, moj);
            mojangToObf.put(moj, obf);
        }
        String cur = null;
        for (String l : lines) {
            if (l.startsWith("#") || l.isBlank()) continue;
            if (!l.startsWith(" ")) { cur = l.substring(0, l.length() - 1).split(" -> ")[1].replace('.', '/'); continue; }
            String[] p = l.trim().split(" -> ");
            String obfName = p[1];
            String left = p[0];
            if (left.contains("(")) {
                // [start:end:]type name(args)[:orig:orig]
                String[] parts = left.split(":");
                int i = 0;
                while (i < parts.length && parts[i].matches("\\d+")) i++;
                String sig = parts[i];
                int sp = sig.indexOf(' ');
                String ret = sig.substring(0, sp);
                String nameArgs = sig.substring(sp + 1);
                int lp = nameArgs.indexOf('(');
                String name = nameArgs.substring(0, lp);
                String args = nameArgs.substring(lp + 1, nameArgs.indexOf(')'));
                StringBuilder d = new StringBuilder("(");
                if (!args.isEmpty()) for (String t : args.split(",")) d.append(obfType(t));
                d.append(")").append(obfType(ret));
                methods.put(cur + "." + obfName + d, name);
            } else {
                String[] tn = left.split(" ");
                fields.put(cur + "." + obfName, tn[1]);
            }
        }
        // hierarchy
        try (ZipFile z = new ZipFile(a[1])) {
            for (var e : Collections.list(z.entries())) {
                if (!e.getName().endsWith(".class")) continue;
                ClassReader r = new ClassReader(z.getInputStream(e));
                String[] ifs = r.getInterfaces();
                String[] all = new String[ifs.length + 1];
                all[0] = r.getSuperName();
                System.arraycopy(ifs, 0, all, 1, ifs.length);
                supers.put(r.getClassName(), all);
            }
        }
        Remapper rm = new Remapper() {
            public String map(String n) { return classes.getOrDefault(n, n); }
            public String mapFieldName(String owner, String name, String desc) {
                String r = findField(owner, name, new HashSet<>());
                return r != null ? r : name;
            }
            public String mapMethodName(String owner, String name, String desc) {
                if (name.startsWith("<")) return name;
                String r = findMethod(owner, name + desc, new HashSet<>());
                return r != null ? r : name;
            }
            String findField(String o, String n, Set<String> seen) {
                if (o == null || !seen.add(o)) return null;
                String r = fields.get(o + "." + n);
                if (r != null) return r;
                for (String s : supers.getOrDefault(o, new String[0])) { r = findField(s, n, seen); if (r != null) return r; }
                return null;
            }
            String findMethod(String o, String nd, Set<String> seen) {
                if (o == null || !seen.add(o)) return null;
                String r = methods.get(o + "." + nd);
                if (r != null) return r;
                for (String s : supers.getOrDefault(o, new String[0])) { r = findMethod(s, nd, seen); if (r != null) return r; }
                return null;
            }
        };
        try (ZipFile z = new ZipFile(a[1]);
             ZipOutputStream out = new ZipOutputStream(new BufferedOutputStream(new FileOutputStream(a[2])))) {
            for (var e : Collections.list(z.entries())) {
                String n = e.getName();
                if (n.endsWith(".SF") || n.endsWith(".RSA") || n.endsWith(".DSA")) continue;
                byte[] data = z.getInputStream(e).readAllBytes();
                if (n.endsWith(".class")) {
                    ClassReader r = new ClassReader(data);
                    ClassWriter w = new ClassWriter(0);
                    r.accept(new ClassRemapper(w, rm), 0);
                    data = w.toByteArray();
                    n = rm.map(r.getClassName()) + ".class";
                }
                out.putNextEntry(new ZipEntry(n));
                out.write(data);
                out.closeEntry();
            }
        }
    }
}
