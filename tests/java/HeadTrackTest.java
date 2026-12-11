package org.lunaris.dolby.headtrack;

import java.util.List;

/** 电脑端单测：SpatialStatus 解析、ChannelLayout 坐标映射、QuatMath 旋转互逆性、HeadMesh 外法线一致性。 */
public final class HeadTrackTest {
    private static int pass, fail;

    private static void check(String name, boolean cond) {
        if (cond) {
            pass++;
            System.out.println("通过 " + name);
        } else {
            fail++;
            System.out.println("失败 " + name);
        }
    }

    private static boolean near(float a, float b, float eps) {
        return Math.abs(a - b) <= eps;
    }

    public static void main(String[] args) {
        testSpatialStatus();
        testChannelLayout();
        testQuatMath();
        testAxisCalibration();
        testChannelLock();
        testHeadMesh();
        System.out.println("头部追踪合计：通过 " + pass + "，失败 " + fail);
        if (fail != 0) System.exit(1);
    }

    private static void testSpatialStatus() {
        String live = " Spatializer:\n"
                + "  Supported levels: [ NONE MULTICHANNEL BED_PLUS_OBJECTS], mLevel: MULTICHANNEL\n"
                + "  mHeadTrackingModes: [ DISABLED RELATIVE_WORLD], Desired: WORLD_RELATIVE, Actual RELATIVE_WORLD\n"
                + "  mSupportsHeadTracking: true\n"
                + "  Num Active Tracks: 1\n"
                + "  HeadSensorHandle: 0x01000002\n"
                + "    autoRecenterWindowDuration: 6000.0000 ms\n"
                + "    autoRecenterRotationalThreshold: 0.183260 radians\n"
                + "LastRecenterHead: 12-06 13:30:12.780 recenter Head from calculate: head movement\n";
        SpatialStatus st = SpatialStatus.parse(live);
        check("SpatialStatus 实时追踪与自动回正参数解析",
                st.spatialEnabled && st.headTrackingSupported && st.headTrackingEnabled
                        && st.headTrackingActive && st.shouldShowDock()
                        && st.activeTracks == 1 && st.headSensorHandle == 0x01000002
                        && st.autoRecenterWindowMs == 6000L
                        && near(st.autoRecenterThresholdRad, 0.18326f, 1e-4f)
                        && st.lastRecenterEvent.contains("13:30:12.780"));

        String paused = " Spatializer:\n"
                + "  mLevel: MULTICHANNEL\n"
                + "  Desired: WORLD_RELATIVE, Actual STATIC\n"
                + "  mSupportsHeadTracking: true\n"
                + "  Num Active Tracks: 0\n";
        SpatialStatus stPaused = SpatialStatus.parse(paused);
        check("SpatialStatus 暂停但头部追踪开着仍显示 Dock",
                stPaused.spatialEnabled && stPaused.headTrackingEnabled && !stPaused.headTrackingActive
                        && stPaused.shouldShowDock());

        String off = " Spatializer:\n"
                + "  mLevel: MULTICHANNEL\n"
                + "  Desired: DISABLED, Actual DISABLED\n"
                + "  mSupportsHeadTracking: true\n";
        SpatialStatus stOff = SpatialStatus.parse(off);
        check("SpatialStatus 仅开空间音频未开头部追踪不显示 Dock",
                stOff.spatialEnabled && !stOff.headTrackingEnabled && !stOff.shouldShowDock());

        String none = " Spatializer:\n  mLevel: NONE\n  Desired: WORLD_RELATIVE, Actual DISABLED\n";
        check("SpatialStatus 空间音频关闭时不显示 Dock", !SpatialStatus.parse(none).shouldShowDock());
    }

