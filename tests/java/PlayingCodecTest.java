package org.lunaris.dolby.info;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.List;
import java.util.Objects;

/** Pure-Java unit tests for the package-private P1/PL1 codec (no JNI needed). */
public final class PlayingCodecTest {
    private static final String FS = "\u0002";
    private static int cases = 0;
    private static int asserts = 0;

    private static void eq(Object exp, Object got, String what) {
        if (!Objects.equals(exp, got)) {
            throw new AssertionError("FAIL " + what + "\n exp=" + exp + "\n got=" + got);
        }
        asserts++;
    }

    private static void isTrue(boolean cond, String what) {
        if (!cond) throw new AssertionError("FAIL " + what);
        asserts++;
    }

    private static AudioDump.Playing mk(int tt, int tr, int hf, long hm, long dev,
            int pid, int uid, int session, int id, int port, int fmt, long mask, int rate,
            int usage, boolean muted, boolean dap) {
        AudioDump.Playing p = new AudioDump.Playing();
        p.threadType = tt; p.threadRate = tr; p.halFormat = hf; p.halMask = hm; p.devices = dev;
        p.pid = pid; p.uid = uid; p.session = session; p.id = id; p.port = port;
        p.format = fmt; p.mask = mask; p.rate = rate; p.usage = usage; p.muted = muted; p.dap = dap;
        return p;
    }

    private static String[] zeroFields() {
        String[] f = new String[16];
        Arrays.fill(f, 0, 14, "0");
        f[14] = "false"; f[15] = "false";
        return f;
    }

    private static String rawP1(String[] f) { return "P1" + FS + String.join(FS, f); }
    private static String rawPl1(String n, String... recs) {
        StringBuilder b = new StringBuilder("PL1").append(FS).append(n);
        for (String r : recs) b.append(FS).append(r);
        return b.toString();
    }
    private static String withField(int idx, String v) {
        String[] f = zeroFields(); f[idx] = v; return rawP1(f);
    }

    private static void case01_zeroExactAndRoundTrip() {
        AudioDump.Playing p = new AudioDump.Playing();
        StringBuilder w = new StringBuilder("P1");
        for (int i = 0; i < 14; i++) w.append(FS).append('0');
        w.append(FS).append("false").append(FS).append("false");
        eq(w.toString(), PlayingCodec.toWire(p), "zero canonical P1");
        eq(w.toString(), PlayingCodec.toWire(PlayingCodec.fromWire(w.toString())), "zero roundtrip");
        cases++;
    }

    private static void case02_extremeFieldsRoundTrip() {
        AudioDump.Playing p = mk(Integer.MIN_VALUE, Integer.MAX_VALUE, Integer.MIN_VALUE, Long.MIN_VALUE,
                Long.MAX_VALUE, Integer.MAX_VALUE, -1, Integer.MIN_VALUE, -2, 0, -1, Long.MIN_VALUE,
                192000, Integer.MAX_VALUE, true, false);
        String w = PlayingCodec.toWire(p);
        String[] t = w.split(FS, -1);
        eq(17, t.length, "P1 token count");
        eq("-2147483648", t[1], "i32 min slot");
        eq("2147483647", t[2], "i32 max slot");
        eq("-9223372036854775808", t[4], "i64 min slot");
        eq("9223372036854775807", t[5], "i64 max slot");
        eq("true", t[15], "muted slot");
        eq("false", t[16], "dap slot");
        AudioDump.Playing back = PlayingCodec.fromWire(w);
        isTrue(back != null, "extreme decodes");
        eq(w, PlayingCodec.toWire(back), "extreme fields preserved in positions");
        cases++;
    }

    private static void case03_booleanCombinations() {
        for (int bits = 0; bits < 4; bits++) {
            AudioDump.Playing p = mk(0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
                    (bits & 1) != 0, (bits & 2) != 0);
            String w = PlayingCodec.toWire(p);
            AudioDump.Playing b = PlayingCodec.fromWire(w);
            eq(w, PlayingCodec.toWire(b), "bool combo " + bits);
            eq(p.muted, b.muted, "muted " + bits);
            eq(p.dap, b.dap, "dap " + bits);
        }
        isTrue(PlayingCodec.toWire(mk(0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, true, true)).endsWith(FS + "true" + FS + "true"), "both true ending");
        cases++;
    }

    private static void case04_emptyListAndRoundTrip() {
        String w = PlayingCodec.listToWire(Collections.emptyList());
        eq("PL1" + FS + "0", w, "PL1 n=0 exact");
        List<AudioDump.Playing> l = PlayingCodec.listFromWire(w);
        isTrue(l != null && l.isEmpty(), "PL1 n=0 decodes to empty list");
        eq(w, PlayingCodec.listToWire(l), "empty re-encode");
        cases++;
    }

