package org.lunaris.dolby.info;

import java.util.List;

/**
 * Public A/B normalization and assertion helper for parity harnesses (pure Java logic, no JNI load).
 *
 * Conventions encoded explicitly:
 * 1) Java object domain -> wire domain via toWire (never compare Java object identity).
 * 2) No-main-track sentinel is literal "-" on wire vs null in Java ({@link #mainOrDash} / {@link #fromMainOrDash}).
 * 3) API slot version must be stated explicitly: legacy resolve returns 3 slots with inferred "1"/"0",
 *    whereas resolveFull returns 4 slots; passing one into the other's assertion throws immediately.
 * 4) Wire values are compared as raw wire plaintext (no outer hex(D') wrapper).
 */
public final class ParityWireAssert {
    public enum BoolFormat { TRUE_FALSE, ONE_ZERO }

    private ParityWireAssert() {}

    /** Java Playing -> P1 wire; null stays null (null input sentinel, never a P1 record). */
    public static String playingToWire(AudioDump.Playing p) {
        return p == null ? null : PlayingCodec.toWire(p);
    }

    /** Java main(List) result (null when none) -> wire main result ("-" when none). */
    public static String mainOrDash(AudioDump.Playing javaMain) {
        return javaMain == null ? "-" : PlayingCodec.toWire(javaMain);
    }

    /** Wire main result ("-" or P1, or null on failure) -> Java Playing; "-" and null map to Java null. */
    public static AudioDump.Playing fromMainOrDash(String wire) {
        if (wire == null || "-".equals(wire)) return null;
        return PlayingCodec.fromWire(wire);
    }

    /** Java parse(dump) list -> PL1 wire; null list maps to null. */
    public static String listToPl1(List<AudioDump.Playing> list) {
        return list == null ? null : PlayingCodec.listToWire(list);
    }

    /** PL1 wire -> List<Playing> (or null on invalid wire). */
    public static List<AudioDump.Playing> listFromPl1(String pl1) {
        return pl1 == null ? null : PlayingCodec.listFromWire(pl1);
    }

    /** Java key(Playing) result for reference oracle; null Playing -> null key. */
    public static String javaKey(AudioDump.Playing p) {
        return p == null ? null : AudioDump.key(p);
    }

    public static void assertEq(String label, Object expected, Object actual) {
        boolean eq = expected == null ? actual == null : expected.equals(actual);
        if (!eq) {
            throw new AssertionError("PARITY FAIL [" + label + "]\n expected=" + expected + "\n actual  =" + actual);
        }
    }

    /** Compare a Native main/parseMain wire result against Java main(Playing) with explicit "-" normalization. */
    public static void assertMainOrParseMain(String label, String nativeWire, AudioDump.Playing javaMain) {
        assertEq(label + " (main wire vs Java-to-wire)", mainOrDash(javaMain), nativeWire);
    }

    public static void assertKey(String label, String nativeKey, AudioDump.Playing javaPlaying) {
        assertEq(label + " (key)", javaKey(javaPlaying), nativeKey);
    }

    /** Strictly assert legacy 3-slot AudioFormatNative.resolve shape and values (inferred "1"/"0"). */
    public static void assertResolveV1(String label, String[] got3, String expKind, String expDecoder, boolean expInferred) {
        if (got3 == null || got3.length != 3) {
            throw new AssertionError("PARITY FAIL [" + label + "] expected 3-slot resolve array, got "
                    + (got3 == null ? "null" : "len=" + got3.length) + " (wrong API version passed to assertResolveV1)");
        }
        assertEq(label + " kind", expKind, got3[0]);
        assertEq(label + " decoder", expDecoder, got3[1]);
        assertEq(label + " inferred(1/0)", expInferred ? "1" : "0", got3[2]);
    }

    /** Strictly assert resolveFull 4-slot array shape (values checked by caller via SourceCodec / PlaybackFormat). */
    public static void assertResolveFullShape(String label, String[] got4) {
        if (got4 == null || got4.length != 4) {
            throw new AssertionError("PARITY FAIL [" + label + "] expected 4-slot resolveFull array, got "
                    + (got4 == null ? "null" : "len=" + got4.length));
        }
        assertBoolToken(label + " slot[3] inferred", got4[3], BoolFormat.TRUE_FALSE);
    }

    /** Strictly validate a boolean wire token for the stated format; never silently mixes true/false with 1/0. */
    public static String normalizeBool(String label, String token, BoolFormat format) {
        assertBoolToken(label, token, format);
        return token;
    }

    private static void assertBoolToken(String label, String token, BoolFormat format) {
        if (BoolFormat.TRUE_FALSE == format) {
            if (!"true".equals(token) && !"false".equals(token)) {
                throw new AssertionError("PARITY FAIL [" + label + "] expected true/false token, got " + token);
            }
        } else if (!"1".equals(token) && !"0".equals(token)) {
            throw new AssertionError("PARITY FAIL [" + label + "] expected 1/0 token, got " + token);
        }
    }
}
