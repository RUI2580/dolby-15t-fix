import java.util.Arrays;
import java.util.Random;
import org.lunaris.dolby.headtrack.QuatMath;

/**
 * 生成 QuatMath.java 黄金 fixture（TSV：method \t 输入 f32 bits(8hex,逗号分隔) \t 输出 f32 bits）。
 * 编译：javac -d <dir> app/src/org/lunaris/dolby/headtrack/QuatMath.java tools/gen_quat_fixture.java
 * 运行：java -cp <dir> GenQuatFixture > crates/dolby_app/tests/data/quat_golden.tsv
 *
 * 所有浮点按 Float.floatToIntBits 输出（NaN 统一规范为 7fc00000），保留 -0.0 符号。
 * 输入数组与输出数组始终分离（Java 允许 out 与输入别名，Rust 借用检查器禁止同 &mut/&，
 * 故别名语义由 quat_math.rs 单元测试覆盖，对拍仅使用独立数组）。
 */
final class GenQuatFixture {
    private static final StringBuilder OUT = new StringBuilder();

    private static String bits(float v) {
        return String.format("%08x", Float.floatToIntBits(v));
    }

    private static String bits(float[] a) {
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < a.length; i++) {
            if (i > 0) sb.append(',');
            sb.append(bits(a[i]));
        }
        return sb.toString();
    }

    private static void emit(String method, String in, String out) {
        OUT.append(method).append('\t').append(in).append('\t').append(out).append('\n');
    }

    private static void emit(String method, String in, float ret) {
        emit(method, in, bits(ret));
    }

    private static void emit(String method, String in, float[] out) {
        emit(method, in, bits(out));
    }

    private static float[] f4(float a, float b, float c, float d) {
        return new float[] {a, b, c, d};
    }

    private static float[] f3(float a, float b, float c) {
        return new float[] {a, b, c};
    }

    private static float[] f9(float... v) {
        return v;
    }

    public static void main(String[] args) {
        Random rnd = new Random(20261223L);
        float[] special = {0f, -0f, 1f, -1f, 0.5f, -0.5f, 2f, 1e-7f, 1e-6f, 1e-5f,
                1e-12f, 1e12f, Float.MIN_VALUE, Float.MAX_VALUE, Float.POSITIVE_INFINITY,
                Float.NEGATIVE_INFINITY, Float.NaN};

        // 1) identity / normalize / conjugate：特殊值 + 随机
        for (int i = 0; i < 80; i++) {
            float[] q = (i < special.length)
                ? f4(special[i], 0f, 0f, 0f)
                : f4((float) (rnd.nextGaussian()), (float) (rnd.nextGaussian()),
                     (float) (rnd.nextGaussian()), (float) (rnd.nextGaussian()));
            float[] q1 = q.clone();
            QuatMath.identity(q1);
            emit("identity", bits(q), q1);

            float[] q2 = q.clone();
            QuatMath.normalize(q2);
            emit("normalize", bits(q), q2);

            float[] q3 = q.clone();
            QuatMath.conjugate(q, q3);
            emit("conjugate", bits(q), q3);
        }

        // 2) fromHeadTrackerVec / toHeadTrackerVec / fromAxisAngleVec / toAxisAngleVec
        for (int i = 0; i < 80; i++) {
            float a = (i < special.length) ? special[i] : (float) (rnd.nextGaussian() * 0.8);
            float b = (i < special.length) ? special[(i + 5) % special.length] : (float) (rnd.nextGaussian() * 0.8);
            float c = (i < special.length) ? special[(i + 11) % special.length] : (float) (rnd.nextGaussian() * 0.8);
            float[] v = f3(a, b, c);
            float[] q = new float[4];
            QuatMath.fromHeadTrackerVec(a, b, c, q);
            emit("fromHeadTrackerVec", bits(v), q);
            float[] vout = new float[3];
            QuatMath.toHeadTrackerVec(q, vout);
            emit("toHeadTrackerVec", bits(q), vout);

            float[] q2 = new float[4];
            QuatMath.fromAxisAngleVec(a, b, c, q2);
            emit("fromAxisAngleVec", bits(v), q2);
            float[] vout2 = new float[3];
            QuatMath.toAxisAngleVec(q2, vout2);
            emit("toAxisAngleVec", bits(q2), vout2);
        }
        // to*Vec 的输入侧特殊值（w<0、近零、NaN）
        for (int i = 0; i < special.length; i++) {
            float[] q = f4(special[i], special[(i + 3) % special.length],
                           special[(i + 7) % special.length], special[(i + 13) % special.length]);
            float[] v1 = new float[3], v2 = new float[3];
            QuatMath.toHeadTrackerVec(q, v1);
            QuatMath.toAxisAngleVec(q, v2);
            emit("toHeadTrackerVec", bits(q), v1);
            emit("toAxisAngleVec", bits(q), v2);
        }

        // 3) multiply / conjugateTransform / relative / slerp / angleBetween
        float[] fixedQ = f4(0.8f, 0.3f, -0.4f, 0.2f);
        QuatMath.normalize(fixedQ);
        for (int i = 0; i < 100; i++) {
            float[] a = (i == 0) ? f4(1f, 0f, 0f, 0f) : f4(
                (float) rnd.nextGaussian(), (float) rnd.nextGaussian(),
                (float) rnd.nextGaussian(), (float) rnd.nextGaussian());
            float[] b = (i == 0) ? f4(-1f, 0f, 0f, 0f) : f4(
                (float) rnd.nextGaussian(), (float) rnd.nextGaussian(),
                (float) rnd.nextGaussian(), (float) rnd.nextGaussian());
            float[] cal = (i % 2 == 0) ? fixedQ.clone() : a.clone();
            QuatMath.normalize(cal);
            String ab = bits(a) + ";" + bits(b);
            float[] mul = new float[4];
            QuatMath.multiply(a, b, mul);
            emit("multiply", ab, mul);

            float[] ct = new float[4];
            QuatMath.conjugateTransform(cal, b, ct);
            emit("conjugateTransform", bits(cal) + ";" + bits(b), ct);

            float[] rel = new float[4];
            QuatMath.relative(cal, b, rel);
            emit("relative", bits(cal) + ";" + bits(b), rel);

            emit("angleBetween", ab, QuatMath.angleBetween(a, b));

            float[] tvals = {0f, 0.25f, 0.5f, 0.75f, 1f, -0.5f, 1.5f, Float.NaN};
            float t = tvals[i % tvals.length];
            float[] sl = new float[4];
            QuatMath.slerp(a, b, t, sl);
            emit("slerp", ab + ";" + bits(t), sl);
        }

        // 4) fromEulerDeg / toEulerDeg
        for (int i = 0; i < 80; i++) {
            float yaw = (i < 8) ? new float[] {0f, 90f, -90f, 180f, -180f, 360f, Float.NaN, Float.POSITIVE_INFINITY}[i]
                                : (float) (rnd.nextGaussian() * 90);
            float pitch = (i < 8) ? new float[] {0f, 90f, -90f, 89.99f, -89.99f, 45f, Float.NaN, Float.NEGATIVE_INFINITY}[i]
                                  : (float) (rnd.nextGaussian() * 45);
            float roll = (i < 8) ? new float[] {0f, 30f, -30f, 180f, -180f, 45f, Float.NaN, 0f}[i]
                                 : (float) (rnd.nextGaussian() * 60);
            float[] q = new float[4];
            QuatMath.fromEulerDeg(yaw, pitch, roll, q);
            emit("fromEulerDeg", bits(f3(yaw, pitch, roll)), q);
            float[] e = new float[3];
            QuatMath.toEulerDeg(q, e);
            emit("toEulerDeg", bits(q), e);
        }

        // 5) toMatrix3 / fromMatrix3（覆盖 4 个分支 + 特殊值）
        for (int i = 0; i < 100; i++) {
            float[] q = (i < special.length)
                ? f4(special[i], special[(i + 2) % special.length], 0f, 0f)
                : f4((float) rnd.nextGaussian(), (float) rnd.nextGaussian(),
                     (float) rnd.nextGaussian(), (float) rnd.nextGaussian());
            QuatMath.normalize(q);
            float[] m = new float[9];
            QuatMath.toMatrix3(q, m);
            emit("toMatrix3", bits(q), m);
            float[] q2 = new float[4];
            QuatMath.fromMatrix3(m, q2);
            emit("fromMatrix3", bits(m), q2);
        }
        // 构造强制走 trace<=0 的四个分支的矩阵
        float[][] branchM = {
            f9(-0.5f, 0f, 0f, 0f, -0.5f, 0f, 0f, 0f, -0.5f),
            f9(0.9f, 0.1f, 0.2f, 0.1f, -0.7f, 0.3f, 0.2f, 0.3f, -0.6f),
            f9(-0.7f, 0.1f, 0.2f, 0.1f, 0.9f, 0.3f, 0.2f, 0.3f, -0.6f),
            f9(-0.7f, 0.1f, 0.2f, 0.1f, -0.6f, 0.3f, 0.2f, 0.3f, 0.9f),
            f9(1f, 0f, 0f, 0f, 1f, 0f, 0f, 0f, 1f),
            f9(0f, 0f, 0f, 0f, 0f, 0f, 0f, 0f, 0f),
        };
        for (float[] m : branchM) {
            float[] q = new float[4];
            QuatMath.fromMatrix3(m, q);
            emit("fromMatrix3", bits(m), q);
        }
        // toEulerDeg 近万向锁与特殊值
        for (int i = 0; i < 20; i++) {
            float[] q = f4(special[i % special.length], special[(i + 3) % special.length],
                           special[(i + 7) % special.length], special[(i + 13) % special.length]);
            QuatMath.normalize(q);
            float[] e = new float[3];
            QuatMath.toEulerDeg(q, e);
            emit("toEulerDeg", bits(q), e);
        }

        // 6) clamp
        for (float v : special) {
            for (float lo : new float[] {-1f, 0f, Float.NaN}) {
                for (float hi : new float[] {1f, 0f, Float.NaN}) {
                    emit("clamp", bits(f3(v, lo, hi)), QuatMath.clamp(v, lo, hi));
                }
            }
        }

        System.out.print(OUT);
    }
}
