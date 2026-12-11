package org.lunaris.dolby.headtrack;

import java.util.Locale;

/**
 * 高精度三动作双向主动姿势校准（Kabsch / 极分解全局最小二乘）。
 *
 * 物理原理：
 * 耳机 IMU 佩戴在耳道内相对人体解剖三轴存在固定安装旋转 M，传感器输出的相对姿态满足相似变换：
 *   q_meas = inv(M) * q_true * M
 * 通过三个正交双向动作（每步均采集正反两侧轨迹，总跨度翻倍并自动抵消起点微偏）：
 *   1) 水平左右摇头（先向左转 -> 再向右转）：先左方向对应真实头顶轴 +Y
 *   2) 垂直上下点头（先向下低头 -> 再向上抬头）：先低头方向对应真实左耳轴 -X（取反即 +X）
 *   3) 左右歪头（先向左耳倾 -> 再向右耳倾）：先左歪方向对应真实脑后轴 +Z
 * 每步使用去中心化（Welford）3x3 协方差 Jacobi 特征分解提取主轴，再对三条实测轴做
 * 右手性检查（三重积 > 0，可拦截方向做反）与 Kabsch 极分解 R = B * (B^T B)^(-1/2) 求解
 * 全局最优正交校准矩阵与拟合残差，彻底消除佩戴倾角与固件坐标系偏差。
 *
 * 不依赖安卓类，可在电脑上单测。
 */
public final class AxisCalibration {
    public static final int ERR_OK = 0;
    public static final int ERR_YAW_TOO_SMALL = 1;
    public static final int ERR_PITCH_TOO_SMALL = 2;
    public static final int ERR_ROLL_TOO_SMALL = 3;
    public static final int ERR_YAW_NOISY = 4;
    public static final int ERR_PITCH_NOISY = 5;
    public static final int ERR_ROLL_NOISY = 6;
    public static final int ERR_NOT_ORTHOGONAL = 7;
    public static final int ERR_HANDEDNESS = 8;

    /** 自动达标目标角（每侧，度）与允许手动推进的最低角（每侧，度）。 */
    public static final float TARGET_YAW_DEG = 26f;
    public static final float TARGET_PITCH_DEG = 20f;
    public static final float TARGET_ROLL_DEG = 16f;
    public static final float MIN_YAW_DEG = 14f;
    public static final float MIN_PITCH_DEG = 12f;
    public static final float MIN_ROLL_DEG = 10f;

    private static final float SAMPLE_MIN_RAD = (float) Math.toRadians(4.5);
    private static final float MIN_LINEARITY = 0.80f;
    private static final float ORTHO_MIN_DEG = 60f;
    private static final float ORTHO_MAX_DEG = 120f;
    private static final float MIN_TRIPLE_PROD = 0.35f;

    private AxisCalibration() {}

    /** 持久化与对外展示用的校准结果。 */
    public static final class Result {
        public final int error;
        public final float[] qCal;           // 单位四元数 [w, x, y, z]
        public final float correctionDeg;    // 总佩戴轴偏修正角（度）
        public final float orthoDeg;         // 三组实测轴夹角中偏离 90° 最远的值（度）
        public final float residualDeg;      // Kabsch 三轴 RMS 拟合残差（度，越小越精准）
        public final float yawSpanDeg;       // 第 1 步双向总摆幅（度）
        public final float pitchSpanDeg;     // 第 2 步双向总摆幅（度）
        public final float rollSpanDeg;      // 第 3 步双向总摆幅（度）

        public Result(int error, float[] qCal, float correctionDeg, float orthoDeg, float residualDeg,
                float yawSpanDeg, float pitchSpanDeg, float rollSpanDeg) {
            this.error = error;
            this.qCal = qCal;
            this.correctionDeg = correctionDeg;
            this.orthoDeg = orthoDeg;
            this.residualDeg = residualDeg;
            this.yawSpanDeg = yawSpanDeg;
            this.pitchSpanDeg = pitchSpanDeg;
            this.rollSpanDeg = rollSpanDeg;
        }

        public boolean isOk() {
            return error == ERR_OK;
        }

        public static Result fail(int error, float orthoDeg, float yawSpan, float pitchSpan, float rollSpan) {
            return new Result(error, new float[] { 1f, 0f, 0f, 0f }, 0f, orthoDeg, 0f,
                    yawSpan, pitchSpan, rollSpan);
        }
    }

