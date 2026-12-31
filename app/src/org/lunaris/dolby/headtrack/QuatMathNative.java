package org.lunaris.dolby.headtrack;

/**
 * 2H-7-10a：dolby_app Rust 迁移的 JNI 入口（手写 extern "C"，
 * 实现见 crates/dolby_app_jni）。原 QuatMath.java 保持不动，
 * 调用方在 2H-7-10c 逐点切换。
 */
public final class QuatMathNative {
    static {
        System.loadLibrary("dolby_app_jni");
    }

    private QuatMathNative() {
    }

    /**
     * Rust: dolby_app::quat_math::angle_between(&amp;[f32], &amp;[f32]) -&gt; f32。
     * 任一数组为 null 或长度 &lt; 4 时返回 Float.NaN（输入非法标记）。
     */
    public static native float angleBetween(float[] a, float[] b);

    /**
     * Rust: dolby_app::quat_math::conjugate_transform(&amp;[f32], &amp;[f32], &amp;mut [f32])。
     * 任一数组为 null 或长度 &lt; 4 时返回 null（输入非法标记）。
     */
    public static native float[] conjugateTransform(float[] qCal, float[] qMeas);

    /**
     * Rust: dolby_app::quat_math::slerp(&amp;[f32], &amp;[f32], f32, &amp;mut [f32])。
     * 任一数组为 null 或长度 &lt; 4 时返回 null（输入非法标记）。
     */
    public static native float[] slerp(float[] a, float[] b, float t);
}