    private static void testChannelLayout() {
        List<ChannelLayout.Speaker> ch714 = ChannelLayout.fromMask(ChannelLayout.MASK_7_1_4);
        int active714 = 0, heights = 0;
        for (ChannelLayout.Speaker s : ch714) {
            if (s.active) active714++;
            if (s.active && s.tier == ChannelLayout.TIER_HEIGHT) heights++;
        }
        check("ChannelLayout 7.1.4 共 12 激活声道含 4 天空", active714 == 12 && heights == 4);
        check("ChannelLayout 7.1.4 标签", "7.1.4".equals(ChannelLayout.layoutLabel(ChannelLayout.MASK_7_1_4)));

        List<ChannelLayout.Speaker> ch51 = ChannelLayout.fromMask(0x3fL);
        int active51 = 0;
        boolean hasSurround110 = false;
        for (ChannelLayout.Speaker s : ch51) {
            if (s.active) active51++;
            if (s.active && "Ls".equals(s.code) && near(s.azimuthDeg, -110f, 0.1f)) hasSurround110 = true;
        }
        check("ChannelLayout 5.1 映射 6 声道且环绕摆位 110°", active51 == 6 && hasSurround110);
        check("ChannelLayout 5.1 标签", "5.1".equals(ChannelLayout.layoutLabel(0x3fL)));
        check("ChannelLayout 2.0 标签", "2.0".equals(ChannelLayout.layoutLabel(0x3L)));
        check("ChannelLayout 空掩码默认 7.1.4", "7.1.4".equals(ChannelLayout.layoutLabel(0L)));
    }

    private static void testQuatMath() {
        float[] q = new float[4], deg = new float[3];
        QuatMath.fromEulerDeg(32f, -15f, 8f, q);
        QuatMath.toEulerDeg(q, deg);
        check("QuatMath 欧拉角往返一致",
                near(deg[0], 32f, 0.1f) && near(deg[1], -15f, 0.1f) && near(deg[2], 8f, 0.1f));

        // 传感器正 Z 旋转 90°（左转头） -> 世界系 yaw = +90°
        QuatMath.fromHeadTrackerVec(0f, 0f, (float) (Math.PI * 0.5), q);
        QuatMath.toEulerDeg(q, deg);
        check("QuatMath 传感器左转头对应 +90° Yaw", near(deg[0], 90f, 0.2f) && near(deg[1], 0f, 0.2f));

        // 传感器正 Y 旋转 25°（+Y=左耳，正转=低头） -> 世界系 pitch = -25°
        QuatMath.fromHeadTrackerVec(0f, (float) Math.toRadians(25.0), 0f, q);
        QuatMath.toEulerDeg(q, deg);
        check("QuatMath 传感器低头对应 -25° Pitch", near(deg[1], -25f, 0.2f) && near(deg[0], 0f, 0.2f) && near(deg[2], 0f, 0.2f));

        // 传感器负 Y 旋转 25°（抬头） -> 世界系 pitch = +25°
        QuatMath.fromHeadTrackerVec(0f, (float) Math.toRadians(-25.0), 0f, q);
        QuatMath.toEulerDeg(q, deg);
        check("QuatMath 传感器抬头对应 +25° Pitch", near(deg[1], 25f, 0.2f) && near(deg[0], 0f, 0.2f) && near(deg[2], 0f, 0.2f));

        // 传感器正 X 旋转 20°（+X=鼻尖，正转=右耳下倾） -> 世界系 roll = +20°
        QuatMath.fromHeadTrackerVec((float) Math.toRadians(20.0), 0f, 0f, q);
        QuatMath.toEulerDeg(q, deg);
        check("QuatMath 传感器右倾对应 +20° Roll", near(deg[2], 20f, 0.2f) && near(deg[0], 0f, 0.2f) && near(deg[1], 0f, 0.2f));

        // 相对归中：ref == cur -> 0°
        float[] rel = new float[4];
        QuatMath.relative(q, q, rel);
        QuatMath.toEulerDeg(rel, deg);
        check("QuatMath 归中后相对角归零", near(deg[0], 0f, 0.05f) && near(deg[1], 0f, 0.05f) && near(deg[2], 0f, 0.05f));

        // 四元数夹角计算
        float[] qa = new float[4], qb = new float[4];
        QuatMath.fromEulerDeg(0f, 0f, 0f, qa);
        QuatMath.fromEulerDeg(30f, 0f, 0f, qb);
        check("QuatMath 夹角计算准确", near((float) Math.toDegrees(QuatMath.angleBetween(qa, qb)), 30f, 0.1f));

        // fromHeadTrackerVec <-> toHeadTrackerVec 严格互逆（含复合三轴）
        float[] vIn = new float[] { 0.28f, -0.41f, 0.73f };
        float[] qRt = new float[4], vOut = new float[3];
        QuatMath.fromHeadTrackerVec(vIn[0], vIn[1], vIn[2], qRt);
        QuatMath.toHeadTrackerVec(qRt, vOut);
        check("QuatMath 头追轴角往返互逆",
                near(vIn[0], vOut[0], 1e-4f) && near(vIn[1], vOut[1], 1e-4f) && near(vIn[2], vOut[2], 1e-4f));

        // fromMatrix3 <-> toMatrix3 全分支往返（含 180° 边界）
        float[][] testEulers = {
                { 25f, -18f, 12f },
                { 179f, 0f, 0f },
                { 0f, 89f, 179f },
                { 0f, 0f, 180f },
                { -90f, 45f, -60f }
        };
        boolean matOk = true;
        float[] m1 = new float[9], m2 = new float[9], q2 = new float[4];
        for (float[] e : testEulers) {
            QuatMath.fromEulerDeg(e[0], e[1], e[2], q);
            QuatMath.toMatrix3(q, m1);
            QuatMath.fromMatrix3(m1, q2);
            QuatMath.toMatrix3(q2, m2);
            for (int k = 0; k < 9; k++) {
                if (!near(m1[k], m2[k], 1e-3f)) matOk = false;
            }
        }
        check("QuatMath 旋转矩阵与四元数全分支往返一致", matOk);
    }