    /**
     * 双向单轴累积器：
     * - 采用 Welford 在线去中心化 3x3 协方差，抵消起始姿态轻微偏移；
     * - 分别记录正半程（先做方向）与反半程的均值向量，用 (meanPos - meanNeg) 无歧义定正负号。
     */
    public static final class AxisAccumulator {
        private int n;
        private double mx, my, mz;
        private double cxx, cxy, cxz, cyy, cyz, czz;

        private int posN, negN;
        private double posSumX, posSumY, posSumZ;
        private double negSumX, negSumY, negSumZ;
        private float posPeakRad, negPeakRad;
        private float curSignedRad;
        private boolean hasFirstDir;
        private final float[] firstDir = new float[3];

        public void reset() {
            n = 0;
            mx = my = mz = 0.0;
            cxx = cxy = cxz = cyy = cyz = czz = 0.0;
            posN = negN = 0;
            posSumX = posSumY = posSumZ = 0.0;
            negSumX = negSumY = negSumZ = 0.0;
            posPeakRad = negPeakRad = 0f;
            curSignedRad = 0f;
            hasFirstDir = false;
            firstDir[0] = firstDir[1] = firstDir[2] = 0f;
        }

        /** 添加一帧相对本步起点的旋转向量 [vx, vy, vz]（弧度）。negativePhase=false 为正半程，true 为反半程。 */
        public void addRotVec(float vx, float vy, float vz, boolean negativePhase) {
            float ang = (float) Math.sqrt(vx * vx + vy * vy + vz * vz);
            if (!negativePhase) {
                curSignedRad = ang;
                if (ang > posPeakRad) posPeakRad = ang;
                if (ang >= SAMPLE_MIN_RAD) {
                    posSumX += vx; posSumY += vy; posSumZ += vz;
                    posN++;
                }
            } else {
                float proj = hasFirstDir
                        ? -(vx * firstDir[0] + vy * firstDir[1] + vz * firstDir[2])
                        : 0f;
                curSignedRad = Math.max(0f, proj);
                if (curSignedRad > negPeakRad) negPeakRad = curSignedRad;
                if (curSignedRad >= SAMPLE_MIN_RAD) {
                    negSumX += vx; negSumY += vy; negSumZ += vz;
                    negN++;
                }
            }

            if (ang < SAMPLE_MIN_RAD) return;
            // Welford 在线协方差累积（对正反两侧全轨迹去均值，彻底消除起点微偏）
            n++;
            double dx = vx - mx, dy = vy - my, dz = vz - mz;
            double invN = 1.0 / n;
            mx += dx * invN; my += dy * invN; mz += dz * invN;
            double dx2 = vx - mx, dy2 = vy - my, dz2 = vz - mz;
            cxx += dx * dx2;
            cxy += dx * dy2;
            cxz += dx * dz2;
            cyy += dy * dy2;
            cyz += dy * dz2;
            czz += dz * dz2;
        }

        /** 锁定正半程方向（由正半程平均向量确定），供反半程实时计算反向进度。 */
        public boolean lockFirstDirection() {
            double len = Math.sqrt(posSumX * posSumX + posSumY * posSumY + posSumZ * posSumZ);
            if (posN < 2 || len < 1e-6) return false;
            firstDir[0] = (float) (posSumX / len);
            firstDir[1] = (float) (posSumY / len);
            firstDir[2] = (float) (posSumZ / len);
            hasFirstDir = true;
            return true;
        }

        public int getSampleCount() { return n; }
        public int getPosCount() { return posN; }
        public int getNegCount() { return negN; }
        public float getPosPeakDeg() { return (float) Math.toDegrees(posPeakRad); }
        public float getNegPeakDeg() { return (float) Math.toDegrees(negPeakRad); }
        public float getSpanDeg() { return getPosPeakDeg() + getNegPeakDeg(); }
        public float getCurAngleDeg() { return (float) Math.toDegrees(curSignedRad); }

