package org.lunaris.dolby.headtrack;

/**
 * 四元数与姿态数学工具。不依赖安卓类，可在电脑上单测。
 * 世界坐标系（右手系）：+X 右耳，+Y 头顶，-Z 正前方（鼻尖）。
 */
public final class QuatMath {
    private QuatMath() {}

    public static void identity(float[] q) {
        q[0] = 1f; q[1] = 0f; q[2] = 0f; q[3] = 0f; // w, x, y, z
    }

    public static void normalize(float[] q) {
        float n = (float) Math.sqrt(q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]);
        if (n < 1e-6f) {
            identity(q);
            return;
        }
        float inv = 1f / n;
        q[0] *= inv; q[1] *= inv; q[2] *= inv; q[3] *= inv;
    }

    /**
     * 将 Android Sensor.TYPE_HEAD_TRACKER / AOSP libheadtracking 的旋转向量 [rx, ry, rz]（弧度，轴角）
     * 映射到我们的世界坐标系四元数 [w, x, y, z]。
     * AOSP libheadtracking / 蓝牙头追（右手系）：+X 鼻尖正前（绕 X 为 Roll），+Y 左耳（绕 Y 为 Pitch，正=低头、负=抬头），+Z 头顶（绕 Z 为 Yaw，正=左转）。
     * 世界系（右手系，+X 右耳, +Y 头顶, -Z 鼻尖正前）：(+X, +Y, +Z) = (-Y_s, +Z_s, -X_s)，行列式为 +1（保右手系）。
     */
    public static void fromHeadTrackerVec(float rx, float ry, float rz, float[] out) {
        float wx = -ry;
        float wy = rz;
        float wz = -rx;
        fromAxisAngleVec(wx, wy, wz, out);
    }

    /**
     * 将世界坐标系四元数 [w, x, y, z] 反向转换回 Android / AOSP libheadtracking 的旋转向量 [rx, ry, rz]（弧度，轴角）。
     * 与 fromHeadTrackerVec 严格互逆：rx = -wz, ry = -wx, rz = +wy。
     */
    public static void toHeadTrackerVec(float[] q, float[] outVec3) {
        float w = q[0], x = q[1], y = q[2], z = q[3];
        if (w < 0f) {
            w = -w; x = -x; y = -y; z = -z;
        }
        float sinHalf = (float) Math.sqrt(x * x + y * y + z * z);
        if (sinHalf < 1e-6f) {
            outVec3[0] = 0f; outVec3[1] = 0f; outVec3[2] = 0f;
            return;
        }
        float angle = 2f * (float) Math.atan2(sinHalf, w);
        float s = angle / sinHalf;
        float wx = x * s, wy = y * s, wz = z * s;
        outVec3[0] = -wz;
        outVec3[1] = -wx;
        outVec3[2] = wy;
    }

    /** 轴角向量（长度=弧度）转单位四元数。 */
    public static void fromAxisAngleVec(float vx, float vy, float vz, float[] out) {
        float angle = (float) Math.sqrt(vx * vx + vy * vy + vz * vz);
        if (angle < 1e-6f) {
            identity(out);
            return;
        }
        float half = 0.5f * angle;
        float s = (float) Math.sin(half) / angle;
        out[0] = (float) Math.cos(half);
        out[1] = vx * s;
        out[2] = vy * s;
        out[3] = vz * s;
        normalize(out);
    }

    /** 单位四元数转世界系轴角向量 [vx, vy, vz]（长度=弧度，[0, pi]）。 */
    public static void toAxisAngleVec(float[] q, float[] outVec3) {
        float w = q[0], x = q[1], y = q[2], z = q[3];
        if (w < 0f) {
            w = -w; x = -x; y = -y; z = -z;
        }
        float sinHalf = (float) Math.sqrt(x * x + y * y + z * z);
        if (sinHalf < 1e-6f) {
            outVec3[0] = 0f; outVec3[1] = 0f; outVec3[2] = 0f;
            return;
        }
        float angle = 2f * (float) Math.atan2(sinHalf, w);
        float s = angle / sinHalf;
        outVec3[0] = x * s;
        outVec3[1] = y * s;
        outVec3[2] = z * s;
    }

    /**
     * 相似变换（坐标系基变换）：out = qCal * qMeas * conj(qCal)。
     * 用于把传感器/佩戴偏角坐标系下的相对旋转映射回真实人体解剖坐标系。
     * 允许 out 与 qMeas 重叠。
     */
    public static void conjugateTransform(float[] qCal, float[] qMeas, float[] out) {
        float cw = qCal[0], cx = qCal[1], cy = qCal[2], cz = qCal[3];
        float mw = qMeas[0], mx = qMeas[1], my = qMeas[2], mz = qMeas[3];
        // t = qCal * qMeas
        float tw = cw * mw - cx * mx - cy * my - cz * mz;
        float tx = cw * mx + cx * mw + cy * mz - cz * my;
        float ty = cw * my - cx * mz + cy * mw + cz * mx;
        float tz = cw * mz + cx * my - cy * mx + cz * mw;
        // out = t * conj(qCal)
        out[0] = tw * cw + tx * cx + ty * cy + tz * cz;
        out[1] = -tw * cx + tx * cw - ty * cz + tz * cy;
        out[2] = -tw * cy + tx * cz + ty * cw - tz * cx;
        out[3] = -tw * cz - tx * cy + ty * cx + tz * cw;
        normalize(out);
    }

    /**
     * 欧拉角（度）转四元数（内在 Y-X-Z 顺序）：
     * yawDeg: 正=向左转头（绕 +Y）
     * pitchDeg: 正=抬头（绕 +X）
     * rollDeg: 正=右耳下倾（绕 -Z，即绕 +Z 旋转 -roll）
     */
    public static void fromEulerDeg(float yawDeg, float pitchDeg, float rollDeg, float[] out) {
        double hy = Math.toRadians(yawDeg) * 0.5;
        double hp = Math.toRadians(pitchDeg) * 0.5;
        double hr = Math.toRadians(-rollDeg) * 0.5;
        float cy = (float) Math.cos(hy), sy = (float) Math.sin(hy);
        float cp = (float) Math.cos(hp), sp = (float) Math.sin(hp);
        float cr = (float) Math.cos(hr), sr = (float) Math.sin(hr);
        // q = qY * qX * qZ
        out[0] = cy * cp * cr + sy * sp * sr;
        out[1] = cy * sp * cr + sy * cp * sr;
        out[2] = sy * cp * cr - cy * sp * sr;
        out[3] = cy * cp * sr - sy * sp * cr;
        normalize(out);
    }

    /** 共轭（单位四元数的逆）。 */
    public static void conjugate(float[] q, float[] out) {
        out[0] = q[0];
        out[1] = -q[1];
        out[2] = -q[2];
        out[3] = -q[3];
    }

    /** out = a * b（允许 out 与 a 或 b 重叠）。 */
    public static void multiply(float[] a, float[] b, float[] out) {
        float w = a[0] * b[0] - a[1] * b[1] - a[2] * b[2] - a[3] * b[3];
        float x = a[0] * b[1] + a[1] * b[0] + a[2] * b[3] - a[3] * b[2];
        float y = a[0] * b[2] - a[1] * b[3] + a[2] * b[0] + a[3] * b[1];
        float z = a[0] * b[3] + a[1] * b[2] - a[2] * b[1] + a[3] * b[0];
        out[0] = w; out[1] = x; out[2] = y; out[3] = z;
    }

    /** 相对旋转：out = conj(ref) * cur。 */
    public static void relative(float[] ref, float[] cur, float[] out) {
        float rw = ref[0], rx = -ref[1], ry = -ref[2], rz = -ref[3];
        float w = rw * cur[0] - rx * cur[1] - ry * cur[2] - rz * cur[3];
        float x = rw * cur[1] + rx * cur[0] + ry * cur[3] - rz * cur[2];
        float y = rw * cur[2] - rx * cur[3] + ry * cur[0] + rz * cur[1];
        float z = rw * cur[3] + rx * cur[2] - ry * cur[1] + rz * cur[0];
        out[0] = w; out[1] = x; out[2] = y; out[3] = z;
        normalize(out);
    }

    /** 球面线性插值（最短路径）。 */
    public static void slerp(float[] a, float[] b, float t, float[] out) {
        float dot = a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3];
        float bw = b[0], bx = b[1], by = b[2], bz = b[3];
        if (dot < 0f) {
            dot = -dot;
            bw = -bw; bx = -bx; by = -by; bz = -bz;
        }
        float s0, s1;
        if (dot > 0.9995f) {
            s0 = 1f - t;
            s1 = t;
        } else {
            double theta = Math.acos(Math.min(1.0, dot));
            double sinT = Math.sin(theta);
            s0 = (float) (Math.sin((1.0 - t) * theta) / sinT);
            s1 = (float) (Math.sin(t * theta) / sinT);
        }
        out[0] = s0 * a[0] + s1 * bw;
        out[1] = s0 * a[1] + s1 * bx;
        out[2] = s0 * a[2] + s1 * by;
        out[3] = s0 * a[3] + s1 * bz;
        normalize(out);
    }

    /** 3x3 行优先正交旋转矩阵 m[9] 转单位四元数（Shepperd 方法，与 toMatrix3 严格互逆）。 */
    public static void fromMatrix3(float[] m, float[] out) {
        float tr = m[0] + m[4] + m[8];
        if (tr > 0f) {
            float s = 2f * (float) Math.sqrt(tr + 1f);
            out[0] = 0.25f * s;
            out[1] = (m[7] - m[5]) / s;
            out[2] = (m[2] - m[6]) / s;
            out[3] = (m[3] - m[1]) / s;
        } else if (m[0] > m[4] && m[0] > m[8]) {
            float s = 2f * (float) Math.sqrt(Math.max(1e-12f, 1f + m[0] - m[4] - m[8]));
            out[0] = (m[7] - m[5]) / s;
            out[1] = 0.25f * s;
            out[2] = (m[1] + m[3]) / s;
            out[3] = (m[2] + m[6]) / s;
        } else if (m[4] > m[8]) {
            float s = 2f * (float) Math.sqrt(Math.max(1e-12f, 1f + m[4] - m[0] - m[8]));
            out[0] = (m[2] - m[6]) / s;
            out[1] = (m[1] + m[3]) / s;
            out[2] = 0.25f * s;
            out[3] = (m[5] + m[7]) / s;
        } else {
            float s = 2f * (float) Math.sqrt(Math.max(1e-12f, 1f + m[8] - m[0] - m[4]));
            out[0] = (m[3] - m[1]) / s;
            out[1] = (m[2] + m[6]) / s;
            out[2] = (m[5] + m[7]) / s;
            out[3] = 0.25f * s;
        }
        if (out[0] < 0f) {
            out[0] = -out[0]; out[1] = -out[1]; out[2] = -out[2]; out[3] = -out[3];
        }
        normalize(out);
    }

    /** 四元数转 3x3 行优先旋转矩阵 m[9]。 */
    public static void toMatrix3(float[] q, float[] m) {
        float w = q[0], x = q[1], y = q[2], z = q[3];
        float xx = x * x, yy = y * y, zz = z * z;
        float xy = x * y, xz = x * z, yz = y * z;
        float wx = w * x, wy = w * y, wz = w * z;
        m[0] = 1f - 2f * (yy + zz);
        m[1] = 2f * (xy - wz);
        m[2] = 2f * (xz + wy);
        m[3] = 2f * (xy + wz);
        m[4] = 1f - 2f * (xx + zz);
        m[5] = 2f * (yz - wx);
        m[6] = 2f * (xz - wy);
        m[7] = 2f * (yz + wx);
        m[8] = 1f - 2f * (xx + yy);
    }

    /**
     * 提取直觉欧拉角 [yawDeg, pitchDeg, rollDeg]：
     * yawDeg: 正=向左转，负=向右转（[-180, 180]）
     * pitchDeg: 正=抬头，负=低头（[-90, 90]）
     * rollDeg: 正=右耳下倾，负=左耳下倾（[-180, 180]）
     */
    public static void toEulerDeg(float[] q, float[] outDeg) {
        float[] m = new float[9];
        toMatrix3(q, m);
        // 与 fromEulerDeg (R = Ry(yaw) * Rx(pitch) * Rz(-roll)) 严格互逆：
        // m[5] = -sin(pitch), m[2] = sin(yaw)*cos(pitch), m[8] = cos(yaw)*cos(pitch)
        // m[3] = cos(pitch)*sin(-roll), m[4] = cos(pitch)*cos(-roll)
        float sinP = clamp(-m[5], -1f, 1f);
        float pitch = (float) Math.toDegrees(Math.asin(sinP));
        float yaw;
        float roll;
        if (Math.abs(sinP) < 0.999f) {
            yaw = (float) Math.toDegrees(Math.atan2(m[2], m[8]));
            roll = (float) -Math.toDegrees(Math.atan2(m[3], m[4]));
        } else {
            yaw = (float) Math.toDegrees(Math.atan2(-m[6], m[0]));
            roll = 0f;
        }
        outDeg[0] = yaw;
        outDeg[1] = pitch;
        outDeg[2] = roll;
    }

    /** 两个单位四元数之间的最小旋转夹角（弧度，[0, pi]）。 */
    public static float angleBetween(float[] a, float[] b) {
        float dot = Math.abs(a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3]);
        return (float) (2.0 * Math.acos(clamp(dot, 0f, 1f)));
    }

    public static float clamp(float v, float lo, float hi) {
        return v < lo ? lo : Math.min(v, hi);
    }
}