    /** 主动姿势校准：验证三动作双向 Kabsch 求解、90° 厂商轴差、方向做反/异常动作拦截、兼容编码往返。 */
    private static void testAxisCalibration() {
        // 1) 模拟真实耳机佩戴偏角 M = (Yaw +28°, Pitch -16°, Roll +19°)，传感器看到 q_meas = inv(M) * q_true * M
        float[] qMount = new float[4], qMountInv = new float[4];
        QuatMath.fromEulerDeg(28f, -16f, 19f, qMount);
        QuatMath.conjugate(qMount, qMountInv);

        // 先确认未校准时纯低头 30° 确实出现明显歪斜（Roll/Yaw 非零）
        float[] qTrueNod = new float[4], qMeasNod = new float[4], degRaw = new float[3];
        QuatMath.fromEulerDeg(0f, -30f, 0f, qTrueNod);
        QuatMath.conjugateTransform(qMountInv, qTrueNod, qMeasNod);
        QuatMath.toEulerDeg(qMeasNod, degRaw);
        check("轴向校准前：佩戴倾角导致垂直低头出现明显滚转/偏航歪斜",
                Math.abs(degRaw[2]) > 8f || Math.abs(degRaw[0]) > 5f);

        // 用完整 3 步双向状态机模拟用户操作（带非零初始姿态 q0）：
        float[] q0 = new float[4], qTmp = new float[4], qMeas = new float[4], qStep = new float[4];
        QuatMath.fromEulerDeg(-7f, 5f, -4f, q0);
        AxisCalibration.Session sess = new AxisCalibration.Session();
        long t = 1000L;
        sess.start(t);
        for (int i = 0; i < 15; i++) {
            t += 20L;
            QuatMath.conjugateTransform(qMountInv, q0, qMeas);
            sess.onSample(qMeas, t);
        }

        // 第 1 步正半程：水平向左转 0° -> +32°
        boolean enteredYawNeg = false;
        for (int i = 1; i <= 40; i++) {
            t += 25L;
            QuatMath.fromEulerDeg(Math.min(32f, i * 1.6f), 0f, 0f, qStep);
            QuatMath.multiply(q0, qStep, qTmp);
            QuatMath.conjugateTransform(qMountInv, qTmp, qMeas);
            if (sess.onSample(qMeas, t) && sess.getStage() == AxisCalibration.Session.STAGE_YAW_NEG) {
                enteredYawNeg = true;
                break;
            }
        }
        check("三轴校准状态机：左转达标自动切向右转", enteredYawNeg);

        // 第 1 步反半程：+32° -> -32°
        boolean enteredRet1 = false;
        for (int i = 1; i <= 60; i++) {
            t += 25L;
            QuatMath.fromEulerDeg(Math.max(-32f, 32f - i * 2.2f), 0f, 0f, qStep);
            QuatMath.multiply(q0, qStep, qTmp);
            QuatMath.conjugateTransform(qMountInv, qTmp, qMeas);
            if (sess.onSample(qMeas, t) && sess.getStage() == AxisCalibration.Session.STAGE_RETURN_1) {
                enteredRet1 = true;
                break;
            }
        }
        check("三轴校准状态机：右转达标自动进入回正 1", enteredRet1);

        // 停留在右转 -32° 原地 1.2 秒不应误判为已回正
        boolean premature = false;
        for (int i = 0; i < 40; i++) {
            t += 30L;
            QuatMath.fromEulerDeg(-32f, 0f, 0f, qStep);
            QuatMath.multiply(q0, qStep, qTmp);
            QuatMath.conjugateTransform(qMountInv, qTmp, qMeas);
            if (sess.onSample(qMeas, t)) premature = true;
        }
        check("三轴校准状态机：停留在右转端位不会误跳第 2 步",
                !premature && sess.getStage() == AxisCalibration.Session.STAGE_RETURN_1);

        // 回正 1 -> 自动进入第 2 步（先低头）
        boolean enteredPitchPos = false;
        for (int i = 1; i <= 40; i++) {
            t += 25L;
            QuatMath.fromEulerDeg(Math.min(0f, -32f + i * 3f), 0f, 0f, qStep);
            QuatMath.multiply(q0, qStep, qTmp);
            QuatMath.conjugateTransform(qMountInv, qTmp, qMeas);
            if (sess.onSample(qMeas, t) && sess.getStage() == AxisCalibration.Session.STAGE_PITCH_POS) {
                enteredPitchPos = true;
                break;
            }
        }
        check("三轴校准状态机：回正 1 稳住后自动进入第 2 步（低头）", enteredPitchPos);

        // 第 2 步：先低头 0° -> -26°，再抬头 -26° -> +26°
        boolean enteredPitchNeg = false;
        for (int i = 1; i <= 40; i++) {
            t += 25L;
            QuatMath.fromEulerDeg(0f, -Math.min(26f, i * 1.4f), 0f, qStep);
            QuatMath.multiply(q0, qStep, qTmp);
            QuatMath.conjugateTransform(qMountInv, qTmp, qMeas);
            if (sess.onSample(qMeas, t) && sess.getStage() == AxisCalibration.Session.STAGE_PITCH_NEG) {
                enteredPitchNeg = true;
                break;
            }
        }
        boolean enteredRet2 = false;
        for (int i = 1; i <= 60; i++) {
            t += 25L;
            QuatMath.fromEulerDeg(0f, Math.min(26f, -26f + i * 2.0f), 0f, qStep);
            QuatMath.multiply(q0, qStep, qTmp);
            QuatMath.conjugateTransform(qMountInv, qTmp, qMeas);
            if (sess.onSample(qMeas, t) && sess.getStage() == AxisCalibration.Session.STAGE_RETURN_2) {
                enteredRet2 = true;
                break;
            }
        }
        check("三轴校准状态机：低头+抬头双向达标自动进入回正 2", enteredPitchNeg && enteredRet2);

        // 回正 2 -> 自动进入第 3 步（先左歪）
        boolean enteredRollPos = false;
        for (int i = 1; i <= 40; i++) {
            t += 25L;
            QuatMath.fromEulerDeg(0f, Math.max(0f, 26f - i * 3f), 0f, qStep);
            QuatMath.multiply(q0, qStep, qTmp);
            QuatMath.conjugateTransform(qMountInv, qTmp, qMeas);
            if (sess.onSample(qMeas, t) && sess.getStage() == AxisCalibration.Session.STAGE_ROLL_POS) {
                enteredRollPos = true;
                break;
            }
        }
        check("三轴校准状态机：回正 2 稳住后自动进入第 3 步（歪头）", enteredRollPos);

        // 第 3 步：先左歪（roll 负值 0° -> -22°），再右歪（-22° -> +22°）
        boolean enteredRollNeg = false;
        for (int i = 1; i <= 40; i++) {
            t += 25L;
            QuatMath.fromEulerDeg(0f, 0f, -Math.min(22f, i * 1.2f), qStep);
            QuatMath.multiply(q0, qStep, qTmp);
            QuatMath.conjugateTransform(qMountInv, qTmp, qMeas);
            if (sess.onSample(qMeas, t) && sess.getStage() == AxisCalibration.Session.STAGE_ROLL_NEG) {
                enteredRollNeg = true;
                break;
            }
        }
        boolean finished = false;
        for (int i = 1; i <= 60; i++) {
            t += 25L;
            QuatMath.fromEulerDeg(0f, 0f, Math.min(22f, -22f + i * 1.8f), qStep);
            QuatMath.multiply(q0, qStep, qTmp);
            QuatMath.conjugateTransform(qMountInv, qTmp, qMeas);
            if (sess.onSample(qMeas, t) && sess.getStage() == AxisCalibration.Session.STAGE_DONE) {
                finished = true;
                break;
            }
        }
        AxisCalibration.Result res = sess.getResult();
        check("三轴校准状态机：三步双向完成且拟合残差≈0°",
                enteredRollNeg && finished && res != null && res.isOk()
                        && near(res.orthoDeg, 90f, 0.5f) && res.residualDeg < 0.3f);

        // 应用校准四元数后，三轴独立动作（低头 30° / 左转 40° / 右歪 20°）均应笔直无串轴
        float[] qFixed = new float[4], degFixed = new float[3];
        QuatMath.conjugateTransform(res.qCal, qMeasNod, qFixed);
        QuatMath.toEulerDeg(qFixed, degFixed);
        check("三轴校准后：垂直低头 30° 恢复纯 Pitch（Yaw/Roll 归零）",
                near(degFixed[0], 0f, 0.3f) && near(degFixed[1], -30f, 0.3f) && near(degFixed[2], 0f, 0.3f));

        float[] qTrueYaw = new float[4], qMeasYaw = new float[4];
        QuatMath.fromEulerDeg(40f, 0f, 0f, qTrueYaw);
        QuatMath.conjugateTransform(qMountInv, qTrueYaw, qMeasYaw);
        QuatMath.conjugateTransform(res.qCal, qMeasYaw, qFixed);
        QuatMath.toEulerDeg(qFixed, degFixed);
        check("三轴校准后：水平左转 40° 恢复纯 Yaw（Pitch/Roll 归零）",
                near(degFixed[0], 40f, 0.3f) && near(degFixed[1], 0f, 0.3f) && near(degFixed[2], 0f, 0.3f));

        float[] qTrueRoll = new float[4], qMeasRoll = new float[4];
        QuatMath.fromEulerDeg(0f, 0f, 20f, qTrueRoll);
        QuatMath.conjugateTransform(qMountInv, qTrueRoll, qMeasRoll);
        QuatMath.conjugateTransform(res.qCal, qMeasRoll, qFixed);
        QuatMath.toEulerDeg(qFixed, degFixed);
        check("三轴校准后：向右歪头 20° 恢复纯 Roll（Yaw/Pitch 归零）",
                near(degFixed[0], 0f, 0.3f) && near(degFixed[1], 0f, 0.3f) && near(degFixed[2], 20f, 0.3f));

        // 2) 90° 固件坐标系差异 + 单步人为轻微带偏 6° 时 Kabsch 最小二乘仍稳健收敛
        float[] q90 = new float[4], q90Inv = new float[4];
        QuatMath.fromEulerDeg(90f, 0f, 0f, q90);
        QuatMath.conjugate(q90, q90Inv);
        AxisCalibration.AxisAccumulator y90 = buildBiAxis(q90Inv, 0, 30f);
        AxisCalibration.AxisAccumulator p90 = buildBiAxis(q90Inv, 1, 24f);
        AxisCalibration.AxisAccumulator r90 = buildBiAxis(q90Inv, 2, 18f);
        AxisCalibration.Result res90 = AxisCalibration.solve(y90, p90, r90);
        QuatMath.fromEulerDeg(0f, 25f, 0f, qTmp);
        QuatMath.conjugateTransform(q90Inv, qTmp, qMeas);
        QuatMath.conjugateTransform(res90.qCal, qMeas, qFixed);
        QuatMath.toEulerDeg(qFixed, degFixed);
        check("三轴校准：90° 固件坐标系差异也可完整校平",
                res90.isOk() && near(degFixed[0], 0f, 0.3f) && near(degFixed[1], 25f, 0.3f) && near(degFixed[2], 0f, 0.3f));

        // 3) 异常动作拦截：方向做反 -> ERR_HANDEDNESS；两轴重合 -> ERR_NOT_ORTHOGONAL；幅度过小 -> ERR_YAW_TOO_SMALL
        AxisCalibration.AxisAccumulator revRoll = buildBiAxis(q90Inv, 2, -18f); // 先右歪后左歪（做反）
        check("三轴校准拦截：任意一步方向做反返回 ERR_HANDEDNESS",
                AxisCalibration.solve(y90, p90, revRoll).error == AxisCalibration.ERR_HANDEDNESS);
        check("三轴校准拦截：两轴不垂直返回 ERR_NOT_ORTHOGONAL",
                AxisCalibration.solve(y90, y90, r90).error == AxisCalibration.ERR_NOT_ORTHOGONAL);
        AxisCalibration.AxisAccumulator smallYaw = buildBiAxis(q90Inv, 0, 8f);
        check("三轴校准拦截：转角过小返回 ERR_YAW_TOO_SMALL",
                AxisCalibration.solve(smallYaw, p90, r90).error == AxisCalibration.ERR_YAW_TOO_SMALL);

        // 4) 编码与解码往返（含旧 5 字段兼容与损坏串拦截）
        String enc = AxisCalibration.encode(res);
        AxisCalibration.Result dec = AxisCalibration.decode(enc);
        AxisCalibration.Result legacy = AxisCalibration.decode("0.980657,0.166923,0.007453,0.101948,94.71");
        check("三轴校准：SharedPreferences 新旧格式编码往返一致",
                dec != null && dec.isOk() && near(dec.correctionDeg, res.correctionDeg, 0.1f)
                        && near(dec.residualDeg, res.residualDeg, 0.1f)
                        && legacy != null && legacy.isOk() && near(legacy.orthoDeg, 94.71f, 0.1f));
        check("三轴校准：损坏存储串安全返回 null",
                AxisCalibration.decode("") == null && AxisCalibration.decode("bad,data") == null
                        && AxisCalibration.decode("0,0,0,0,90") == null);
    }

