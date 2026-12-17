import java.io.BufferedOutputStream;
import java.io.PrintStream;
import java.lang.reflect.Method;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.HexFormat;
import java.util.List;
import net.minecraft.commands.FunctionInstantiationException;
import net.minecraft.commands.functions.MacroFunction;
import net.minecraft.commands.functions.StringTemplate;
import net.minecraft.network.chat.Component;
import net.minecraft.network.chat.contents.TranslatableContents;
import net.minecraft.resources.Identifier;
import net.minecraft.nbt.NbtOps;
import net.minecraft.nbt.Tag;
import net.minecraft.nbt.TagParser;

public final class MacroFormatOracle {
    public static void main(String[] args) throws Exception {
        Method stringify = MacroFunction.class.getDeclaredMethod("stringify", Tag.class);
        stringify.setAccessible(true);
        PrintStream out = new PrintStream(new BufferedOutputStream(System.out, 1 << 16), false, "UTF-8");
        for (String line : Files.readAllLines(Path.of(args[0]))) {
            if (line.isEmpty()) continue;
            String[] fields = line.split("\\t", 3);
            String mode = fields[0];
            StringTemplate template = StringTemplate.fromString(fields[1].substring(1));
            if (mode.equals("none") || mode.equals("empty")) {
                java.lang.reflect.Constructor<?> ctor = MacroFunction.class.getDeclaredConstructor(net.minecraft.commands.functions.CommandParser.Provider.class, Identifier.class, List.class, List.class);
                ctor.setAccessible(true);
                MacroFunction<?> function = (MacroFunction<?>) ctor.newInstance(null, Identifier.withDefaultNamespace("parity"), List.of(), template.variables());
                try {
                    function.instantiate(mode.equals("none") ? null : new net.minecraft.nbt.CompoundTag());
                    out.println("NO_ERROR");
                } catch (FunctionInstantiationException error) {
                    TranslatableContents contents = (TranslatableContents) error.messageComponent().getContents();
                    ArrayList<String> rendered = new ArrayList<>();
                    for (Object argument : contents.getArgs()) {
                        rendered.add(argument instanceof Component component ? component.getString() : argument.toString());
                    }
                    out.println("ERR\t" + contents.getKey() + "\t" + String.join("\t", rendered));
                }
                continue;
            }
            Tag value = TagParser.create(NbtOps.INSTANCE).parseFully(fields[2]);
            ArrayList<String> values = new ArrayList<>();
            for (String variable : template.variables()) {
                if (!variable.equals("value")) throw new IllegalArgumentException(variable);
                values.add((String) stringify.invoke(null, value));
            }
            String expanded = template.substitute(values);
            out.println(HexFormat.of().formatHex(expanded.getBytes(StandardCharsets.UTF_8)));
        }
        out.flush();
    }
}
