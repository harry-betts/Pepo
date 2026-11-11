import java.io.*;
import java.nio.file.*;
import java.util.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.levelgen.structure.BoundingBox;
import net.minecraft.world.phys.AABB;
import net.minecraft.world.phys.Vec3;

/**
 * Geometry. Lines:
 *   bb_new <6 ints>                      bb_orient x y z ox oy oz sx sy sz <n|s|e|w|u|d>
 *   bb <6 ints> <op> args                ops: center spans inside x y z | intersects <6 ints> | intersects_xz x1 z1 x2 z2 |
 *                                             encaps <6 ints> | encaps_pos x y z | move dx dy dz | inflate n | inflate3 a b c
 *   ab <6 f64 bits> <op> args            ops: inflate3 | inflate | deflate | towards | move | minmax <6> | intersects <6> |
 *                                             contains x y z | dist x y z | clip <from 3> <to 3> | sizes | center
 * ints decimal, doubles as 0x%016x bits. Output: ints decimal, doubles bits.
 */
public class GeometryOracle {
    static double D(String s) { return Double.longBitsToDouble(Long.parseUnsignedLong(s.substring(2), 16)); }
    static String d(double v) { return String.format("0x%016x", Double.doubleToRawLongBits(v)); }
    static int I(String s) { return Integer.parseInt(s); }
    static String bb(BoundingBox b) { return b.minX() + " " + b.minY() + " " + b.minZ() + " " + b.maxX() + " " + b.maxY() + " " + b.maxZ(); }
    static String ab(AABB b) { return d(b.minX) + " " + d(b.minY) + " " + d(b.minZ) + " " + d(b.maxX) + " " + d(b.maxY) + " " + d(b.maxZ); }
    static String v(Vec3 p) { return d(p.x) + " " + d(p.y) + " " + d(p.z); }
    static Direction dir(String s) {
        return switch (s) { case "n" -> Direction.NORTH; case "s" -> Direction.SOUTH; case "e" -> Direction.EAST;
            case "w" -> Direction.WEST; case "u" -> Direction.UP; default -> Direction.DOWN; };
    }

    public static void main(String[] a) throws Exception {
        PrintStream realOut = System.out;
        System.setOut(System.err);
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        PrintStream out = new PrintStream(new BufferedOutputStream(realOut, 1 << 16), false, "UTF-8");
        for (String line : Files.readAllLines(Path.of(a[0]))) {
            if (line.isBlank()) continue;
            String[] t = line.split(" ");
            String r;
            try {
                switch (t[0]) {
                    case "bb_new" -> r = bb(new BoundingBox(I(t[1]), I(t[2]), I(t[3]), I(t[4]), I(t[5]), I(t[6])));
                    case "bb_orient" -> r = bb(BoundingBox.orientBox(I(t[1]), I(t[2]), I(t[3]), I(t[4]), I(t[5]), I(t[6]), I(t[7]), I(t[8]), I(t[9]), dir(t[10])));
                    case "bb" -> {
                        BoundingBox b = new BoundingBox(I(t[1]), I(t[2]), I(t[3]), I(t[4]), I(t[5]), I(t[6]));
                        switch (t[7]) {
                            case "center" -> { BlockPos c = b.getCenter(); r = c.getX() + " " + c.getY() + " " + c.getZ(); }
                            case "spans" -> r = b.getXSpan() + " " + b.getYSpan() + " " + b.getZSpan();
                            case "inside" -> r = String.valueOf(b.isInside(I(t[8]), I(t[9]), I(t[10])));
                            case "intersects" -> r = String.valueOf(b.intersects(new BoundingBox(I(t[8]), I(t[9]), I(t[10]), I(t[11]), I(t[12]), I(t[13]))));
                            case "intersects_xz" -> r = String.valueOf(b.intersects(I(t[8]), I(t[9]), I(t[10]), I(t[11])));
                            case "encaps" -> r = bb(new BoundingBox(I(t[1]), I(t[2]), I(t[3]), I(t[4]), I(t[5]), I(t[6])).encapsulate(new BoundingBox(I(t[8]), I(t[9]), I(t[10]), I(t[11]), I(t[12]), I(t[13]))));
                            case "encaps_pos" -> r = bb(b.encapsulate(new BlockPos(I(t[8]), I(t[9]), I(t[10]))));
                            case "move" -> r = bb(b.moved(I(t[8]), I(t[9]), I(t[10])));
                            case "inflate" -> r = bb(b.inflatedBy(I(t[8])));
                            case "inflate3" -> r = bb(b.inflatedBy(I(t[8]), I(t[9]), I(t[10])));
                            default -> throw new IllegalArgumentException(t[7]);
                        }
                    }
                    case "ab" -> {
                        AABB b = new AABB(D(t[1]), D(t[2]), D(t[3]), D(t[4]), D(t[5]), D(t[6]));
                        switch (t[7]) {
                            case "inflate3" -> r = ab(b.inflate(D(t[8]), D(t[9]), D(t[10])));
                            case "inflate" -> r = ab(b.inflate(D(t[8])));
                            case "deflate" -> r = ab(b.deflate(D(t[8])));
                            case "towards" -> r = ab(b.expandTowards(D(t[8]), D(t[9]), D(t[10])));
                            case "move" -> r = ab(b.move(D(t[8]), D(t[9]), D(t[10])));
                            case "minmax" -> r = ab(b.minmax(new AABB(D(t[8]), D(t[9]), D(t[10]), D(t[11]), D(t[12]), D(t[13]))));
                            case "intersects" -> r = String.valueOf(b.intersects(D(t[8]), D(t[9]), D(t[10]), D(t[11]), D(t[12]), D(t[13])));
                            case "contains" -> r = String.valueOf(b.contains(D(t[8]), D(t[9]), D(t[10])));
                            case "dist" -> r = d(b.distanceToSqr(new Vec3(D(t[8]), D(t[9]), D(t[10]))));
                            case "sizes" -> r = d(b.getXsize()) + " " + d(b.getYsize()) + " " + d(b.getZsize()) + " " + d(b.getSize());
                            case "center" -> r = v(b.getCenter());
                            case "clip" -> {
                                Optional<Vec3> h = b.clip(new Vec3(D(t[8]), D(t[9]), D(t[10])), new Vec3(D(t[11]), D(t[12]), D(t[13])));
                                r = h.isPresent() ? v(h.get()) : "none";
                            }
                            case "cliphit" -> r = b.clip(new Vec3(D(t[8]), D(t[9]), D(t[10])), new Vec3(D(t[11]), D(t[12]), D(t[13]))).isPresent() ? "hit" : "none";
                            default -> throw new IllegalArgumentException(t[7]);
                        }
                    }
                    default -> throw new IllegalArgumentException(t[0]);
                }
            } catch (RuntimeException e) {
                r = "ERR";
            }
            out.println(r);
        }
        out.flush();
    }
}