    /** 构造一条理想双向采集轴：axis=0(Yaw 先左后右), 1(Pitch 先低后抬), 2(Roll 先左歪后右歪)。 */
    private static AxisCalibration.AxisAccumulator buildBiAxis(float[] qMountInv, int axis, float peakDeg) {
        AxisCalibration.AxisAccumulator acc = new AxisCalibration.AxisAccumulator();
        float[] q = new float[4], qm = new float[4], rv = new float[3];
        for (int i = 1; i <= 8; i++) {
            float a = peakDeg * (i / 8f);
            if (axis == 0) QuatMath.fromEulerDeg(a, 0f, 0f, q);
            else if (axis == 1) QuatMath.fromEulerDeg(0f, -a, 0f, q);
            else QuatMath.fromEulerDeg(0f, 0f, -a, q);
            QuatMath.conjugateTransform(qMountInv, q, qm);
            QuatMath.toAxisAngleVec(qm, rv);
            acc.addRotVec(rv[0], rv[1], rv[2], false);
        }
        acc.lockFirstDirection();
        for (int i = 1; i <= 8; i++) {
            float a = -peakDeg * (i / 8f);
            if (axis == 0) QuatMath.fromEulerDeg(a, 0f, 0f, q);
            else if (axis == 1) QuatMath.fromEulerDeg(0f, -a, 0f, q);
            else QuatMath.fromEulerDeg(0f, 0f, -a, q);
            QuatMath.conjugateTransform(qMountInv, q, qm);
            QuatMath.toAxisAngleVec(qm, rv);
            acc.addRotVec(rv[0], rv[1], rv[2], true);
        }
        return acc;
    }

