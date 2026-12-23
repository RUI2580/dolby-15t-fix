package org.lunaris.dolby.headtrack;

import java.io.PrintWriter;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Random;

/**
 * 生成 AxisCalibration 的 Java 黄金 fixture（TSV：method \t args \t expected）。
 * 用法：java org.lunaris.dolby.headtrack.gen_axis_calibration_fixture <out.tsv>
 * 纯 Java 标准库 + AxisCalibration/QuatMath 源码，不依赖 Android。
 */
public final class gen_axis_calibration_fixture {
    private static final List<String> LINES = new ArrayList<>();

    private static String f(float v) {
        if (Float.isNaN(v)) return "7fc00000";
        return String.format("%08x", Float.floatToIntBits(v));
    }

    private static String d(double v) {
        if (Double.isNaN(v)) return "7ff8000000000000";
        return String.format("%016x", Double.doubleToLongBits(v));
    }

    private static float fb(String hex) {
        return Float.intBitsToFloat((int) Long.parseLong(hex, 16));
    }

    private static double db(String hex) {
        return Double.longBitsToDouble(Long.parseUnsignedLong(hex, 16));
    }

    private static void emit(String method, String args, String expected) {
        LINES.add(method + "\t" + args + "\t" + expected);
    }

    private static String resOut(AxisCalibration.Result r) {
        if (r == null) return "null";
        StringBuilder sb = new StringBuilder();
        sb.append(r.error);
        float[] q = r.qCal;
        sb.append(',').append(f(q != null && q.length > 0 ? q[0] : 0f));
        sb.append(',').append(f(q != null && q.length > 1 ? q[1] : 0f));
        sb.append(',').append(f(q != null && q.length > 2 ? q[2] : 0f));
        sb.append(',').append(f(q != null && q.length > 3 ? q[3] : 0f));
        sb.append(',').append(f(r.correctionDeg));
        sb.append(',').append(f(r.orthoDeg));
        sb.append(',').append(f(r.residualDeg));
        sb.append(',').append(f(r.yawSpanDeg));
        sb.append(',').append(f(r.pitchSpanDeg));
        sb.append(',').append(f(r.rollSpanDeg));
        return sb.toString();
    }

    private static String sessSummary(AxisCalibration.Session s) {
        AxisCalibration.Result r = s.getResult();
        return s.getStage() + "," + (s.isRunning() ? 1 : 0) + "," + (s.canAdvanceManually() ? 1 : 0)
                + "," + f(s.getStepPeakDeg()) + "," + f(s.getStepTargetDeg()) + ","
                + f(s.getStepProgress()) + "," + (r == null ? "null" : "res:" + resOut(r));
    }

    // ------------------------------------------------------------------ consts
    private static void genConsts() {
        String e = AxisCalibration.ERR_OK + "," + AxisCalibration.ERR_YAW_TOO_SMALL + ","
                + AxisCalibration.ERR_PITCH_TOO_SMALL + "," + AxisCalibration.ERR_ROLL_TOO_SMALL + ","
                + AxisCalibration.ERR_YAW_NOISY + "," + AxisCalibration.ERR_PITCH_NOISY + ","
                + AxisCalibration.ERR_ROLL_NOISY + "," + AxisCalibration.ERR_NOT_ORTHOGONAL + ","
                + AxisCalibration.ERR_HANDEDNESS;
        e += ";" + f(AxisCalibration.TARGET_YAW_DEG) + "," + f(AxisCalibration.TARGET_PITCH_DEG) + ","
                + f(AxisCalibration.TARGET_ROLL_DEG);
        e += ";" + f(AxisCalibration.MIN_YAW_DEG) + "," + f(AxisCalibration.MIN_PITCH_DEG) + ","
                + f(AxisCalibration.MIN_ROLL_DEG);
        e += ";" + AxisCalibration.Session.STAGE_IDLE + "," + AxisCalibration.Session.STAGE_YAW_POS + ","
                + AxisCalibration.Session.STAGE_YAW_NEG + "," + AxisCalibration.Session.STAGE_RETURN_1 + ","
                + AxisCalibration.Session.STAGE_PITCH_POS + "," + AxisCalibration.Session.STAGE_PITCH_NEG + ","
                + AxisCalibration.Session.STAGE_RETURN_2 + "," + AxisCalibration.Session.STAGE_ROLL_POS + ","
                + AxisCalibration.Session.STAGE_ROLL_NEG + "," + AxisCalibration.Session.STAGE_DONE + ","
                + AxisCalibration.Session.STAGE_ERROR;
        emit("consts", "", e);
    }

    // ------------------------------------------------------------------ jacobi
    private static void jacobiCase(double a00, double a01, double a02, double a11, double a12, double a22) {
        double[] vals = new double[3];
        double[] vecs = new double[9];
        AxisCalibration.jacobi3x3(a00, a01, a02, a11, a12, a22, vals, vecs);
        StringBuilder sb = new StringBuilder();
        sb.append(d(vals[0])).append(',').append(d(vals[1])).append(',').append(d(vals[2])).append(';');
        for (int i = 0; i < 9; i++) {
            if (i > 0) sb.append(',');
            sb.append(d(vecs[i]));
        }
        String args = d(a00) + "," + d(a01) + "," + d(a02) + "," + d(a11) + "," + d(a12) + "," + d(a22);
        emit("jacobi", args, sb.toString());
    }