    private static void case05_singleAndManyPreserveOrderAndDuplicates() {
        AudioDump.Playing a = mk(0, 48000, 2, 3, 2, 1234, 10361, 42, 7, 3, 0x01000000, 3, 48000, 1, false, true);
        AudioDump.Playing b = mk(-1, Integer.MIN_VALUE, 9, Long.MAX_VALUE, Long.MIN_VALUE, -3, -4, -5, -6, -7, -8, Long.MIN_VALUE, 192000, 14, true, false);
        List<AudioDump.Playing> list = Arrays.asList(a, b, a);
        String w = PlayingCodec.listToWire(list);
        eq(2 + 16 * 3, w.split(FS, -1).length, "PL1 token count 2+16*n");
        eq(w, PlayingCodec.listToWire(PlayingCodec.listFromWire(w)), "PL1 order/duplicates roundtrip");
        eq(a.pid, PlayingCodec.listFromWire(w).get(2).pid, "third record is duplicate of first");
        String one = PlayingCodec.listToWire(Collections.singletonList(b));
        eq(PlayingCodec.toWire(b), PlayingCodec.toWire(PlayingCodec.listFromWire(one).get(0)), "n=1 record");
        cases++;
    }

    private static void case06_rejectP1Structure() {
        String[] z = zeroFields();
        eq(null, PlayingCodec.fromWire(null), "null P1");
        eq(null, PlayingCodec.fromWire(""), "empty P1");
        eq(null, PlayingCodec.fromWire("P1"), "tag-only P1");
        eq(null, PlayingCodec.fromWire(rawP1(Arrays.copyOf(z, 15))), "P1 short");
        String[] extra = Arrays.copyOf(z, 17); extra[16] = "0";
        eq(null, PlayingCodec.fromWire(rawP1(extra)), "P1 extra");
        eq(null, PlayingCodec.fromWire(rawP1(z) + FS), "P1 trailing FS");
        eq(null, PlayingCodec.fromWire("P2" + FS + String.join(FS, z)), "P1 wrong tag");
        eq(null, PlayingCodec.fromWire("p1" + FS + String.join(FS, z)), "P1 wrong tag case");
        cases++;
    }

    private static void case07_rejectNoncanonicalAndOverflowIntegers() {
        for (String bad : new String[]{"+0", "00", "01", "-0", " 0", "0 ", "", "2147483648", "-2147483649", "\u0661"}) {
            eq(null, PlayingCodec.fromWire(withField(0, bad)), "bad i32 " + bad);
            eq(null, PlayingCodec.fromWire(withField(12, bad)), "bad rate i32 " + bad);
        }
        for (String bad : new String[]{"9223372036854775808", "-9223372036854775809", "+0", "00", "-0", "01", " 1", ""}) {
            eq(null, PlayingCodec.fromWire(withField(3, bad)), "bad i64 " + bad);
            eq(null, PlayingCodec.fromWire(withField(4, bad)), "bad devices i64 " + bad);
            eq(null, PlayingCodec.fromWire(withField(11, bad)), "bad mask i64 " + bad);
        }
        cases++;
    }

    private static void case08_rejectInvalidBooleans() {
        for (String bad : new String[]{"TRUE", "FALSE", "True", "False", "yes", "1", ""}) {
            eq(null, PlayingCodec.fromWire(withField(14, bad)), "bad bool muted " + bad);
            eq(null, PlayingCodec.fromWire(withField(15, bad)), "bad bool dap " + bad);
        }
        cases++;
    }

    private static void case09_rejectPl1CountErrorsAndMismatch() {
        String zp = String.join(FS, zeroFields());
        eq(null, PlayingCodec.listFromWire(null), "null PL1");
        eq(null, PlayingCodec.listFromWire(""), "empty PL1");
        eq(null, PlayingCodec.listFromWire("PL1"), "missing count");
        eq(null, PlayingCodec.listFromWire("PL2" + FS + "0"), "wrong PL1 tag");
        for (String bad : new String[]{"-1", "-0", "+0", "00", "01", " 0", "2147483648", "4294967295", "999999999999999999999999"}) {
            eq(null, PlayingCodec.listFromWire(rawPl1(bad)), "bad count " + bad);
        }
        eq(null, PlayingCodec.listFromWire("PL1" + FS + "0" + FS), "trailing FS");
        eq(null, PlayingCodec.listFromWire(rawPl1("0", "0")), "extra with zero count");
        eq(null, PlayingCodec.listFromWire(rawPl1("1")), "one record missing");
        eq(null, PlayingCodec.listFromWire(rawPl1("2", zp)), "count 2 only one record");
        eq(null, PlayingCodec.listFromWire(rawPl1("1", zp, "0")), "count 1 extra token");
        eq(null, PlayingCodec.listFromWire(rawPl1("1", zp, zp)), "count 1 extra record");
        cases++;
    }