    /** 锁定声道 = 头转向它：把声道方向变换到头部坐标系后应在正前方（-Z），仰角超过 45° 的只差被截掉的那部分。 */
    private static void testChannelLock() {
        float[] q = new float[4];
        float[] m = new float[9];
        float[] c = new float[4];
        boolean allFront = true;
        String bad = "";
        for (ChannelLayout.Speaker sp : ChannelLayout.fromMask(ChannelLayout.MASK_7_1_4)) {
            if (!ChannelLayout.lockable(sp)) continue;
            QuatMath.fromEulerDeg(ChannelLayout.faceYawDeg(sp), ChannelLayout.facePitchDeg(sp), 0f, q);
            QuatMath.conjugate(q, c);              // 与 3D 视图一致：headToStage = conj(stageToHead)
            QuatMath.toMatrix3(c, m);
            float hx = m[0] * sp.ux + m[1] * sp.uy + m[2] * sp.uz;
            float hy = m[3] * sp.ux + m[4] * sp.uy + m[5] * sp.uz;
            float hz = m[6] * sp.ux + m[7] * sp.uy + m[8] * sp.uz;
            if (!(near(hx, 0f, 0.01f) && near(hy, 0f, 0.01f) && near(hz, -1f, 0.01f))) {
                allFront = false;
                bad += sp.code + " ";
            }
        }
        check("声道锁定：转头后被锁声道正对鼻尖" + (bad.isEmpty() ? "" : "（偏了：" + bad.trim() + "）"), allFront);
        boolean lfeSkipped = true;
        for (ChannelLayout.Speaker sp : ChannelLayout.fromMask(ChannelLayout.MASK_7_1_4)) {
            if (sp.bit == ChannelLayout.BIT_LFE) lfeSkipped = !ChannelLayout.lockable(sp);
        }
        check("声道锁定：LFE 只高亮不锁定", lfeSkipped);
        ChannelLayout.Speaker l = ChannelLayout.REFERENCE_7_1_4[0];
        check("声道锁定：左前声道对应向左转 30°", near(ChannelLayout.faceYawDeg(l), 30f, 0.01f));
        // 推给耳机的是 conj(q)，往返后仍是同一个转角
        QuatMath.fromEulerDeg(ChannelLayout.faceYawDeg(l), 0f, 0f, q);
        QuatMath.conjugate(q, c);
        float[] v = new float[3];
        QuatMath.toHeadTrackerVec(c, v);
        QuatMath.fromHeadTrackerVec(v[0], v[1], v[2], q);
        float[] deg = new float[3];
        QuatMath.toEulerDeg(q, deg);
        check("声道锁定：推给耳机的变换往返一致（-30° Yaw）", near(deg[0], -30f, 0.2f));
    }