    private static void genJacobi() {
        jacobiCase(3, 0, 0, 2, 0, 1);
        jacobiCase(0, 0, 0, 0, 0, 0);
        jacobiCase(2, 1, 0, 2, 0, 5);
        jacobiCase(4, 1, 2, 3, 0.5, 6);
        jacobiCase(-4, -1, 2, -3, 0.5, -6);
        jacobiCase(1e8, 1e7, -2e7, 3e8, 0.5e8, 6e8);
        jacobiCase(1e-8, 1e-9, -2e-9, 3e-8, 5e-10, 6e-8);
        jacobiCase(1, 1e-13, 0, 2, 0, 3);
        jacobiCase(1, 1, 1, 1, 1, 1);
        jacobiCase(5, 4, 3, 4, 2, 1);
        Random rnd = new Random(20261224L);
        for (int k = 0; k < 30; k++) {
            double s = (k % 3 == 0) ? 0.001 : (k % 3 == 1) ? 1.0 : 1000.0;
            double a00 = (rnd.nextInt(60001) - 30000) / 10000.0 * s;
            double a11 = (rnd.nextInt(60001) - 30000) / 10000.0 * s;
            double a22 = (rnd.nextInt(60001) - 30000) / 10000.0 * s;
            double a01 = (rnd.nextInt(60001) - 30000) / 10000.0 * s;
            double a02 = (rnd.nextInt(60001) - 30000) / 10000.0 * s;
            double a12 = (rnd.nextInt(60001) - 30000) / 10000.0 * s;
            jacobiCase(a00, a01, a02, a11, a12, a22);
        }
    }

    // ------------------------------------------------------------------ accumulators
    private static String op(String kind, float vx, float vy, float vz) {
        return kind + "," + f(vx) + "," + f(vy) + "," + f(vz);
    }

    private static String p(float vx, float vy, float vz) {
        return op("p", vx, vy, vz);
    }

    private static String n(float vx, float vy, float vz) {
        return op("n", vx, vy, vz);
    }

    private static String rad(float deg) {
        return "" + (float) Math.toRadians(deg);
    }

    private static float radF(float deg) {
        return (float) Math.toRadians(deg);
    }

    /** 构造沿 axis 的正/负半程 ops；axis 为期望的“正半程方向”。 */
    private static String perfectOps(float[] axis, float[] posDegs, float[] negDegs, boolean lock) {
        StringBuilder sb = new StringBuilder();
        for (float deg : posDegs) {
            float r = radF(deg);
            if (sb.length() > 0) sb.append(';');
            sb.append(p(axis[0] * r, axis[1] * r, axis[2] * r));
        }
        if (lock) sb.append(";lock");
        for (float deg : negDegs) {
            float r = radF(deg);
            sb.append(';').append(n(-axis[0] * r, -axis[1] * r, -axis[2] * r));
        }
        return sb.toString();
    }

    private static float[] perp(float[] axis) {
        // 取与 axis 最不平行的坐标轴做叉积
        float ax = Math.abs(axis[0]), ay = Math.abs(axis[1]), az = Math.abs(axis[2]);
        float[] ref = (ax <= ay && ax <= az) ? new float[] {1, 0, 0}
                : (ay <= az) ? new float[] {0, 1, 0} : new float[] {0, 0, 1};
        float[] u = {axis[1] * ref[2] - axis[2] * ref[1], axis[2] * ref[0] - axis[0] * ref[2],
                axis[0] * ref[1] - axis[1] * ref[0]};
        float len = (float) Math.sqrt(u[0] * u[0] + u[1] * u[1] + u[2] * u[2]);
        u[0] /= len; u[1] /= len; u[2] /= len;
        return u;
    }

