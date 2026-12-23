package org.lunaris.dolby.headtrack;

import java.io.PrintStream;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.Base64;
import java.util.List;
import java.util.Random;

/**
 * 生成 ChannelLayout.java + SpatialStatus.java 黄金 fixture（TSV）。
 * 编译：javac -encoding UTF-8 -d <dir> app/src/org/lunaris/dolby/headtrack/{QuatMath,ChannelLayout,SpatialStatus}.java tools/gen_headtrack_logic_fixture.java
 * 运行：java -Dfile.encoding=UTF-8 -cp <dir> GenHeadtrackLogicFixture > crates/dolby_app/tests/data/headtrack_logic_golden.tsv
 *
 * TSV 三列：method \t 输入 \t 输出。
 * 浮点统一 Float.floatToIntBits（8位十六进制，保留 -0.0，NaN 为 7fc00000）。
 * 含非 ASCII 中文声道名的输出由 Java 以 UTF-8 原样写出。
 */
final class GenHeadtrackLogicFixture {
    private static final StringBuilder OUT = new StringBuilder();
    private static final long[] MASKS = {
        0L, 1L, 3L, 7L, 0x8L, 0x3fL, 0x63fL, 0x2d63fL,
        0x2d63fL | 0x1000L | 0x2000L | 0x4000L | 0x8000L | 0x10000L | 0x20000L,
        0x3fff_ffffL, (1L << 30) | 0x3fL, (1L << 31) | 0x7L,
        0x00001L | 0x00002L | 0x00008L | 0x20000L | 0x80000L,
        0x00001L | 0x00002L | 0x00004L | 0x00008L | 0x00010L | 0x00020L,
        0x00001L | 0x00002L | 0x00004L | 0x00008L | 0x00200L | 0x00400L,
        0x00001L | 0x00002L | 0x00008L | 0x01000L | 0x04000L | 0x08000L | 0x20000L,
        0x800008L, 0x00400L | 0x20000L | 0x40000L | 0x80000L,
    };

    private static String bits(float v) {
        return String.format("%08x", Float.floatToIntBits(v));
    }

    private static String hex(long v) {
        return String.format("%016x", v);
    }

    private static String b64(String s) {
        return Base64.getEncoder().encodeToString(s.getBytes(StandardCharsets.UTF_8));
    }

    private static void emit(String method, String in, String out) {
        OUT.append(method).append('\t').append(in).append('\t').append(out).append('\n');
    }

    private static String speakerLine(ChannelLayout.Speaker s) {
        return hex(s.bit) + "|" + s.code + "|" + s.zhName + "|" + s.enName + "|"
                + bits(s.azimuthDeg) + "|" + bits(s.elevationDeg) + "|" + s.tier + "|"
                + bits(s.ux) + "|" + bits(s.uy) + "|" + bits(s.uz) + "|" + s.active;
    }

