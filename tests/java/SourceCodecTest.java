package org.lunaris.dolby.info;

import java.nio.charset.StandardCharsets;
import java.util.Objects;

/**
 * 2H-7-10c-5b-2：SourceCodec（D' 明文 wire）Java 侧单测。
 * 期望值取自 crates/dolby_app/src/playback_format.rs 的 source_codec_tests 与 D' 格式定义。
 * 与 SourceCodec 同包以直接调用 package-private API；不依赖 JUnit。
 */
public final class SourceCodecTest {
    private static int cases = 0;
    private static int asserts = 0;

    private static void eq(Object exp, Object got, String what) {
        if (!Objects.equals(exp, got)) {
            throw new AssertionError("FAIL: " + what + "\n  exp=" + exp + "\n  got=" + got);
        }
        asserts++;
    }

    private static void isTrue(boolean cond, String what) {
        if (!cond) {
            throw new AssertionError("FAIL: " + what);
        }
        asserts++;
    }

    private static AudioText.Source src(String kind, int channels, int rate, int bits, long bitrate,
            boolean average, int objects, boolean header) {
        AudioText.Source s = new AudioText.Source();
        s.kind = kind;
        s.channels = channels;
        s.rate = rate;
        s.bits = bits;
        s.bitrate = bitrate;
        s.average = average;
        s.objects = objects;
        s.header = header;
        return s;
    }

    private static void sameSource(AudioText.Source exp, AudioText.Source got, String what) {
        isTrue(got != null, what + ": decoded non-null");
        eq(exp.kind, got.kind, what + ".kind");
        eq(exp.channels, got.channels, what + ".channels");
        eq(exp.rate, got.rate, what + ".rate");
        eq(exp.bits, got.bits, what + ".bits");
        eq(exp.bitrate, got.bitrate, what + ".bitrate");
        eq(exp.average, got.average, what + ".average");
        eq(exp.objects, got.objects, what + ".objects");
        eq(exp.header, got.header, what + ".header");
    }

    private static void encodeMatchesGoldenWireFormat() {
        AudioText.Source s = src("AAC", 2, 48000, 0, 768000L, false, 0, true);
        eq("414143\u00022\u000248000\u00020\u0002768000\u0002false\u00020\u0002true",
                SourceCodec.encode(s), "golden wire row AAC");
        cases++;
    }

    private static void encodeNullKindUsesDash() {
        AudioText.Source s = src(null, 2, 48000, 16, 128000L, true, 0, false);
        eq("-\u00022\u000248000\u000216\u0002128000\u0002true\u00020\u0002false",
                SourceCodec.encode(s), "null kind slot is '-'");
        cases++;
    }

    private static void encodeUnicodeKindUsesUtf8Hex() {
        AudioText.Source s = src("杜比 AC4", 8, 96000, 24, 1234567L, false, 3, true);
        eq("e69d9ce6af9420414334\u00028\u000296000\u000224\u00021234567\u0002false\u00023\u0002true",
                SourceCodec.encode(s), "UTF-8 hex lower-case for Chinese kind");
        cases++;
    }

    private static void encodeEmojiKindUsesUtf8Hex() {
        AudioText.Source s = src("A😀中", 2, 48000, 16, 0L, true, 1, false);
        eq("41f09f9880e4b8ad\u00022\u000248000\u000216\u00020\u0002true\u00021\u0002false",
                SourceCodec.encode(s), "UTF-8 hex lower-case for emoji (4-byte) kind");
        cases++;
    }

    private static void encodeEmptyKindAndZeroFields() {
        AudioText.Source s = src("", 0, 0, 0, 0L, false, 0, false);
        String enc = "\u00020\u00020\u00020\u00020\u0002false\u00020\u0002false";
        eq(enc, SourceCodec.encode(s), "empty kind is an empty hex slot, zero numbers stay decimal");
        sameSource(s, SourceCodec.decode(enc), "empty kind roundtrip");
        cases++;
    }

    private static void nullSourceIsSingleDash() {
        eq("-", SourceCodec.encode(null), "encode(null)");
        eq(null, SourceCodec.decode("-"), "decode('-')");
        eq(null, SourceCodec.decode(null), "decode(null)");
        cases++;
    }

    private static void roundTripAllFieldsExtremes() {
        AudioText.Source s = src("杜比 AC4", Integer.MAX_VALUE, Integer.MIN_VALUE, -1, Long.MAX_VALUE,
                true, Integer.MIN_VALUE, false);
        sameSource(s, SourceCodec.decode(SourceCodec.encode(s)), "extremes");
        AudioText.Source s2 = src("", Integer.MIN_VALUE, Integer.MAX_VALUE, Integer.MIN_VALUE, Long.MIN_VALUE,
                false, Integer.MAX_VALUE, true);
        sameSource(s2, SourceCodec.decode(SourceCodec.encode(s2)), "extremes2");
        cases++;
    }

