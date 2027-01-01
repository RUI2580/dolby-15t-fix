package org.lunaris.dolby.info;

/**
 * JNI bridge for AudioDump's Playing pipeline (2H-7-11-4a). Wire strings are
 * raw P1/PL1 plaintext; see crates/dolby_app/src/wire_format.md.
 */
public final class AudioDumpNative {
    static {
        System.loadLibrary("dolby_app_jni");
    }

    private AudioDumpNative() {}

    /** dumpsys text → PL1; null input or native failure → null. */
    public static native String parse(String dump);

    /** P1 → original raw ASCII AudioDump.key feature string; invalid input → null. */
    public static native String key(String playingWire);

    /** PL1 → selected P1, or literal "-" when a valid list has no eligible track; invalid input → null. */
    public static native String main(String playingsWire);

    /** Fused parse+main: dumpsys text → P1, or literal "-" when no track wins; null input → null. */
    public static native String parseMain(String dump);

    /** Java AudioDump.playerExclusive(text, pid): null text or non-positive pid → false. */
    public static native boolean playerExclusive(String text, int pid);
}
