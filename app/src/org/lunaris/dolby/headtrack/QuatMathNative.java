package org.lunaris.dolby.headtrack;

/**
 * 2H-7-10a：dolby_app Rust 迁移的 JNI 入口（手写 extern "C"，
 * 实现见 crates/dolby_app_jni）。原 QuatMath.java 保持不动。
 *
 * 2H-7-10c-1 规划结论：本类 3 个 native 方法（angleBetween/slerp/
 * conjugateTransform）当前无调用方，保留为已知可用 JNI 管道——它们服务的
 * 是传感器回调热路径，float[4] 数组拷贝开销大于 Rust 端极简算术收益，
 * 刻意不切。请勿当作漏切顺手把 QuatMath 调用方迁过来。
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