        /** 提取有向单位主轴（指向正半程方向），返回第一特征值占比 linearity in [0, 1]。 */
        public float fitAxis(float[] outAxis) {
            if (n < 4 || posN < 2 || negN < 2) {
                outAxis[0] = 0f; outAxis[1] = 0f; outAxis[2] = 0f;
                return 0f;
            }
            double tr = cxx + cyy + czz;
            if (tr < 1e-9) {
                outAxis[0] = 0f; outAxis[1] = 0f; outAxis[2] = 0f;
                return 0f;
            }
            double[] eigVals = new double[3];
            double[] eigVecs = new double[9];
            jacobi3x3(cxx, cxy, cxz, cyy, cyz, czz, eigVals, eigVecs);
            int best = 0;
            if (eigVals[1] > eigVals[best]) best = 1;
            if (eigVals[2] > eigVals[best]) best = 2;
            double ax = eigVecs[best * 3];
            double ay = eigVecs[best * 3 + 1];
            double az = eigVecs[best * 3 + 2];
            double len = Math.sqrt(ax * ax + ay * ay + az * az);
            if (len < 1e-9) {
                outAxis[0] = 0f; outAxis[1] = 0f; outAxis[2] = 0f;
                return 0f;
            }
            ax /= len; ay /= len; az /= len;

            // 用 (正半程均值 - 反半程均值) 无歧义确定主轴正方向
            double refX = (posSumX / posN) - (negSumX / negN);
            double refY = (posSumY / posN) - (negSumY / negN);
            double refZ = (posSumZ / posN) - (negSumZ / negN);
            if (ax * refX + ay * refY + az * refZ < 0.0) {
                ax = -ax; ay = -ay; az = -az;
            }
            outAxis[0] = (float) ax;
            outAxis[1] = (float) ay;
            outAxis[2] = (float) az;
            return (float) QuatMath.clamp((float) (eigVals[best] / tr), 0f, 1f);
        }
    }