    private static void testHeadMesh() {
        HeadMesh m = HeadMesh.create();
        check("HeadMesh 顶点与三角数充足", m.vertexCount > 3000 && m.triCount > 5000);
        // 核对主体、双耳与 TWS 耳机各材质外法线朝向
        double[] dotSum = new double[5];
        int[] cnt = new int[5];
        for (int i = 0; i < m.vertexCount; i++) {
            int k = i * 3;
            float px = m.pos[k], py = m.pos[k + 1], pz = m.pos[k + 2];
            float nx = m.norm[k], ny = m.norm[k + 1], nz = m.norm[k + 2];
            int mt = m.mat[i];
            float cx = 0f, cy = 0f, cz = 0f;
            if (mt == HeadMesh.MAT_EAR) {
                cx = px >= 0f ? 0.49f : -0.49f;
                cy = -0.015f;
                cz = 0.045f;
            } else if (mt >= HeadMesh.MAT_TWS_BODY) {
                cx = px >= 0f ? 0.58f : -0.58f;
                cy = py < -0.10f ? py : -0.044f;
                cz = py < -0.10f ? pz + 0.01f : 0.015f;
            }
            dotSum[mt] += (px - cx) * nx + (py - cy) * ny + (pz - cz) * nz;
            cnt[mt]++;
        }
        check("HeadMesh 标准椭圆头主体外法线正确", cnt[0] > 0 && dotSum[0] > 0);
        check("HeadMesh 雕塑双耳外法线正确", cnt[1] > 0 && dotSum[1] > 0);
        check("HeadMesh TWS 耳机主体外法线正确", cnt[2] > 0 && dotSum[2] > 0);
        check("HeadMesh TWS 硅胶耳塞外法线正确", cnt[3] > 0 && dotSum[3] > 0);
        check("HeadMesh TWS 金属饰环外法线正确", cnt[4] > 0 && dotSum[4] > 0);
    }
}