    private static String speakers(List<ChannelLayout.Speaker> list) {
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < list.size(); i++) {
            if (i > 0) sb.append(';');
            sb.append(speakerLine(list.get(i)));
        }
        return sb.toString();
    }

    private static String speakers(ChannelLayout.Speaker[] list) {
        return speakers(Arrays.asList(list));
    }

    private static String statusLine(SpatialStatus s) {
        return s.spatialEnabled + "|" + s.headTrackingSupported + "|" + s.headTrackingEnabled
                + "|" + s.headTrackingActive + "|" + s.activeTracks + "|" + s.headSensorHandle
                + "|" + s.desiredMode + "|" + s.actualMode + "|" + s.autoRecenterWindowMs
                + "|" + bits(s.autoRecenterThresholdRad) + "|" + b64(s.lastRecenterEvent);
    }

    public static void main(String[] args) throws Exception {
        Random rnd = new Random(20261223L);
        long[] all = new long[MASKS.length + 300];
        System.arraycopy(MASKS, 0, all, 0, MASKS.length);
        for (int i = MASKS.length; i < all.length; i++) {
            all[i] = rnd.nextLong() & 0x3fff_ffffL;
        }

        // 1) ChannelLayout：fromMask / layoutLabel / tierCounts
        for (long mask : all) {
            String in = hex(mask);
            emit("fromMask", in, speakers(ChannelLayout.fromMask(mask)));
            emit("layoutLabel", in, ChannelLayout.layoutLabel(mask));
            int[] tc = ChannelLayout.tierCounts(mask);
            emit("tierCounts", in, tc[0] + "," + tc[1] + "," + tc[2]);
        }

        // 2) ChannelLayout：reference_7_1_4 + withActive + 角度/锁定
        ChannelLayout.Speaker[] ref = ChannelLayout.REFERENCE_7_1_4;
        emit("reference", "7.1.4", speakers(ref));
        emit("withActive", "false", speakers(java.util.Collections.singletonList(ref[0].withActive(false))));
        emit("withActive", "true", speakers(java.util.Collections.singletonList(ref[11].withActive(true))));
        for (ChannelLayout.Speaker s : ref) {
            emit("lockable", hex(s.bit), String.valueOf(ChannelLayout.lockable(s)));
            emit("lockable", hex(s.bit | 0x1000000L), String.valueOf(ChannelLayout.lockable(null)));
        }
        for (ChannelLayout.Speaker s : ref) {
            emit("faceYawDeg", bits(s.azimuthDeg), bits(ChannelLayout.faceYawDeg(s)));
            emit("facePitchDeg", bits(s.elevationDeg), bits(ChannelLayout.facePitchDeg(s)));
        }
        float[] az = {0f, -0f, 30f, -30f, 95f, -95f, 138f, -138f, 180f, -180f, 181f, -181f, 360f, 720f, 42f, -42f, 135f, -135f};
        float[] el = {-45f, -20f, 0f, 20f, 42f, 45f, 90f, -90f, 120f, -120f, 180f, -180f, Float.NaN, Float.POSITIVE_INFINITY, Float.NEGATIVE_INFINITY};
        for (float a : az) {
            ChannelLayout.Speaker s = new ChannelLayout.Speaker(1L, "L", "左前", "Front Left", a, 0f, 0, true);
            emit("faceYawDeg", bits(a), bits(ChannelLayout.faceYawDeg(s)));
        }
        for (float e : el) {
            ChannelLayout.Speaker s = new ChannelLayout.Speaker(1L, "L", "左前", "Front Left", 0f, e, 0, true);
            emit("facePitchDeg", bits(e), bits(ChannelLayout.facePitchDeg(s)));
        }

        // 3) SpatialStatus.parse / shouldShowDock
        String[] dumps = {
            "",
            "   ",
            "mLevel: NONE\n",
            "  mLevel: HEAD_TRACKING \r\n mSupportsHeadTracking: true\n Desired: WORLD_RELATIVE\n Actual: SCREEN_RELATIVE\n Num Active Tracks: 3\n HeadSensorHandle: 0x7F000001\n autoRecenterWindowDuration: 8000.0\n autoRecenterRotationalThreshold: 0.25\n LastRecenterHead: 2026-12-23 12:00:00 \n",
            "mLevel: SPATIAL\nDesired: STATIC\nActual: DISABLED\nNum Active Tracks: 0\nHeadSensorHandle: -1\n",
            "Desired: RELATIVE_WORLD\nActual: OTHER\nNum Active Tracks: 99\nHeadSensorHandle: 0x00000001\n",
            "Actual WORLD_RELATIVE\nDesired: DISABLED\n",
            "mLevel: HEAD_TRACKING\nDesired: SCREEN_RELATIVE\nActual: SCREEN_RELATIVE\n",
            "autoRecenterWindowDuration: 999.0\nautoRecenterRotationalThreshold: 2.0\nautoRecenterWindowDuration: 1.2.3\n",
            "autoRecenterWindowDuration: 1000\nautoRecenterRotationalThreshold: 0.021\n",
            "autoRecenterWindowDuration: 30000\nautoRecenterRotationalThreshold: 1.499\n",
            "HeadSensorHandle: 0x8000000000000000\n",
            "HeadSensorHandle: 0x7FFFFFFFFFFFFFFF\nNum Active Tracks: 2147483647\n",
            "LastRecenterHead: \t2026-12-23 12:00:00\t\n",
            "Desired: WORLD_SCREEN\nActual: DISABLED\n",
            "Desired: DISABLED\nActual: WORLD_RELATIVE\n",
        };
        for (String d : dumps) {
            String in = b64(d);
            SpatialStatus s = SpatialStatus.parse(d);
            emit("statusParse", in, statusLine(s));
            emit("shouldShowDock", in, String.valueOf(s.shouldShowDock()));
        }
        // 随机抽象 dumpsys 行，验证 Pattern.find 的首个匹配与 \s* 语义
        String[] noise = {
            "mLevel: \t NONE", "Desired:  DISABLED", "Actual:  WORLD_RELATIVE ",
            "Num Active Tracks:  +7", "HeadSensorHandle: 0xAbCdEf",
            "autoRecenterWindowDuration: 6000.5", "autoRecenterRotationalThreshold: 0.18326",
            "mLevel: NONE mLevel: HEAD_TRACKING", "Desired: STATIC Desired: WORLD_RELATIVE",
            // 7 Pattern 边缘覆盖：Java \s ASCII 全集、Unicode 空白非 \s、\d/[A-Z0-9_]/hex 遇 Unicode 截断、多字节前后缀
            "mLevel:\u000b\u000c\rNONE",
            "mLevel:\u3000NONE",
            "mLevel:\u00a0NONE",
            "Num Active Tracks: 3\u0663",
            "Num Active Tracks: \u0663",
            "Desired: STATIC\u4e2d\u6587",
            "\u4e2d\u6587Desired: DISABLED",
            "Desired: DISABLED \u4e2d\u6587",
            "HeadSensorHandle: 0x1f\u0663",
            "autoRecenterRotationalThreshold: 0.18326\u3000",
        };
        for (String line : noise) {
            String in = b64(line);
            emit("statusParse", in, statusLine(SpatialStatus.parse(line)));
        }

        PrintStream ps = new PrintStream(System.out, true, "UTF-8");
        ps.print(OUT);
        ps.flush();
    }
}