    /**
     * 三轴双向 Kabsch 最小二乘求解：
     * - yawAcc   : 水平摇头（先向左 +Y -> 再向右 -Y）
     * - pitchAcc : 垂直点头（先低头 -X -> 再抬头 +X）
     * - rollAcc  : 左右歪头（先左歪 +Z -> 再右歪 -Z）
     */
    public static Result solve(AxisAccumulator yawAcc, AxisAccumulator pitchAcc, AxisAccumulator rollAcc) {
        float ySpan = yawAcc.getSpanDeg();
        float pSpan = pitchAcc.getSpanDeg();
        float rSpan = rollAcc.getSpanDeg();

        if (yawAcc.getPosPeakDeg() < MIN_YAW_DEG || yawAcc.getNegPeakDeg() < MIN_YAW_DEG
                || yawAcc.getPosCount() < 2 || yawAcc.getNegCount() < 2) {
            return Result.fail(ERR_YAW_TOO_SMALL, 0f, ySpan, pSpan, rSpan);
        }
        if (pitchAcc.getPosPeakDeg() < MIN_PITCH_DEG || pitchAcc.getNegPeakDeg() < MIN_PITCH_DEG
                || pitchAcc.getPosCount() < 2 || pitchAcc.getNegCount() < 2) {
            return Result.fail(ERR_PITCH_TOO_SMALL, 0f, ySpan, pSpan, rSpan);
        }
        if (rollAcc.getPosPeakDeg() < MIN_ROLL_DEG || rollAcc.getNegPeakDeg() < MIN_ROLL_DEG
                || rollAcc.getPosCount() < 2 || rollAcc.getNegCount() < 2) {
            return Result.fail(ERR_ROLL_TOO_SMALL, 0f, ySpan, pSpan, rSpan);
        }

        float[] ay = new float[3];
        float[] aNegX = new float[3];
        float[] az = new float[3];
        float yLin = yawAcc.fitAxis(ay);
        float pLin = pitchAcc.fitAxis(aNegX);
        float rLin = rollAcc.fitAxis(az);

        if (yLin < MIN_LINEARITY) return Result.fail(ERR_YAW_NOISY, 0f, ySpan, pSpan, rSpan);
        if (pLin < MIN_LINEARITY) return Result.fail(ERR_PITCH_NOISY, 0f, ySpan, pSpan, rSpan);
        if (rLin < MIN_LINEARITY) return Result.fail(ERR_ROLL_NOISY, 0f, ySpan, pSpan, rSpan);

        // 低头绕 -X，取反得右耳轴 +X
        float[] ax = new float[] { -aNegX[0], -aNegX[1], -aNegX[2] };

        // 检查三对夹角正交性
        float angXY = angleBetweenUnitDeg(ax, ay);
        float angYZ = angleBetweenUnitDeg(ay, az);
        float angZX = angleBetweenUnitDeg(az, ax);
        float worstOrtho = angXY;
        if (Math.abs(angYZ - 90f) > Math.abs(worstOrtho - 90f)) worstOrtho = angYZ;
        if (Math.abs(angZX - 90f) > Math.abs(worstOrtho - 90f)) worstOrtho = angZX;
        if (angXY < ORTHO_MIN_DEG || angXY > ORTHO_MAX_DEG
                || angYZ < ORTHO_MIN_DEG || angYZ > ORTHO_MAX_DEG
                || angZX < ORTHO_MIN_DEG || angZX > ORTHO_MAX_DEG) {
            return Result.fail(ERR_NOT_ORTHOGONAL, worstOrtho, ySpan, pSpan, rSpan);
        }

        // 右手系三重积检验：(aX x aY) · aZ 必须明显为正，拦截任意一步方向做反
        double cx = ax[1] * ay[2] - ax[2] * ay[1];
        double cy = ax[2] * ay[0] - ax[0] * ay[2];
        double cz = ax[0] * ay[1] - ax[1] * ay[0];
        double triple = cx * az[0] + cy * az[1] + cz * az[2];
        if (triple < MIN_TRIPLE_PROD) {
            return Result.fail(ERR_HANDEDNESS, worstOrtho, ySpan, pSpan, rSpan);
        }

        // Kabsch 极分解 R = B * (B^T B)^(-1/2)：B 的三行依次为 w_x*aX^T, w_y*aY^T, w_z*aZ^T
        double wx = pLin;
        double wy = yLin;
        double wz = rLin;
        double[][] b = {
                { wx * ax[0], wx * ax[1], wx * ax[2] },
                { wy * ay[0], wy * ay[1], wy * ay[2] },
                { wz * az[0], wz * az[1], wz * az[2] }
        };
        double[] g = new double[6]; // 对称矩阵 G = B^T B: g00, g01, g02, g11, g12, g22
        g[0] = b[0][0] * b[0][0] + b[1][0] * b[1][0] + b[2][0] * b[2][0];
        g[1] = b[0][0] * b[0][1] + b[1][0] * b[1][1] + b[2][0] * b[2][1];
        g[2] = b[0][0] * b[0][2] + b[1][0] * b[1][2] + b[2][0] * b[2][2];
        g[3] = b[0][1] * b[0][1] + b[1][1] * b[1][1] + b[2][1] * b[2][1];
        g[4] = b[0][1] * b[0][2] + b[1][1] * b[1][2] + b[2][1] * b[2][2];
        g[5] = b[0][2] * b[0][2] + b[1][2] * b[1][2] + b[2][2] * b[2][2];

        double[] eigVals = new double[3];
        double[] eigVecs = new double[9];
        jacobi3x3(g[0], g[1], g[2], g[3], g[4], g[5], eigVals, eigVecs);
        if (eigVals[0] <= 1e-6 || eigVals[1] <= 1e-6 || eigVals[2] <= 1e-6) {
            return Result.fail(ERR_NOT_ORTHOGONAL, worstOrtho, ySpan, pSpan, rSpan);
        }

        // G^(-1/2) = sum_k (1/sqrt(lambda_k)) * v_k * v_k^T
        double[][] gInvSqrt = new double[3][3];
        for (int k = 0; k < 3; k++) {
            double invS = 1.0 / Math.sqrt(eigVals[k]);
            double vx = eigVecs[k * 3], vy = eigVecs[k * 3 + 1], vz = eigVecs[k * 3 + 2];
            gInvSqrt[0][0] += invS * vx * vx;
            gInvSqrt[0][1] += invS * vx * vy;
            gInvSqrt[0][2] += invS * vx * vz;
            gInvSqrt[1][0] += invS * vy * vx;
            gInvSqrt[1][1] += invS * vy * vy;
            gInvSqrt[1][2] += invS * vy * vz;
            gInvSqrt[2][0] += invS * vz * vx;
            gInvSqrt[2][1] += invS * vz * vy;
            gInvSqrt[2][2] += invS * vz * vz;
        }

        // R = B * G^(-1/2)
        float[] r = new float[9];
        for (int row = 0; row < 3; row++) {
            for (int col = 0; col < 3; col++) {
                r[row * 3 + col] = (float) (b[row][0] * gInvSqrt[0][col]
                        + b[row][1] * gInvSqrt[1][col]
                        + b[row][2] * gInvSqrt[2][col]);
            }
        }

        float[] qCal = new float[4];
        QuatMath.fromMatrix3(r, qCal);
        // 由归一化四元数还原精确正交矩阵再算 RMS 残差，反映实际运行时的精确贴合度
        QuatMath.toMatrix3(qCal, r);
        double ex = Math.toDegrees(Math.acos(QuatMath.clamp(r[0] * ax[0] + r[1] * ax[1] + r[2] * ax[2], -1f, 1f)));
        double ey = Math.toDegrees(Math.acos(QuatMath.clamp(r[3] * ay[0] + r[4] * ay[1] + r[5] * ay[2], -1f, 1f)));
        double ez = Math.toDegrees(Math.acos(QuatMath.clamp(r[6] * az[0] + r[7] * az[1] + r[8] * az[2], -1f, 1f)));
        float residualDeg = (float) Math.sqrt((ex * ex + ey * ey + ez * ez) / 3.0);

        float[] id = new float[] { 1f, 0f, 0f, 0f };
        float corrDeg = (float) Math.toDegrees(QuatMath.angleBetween(id, qCal));
        return new Result(ERR_OK, qCal, corrDeg, worstOrtho, residualDeg, ySpan, pSpan, rSpan);
    }

