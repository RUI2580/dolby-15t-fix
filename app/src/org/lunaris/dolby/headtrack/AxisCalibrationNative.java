package org.lunaris.dolby.headtrack;

/**
 * 2H-7-10b：AxisCalibration Rust 迁移的 JNI 入口（手写 extern "C"，
 * 实现见 crates/dolby_app_jni）。原 AxisCalibration.java 保持不动，
 * 调用方在 2H-7-10c 逐点切换。
 */
public final class AxisCalibrationNative {
    static {
        System.loadLibrary("dolby_app_jni");
    }

    private AxisCalibrationNative() {
    }

    /**
     * Rust: dolby_app::axis_calibration::encode(Option&lt;&amp;CalibrationResult&gt;)。
     * 内部按 CalibrationResult::new(error, qCal, 0, ortho, residual, 0, 0, 0) 构造；
     * qCal 为 null 等价 encode(None) → 空串；error 非法（!is_ok）→ 空串。
     */
    public static native String encode(int error, float[] qCal, float orthoDeg, float residualDeg);

    /**
     * Rust: dolby_app::axis_calibration::decode(Option&lt;&amp;str&gt;)。
     * 成功 → [w,x,y,z,orthoDeg,residualDeg]；raw null / 损坏 → null。
     */
    public static native float[] decode(String raw);
}
