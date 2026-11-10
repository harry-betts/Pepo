import java.io.*;
import java.nio.file.*;
import net.minecraft.util.Mth;

/** Mth helpers. Line: "<op> args" (f32/f64 args as 0x hex bits, ints decimal). Prints result as hex bits / decimal. */
public class MthOracle {
    static float F(String s) { return Float.intBitsToFloat((int) Long.parseLong(s.substring(2), 16)); }
    static double D(String s) { return Double.longBitsToDouble(Long.parseUnsignedLong(s.substring(2), 16)); }
    static int I(String s) { return Integer.parseInt(s); }
    static String f(float v) { return String.format("0x%08x", Float.floatToIntBits(v)); }
    static String d(double v) { return String.format("0x%016x", Double.doubleToLongBits(v)); }

    public static void main(String[] a) throws Exception {
        PrintStream out = new PrintStream(new BufferedOutputStream(System.out, 1 << 16), false, "UTF-8");
        for (String line : Files.readAllLines(Path.of(a[0]))) {
            if (line.isBlank()) continue;
            String[] t = line.split(" ");
            String r;
            switch (t[0]) {
                case "sin" -> r = f(Mth.sin((double) F(t[1])));
                case "cos" -> r = f(Mth.cos((double) F(t[1])));
                case "atan2" -> r = d(Mth.atan2(D(t[1]), D(t[2])));
                case "wrapDegF" -> r = f(Mth.wrapDegrees(F(t[1])));
                case "wrapDegD" -> r = d(Mth.wrapDegrees(D(t[1])));
                case "wrapDegI" -> r = "" + Mth.wrapDegrees(I(t[1]));
                case "packDegrees" -> r = "" + (Mth.packDegrees(F(t[1])) & 0xff);
                case "wrapDeg90" -> r = f(Mth.wrapDegrees90(F(t[1])));
                case "degDiff" -> r = f(Mth.degreesDifference(F(t[1]), F(t[2])));
                case "degDiffAbs" -> r = f(Mth.degreesDifferenceAbs(F(t[1]), F(t[2])));
                case "rotateIfNecessary" -> r = f(Mth.rotateIfNecessary(F(t[1]), F(t[2]), F(t[3])));
                case "approach" -> r = f(Mth.approach(F(t[1]), F(t[2]), F(t[3])));
                case "approachDegrees" -> r = f(Mth.approachDegrees(F(t[1]), F(t[2]), F(t[3])));
                case "fastInvSqrt" -> r = d(Mth.fastInvSqrt(D(t[1])));
                case "fastInvCubeRoot" -> r = f(Mth.fastInvCubeRoot(F(t[1])));
                case "ceillog2" -> r = "" + Mth.ceillog2(I(t[1]));
                case "log2" -> r = "" + Mth.log2(I(t[1]));
                case "smallestPow2" -> r = "" + Mth.smallestEncompassingPowerOfTwo(I(t[1]));
                case "floorDiv" -> r = "" + Mth.floorDiv(I(t[1]), I(t[2]));
                case "positiveModulo" -> r = "" + Mth.positiveModulo(I(t[1]), I(t[2]));
                case "lerpD" -> r = d(Mth.lerp(D(t[1]), D(t[2]), D(t[3])));
                case "lerpF" -> r = f(Mth.lerp(F(t[1]), F(t[2]), F(t[3])));
                case "inverseLerpD" -> r = d(Mth.inverseLerp(D(t[1]), D(t[2]), D(t[3])));
                case "inverseLerpF" -> r = f(Mth.inverseLerp(F(t[1]), F(t[2]), F(t[3])));
                case "clampedLerpD" -> r = d(Mth.clampedLerp(D(t[1]), D(t[2]), D(t[3])));
                case "clampedLerpF" -> r = f(Mth.clampedLerp(F(t[1]), F(t[2]), F(t[3])));
                case "mapD" -> r = d(Mth.map(D(t[1]), D(t[2]), D(t[3]), D(t[4]), D(t[5])));
                case "mapF" -> r = f(Mth.map(F(t[1]), F(t[2]), F(t[3]), F(t[4]), F(t[5])));
                case "clampedMapD" -> r = d(Mth.clampedMap(D(t[1]), D(t[2]), D(t[3]), D(t[4]), D(t[5])));
                case "clampedMapF" -> r = f(Mth.clampedMap(F(t[1]), F(t[2]), F(t[3]), F(t[4]), F(t[5])));
                case "lerp2D" -> r = d(Mth.lerp2(D(t[1]), D(t[2]), D(t[3]), D(t[4]), D(t[5]), D(t[6])));
                case "lerp3D" -> r = d(Mth.lerp3(D(t[1]), D(t[2]), D(t[3]), D(t[4]), D(t[5]), D(t[6]), D(t[7]), D(t[8]), D(t[9]), D(t[10]), D(t[11])));
                case "catmullrom" -> r = f(Mth.catmullrom(F(t[1]), F(t[2]), F(t[3]), F(t[4]), F(t[5])));
                case "smoothstep" -> r = f(Mth.smoothstep(F(t[1])));
                case "smoothstepDeriv" -> r = f(Mth.smoothstepDerivative(F(t[1])));
                case "rotLerpF" -> r = f(Mth.rotLerp(F(t[1]), F(t[2]), F(t[3])));
                case "rotLerpD" -> r = d(Mth.rotLerp(D(t[1]), D(t[2]), D(t[3])));
                case "rotLerpRad" -> r = f(Mth.rotLerpRad(F(t[1]), F(t[2]), F(t[3])));
                case "triangleWave" -> r = f(Mth.triangleWave(F(t[1]), F(t[2])));
                case "positiveCeilDiv" -> r = "" + Mth.positiveCeilDiv(I(t[1]), I(t[2]));
                case "roundToward" -> r = "" + Mth.roundToward(I(t[1]), I(t[2]));
                case "quantize" -> r = "" + Mth.quantize(D(t[1]), I(t[2]));
                case "getSeed" -> r = "" + Mth.getSeed(I(t[1]), I(t[2]), I(t[3]));
                case "lengthSqD" -> r = d(Mth.lengthSquared(D(t[1]), D(t[2])));
                case "lengthD" -> r = d(Mth.length(D(t[1]), D(t[2])));
                case "lengthSq3D" -> r = d(Mth.lengthSquared(D(t[1]), D(t[2]), D(t[3])));
                case "length3D" -> r = d(Mth.length(D(t[1]), D(t[2]), D(t[3])));
                case "lengthSqF" -> r = f(Mth.lengthSquared(F(t[1]), F(t[2])));
                case "lengthF" -> r = f(Mth.length(F(t[1]), F(t[2])));
                case "lengthSq3F" -> r = f(Mth.lengthSquared(F(t[1]), F(t[2]), F(t[3])));
                case "length3F" -> r = f(Mth.length(F(t[1]), F(t[2]), F(t[3])));
                default -> throw new IllegalArgumentException(t[0]);
            }
            out.println(r);
        }
        out.flush();
    }
}