    private static float angleBetweenUnitDeg(float[] u, float[] v) {
        float dot = QuatMath.clamp(u[0] * v[0] + u[1] * v[1] + u[2] * v[2], -1f, 1f);
        return (float) Math.toDegrees(Math.acos(dot));
    }

    /**
     * 三动作双向交互式校准状态机（不依赖 Android Looper，外部以单调时间戳 ms 驱动）。
     * 流转：IDLE -> YAW_POS -> YAW_NEG -> RETURN_1 -> PITCH_POS -> PITCH_NEG -> RETURN_2 -> ROLL_POS -> ROLL_NEG -> DONE / ERROR
     */
    public static final class Session {
        public static final int STAGE_IDLE = 0;
        public static final int STAGE_YAW_POS = 1;
        public static final int STAGE_YAW_NEG = 2;
        public static final int STAGE_RETURN_1 = 3;
        public static final int STAGE_PITCH_POS = 4;
        public static final int STAGE_PITCH_NEG = 5;
        public static final int STAGE_RETURN_2 = 6;
        public static final int STAGE_ROLL_POS = 7;
        public static final int STAGE_ROLL_NEG = 8;
        public static final int STAGE_DONE = 9;
        public static final int STAGE_ERROR = 10;

        private static final long SETTLE_MS = 260L;            // 开始校准后等待异步 recenter 落稳
        private static final long HOLD_SIDE_MS = 200L;         // 达标后短暂稳定自动切换下一侧/下一步
        private static final long RETURN_NEAR_HOLD_MS = 380L;  // 回正到起点附近并稳住自动进下一步
        private static final long RETURN_STILL_HOLD_MS = 1000L; // 离开端位且静止 1s 自动进下一步
        private static final float RETURN_NEAR_RAD = (float) Math.toRadians(11.0);
        private static final float RETURN_AWAY_RAD = (float) Math.toRadians(9.0);
        private static final float STILL_EPS_RAD = (float) Math.toRadians(3.0);
        private static final float JUMP_GUARD_RAD = (float) Math.toRadians(28.0);

        private int stage = STAGE_IDLE;
        private long stageStartMs;
        private boolean hasBase;
        private boolean hasPrev;
        private boolean hasStillRef;
        private final float[] qBase = new float[] { 1f, 0f, 0f, 0f };
        private final float[] qStepEnd = new float[] { 1f, 0f, 0f, 0f };
        private final float[] qPrev = new float[] { 1f, 0f, 0f, 0f };
        private final float[] qStillRef = new float[] { 1f, 0f, 0f, 0f };
        private final float[] qDelta = new float[4];
        private final float[] rotVec = new float[3];
        private long reachedSinceMs;
        private long stillSinceMs;

        private final AxisAccumulator yawAcc = new AxisAccumulator();
        private final AxisAccumulator pitchAcc = new AxisAccumulator();
        private final AxisAccumulator rollAcc = new AxisAccumulator();
        private Result result;

        public int getStage() { return stage; }
        public Result getResult() { return result; }

        public boolean isRunning() {
            return stage >= STAGE_YAW_POS && stage <= STAGE_ROLL_NEG;
        }

        /** 当前侧已达峰值角（度）。 */
        public float getStepPeakDeg() {
            switch (stage) {
                case STAGE_YAW_POS:   return yawAcc.getPosPeakDeg();
                case STAGE_YAW_NEG:   return yawAcc.getNegPeakDeg();
                case STAGE_PITCH_POS: return pitchAcc.getPosPeakDeg();
                case STAGE_PITCH_NEG: return pitchAcc.getNegPeakDeg();
                case STAGE_ROLL_POS:  return rollAcc.getPosPeakDeg();
                case STAGE_ROLL_NEG:  return rollAcc.getNegPeakDeg();
                default:              return 0f;
            }
        }

