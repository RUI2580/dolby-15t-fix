package org.lunaris.dolby.info;

/**
 * 2H-7-10b：PlaybackFormat Rust 迁移的 JNI 入口（手写 extern "C"，
 * 实现见 crates/dolby_app_jni）。原 PlaybackFormat.java 保持不动，
 * 调用方在 2H-7-10c 逐点切换。
 */
public final class AudioFormatNative {
    static {
        System.loadLibrary("dolby_app_jni");
    }

    private AudioFormatNative() {
    }

    /** Rust: dolby_app::playback_format::compat(Option&lt;&amp;str&gt;, Option&lt;&amp;str&gt;)；null 透传为 None。 */
    public static native boolean compat(String a, String b);

    /**
     * Rust: dolby_app::playback_format::resolve(format, names, local, extracted)
     * （local/extracted 暂传 null，Source 载体接口随 2H-7-10c 需要再加）。
     * 返回 String[3] = {kind, decoder, inferred:"1"/"0"}，元素可为 null。
     * names 为 null 视为 None；names 含 null 元素按空串处理。
     */
    public static native String[] resolve(int format, String[] names);

    /**
     * 2H-7-10c-5b：完整 resolve，Source 以 D' 编码串传入（SourceCodec.encode，"-" = null）。
     * 返回 String[4] = {hex(kind)|"-", hex(decoder)|"-", sourceEnc|"-", "true"/"false"}。
     * names 为 null 视为无编解码器名；简化版 resolve(int, String[]) 保留不动。
     */
    public static native String[] resolveFull(int format, String[] names, String localEnc, String extractedEnc);
}