    private static void case10_rejectInvalidInnerAndInjectedSeparators() {
        String zp = String.join(FS, zeroFields());
        eq(null, PlayingCodec.listFromWire(rawPl1("1", withField(14, "TRUE").substring(3))), "PL1 inner bad bool");
        eq(null, PlayingCodec.listFromWire(rawPl1("1", withField(0, "2147483648").substring(3))), "PL1 inner overflow");
        eq(null, PlayingCodec.listFromWire(rawPl1("1", withField(0, "P1").substring(3))), "PL1 inner tag as number");
        eq(null, PlayingCodec.fromWire(withField(0, "0" + FS + "0")), "FS injection in P1 numeric token");
        eq(null, PlayingCodec.listFromWire("PL1" + FS + "1" + FS + zp + FS + "0"), "count/field injection");
        eq(null, PlayingCodec.listFromWire(rawPl1("1", zp + FS + "0")), "field count injection");
        cases++;
    }

    private static void case11_nullEncoderInputs() {
        eq(null, PlayingCodec.toWire(null), "toWire(null)");
        eq(null, PlayingCodec.listToWire(null), "listToWire(null)");
        List<AudioDump.Playing> withNull = new ArrayList<>();
        withNull.add(new AudioDump.Playing()); withNull.add(null);
        eq(null, PlayingCodec.listToWire(withNull), "listToWire null element");
        cases++;
    }

    private static void case12_negativeAndRoundTripAllFields() {
        AudioDump.Playing p = mk(-7, -48000, -2, -3, -2, -1234, -10361, -42, -7, -3, -16777216, -3, -96000, -1, false, true);
        String w = PlayingCodec.toWire(p);
        AudioDump.Playing b = PlayingCodec.fromWire(w);
        isTrue(b != null, "negative fields decode");
        eq(w, PlayingCodec.toWire(b), "negative fields all positions preserved");
        eq(p.mask, b.mask, "negative i64 mask preserved");
        cases++;
    }

    private static void case13_everyNumericSlotCanonicalBounds() {
        int[] i32Slots = {0, 1, 2, 5, 6, 7, 8, 9, 10, 12, 13};
        for (int idx : i32Slots) {
            for (String v : new String[]{"-2147483648", "2147483647"}) {
                String w = withField(idx, v);
                AudioDump.Playing b = PlayingCodec.fromWire(w);
                isTrue(b != null, "i32 slot " + idx + " accepts " + v);
                eq(w, PlayingCodec.toWire(b), "i32 slot " + idx + " canonical " + v);
            }
            for (String v : new String[]{"-2147483649", "2147483648", "+1", "01", "-0"}) {
                eq(null, PlayingCodec.fromWire(withField(idx, v)), "i32 slot " + idx + " rejects " + v);
            }
        }
        int[] i64Slots = {3, 4, 11};
        for (int idx : i64Slots) {
            for (String v : new String[]{"-9223372036854775808", "9223372036854775807"}) {
                String w = withField(idx, v);
                AudioDump.Playing b = PlayingCodec.fromWire(w);
                isTrue(b != null, "i64 slot " + idx + " accepts " + v);
                eq(w, PlayingCodec.toWire(b), "i64 slot " + idx + " canonical " + v);
            }
            for (String v : new String[]{"-9223372036854775809", "9223372036854775808", "+1", "01", "-0"}) {
                eq(null, PlayingCodec.fromWire(withField(idx, v)), "i64 slot " + idx + " rejects " + v);
            }
        }
        cases++;
    }

    public static void main(String[] args) {
        case01_zeroExactAndRoundTrip();
        case02_extremeFieldsRoundTrip();
        case03_booleanCombinations();
        case04_emptyListAndRoundTrip();
        case05_singleAndManyPreserveOrderAndDuplicates();
        case06_rejectP1Structure();
        case07_rejectNoncanonicalAndOverflowIntegers();
        case08_rejectInvalidBooleans();
        case09_rejectPl1CountErrorsAndMismatch();
        case10_rejectInvalidInnerAndInjectedSeparators();
        case11_nullEncoderInputs();
        case12_negativeAndRoundTripAllFields();
        case13_everyNumericSlotCanonicalBounds();
        System.out.println("PlayingCodecTest passed cases=" + cases + " asserts=" + asserts);
    }
}
