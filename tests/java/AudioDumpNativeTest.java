package org.lunaris.dolby.info;

import java.util.Arrays;
import java.util.Collections;
import java.util.List;
import java.util.Objects;

/** Host-JNI parity for AudioDumpNative; original Java AudioDump is the semantic oracle. */
public final class AudioDumpNativeTest {
    private static int asserts = 0;
    private static final String FS = "\u0002";
    private static final String DUMP_ONE = "Output thread 0x7f12, name AudioOut_1A, tid 123, type 0 (MIXER)\n"
            + "  Sample rate: 48000\n  HAL format: 0x2\n  Channel mask: 0x3\n  Output devices: 0x2\n"
            + "  Tracks:\n  1 yes 1234/ 1001 42 0 A 0x1 01000000 00000003 48000 16 1 0 0.5\n";
    private static final String DUMP_TWO = DUMP_ONE
            + "  2 yes 2345/ 1002 43 1 B 0x1 02000000 00000003 48000 16 1 0 -inf\n";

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

    private static AudioDump.Playing mk(int id, int pid, boolean muted) {
        AudioDump.Playing p = new AudioDump.Playing();
        p.threadType = 0; p.threadRate = 48000; p.halFormat = 2; p.halMask = 3; p.devices = 2;
        p.pid = pid; p.uid = 1001; p.session = 42; p.id = id; p.port = 0;
        p.format = 0x01000000; p.mask = 3; p.rate = 48000; p.usage = 1; p.muted = muted; p.dap = true;
        return p;
    }

    public static void main(String[] args) {
        // parse: one track, two tracks, empty/garbage dump, null.
        List<AudioDump.Playing> one = AudioDump.parse(DUMP_ONE);
        List<AudioDump.Playing> two = AudioDump.parse(DUMP_TWO);
        eq(1, one.size(), "original parse one track");
        eq(2, two.size(), "original parse two tracks");
        eq(PlayingCodec.listToWire(one), AudioDumpNative.parse(DUMP_ONE), "native parse one");
        eq(PlayingCodec.listToWire(two), AudioDumpNative.parse(DUMP_TWO), "native parse two");
        eq("PL1" + FS + "0", AudioDumpNative.parse(""), "native parse empty => PL1 n=0");
        eq(PlayingCodec.listToWire(AudioDump.parse("garbage")), AudioDumpNative.parse("garbage"), "native parse garbage");
        eq(null, AudioDumpNative.parse(null), "native parse(null) failure sentinel");

        // key: raw ASCII output (never hex wrapped), exact original equality, invalid/null.
        String w1 = PlayingCodec.toWire(one.get(0));
        String key = AudioDump.key(one.get(0));
        eq(key, AudioDumpNative.key(w1), "native key raw equals Java original");
        isTrue(key.indexOf('\n') < 0 && key.contains("/"), "key is a single raw ASCII feature string");
        eq("1234/1001/42/1/0/16777216/3/48000/0/2", key, "key literal value");
        eq(null, AudioDumpNative.key(""), "native key empty => null");
        eq(null, AudioDumpNative.key("P1" + FS + "0"), "native key truncated => null");
        eq(null, AudioDumpNative.key(null), "native key(null)");

        // main: selection, tie keeps first, empty list -> literal "-", invalid/null -> null.
        eq(PlayingCodec.toWire(AudioDump.main(one)), AudioDumpNative.main(PlayingCodec.listToWire(one)), "native main one");
        eq(PlayingCodec.toWire(AudioDump.main(two)), AudioDumpNative.main(PlayingCodec.listToWire(two)), "native main two");
        AudioDump.Playing a = mk(1, 111, false), b = mk(2, 222, false);
        eq(PlayingCodec.toWire(AudioDump.main(Arrays.asList(a, b))),
                AudioDumpNative.main(PlayingCodec.listToWire(Arrays.asList(a, b))), "native main tie first");
        eq(PlayingCodec.toWire(a), AudioDumpNative.main(PlayingCodec.listToWire(Arrays.asList(a, b))), "tie oracle picks first");
        eq("-", AudioDumpNative.main("PL1" + FS + "0"), "valid empty list => literal dash");
        eq(null, AudioDumpNative.main("PL1" + FS + "-1"), "invalid PL1 => null");
        eq(null, AudioDumpNative.main(null), "native main(null)");

        // parseMain: fused equals original parse then main for one/two/empty; invalid JSON-ish text stays non-null "-" or result.
        for (String dump : new String[]{DUMP_ONE, DUMP_TWO, "", "garbage"}) {
            AudioDump.Playing best = AudioDump.main(AudioDump.parse(dump));
            String exp = best == null ? "-" : PlayingCodec.toWire(best);
            eq(exp, AudioDumpNative.parseMain(dump), "native parseMain " + dump.length());
        }
        String p1 = AudioDumpNative.parseMain(DUMP_TWO);
        isTrue(p1 != null && p1.startsWith("P1" + FS), "parseMain returns P1 plaintext");
        eq(PlayingCodec.toWire(AudioDump.main(AudioDump.parse(DUMP_TWO))), p1, "fused equals separate on non-empty");
        eq(null, AudioDumpNative.parseMain(null), "native parseMain(null)");

        // playerExclusive: every case compared with original Java; null and invalid pid are false.
        String[][] cases = {
            {null, "1234"}, {"", "1234"}, {"1234", "1234"}, {"1234\n1234\n", "1234"},
            {" 1234 \r\n\t1234\t", "1234"}, {"1234\n1235", "1234"}, {"1234\nabc", "1234"},
            {"1234", "0"}, {"1234", "-1"}, {"00001234", "1234"}, {"0000001234", "1234"},
            {"123456789", "123456789"}, {"\u0661\u0662\u0663\u0664", "1234"}, {"1234\n  ", "1234"}
        };
        for (String[] c : cases) {
            int pid = Integer.parseInt(c[1]);
            eq(AudioDump.playerExclusive(c[0], pid), AudioDumpNative.playerExclusive(c[0], pid),
                    "native playerExclusive text=" + c[0] + " pid=" + pid);
        }
        eq(false, AudioDumpNative.playerExclusive(null, 1234), "playerExclusive null => false");
        eq(true, AudioDumpNative.playerExclusive("1234\n1234\n", 1234), "playerExclusive repeated pid => true");
        eq(false, AudioDumpNative.playerExclusive("1234\n1235", 1234), "playerExclusive foreign pid => false");

        // Constructed valid wire list with empty/null source is not passed to native main; null maps to null.
        List<AudioDump.Playing> none = Collections.emptyList();
        eq("-", AudioDumpNative.main(PlayingCodec.listToWire(none)), "native empty main dash");
        System.out.println("AudioDumpNativeTest passed asserts=" + asserts);
    }
}