        /** 当前侧目标角（度）。 */
        public float getStepTargetDeg() {
            switch (stage) {
                case STAGE_YAW_POS:
                case STAGE_YAW_NEG:   return TARGET_YAW_DEG;
                case STAGE_PITCH_POS:
                case STAGE_PITCH_NEG: return TARGET_PITCH_DEG;
                case STAGE_ROLL_POS:
                case STAGE_ROLL_NEG:  return TARGET_ROLL_DEG;
                default:              return 0f;
            }
        }

        /** 当前侧进度 [0, 1]。 */
        public float getStepProgress() {
            float tgt = getStepTargetDeg();
            if (tgt > 0f) return QuatMath.clamp(getStepPeakDeg() / tgt, 0f, 1f);
            if (stage == STAGE_RETURN_1 || stage == STAGE_RETURN_2 || stage == STAGE_DONE) return 1f;
            return 0f;
        }

        /** 当前是否允许用户手动推进（用于颈部活动受限但已超过最低阈值的情况）。 */
        public boolean canAdvanceManually() {
            switch (stage) {
                case STAGE_YAW_POS:   return yawAcc.getPosPeakDeg() >= MIN_YAW_DEG && yawAcc.getPosCount() >= 2;
                case STAGE_YAW_NEG:   return yawAcc.getNegPeakDeg() >= MIN_YAW_DEG && yawAcc.getNegCount() >= 2;
                case STAGE_PITCH_POS: return pitchAcc.getPosPeakDeg() >= MIN_PITCH_DEG && pitchAcc.getPosCount() >= 2;
                case STAGE_PITCH_NEG: return pitchAcc.getNegPeakDeg() >= MIN_PITCH_DEG && pitchAcc.getNegCount() >= 2;
                case STAGE_ROLL_POS:  return rollAcc.getPosPeakDeg() >= MIN_ROLL_DEG && rollAcc.getPosCount() >= 2;
                case STAGE_ROLL_NEG:  return rollAcc.getNegPeakDeg() >= MIN_ROLL_DEG && rollAcc.getNegCount() >= 2;
                case STAGE_RETURN_1:
                case STAGE_RETURN_2:  return true;
                default:              return false;
            }
        }

        public void start(long nowMs) {
            yawAcc.reset();
            pitchAcc.reset();
            rollAcc.reset();
            result = null;
            enterStage(STAGE_YAW_POS, nowMs, true);
        }

        public void cancel() {
            stage = STAGE_IDLE;
            hasBase = false;
            hasPrev = false;
            hasStillRef = false;
        }

        public boolean advanceManually(long nowMs) {
            if (!canAdvanceManually()) return false;
            switch (stage) {
                case STAGE_YAW_POS:
                    if (!yawAcc.lockFirstDirection()) return false;
                    enterStage(STAGE_YAW_NEG, nowMs, false);
                    return true;
                case STAGE_YAW_NEG:
                    System.arraycopy(qPrev, 0, qStepEnd, 0, 4);
                    enterStage(STAGE_RETURN_1, nowMs, false);
                    return true;
                case STAGE_RETURN_1:
                    enterStage(STAGE_PITCH_POS, nowMs, true);
                    return true;
                case STAGE_PITCH_POS:
                    if (!pitchAcc.lockFirstDirection()) return false;
                    enterStage(STAGE_PITCH_NEG, nowMs, false);
                    return true;
                case STAGE_PITCH_NEG:
                    System.arraycopy(qPrev, 0, qStepEnd, 0, 4);
                    enterStage(STAGE_RETURN_2, nowMs, false);
                    return true;
                case STAGE_RETURN_2:
                    enterStage(STAGE_ROLL_POS, nowMs, true);
                    return true;
                case STAGE_ROLL_POS:
                    if (!rollAcc.lockFirstDirection()) return false;
                    enterStage(STAGE_ROLL_NEG, nowMs, false);
                    return true;
                case STAGE_ROLL_NEG:
                    finishSolve();
                    return true;
                default:
                    return false;
            }
        }

        private void enterStage(int next, long nowMs, boolean resetBase) {
            stage = next;
            stageStartMs = nowMs;
            if (resetBase) hasBase = false;
            hasPrev = false;
            hasStillRef = false;
            reachedSinceMs = 0L;
            stillSinceMs = nowMs;
        }

