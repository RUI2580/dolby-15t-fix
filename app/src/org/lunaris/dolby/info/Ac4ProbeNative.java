package org.lunaris.dolby.info;

/**
 * 2H-7-10c-5a：Ac4Probe.probedCodec 的 Rust 迁移 JNI 入口（手写 extern "C"，
 * 实现见 crates/dolby_app_jni）。原 Ac4Probe.java 保持不动，
 * 调用方 PlaybackReader 在本批次切换 3 处。
 */
public final class Ac4ProbeNative {
    static {
        System.loadLibrary("dolby_app_jni");
    }

    private Ac4ProbeNative() {
    }

    /** Rust: dolby_app::ac4_probe::Ac4Probe::probed_codec(&amp;str)；null → false（与 Ac4Probe.java:47 一致）。 */
    public static native boolean probedCodec(String n);
}
