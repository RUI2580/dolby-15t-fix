package org.lunaris.dolby.info;

/**
 * 2H-7-10a：dolby_app Rust 迁移的 JNI 入口（手写 extern "C"，
 * 实现见 crates/dolby_app_jni）。原 AudioNames.java 保持不动，
 * 调用方在 2H-7-10c 逐点切换。
 */
public final class AudioNamesNative {
    static {
        System.loadLibrary("dolby_app_jni");
    }

    private AudioNamesNative() {
    }

    /**
     * Rust: dolby_app::audio_names::codec_kind(Option&lt;&amp;str&gt;) -&gt; Option&lt;&amp;'static str&gt;。
     * name 为 null 时返回 null；空串与普通字符串原样透传给 Rust 判定。
     */
    public static native String codecKind(String name);
}