        /**
         * 喂入一帧未校准的相对姿态四元数 qRawRel。
         * 返回 true 表示阶段发生了切换（用于刷新提示与震动反馈）。
         */
        public boolean onSample(float[] qRawRel, long nowMs) {
            if (!isRunning()) return false;
            if (hasPrev && QuatMath.angleBetween(qPrev, qRawRel) > JUMP_GUARD_RAD) {
                System.arraycopy(qRawRel, 0, qPrev, 0, 4);
                return false;
            }
            System.arraycopy(qRawRel, 0, qPrev, 0, 4);
            hasPrev = true;

            if (stage == STAGE_RETURN_1 || stage == STAGE_RETURN_2) {
                return handleReturn(qRawRel, nowMs,
                        stage == STAGE_RETURN_1 ? STAGE_PITCH_POS : STAGE_ROLL_POS);
            }

            // 仅在刚点“开始校准”后的第 1 步首段等待异步 recenter 落稳
            if (stage == STAGE_YAW_POS && nowMs - stageStartMs < SETTLE_MS) {
                return false;
            }
            if (!hasBase) {
                System.arraycopy(qRawRel, 0, qBase, 0, 4);
                hasBase = true;
                return false;
            }

            QuatMath.relative(qBase, qRawRel, qDelta);
            QuatMath.toAxisAngleVec(qDelta, rotVec);

            switch (stage) {
                case STAGE_YAW_POS:
                    return handleHalfStep(yawAcc, false, TARGET_YAW_DEG, nowMs, STAGE_YAW_NEG, false);
                case STAGE_YAW_NEG:
                    return handleHalfStep(yawAcc, true, TARGET_YAW_DEG, nowMs, STAGE_RETURN_1, true);
                case STAGE_PITCH_POS:
                    return handleHalfStep(pitchAcc, false, TARGET_PITCH_DEG, nowMs, STAGE_PITCH_NEG, false);
                case STAGE_PITCH_NEG:
                    return handleHalfStep(pitchAcc, true, TARGET_PITCH_DEG, nowMs, STAGE_RETURN_2, true);
                case STAGE_ROLL_POS:
                    return handleHalfStep(rollAcc, false, TARGET_ROLL_DEG, nowMs, STAGE_ROLL_NEG, false);
                case STAGE_ROLL_NEG:
                    return handleHalfStep(rollAcc, true, TARGET_ROLL_DEG, nowMs, STAGE_DONE, true);
                default:
                    return false;
            }
        }

        private boolean handleHalfStep(AxisAccumulator acc, boolean negPhase, float targetDeg,
                long nowMs, int nextStage, boolean endOfAxis) {
            acc.addRotVec(rotVec[0], rotVec[1], rotVec[2], negPhase);
            float peak = negPhase ? acc.getNegPeakDeg() : acc.getPosPeakDeg();
            if (peak >= targetDeg) {
                if (reachedSinceMs == 0L) reachedSinceMs = nowMs;
                if (nowMs - reachedSinceMs >= HOLD_SIDE_MS) {
                    if (!negPhase) {
                        if (!acc.lockFirstDirection()) return false;
                        enterStage(nextStage, nowMs, false);
                        return true;
                    }
                    if (nextStage == STAGE_DONE) {
                        finishSolve();
                        return true;
                    }
                    if (endOfAxis) System.arraycopy(qPrev, 0, qStepEnd, 0, 4);
                    enterStage(nextStage, nowMs, false);
                    return true;
                }
            }
            return false;
        }

        private boolean handleReturn(float[] qRawRel, long nowMs, int nextAxisStage) {
            if (!hasStillRef) {
                System.arraycopy(qRawRel, 0, qStillRef, 0, 4);
                stillSinceMs = nowMs;
                hasStillRef = true;
                return false;
            }
            if (QuatMath.angleBetween(qStillRef, qRawRel) > STILL_EPS_RAD) {
                System.arraycopy(qRawRel, 0, qStillRef, 0, 4);
                stillSinceMs = nowMs;
                return false;
            }
            long stillDur = nowMs - stillSinceMs;
            boolean nearStart = QuatMath.angleBetween(qBase, qRawRel) <= RETURN_NEAR_RAD;
            boolean awayFromEnd = QuatMath.angleBetween(qStepEnd, qRawRel) >= RETURN_AWAY_RAD;
            if ((nearStart && stillDur >= RETURN_NEAR_HOLD_MS)
                    || (awayFromEnd && stillDur >= RETURN_STILL_HOLD_MS)) {
                enterStage(nextAxisStage, nowMs, true);
                return true;
            }
            return false;
        }