    private static void roundTripFlagAndObjectCombinations() {
        int n = 0;
        for (boolean avg : new boolean[] {false, true}) {
            for (boolean header : new boolean[] {false, true}) {
                for (int objects : new int[] {0, 1, 3, 16}) {
                    AudioText.Source s = src(objects % 2 == 0 ? "AC4" : null, 1 + objects, 44100 + objects,
                            objects, (long) objects * 1000L, avg, objects, header);
                    String enc = SourceCodec.encode(s);
                    sameSource(s, SourceCodec.decode(enc), "combo avg=" + avg + " header=" + header + " objects=" + objects);
                    eq(avg, enc.contains("\u0002true\u0002"), "average literal true/false at avg=" + avg);
                    n++;
                }
            }
        }
        eq(16, n, "all 16 flag/object combinations exercised");
        cases++;
    }

    private static void fromNativeRebuildsPlaybackFormat() {
        AudioText.Source s = src("AAC", 2, 48000, 0, 768000L, false, 0, true);
        String raw = SourceCodec.encode(s);
        PlaybackFormat pf = SourceCodec.fromNative(new String[] {"414143", "e69d9ce6af9420414334", raw, "true"});
        isTrue(pf != null, "fromNative returned a PlaybackFormat");
        if (pf != null) {
            eq("AAC", pf.kind, "pf.kind decoded from hex");
            eq("杜比 AC4", pf.decoder, "pf.decoder decoded from UTF-8 hex");
            sameSource(s, pf.source, "pf.source from raw D' slot");
            eq(true, pf.inferred, "pf.inferred from literal true");
        }
        cases++;
    }

    private static void fromNativeNullSlotsAndLiteralInferred() {
        PlaybackFormat pf = SourceCodec.fromNative(new String[] {"-", "-", "-", "false"});
        isTrue(pf != null, "fromNative handles all-null slots");
        if (pf != null) {
            eq(null, pf.kind, "dash kind -> null");
            eq(null, pf.decoder, "dash decoder -> null");
            eq(null, pf.source, "dash source -> null");
            eq(false, pf.inferred, "inferred false");
        }
        PlaybackFormat pf2 = SourceCodec.fromNative(new String[] {"-", "-", "-", "TRUE"});
        isTrue(pf2 != null, "fromNative non-null for TRUE");
        if (pf2 != null) {
            eq(false, pf2.inferred, "inferred is exact literal \"true\" only");
        }
        cases++;
    }

    private static void fromNativeRejectsNullAndWrongShape() {
        eq(null, SourceCodec.fromNative(null), "fromNative(null)");
        eq(null, SourceCodec.fromNative(new String[0]), "fromNative(len 0)");
        eq(null, SourceCodec.fromNative(new String[] {"-", "-", "-"}), "fromNative(len 3)");
        eq(null, SourceCodec.fromNative(new String[] {"-", "-", "-", "false", "extra"}), "fromNative(len 5)");
        cases++;
    }

    private static void decodeRejectsMalformedDPrime() {
        eq(null, SourceCodec.decode(""), "empty string is not a Source");
        eq(null, SourceCodec.decode("abc"), "single field");
        eq(null, SourceCodec.decode("a\u0002b"), "two fields");
        eq(null, SourceCodec.decode("41\u0002x\u00020\u00020\u00020\u0002false\u00020\u0002false"),
                "non-numeric channels");
        eq(null, SourceCodec.decode("41\u00022\u000248000\u000216\u0002x\u0002false\u00020\u0002false"),
                "non-numeric bitrate");
        eq(null, SourceCodec.decode("41\u00022\u000248000\u000216\u00020\u0002false\u0002x\u0002false"),
                "non-numeric objects");
        cases++;
    }

    private static void strHexRoundTrip() {
        eq("-", SourceCodec.encStr(null), "encStr(null)");
        eq(null, SourceCodec.decStr("-"), "decStr('-')");
        eq(null, SourceCodec.decStr(null), "decStr(null)");
        eq("", SourceCodec.encStr(""), "encStr('') stays empty");
        eq("", SourceCodec.decStr(""), "decStr('') stays empty");
        String s = "杜比 AC4 😀";
        String h = SourceCodec.encStr(s);
        eq(s, SourceCodec.decStr(h), "UTF-8 hex roundtrip");
        isTrue(h.matches("[0-9a-f]+"), "encStr output is lower-case ASCII hex: " + h);
        cases++;
    }

    public static void main(String[] args) {
        encodeMatchesGoldenWireFormat();
        encodeNullKindUsesDash();
        encodeUnicodeKindUsesUtf8Hex();
        encodeEmojiKindUsesUtf8Hex();
        encodeEmptyKindAndZeroFields();
        nullSourceIsSingleDash();
        roundTripAllFieldsExtremes();
        roundTripFlagAndObjectCombinations();
        fromNativeRebuildsPlaybackFormat();
        fromNativeNullSlotsAndLiteralInferred();
        fromNativeRejectsNullAndWrongShape();
        decodeRejectsMalformedDPrime();
        strHexRoundTrip();
        if (cases < 8) {
            throw new AssertionError("too few cases: " + cases);
        }
        System.out.println("SourceCodecTest OK: " + cases + " cases, " + asserts + " assertions");
    }

    private SourceCodecTest() {
    }
}
