import java.lang.reflect.Method;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import org.lunaris.dolby.headtrack.HeadMesh;

/** HeadMesh.java 黄金 fixture 生成器（确定性、无时间戳/随机数）。 */
public class gen_head_mesh_fixture {
    private static final List<String> LINES = new ArrayList<>();

    private static String clean(float v) {
        return Float.isNaN(v) ? "7fc00000" : String.format("%08x", Float.floatToIntBits(v));
    }

    private static String hex(byte[] b) {
        StringBuilder sb = new StringBuilder(b.length * 2);
        for (byte x : b) sb.append(String.format("%02x", x & 0xff));
        return sb.toString();
    }

    private static String fnv1a64(byte[] b, boolean reverse) {
        long h = 0xcbf29ce484222325L;
        for (int i = 0; i < b.length; i++) {
            int idx = reverse ? b.length - 1 - i : i;
            h ^= (b[idx] & 0xffL);
            h *= 0x100000001b3L;
        }
        return String.format("%016x", h);
    }

    private static String arrHash(byte[] b) {
        return b.length + "|" + fnv1a64(b, false) + "|" + fnv1a64(b, true);
    }

    private static byte[] leBytes(float[] a) {
        ByteBuffer bb = ByteBuffer.allocate(a.length * 4).order(ByteOrder.LITTLE_ENDIAN);
        for (float v : a) bb.putInt(Float.floatToIntBits(v));
        return bb.array();
    }

    private static byte[] leBytes(int[] a) {
        ByteBuffer bb = ByteBuffer.allocate(a.length * 4).order(ByteOrder.LITTLE_ENDIAN);
        for (int v : a) bb.putInt(v);
        return bb.array();
    }

    private static void emit(String method, String args, String expected) {
        LINES.add(method + "\t" + args + "\t" + expected);
    }

    private static Float parseF(String s) {
        if (s.equals("NaN")) return Float.NaN;
        if (s.equals("+Inf")) return Float.POSITIVE_INFINITY;
        if (s.equals("-Inf")) return Float.NEGATIVE_INFINITY;
        if (s.equals("-0.0")) return -0.0f;
        return Float.parseFloat(s);
    }