        private void finishSolve() {
            result = solve(yawAcc, pitchAcc, rollAcc);
            stage = result.isOk() ? STAGE_DONE : STAGE_ERROR;
        }
    }

    /** 3x3 实对称矩阵 Jacobi 特征分解（精度优于 1e-7，零外部依赖）。 */
    static void jacobi3x3(double a00, double a01, double a02, double a11, double a12, double a22,
            double[] outVals, double[] outVecsColMajor) {
        double[][] a = {
                { a00, a01, a02 },
                { a01, a11, a12 },
                { a02, a12, a22 }
        };
        double[][] v = {
                { 1.0, 0.0, 0.0 },
                { 0.0, 1.0, 0.0 },
                { 0.0, 0.0, 1.0 }
        };
        for (int iter = 0; iter < 24; iter++) {
            int p = 0, q = 1;
            double maxOff = Math.abs(a[0][1]);
            if (Math.abs(a[0][2]) > maxOff) { maxOff = Math.abs(a[0][2]); p = 0; q = 2; }
            if (Math.abs(a[1][2]) > maxOff) { maxOff = Math.abs(a[1][2]); p = 1; q = 2; }
            if (maxOff < 1e-12) break;

            double app = a[p][p], aqq = a[q][q], apq = a[p][q];
            double tau = (aqq - app) / (2.0 * apq);
            double t = tau >= 0.0
                    ? 1.0 / (tau + Math.sqrt(1.0 + tau * tau))
                    : -1.0 / (-tau + Math.sqrt(1.0 + tau * tau));
            double c = 1.0 / Math.sqrt(1.0 + t * t);
            double s = t * c;

            a[p][p] = app - t * apq;
            a[q][q] = aqq + t * apq;
            a[p][q] = a[q][p] = 0.0;

            int r = 3 - p - q;
            double arp = a[r][p], arq = a[r][q];
            a[r][p] = a[p][r] = c * arp - s * arq;
            a[r][q] = a[q][r] = s * arp + c * arq;

            for (int i = 0; i < 3; i++) {
                double vip = v[i][p], viq = v[i][q];
                v[i][p] = c * vip - s * viq;
                v[i][q] = s * vip + c * viq;
            }
        }
        for (int k = 0; k < 3; k++) {
            outVals[k] = a[k][k];
            outVecsColMajor[k * 3] = v[0][k];
            outVecsColMajor[k * 3 + 1] = v[1][k];
            outVecsColMajor[k * 3 + 2] = v[2][k];
        }
    }

    /** 编码为 SharedPreferences 单行字符串（w,x,y,z,orthoDeg,residualDeg）。 */
    public static String encode(Result r) {
        if (r == null || !r.isOk() || r.qCal == null || r.qCal.length < 4) return "";
        return String.format(Locale.ROOT, "%.6f,%.6f,%.6f,%.6f,%.2f,%.2f",
                r.qCal[0], r.qCal[1], r.qCal[2], r.qCal[3], r.orthoDeg, r.residualDeg);
    }

    /** 解码已保存的校准字符串（兼容旧 5 字段与新 6 字段），损坏或空串返回 null。 */
    public static Result decode(String raw) {
        if (raw == null || raw.isEmpty()) return null;
        String[] p = raw.trim().split(",");
        if (p.length < 4) return null;
        try {
            float[] q = new float[] {
                    Float.parseFloat(p[0]),
                    Float.parseFloat(p[1]),
                    Float.parseFloat(p[2]),
                    Float.parseFloat(p[3])
            };
            for (float v : q) {
                if (Float.isNaN(v) || Float.isInfinite(v)) return null;
            }
            float norm2 = q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3];
            if (norm2 < 0.5f || norm2 > 1.5f) return null;
            QuatMath.normalize(q);
            float ortho = p.length >= 5 ? Float.parseFloat(p[4]) : 90f;
            if (Float.isNaN(ortho) || Float.isInfinite(ortho)) ortho = 90f;
            float resDeg = p.length >= 6 ? Float.parseFloat(p[5]) : 0f;
            if (Float.isNaN(resDeg) || Float.isInfinite(resDeg)) resDeg = 0f;
            float[] id = new float[] { 1f, 0f, 0f, 0f };
            float corrDeg = (float) Math.toDegrees(QuatMath.angleBetween(id, q));
            return new Result(ERR_OK, q, corrDeg, ortho, resDeg, 0f, 0f, 0f);
        } catch (NumberFormatException ignored) {
            return null;
        }
    }
}