    private static String noisyOps(float[] axis, float amp, boolean lock) {
        float[] u = perp(axis);
        float[] v = {axis[1] * u[2] - axis[2] * u[1], axis[2] * u[0] - axis[0] * u[2],
                axis[0] * u[1] - axis[1] * u[0]};
        float[] degs = {6, 12, 18, 24, 28};
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < degs.length; i++) {
            float r = radF(degs[i]);
            float sgn = (i % 2 == 0) ? 1f : -1f;
            float w = (i % 3 - 1) * 0.5f;
            float vx = axis[0] * r * 0.55f + u[0] * r * amp * sgn + v[0] * r * amp * w;
            float vy = axis[1] * r * 0.55f + u[1] * r * amp * sgn + v[1] * r * amp * w;
            float vz = axis[2] * r * 0.55f + u[2] * r * amp * sgn + v[2] * r * amp * w;
            if (sb.length() > 0) sb.append(';');
            sb.append(p(vx, vy, vz));
        }
        if (lock) sb.append(";lock");
        for (int i = 0; i < degs.length; i++) {
            float r = radF(degs[i]);
            float sgn = (i % 2 == 0) ? -1f : 1f;
            float w = ((i + 1) % 3 - 1) * 0.5f;
            float vx = -axis[0] * r * 0.55f + u[0] * r * amp * sgn + v[0] * r * amp * w;
            float vy = -axis[1] * r * 0.55f + u[1] * r * amp * sgn + v[1] * r * amp * w;
            float vz = -axis[2] * r * 0.55f + u[2] * r * amp * sgn + v[2] * r * amp * w;
            sb.append(';').append(n(vx, vy, vz));
        }
        return sb.toString();
    }

    private static void accCase(String ops) {
        AxisCalibration.AxisAccumulator acc = new AxisCalibration.AxisAccumulator();
        StringBuilder out = new StringBuilder();
        for (String tok : ops.split(";")) {
            if (tok.isEmpty()) continue;
            String[] p = tok.split(",");
            String item;
            switch (p[0]) {
                case "p":
                    acc.addRotVec(fb(p[1]), fb(p[2]), fb(p[3]), false);
                    continue;
                case "n":
                    acc.addRotVec(fb(p[1]), fb(p[2]), fb(p[3]), true);
                    continue;
                case "lock":
                    item = acc.lockFirstDirection() ? "1" : "0";
                    break;
                case "fit": {
                    float[] axis = new float[3];
                    float lin = acc.fitAxis(axis);
                    item = f(lin) + "," + f(axis[0]) + "," + f(axis[1]) + "," + f(axis[2]);
                    break;
                }
                case "state":
                default:
                    item = "state:" + acc.getSampleCount() + "," + acc.getPosCount() + "," + acc.getNegCount()
                            + "," + f(acc.getPosPeakDeg()) + "," + f(acc.getNegPeakDeg()) + ","
                            + f(acc.getSpanDeg()) + "," + f(acc.getCurAngleDeg());
                    break;
            }
            if (out.length() > 0) out.append('|');
            out.append(item);
        }
        emit("acc", ops, out.toString());
    }

    private static void genAcc() {
        float[] y = {0, 1, 0};
        float[] negY = {0, -1, 0};
        // 1) 全部小于 4.5°：n=0，不能锁定
        accCase(p(0, radF(0.5f), 0) + ";" + p(0, radF(4.4f), 0) + ";" + p(0, radF(2.0f), 0)
                + ";lock;state;fit");
        // 2) 精确单轴：正半程 -> lock -> fit -> 负半程 -> state -> fit
        accCase(perfectOps(y, new float[] {5, 10, 15, 20, 26, 30}, new float[] {5, 10, 15, 20, 26, 30}, true)
                + ";state;fit;state;fit");
        // 3) 负半程在 lock 之前：投影为 0，negN=0
        accCase(p(0, radF(10), 0) + ";" + p(0, radF(20), 0) + ";" + n(0, radF(-10), 0) + ";" + n(0, radF(-20), 0)
                + ";state;fit;lock;state;fit");
        // 4) lock 时样本不足
        accCase(p(0, radF(10), 0) + ";lock;state;fit");
        // 5) 带噪声的双向
        accCase(noisyOps(y, 1.0f, true) + ";state;fit");
        accCase(noisyOps(y, 0.35f, true) + ";state;fit");
        accCase(noisyOps(y, 2.0f, true) + ";state;fit");
        // 6) 零向量与 4.5° 边界
        accCase(p(0, 0, 0) + ";" + p(0, radF(4.49f), 0) + ";" + p(0, radF(4.5f), 0) + ";state;lock;state;fit");
        accCase(p(0, radF(4.5001f), 0) + ";" + p(0, radF(9), 0) + ";" + p(0, radF(9), 0) + ";state;lock;fit");
        // 7) 大角度与反向轴
        accCase(perfectOps(negY, new float[] {20, 60, 120, 170}, new float[] {20, 60, 120, 170}, true)
                + ";state;fit;state;fit");
        // 8) 正半程 x/z 主导，负半程沿 -axis
        accCase(perfectOps(new float[] {1, 0, 0}, new float[] {5, 15, 25}, new float[] {5, 15, 25}, true)
                + ";state;fit;state;fit");
        // 9) 负半程方向与 firstDir 垂直（投影 0）
        accCase(p(0, radF(10), 0) + ";" + p(0, radF(20), 0) + ";lock;" + n(radF(-15), 0, 0) + ";" + n(radF(-25), 0, 0)
                + ";state;fit");
        // 10) 负半程部分正向投影（混合符号）
        accCase(perfectOps(y, new float[] {6, 12, 20}, new float[] {5, 15, 25}, true)
                + ";n," + f(radF(10)) + ",0,0;state;fit");
        // 11) 单侧样本数恰好 2 与线性度边界
        accCase(perfectOps(new float[] {0, 1, 0}, new float[] {6, 28}, new float[] {6, 28}, true) + ";state;fit;state;fit");
        // 12) 负半程含 -0.0 与 +0.0
        accCase(p(0, radF(10), 0) + ";" + p(0, radF(20), 0) + ";lock;" + n(-0.0f, -radF(0.0f), -0.0f) + ";"
                + n(0.0f, -radF(16), 0.0f) + ";state;fit");
    }

    // ------------------------------------------------------------------ solve
    private static void solveCase(String yawOps, String pitchOps, String rollOps) {
        AxisCalibration.AxisAccumulator yaw = new AxisCalibration.AxisAccumulator();
        AxisCalibration.AxisAccumulator pitch = new AxisCalibration.AxisAccumulator();
        AxisCalibration.AxisAccumulator roll = new AxisCalibration.AxisAccumulator();
        replay(yaw, yawOps);
        replay(pitch, pitchOps);
        replay(roll, rollOps);
        AxisCalibration.Result r = AxisCalibration.solve(yaw, pitch, roll);
        emit("solve", yawOps + "||" + pitchOps + "||" + rollOps, resOut(r));
    }

    private static void replay(AxisCalibration.AxisAccumulator acc, String ops) {
        for (String tok : ops.split(";")) {
            if (tok.isEmpty()) continue;
            String[] p = tok.split(",");
            if (p[0].equals("p")) acc.addRotVec(fb(p[1]), fb(p[2]), fb(p[3]), false);
            else if (p[0].equals("n")) acc.addRotVec(fb(p[1]), fb(p[2]), fb(p[3]), true);
            else if (p[0].equals("lock")) acc.lockFirstDirection();
        }
    }

    private static final float[] FULL = {5, 10, 15, 20, 26, 30};

    private static String perf(float[] axis) {
        return perfectOps(axis, FULL, FULL, true);
    }

    private static void genSolve() {
        float[] yawAxis = {0, 1, 0};
        float[] pitchAxis = {-1, 0, 0};
        float[] rollAxis = {0, 0, 1};
        // 完美正交：单位四元数
        solveCase(perf(yawAxis), perf(pitchAxis), perf(rollAxis));
        // 轻微倾斜：非零修正角
        solveCase(perf(new float[] {0.06f, 1f, 0.03f}), perf(new float[] {-1f, 0.04f, -0.02f}),
                perf(new float[] {0.02f, -0.05f, 1f}));
        solveCase(perf(new float[] {0.15f, 1f, 0.1f}), perf(new float[] {-1f, 0.12f, 0.05f}),
                perf(new float[] {0.08f, -0.1f, 1f}));
        // 带噪声但仍在 0.80 线性度以上
        solveCase(perf(yawAxis), perf(pitchAxis), perf(rollAxis));
        // 各轴 TOO_SMALL
        float[] smallY = {5, 7, 10};
        float[] smallP = {5, 8, 10};
        float[] smallR = {4, 6, 8};
        solveCase(perfectOps(yawAxis, smallY, smallY, true), perf(pitchAxis), perf(rollAxis));
        solveCase(perf(yawAxis), perfectOps(pitchAxis, smallP, smallP, true), perf(rollAxis));
        solveCase(perf(yawAxis), perf(pitchAxis), perfectOps(rollAxis, smallR, smallR, true));
        // 峰值达标但正半程样本数 < 2
        solveCase(perfectOps(yawAxis, new float[] {30}, FULL, true), perf(pitchAxis), perf(rollAxis));
        solveCase(perf(yawAxis), perfectOps(pitchAxis, new float[] {30}, FULL, true), perf(rollAxis));
        solveCase(perf(yawAxis), perf(pitchAxis), perfectOps(rollAxis, new float[] {30}, FULL, true));
        // 各轴 NOISY
        solveCase(noisyOps(yawAxis, 1.0f, true), perf(pitchAxis), perf(rollAxis));
        solveCase(perf(yawAxis), noisyOps(pitchAxis, 1.0f, true), perf(rollAxis));
        solveCase(perf(yawAxis), perf(pitchAxis), noisyOps(rollAxis, 1.0f, true));
        // 噪声大小谱：观察线性度跨阈值
        for (float amp : new float[] {0.1f, 0.3f, 0.5f, 0.7f, 0.9f, 1.5f}) {
            solveCase(noisyOps(yawAxis, amp, true), perf(pitchAxis), perf(rollAxis));
        }
        // 非正交：俯仰轴与偏航轴同向
        solveCase(perf(yawAxis), perf(new float[] {0, 1, 0}), perf(rollAxis));
        solveCase(perf(yawAxis), perf(new float[] {0, -1, 0}), perf(rollAxis));
        solveCase(perf(yawAxis), perf(pitchAxis), perf(new float[] {0, 1, 0}));
        solveCase(perf(new float[] {0, 1, 0}), perf(new float[] {-0.3f, 0.2f, 0}), perf(rollAxis));
        // 左手系
        solveCase(perf(yawAxis), perf(pitchAxis), perf(new float[] {0, 0, -1}));
        solveCase(perf(yawAxis), perf(new float[] {-1, 0, 0.4f}), perf(rollAxis));
        // 倾斜跨 60/120 边界附近
        solveCase(perf(yawAxis), perf(new float[] {-1f, 0, 0.6f}), perf(rollAxis));
        solveCase(perf(yawAxis), perf(new float[] {-1f, 0, 0.3f}), perf(rollAxis));
        // 空累积器
        solveCase("", perf(pitchAxis), perf(rollAxis));
        solveCase(perf(yawAxis), "", perf(rollAxis));
        solveCase(perf(yawAxis), perf(pitchAxis), "");
    }

    // ------------------------------------------------------------------ encode / decode
    private static void encodeCase(int error, float[] q, int qlen, float ortho, float residual) {
        float[] arr = new float[Math.max(qlen, 4)];
        for (int i = 0; i < qlen && i < 4; i++) arr[i] = q[i];
        AxisCalibration.Result r = new AxisCalibration.Result(error, arr, 0f, ortho, residual, 0f, 0f, 0f);
        String args = error + "," + qlen + "," + f(q[0]) + "," + f(q[1]) + "," + f(q[2]) + "," + f(q[3]) + ","
                + f(ortho) + "," + f(residual);
        emit("encode", args, AxisCalibration.encode(r));
    }

    private static void genEncode() {
        emit("encode", "NULL", AxisCalibration.encode(null));
        float[] unit = {1f, 0f, 0f, 0f};
        encodeCase(AxisCalibration.ERR_HANDEDNESS, unit, 4, 90f, 0f);
        encodeCase(AxisCalibration.ERR_OK, unit, 3, 90f, 0f);
        encodeCase(AxisCalibration.ERR_OK, unit, 0, 90f, 0f);
        encodeCase(AxisCalibration.ERR_OK, new float[] {0.5f, 0.5f, 0.5f, 0.5f}, 4, 90.125f, 0.125f);
        encodeCase(AxisCalibration.ERR_OK, new float[] {0.0078125f, -0.0078125f, 0.125f, -0.125f}, 4, 0.375f, 2.5f);
        encodeCase(AxisCalibration.ERR_OK, new float[] {0f, -0f, 1f, -1f}, 4, 90.005f, 0.015f);
        encodeCase(AxisCalibration.ERR_OK, new float[] {1.0049999f, 0.025f, 0.035f, 0.045f}, 4, 0.005f, 0.995f);
        encodeCase(AxisCalibration.ERR_OK, new float[] {123456.789f, 1e20f, -1e20f, Float.MAX_VALUE}, 4,
                Float.MAX_VALUE, Float.MIN_VALUE);
        encodeCase(AxisCalibration.ERR_OK, new float[] {Float.MIN_VALUE, -Float.MIN_VALUE, 1e-40f, -1e-40f}, 4,
                -0f, -0.0f);
        encodeCase(AxisCalibration.ERR_OK, new float[] {Float.NaN, Float.POSITIVE_INFINITY, Float.NEGATIVE_INFINITY, 0f},
                4, Float.NaN, Float.POSITIVE_INFINITY);
        encodeCase(AxisCalibration.ERR_OK, new float[] {1e-8f, -1e-8f, 999999.94f, 0.99999994f}, 4, -123.456f, 0.0049999999f);
        encodeCase(AxisCalibration.ERR_OK, new float[] {0.9999999f, 0.0000001f, -0.0000001f, 0.5f}, 4, 59.995f, 119.995f);
    }

    private static void decodeCase(String raw) {
        AxisCalibration.Result r = AxisCalibration.decode(raw);
        emit("decode", raw, r == null ? "null" : resOut(r));
    }

    private static void genDecode() {
        decodeCase("1,0,0,0");
        decodeCase("0.70710677,0.70710677,0,0,90.5");
        decodeCase("0.5,0.5,0.5,0.5,90.0,1.25");
        decodeCase("0.5,0.5,0.5,0.5,90.0,1.25,extra,fields");
        decodeCase(" 1 , 0 , 0 , 0 ");
        decodeCase("\u00011,0,0,0\u0002");
        decodeCase("1,0,0,0,");
        decodeCase("1,0,0,0,,");
        decodeCase("1,0,0,0,90.0,");
        decodeCase("1,0,0,0,90.0,1.0,NaN");
        decodeCase("1.0,0,0,0,90,1,extra");
        decodeCase("");
        decodeCase("   ");
        decodeCase(",");
        decodeCase("1,0,0");
        decodeCase("1,0,0,0,");
        decodeCase("NaN,0,0,0");
        decodeCase("Infinity,0,0,0");
        decodeCase("-Infinity,0,0,0");
        decodeCase("0,0,0,0");
        decodeCase("0.5,0.5,0,0");
        decodeCase("0.49999997,0.5,0,0");
        decodeCase("0.50000006,0.5,0,0");
        decodeCase("0.8660254,0.8660254,0,0");
        decodeCase("0.86602545,0.86602545,0,0");
        decodeCase("0.8660253,0.8660253,0,0");
        decodeCase("0.5,0.5,0.5,0.5,NaN,Infinity");
        decodeCase("0.5,0.5,0.5,0.5,-Infinity,-Infinity");
        decodeCase("0.5,0.5,0.5,0.5,abc,1.0");
        decodeCase("0.5,0.5,0.5,0.5,90.0,abc");
        decodeCase("0.5,0.5,0.5,0.5, ,1.0");
        decodeCase("0x1p-1,0x1.8p0,0,0");
        decodeCase("0x1.000002p0,0,0,0,0x1.6p6,0x1.4p0");
        decodeCase("0X1.8P+1,0,0,0");
        decodeCase("0x1.8p1,0,0,0");
        decodeCase("1.0f,0d,0F,0D,90.0f,1.0");
        decodeCase("1.0e0,0,0,0");
        decodeCase("1E0,0,0,0");
        decodeCase("+1,0,0,0");
        decodeCase("+1.0,+0.0,-0.0,0");
        decodeCase("-1,0,0,0");
        decodeCase("1e40,0,0,0");
        decodeCase("1e-50,0,0,0");
        decodeCase("1.0garbage,0,0,0");
        decodeCase("1.0,0,0,0.0,90.5,1.25");
        decodeCase("0.6,0.8,0,0,90,0");
        decodeCase("0.6,0.8,0.0,0.0,90,0");
        decodeCase("0.3,0.4,0.5,0.5,89.995,0.005");
        decodeCase("1.0000001,0,0,0");
        decodeCase("0.99999994,0,0,0");
    }

    // ------------------------------------------------------------------ session
    private static String qEvent(long t, float[] q) {
        return "q," + t + "," + f(q[0]) + "," + f(q[1]) + "," + f(q[2]) + "," + f(q[3]);
    }

    private static float[] qAxis(float ax, float ay, float az, float deg) {
        float[] q = new float[4];
        float r = radF(deg);
        QuatMath.fromAxisAngleVec(ax * r, ay * r, az * r, q);
        return q;
    }

    private static final float[] IDENT = {1f, 0f, 0f, 0f};

    private static String runSession(String events) {
        AxisCalibration.Session s = new AxisCalibration.Session();
        StringBuilder out = new StringBuilder();
        for (String ev : events.split(";")) {
            if (ev.isEmpty()) continue;
            String[] p = ev.split(",");
            String item;
            switch (p[0]) {
                case "s":
                    s.start(Long.parseLong(p[1]));
                    item = "s:" + sessSummary(s);
                    break;
                case "c":
                    s.cancel();
                    item = "c:" + sessSummary(s);
                    break;
                case "a": {
                    boolean r = s.advanceManually(Long.parseLong(p[1]));
                    item = "aret:" + (r ? 1 : 0) + ":" + sessSummary(s);
                    break;
                }
                case "q": {
                    float[] q = {fb(p[2]), fb(p[3]), fb(p[4]), fb(p[5])};
                    boolean r = s.onSample(q, Long.parseLong(p[1]));
                    item = "qret:" + (r ? 1 : 0) + ":" + sessSummary(s);
                    break;
                }
                default:
                    throw new IllegalArgumentException("bad event " + ev);
            }
            if (out.length() > 0) out.append('|');
            out.append(item);
        }
        return out.toString();
    }

    private static void sessionCase(String events) {
        emit("session", events, runSession(events));
    }

    private static void genSession() {
        // A) 全自动成功路径：偏航 +Y / 俯仰 -X / 滚转 +Z，含 settle、jump guard、hold 边界、return 自动推进、DONE
        List<String> a = new ArrayList<>();
        a.add("s,1000");
        a.add(qEvent(1100, IDENT)); // settle 内，忽略
        a.add(qEvent(1300, IDENT)); // base
        long t = 1400;
        for (float d : new float[] {8, 16, 24, 27, 30}) { a.add(qEvent(t, qAxis(0, 1, 0, d))); t += 100; }
        a.add(qEvent(1900, qAxis(0, 1, 0, 30))); // 27 达到目标于 1700，hold 200ms -> YAW_NEG
        t = 2000;
        for (float d : new float[] {8, 16, 24, 27}) { a.add(qEvent(t, qAxis(0, -1, 0, d))); t += 100; }
        a.add(qEvent(2400, qAxis(0, -1, 0, 27)));
        a.add(qEvent(2500, qAxis(0, -1, 0, 27))); // hold -> RETURN_1
        a.add(qEvent(2600, IDENT)); // stillRef
        a.add(qEvent(2700, IDENT));
        a.add(qEvent(2800, IDENT));
        a.add(qEvent(2900, IDENT));
        a.add(qEvent(3000, IDENT)); // 400ms >= 380 -> PITCH_POS(reset base)
        a.add(qEvent(3100, IDENT)); // 新 base
        a.add(qEvent(3200, qAxis(0, 1, 0, 90))); // jump 90° > 28°，忽略
        a.add(qEvent(3300, IDENT)); // 从 90° 跳回，同样被忽略
        a.add(qEvent(3400, IDENT)); // 正常样本，delta 0
        a.add(qEvent(3500, qAxis(-1, 0, 0, 8)));
        a.add(qEvent(3600, qAxis(-1, 0, 0, 16)));
        a.add(qEvent(3700, qAxis(-1, 0, 0, 24))); // reached at 3700
        a.add(qEvent(3800, qAxis(-1, 0, 0, 26)));
        a.add(qEvent(3900, qAxis(-1, 0, 0, 30))); // hold 200ms -> PITCH_NEG
        a.add(qEvent(4000, qAxis(1, 0, 0, 8)));
        a.add(qEvent(4100, qAxis(1, 0, 0, 16)));
        a.add(qEvent(4200, qAxis(1, 0, 0, 24))); // reached
        a.add(qEvent(4300, qAxis(1, 0, 0, 26)));
        a.add(qEvent(4400, qAxis(1, 0, 0, 30))); // -> RETURN_2
        a.add(qEvent(4500, IDENT)); // stillRef
        a.add(qEvent(4600, IDENT));
        a.add(qEvent(4700, IDENT));
        a.add(qEvent(4800, IDENT));
        a.add(qEvent(4900, IDENT)); // 400ms -> ROLL_POS(reset base)
        a.add(qEvent(5000, IDENT)); // base
        a.add(qEvent(5100, qAxis(0, 0, 1, 6)));
        a.add(qEvent(5200, qAxis(0, 0, 1, 12)));
        a.add(qEvent(5300, qAxis(0, 0, 1, 17))); // reached (>=16)
        a.add(qEvent(5400, qAxis(0, 0, 1, 19)));
        a.add(qEvent(5500, qAxis(0, 0, 1, 21))); // -> ROLL_NEG
        a.add(qEvent(5600, qAxis(0, 0, -1, 6)));
        a.add(qEvent(5700, qAxis(0, 0, -1, 12)));
        a.add(qEvent(5800, qAxis(0, 0, -1, 17))); // reached
        a.add(qEvent(5900, qAxis(0, 0, -1, 19)));
        a.add(qEvent(6000, qAxis(0, 0, -1, 21))); // -> DONE
        a.add(qEvent(6100, IDENT)); // 已结束
        a.add("a,6200");
        a.add("c");
        sessionCase(String.join(";", a));

        // B) 手动推进路径（每半程仅到 MIN 阈值以上两个样本），含自动跳转后的手动推进
        List<String> b = new ArrayList<>();
        b.add("s,0");
        b.add("a,50"); // 不能推进
        b.add(qEvent(100, IDENT)); // settle 内
        b.add(qEvent(300, IDENT)); // base
        b.add("a,350"); // 仍不能推进
        b.add(qEvent(400, qAxis(0, 1, 0, 6)));
        b.add("a,450"); // 仅 1 个样本，不能推进
        b.add(qEvent(500, qAxis(0, 1, 0, 15)));
        b.add("a,600"); // -> YAW_NEG
        b.add(qEvent(700, qAxis(0, -1, 0, 6)));
        b.add(qEvent(800, qAxis(0, -1, 0, 15)));
        b.add("a,900"); // -> RETURN_1
        b.add("a,1000"); // -> PITCH_POS
        b.add(qEvent(1100, IDENT)); // base
        b.add(qEvent(1200, qAxis(-1, 0, 0, 6)));
        b.add(qEvent(1300, qAxis(-1, 0, 0, 13)));
        b.add("a,1400"); // -> PITCH_NEG
        b.add(qEvent(1500, qAxis(1, 0, 0, 6)));
        b.add(qEvent(1600, qAxis(1, 0, 0, 13)));
        b.add("a,1700"); // -> RETURN_2
        b.add("a,1800"); // -> ROLL_POS
        b.add(qEvent(1900, IDENT)); // base
        b.add(qEvent(2000, qAxis(0, 0, 1, 5)));
        b.add(qEvent(2100, qAxis(0, 0, 1, 11)));
        b.add("a,2200"); // -> ROLL_NEG
        b.add(qEvent(2300, qAxis(0, 0, -1, 5)));
        b.add(qEvent(2400, qAxis(0, 0, -1, 11)));
        b.add("a,2500"); // -> DONE
        b.add("a,2600"); // DONE 后不可推进
        sessionCase(String.join(";", b));

        // C) 中途取消
        List<String> c = new ArrayList<>();
        c.add("s,100");
        c.add(qEvent(400, IDENT));
        c.add(qEvent(500, qAxis(0, 1, 0, 15)));
        c.add(qEvent(600, qAxis(0, 1, 0, 27)));
        c.add("a,700"); // -> YAW_NEG
        c.add("c");
        c.add(qEvent(800, qAxis(0, 1, 0, 27)));
        c.add("a,900");
        sessionCase(String.join(";", c));

        // D) settle / jump guard / hold 边界
        List<String> d = new ArrayList<>();
        d.add("s,0");
        d.add(qEvent(100, IDENT));
        d.add(qEvent(259, IDENT)); // 259 < 260 忽略
        d.add(qEvent(260, IDENT)); // 恰好 260 -> base
        d.add(qEvent(270, qAxis(0, 1, 0, 10)));
        d.add(qEvent(280, qAxis(0, 1, 0, 20)));
        d.add(qEvent(290, qAxis(0, 1, 0, 27))); // reached at 290
        d.add(qEvent(300, qAxis(0, 1, 0, 30)));
        d.add(qEvent(489, qAxis(0, 1, 0, 30))); // 199 < 200
        d.add(qEvent(490, qAxis(0, 1, 0, 30))); // 恰好 200 -> YAW_NEG
        sessionCase(String.join(";", d));

        // E) 俯仰轴与偏航轴同向 -> 求解 ERR_NOT_ORTHOGONAL -> STAGE_ERROR
        List<String> e = new ArrayList<>();
        e.add("s,0");
        e.add(qEvent(300, IDENT));
        e.add(qEvent(400, qAxis(0, 1, 0, 6)));
        e.add(qEvent(500, qAxis(0, 1, 0, 15)));
        e.add("a,600"); // YAW_NEG
        e.add(qEvent(700, qAxis(0, -1, 0, 6)));
        e.add(qEvent(800, qAxis(0, -1, 0, 15)));
        e.add("a,900"); // RETURN_1
        e.add("a,1000"); // PITCH_POS
        e.add(qEvent(1100, IDENT));
        e.add(qEvent(1200, qAxis(0, -1, 0, 6))); // 俯仰也绕 -Y
        e.add(qEvent(1300, qAxis(0, -1, 0, 13)));
        e.add("a,1400"); // PITCH_NEG
        e.add(qEvent(1500, qAxis(0, 1, 0, 6)));
        e.add(qEvent(1600, qAxis(0, 1, 0, 13)));
        e.add("a,1700"); // RETURN_2
        e.add("a,1800"); // ROLL_POS
        e.add(qEvent(1900, IDENT));
        e.add(qEvent(2000, qAxis(0, 0, 1, 5)));
        e.add(qEvent(2100, qAxis(0, 0, 1, 11)));
        e.add("a,2200"); // ROLL_NEG
        e.add(qEvent(2300, qAxis(0, 0, -1, 5)));
        e.add(qEvent(2400, qAxis(0, 0, -1, 11)));
        e.add("a,2500"); // finish -> STAGE_ERROR
        sessionCase(String.join(";", e));

        // F) 滚转轴取反（左手系）-> ERR_HANDEDNESS
        List<String> fseq = new ArrayList<>();
        fseq.add("s,0");
        fseq.add(qEvent(300, IDENT));
        fseq.add(qEvent(400, qAxis(0, 1, 0, 6)));
        fseq.add(qEvent(500, qAxis(0, 1, 0, 15)));
        fseq.add("a,600");
        fseq.add(qEvent(700, qAxis(0, -1, 0, 6)));
        fseq.add(qEvent(800, qAxis(0, -1, 0, 15)));
        fseq.add("a,900");
        fseq.add("a,1000");
        fseq.add(qEvent(1100, IDENT));
        fseq.add(qEvent(1200, qAxis(-1, 0, 0, 6)));
        fseq.add(qEvent(1300, qAxis(-1, 0, 0, 13)));
        fseq.add("a,1400");
        fseq.add(qEvent(1500, qAxis(1, 0, 0, 6)));
        fseq.add(qEvent(1600, qAxis(1, 0, 0, 13)));
        fseq.add("a,1700");
        fseq.add("a,1800");
        fseq.add(qEvent(1900, IDENT));
        fseq.add(qEvent(2000, qAxis(0, 0, -1, 5))); // 滚转正向朝 -Z
        fseq.add(qEvent(2100, qAxis(0, 0, -1, 11)));
        fseq.add("a,2200");
        fseq.add(qEvent(2300, qAxis(0, 0, 1, 5)));
        fseq.add(qEvent(2400, qAxis(0, 0, 1, 11)));
        fseq.add("a,2500"); // finish -> ERR_HANDEDNESS
        sessionCase(String.join(";", fseq));

        // G) 空闲状态直接喂样本 / 取消后 / 重复 start
        List<String> g = new ArrayList<>();
        g.add(qEvent(10, IDENT));
        g.add("a,20");
        g.add("c");
        g.add("s,100");
        g.add("s,200"); // 重复 start 重新进入 YAW_POS
        g.add(qEvent(300, qAxis(0, 1, 0, 20))); // settle 内
        g.add(qEvent(470, IDENT)); // 270ms 已过 settle -> base
        g.add(qEvent(480, qAxis(0, 1, 0, 10)));
        g.add(qEvent(490, qAxis(0, 1, 0, 20)));
        sessionCase(String.join(";", g));

        // H) RETURN_2 远离起点/端位但静止 1000ms 的自动推进分支
        List<String> h = new ArrayList<>();
        h.add("s,0");
        h.add(qEvent(300, IDENT));
        h.add(qEvent(400, qAxis(0, 1, 0, 6)));
        h.add(qEvent(500, qAxis(0, 1, 0, 15)));
        h.add("a,600"); // YAW_NEG
        h.add(qEvent(700, qAxis(0, -1, 0, 6)));
        h.add(qEvent(800, qAxis(0, -1, 0, 15)));
        h.add("a,900"); // RETURN_1
        h.add("a,1000"); // PITCH_POS
        h.add(qEvent(1100, IDENT));
        h.add(qEvent(1200, qAxis(-1, 0, 0, 6)));
        h.add(qEvent(1300, qAxis(-1, 0, 0, 13)));
        h.add("a,1400"); // PITCH_NEG
        h.add(qEvent(1500, qAxis(1, 0, 0, 6)));
        h.add(qEvent(1600, qAxis(1, 0, 0, 13)));
        h.add("a,1700"); // RETURN_2, qStepEnd = qPrev(+X,13°)
        float[] hold = qAxis(1, 0, 0, 25); // 距 qPrev 12° <=28°；距 qBase 25° >11°；距 qStepEnd 12° >=9°
        for (long tt = 1800; tt <= 2800; tt += 100) h.add(qEvent(tt, hold));
        sessionCase(String.join(";", h));
    }

    public static void main(String[] args) throws Exception {
        if (args.length != 1) {
            System.err.println("usage: gen_axis_calibration_fixture <out.tsv>");
            System.exit(2);
        }
        genConsts();
        genJacobi();
        genAcc();
        genSolve();
        genEncode();
        genDecode();
        genSession();
        Path out = Path.of(args[0]);
        Files.write(out, (String.join("\n", LINES) + "\n").getBytes(StandardCharsets.UTF_8));
        // 生成摘要到 stderr 便于人工核对覆盖
        int jac = 0, acc = 0, solve = 0, enc = 0, dec = 0, ses = 0;
        for (String line : LINES) {
            if (line.startsWith("jacobi\t")) jac++;
            else if (line.startsWith("acc\t")) acc++;
            else if (line.startsWith("solve\t")) solve++;
            else if (line.startsWith("encode\t")) enc++;
            else if (line.startsWith("decode\t")) dec++;
            else if (line.startsWith("session\t")) ses++;
        }
        System.err.println("lines=" + LINES.size() + " jacobi=" + jac + " acc=" + acc + " solve=" + solve
                + " encode=" + enc + " decode=" + dec + " session=" + ses);
    }
}