    private static String fargs(float... xs) {
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < xs.length; i++) {
            if (i > 0) sb.append(',');
            float v = xs[i];
            if (Float.isNaN(v)) sb.append("NaN");
            else if (v == Float.POSITIVE_INFINITY) sb.append("+Inf");
            else if (v == Float.NEGATIVE_INFINITY) sb.append("-Inf");
            else if (v == 0f && Float.floatToRawIntBits(v) < 0) sb.append("-0.0");
            else sb.append(Float.toString(v));
        }
        return sb.toString();
    }

    private static Object invokeStatic(String name, Class<?>[] types, Object[] args) throws Exception {
        Method m = HeadMesh.class.getDeclaredMethod(name, types);
        m.setAccessible(true);
        return m.invoke(null, args);
    }

    public static void main(String[] argv) throws Exception {
        Path out = Path.of(argv.length > 0 ? argv[0] : "crates/dolby_app/tests/data/head_mesh_golden.tsv");

        // 1) create() 全量数组 bit-strict SHA-256 + 计数 + 首尾 5 项抽样
        HeadMesh mesh = HeadMesh.create();
        emit("counts", "", mesh.vertexCount + "|" + mesh.triCount);
        emit("create_hash", "",
            arrHash(leBytes(mesh.pos)) + "|" + arrHash(leBytes(mesh.norm)) + "|"
            + arrHash(mesh.mat) + "|" + arrHash(leBytes(mesh.tri)));
        String[] labels = {"pos", "norm", "mat", "tri"};
        for (int a = 0; a < 4; a++) {
            String label = labels[a];
            StringBuilder first = new StringBuilder(), last = new StringBuilder();
            if (a < 2) {
                float[] src = a == 0 ? mesh.pos : mesh.norm;
                for (int i = 0; i < 5; i++) {
                    if (i > 0) { first.append(','); last.append(','); }
                    first.append(clean(src[i]));
                    last.append(clean(src[src.length - 5 + i]));
                }
            } else if (a == 2) {
                for (int i = 0; i < 5; i++) {
                    if (i > 0) { first.append(','); last.append(','); }
                    first.append(String.format("%02x", mesh.mat[i] & 0xff));
                    last.append(String.format("%02x", mesh.mat[mesh.mat.length - 5 + i] & 0xff));
                }
            } else {
                for (int i = 0; i < 5; i++) {
                    if (i > 0) { first.append(','); last.append(','); }
                    first.append(String.format("%08x", mesh.tri[i]));
                    last.append(String.format("%08x", mesh.tri[mesh.tri.length - 5 + i]));
                }
            }
            emit(label + "_first5", "", first.toString());
            emit(label + "_last5", "", last.toString());
        }

        // 2) sampleProfile：11 组（正常/边界/非法/极值/NaN/±0.0）
        float[] us = {-1f, -0.0f, 0f, 0.05f, 0.33333334f, 0.5f, 0.95f, 1f, 2f, Float.NaN, 1e30f};
        for (float u : us) {
            float[] r = (float[]) invokeStatic("sampleProfile", new Class<?>[]{float.class}, new Object[]{u});
            emit("sampleProfile", fargs(u), clean(r[0]) + "|" + clean(r[1]) + "|" + clean(r[2]) + "|" + clean(r[3]));
        }

        // 3) catmullRom：8 组（±0.0/NaN/Inf/极值/正常）
        float[][] cr = {
            {0f, 0.25f, 0.5f, 0.75f, 0f},
            {0f, 0.25f, 0.5f, 0.75f, 0.5f},
            {0f, 0.25f, 0.5f, 0.75f, 1f},
            {-0.0f, -0.0f, -0.0f, -0.0f, -0.0f},
            {Float.MAX_VALUE, -Float.MAX_VALUE, 0f, 1f, 0.5f},
            {0f, 1f, 2f, 3f, Float.NaN},
            {Float.NaN, 1f, 2f, 3f, 0.5f},
            {Float.POSITIVE_INFINITY, 1f, 2f, 3f, 0.5f},
        };
        for (float[] c : cr) {
            float r = (Float) invokeStatic("catmullRom",
                new Class<?>[]{float.class, float.class, float.class, float.class, float.class},
                new Object[]{c[0], c[1], c[2], c[3], c[4]});
            emit("catmullRom", fargs(c[0], c[1], c[2], c[3], c[4]), clean(r));
        }

        // 4) gauss：8 组
        float[][] g = {
            {0.48f, 0.48f, 0.15f}, {0f, 0.48f, 0.15f}, {1f, 0.48f, 0.15f},
            {-0.0f, 0f, 1f}, {0f, 0f, 0f}, {Float.NaN, 0f, 1f},
            {0f, 0f, Float.POSITIVE_INFINITY}, {Float.MAX_VALUE, 0f, Float.MAX_VALUE},
        };
        for (float[] c : g) {
            float r = (Float) invokeStatic("gauss",
                new Class<?>[]{float.class, float.class, float.class}, new Object[]{c[0], c[1], c[2]});
            emit("gauss", fargs(c[0], c[1], c[2]), clean(r));
        }

        // 5) smoothstep：8 组
        float[][] ss = {
            {-0.45f, 1f, -0.45f}, {-0.45f, 1f, 0.275f}, {-0.45f, 1f, 1f},
            {0.62f, 1f, 2f}, {1f, 1f, 1f}, {-0.0f, 1f, -0.0f},
            {0f, 1f, Float.NaN}, {0f, 1f, Float.NEGATIVE_INFINITY},
        };
        for (float[] c : ss) {
            float r = (Float) invokeStatic("smoothstep",
                new Class<?>[]{float.class, float.class, float.class}, new Object[]{c[0], c[1], c[2]});
            emit("smoothstep", fargs(c[0], c[1], c[2]), clean(r));
        }

        // 6) lerp：8 组
        float[][] lp = {
            {0.031f, 0.023f, 0f}, {0.031f, 0.023f, 0.5f}, {0.031f, 0.023f, 1f},
            {-0.0f, 0f, -0.0f}, {Float.NaN, 1f, 0.5f}, {0f, Float.NaN, 0.5f},
            {0f, 1f, Float.NaN}, {-Float.MAX_VALUE, Float.MAX_VALUE, 0.5f},
        };
        for (float[] c : lp) {
            float r = (Float) invokeStatic("lerp",
                new Class<?>[]{float.class, float.class, float.class}, new Object[]{c[0], c[1], c[2]});
            emit("lerp", fargs(c[0], c[1], c[2]), clean(r));
        }

        Files.createDirectories(out.getParent());
        LINES.add("");
        Files.write(out, LINES, StandardCharsets.UTF_8);
        System.out.println("WROTE " + out + " lines=" + LINES.size());
    }
}
