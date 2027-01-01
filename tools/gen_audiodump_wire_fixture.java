// Java-authoritative golden generator for 2H-7-11-4a Playing D′ wire family.
// Compile: javac -encoding UTF-8 -d <tmp> -sourcepath app/src tools/gen_audiodump_wire_fixture.java
// Run: java -Dfile.encoding=UTF-8 -Dfixture.out=<out.tsv> -cp <tmp> org.lunaris.dolby.info.gen_audiodump_wire_fixture
// Columns: method<TAB>args<TAB>expected. Expected wire is RAW plaintext (never hex wrapped).
// "<null>" means Java null / Rust None; "-" is a literal successful wire result for main/parseMain.
// For parse/parseMain args is lower-case hex(UTF-8 dump); for wire methods args is raw wire text.
package org.lunaris.dolby.info;

import java.io.BufferedWriter;
import java.io.FileOutputStream;
import java.io.OutputStreamWriter;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashSet;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;

public final class gen_audiodump_wire_fixture {
    private static final String FS = "\u0002";
    private static final String RS = "\u0003";
    private static final String NULL = "<null>";
    private static final BufferedWriter OUT;
    private static final Map<String, Integer> COUNTS = new TreeMap<>();
    private static int rows = 0;

    private gen_audiodump_wire_fixture() {}

    static {
        try {
            OUT = new BufferedWriter(new OutputStreamWriter(new FileOutputStream(
                    System.getProperty("fixture.out", "crates/dolby_app/tests/data/audiodump_wire_golden.tsv")),
                    StandardCharsets.UTF_8));
        } catch (Exception e) {
            throw new RuntimeException(e);
        }
    }

    private static String hex(String s) {
        byte[] b = s.getBytes(StandardCharsets.UTF_8);
        final char[] H = "0123456789abcdef".toCharArray();
        StringBuilder sb = new StringBuilder(b.length * 2);
        for (byte x : b) sb.append(H[(x >>> 4) & 15]).append(H[x & 15]);
        return sb.toString();
    }

    private static byte[] fromHex(String h) {
        byte[] b = new byte[h.length() / 2];
        for (int i = 0; i < b.length; i++) b[i] = (byte) Integer.parseInt(h.substring(i * 2, i * 2 + 2), 16);
        return b;
    }

    private static void emit(String method, String args, String expected) throws Exception {
        OUT.write(method + "\t" + args + "\t" + expected + "\n");
        COUNTS.put(method, COUNTS.getOrDefault(method, 0) + 1);
        rows++;
    }

    private static String[] fields(AudioDump.Playing p) {
        return new String[]{
            Integer.toString(p.threadType), Integer.toString(p.threadRate),
            Integer.toString(p.halFormat), Long.toString(p.halMask), Long.toString(p.devices),
            Integer.toString(p.pid), Integer.toString(p.uid), Integer.toString(p.session),
            Integer.toString(p.id), Integer.toString(p.port), Integer.toString(p.format),
            Long.toString(p.mask), Integer.toString(p.rate), Integer.toString(p.usage),
            Boolean.toString(p.muted), Boolean.toString(p.dap)
        };
    }

    private static String payload(AudioDump.Playing p) {
        return String.join(FS, fields(p));
    }

    private static String p1(AudioDump.Playing p) {
        return "P1" + FS + payload(p);
    }

    private static String pl1(List<AudioDump.Playing> list) {
        StringBuilder b = new StringBuilder("PL1").append(FS).append(list.size());
        for (AudioDump.Playing p : list) b.append(FS).append(payload(p));
        return b.toString();
    }

    private static String rawPl1(String count, String... records) {
        StringBuilder b = new StringBuilder("PL1").append(FS).append(count);
        for (String r : records) b.append(FS).append(r);
        return b.toString();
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
        f[14] = "false";
        f[15] = "false";
        return f;
    }

    private static String rawP1(String[] f) {
        return "P1" + FS + String.join(FS, f);
    }

    private static String withField(int index, String value) {
        String[] f = zeroFields();
        f[index] = value;
        return rawP1(f);
    }

    private static void emitValidObject(AudioDump.Playing p) throws Exception {
        String wire = p1(p);
        String pay = payload(p);
        emit("encode_playing", pay, wire);
        emit("decode_playing", wire, wire);
        emit("key", wire, AudioDump.key(p));
        emit("encode_playings", pay, pl1(Collections.singletonList(p)));
        emit("decode_playings", pl1(Collections.singletonList(p)), pl1(Collections.singletonList(p)));
    }

    private static void emitMain(List<AudioDump.Playing> list) throws Exception {
        AudioDump.Playing best = AudioDump.main(list);
        emit("main", pl1(list), best == null ? "-" : p1(best));
    }

    private static void emitExclusive(String text, int pid) throws Exception {
        String th = text == null ? "-" : hex(text);
        emit("playerExclusive", th + FS + pid, Boolean.toString(AudioDump.playerExclusive(text, pid)));
    }

    public static void main(String[] args) throws Exception {
        try {
            build();
        } finally {
            OUT.close();
        }
        System.out.println("generated=" + rows + " methods=" + COUNTS);
    }

    private static void build() throws Exception {
        OUT.write("# method<TAB>args<TAB>expected ; expected is raw D' wire plaintext, never hex wrapped\n");
        OUT.write("# <null> = Java null / Rust None ; literal '-' = successful main/parseMain with no winner\n");
        OUT.write("# parse/parseMain args = hex(UTF-8 dump), '-' would mean null; playerExclusive args = hex_or_dash<FS>pid\n");
        OUT.write("# encode_playing args = 16 raw FS fields; encode_playings = records joined by U+0003 (empty = 0 records)\n");

        AudioDump.Playing zero = new AudioDump.Playing();
        AudioDump.Playing max = mk(Integer.MAX_VALUE, Integer.MAX_VALUE, Integer.MAX_VALUE,
                Long.MAX_VALUE, Long.MAX_VALUE, Integer.MAX_VALUE, Integer.MAX_VALUE, Integer.MAX_VALUE,
                Integer.MAX_VALUE, Integer.MAX_VALUE, Integer.MAX_VALUE, Long.MAX_VALUE,
                Integer.MAX_VALUE, Integer.MAX_VALUE, true, true);
        AudioDump.Playing min = mk(Integer.MIN_VALUE, Integer.MIN_VALUE, Integer.MIN_VALUE,
                Long.MIN_VALUE, Long.MIN_VALUE, Integer.MIN_VALUE, Integer.MIN_VALUE, Integer.MIN_VALUE,
                Integer.MIN_VALUE, Integer.MIN_VALUE, Integer.MIN_VALUE, Long.MIN_VALUE,
                Integer.MIN_VALUE, Integer.MIN_VALUE, true, false);
        AudioDump.Playing neg = mk(-1, -48000, -2, -1L, -2L, -3, -4, -5, -6, -7, -8, -9L,
                -96000, -10, false, true);
        AudioDump.Playing real = mk(0, 48000, 2, 3L, 2L, 1234, 10361, 42, 7, 3,
                0x01000000, 3L, 48000, 1, false, true);
        AudioDump.Playing boolTT = mk(1, 44100, 2, 0x3L, 0x8L, 1, 2, 3, 4, 5, 6, 0x3fL, 44100, 14, true, true);
        List<AudioDump.Playing> singles = Arrays.asList(zero, max, min, neg, real, boolTT);
        for (AudioDump.Playing p : singles) emitValidObject(p);

        // All four boolean combinations, at both positions, through P1/PL1.
        for (int bits = 0; bits < 4; bits++) {
            AudioDump.Playing p = mk(-bits, bits, -bits, -bits, bits, bits, -bits, bits, -bits, bits,
                    -bits, bits, -bits, bits, (bits & 1) != 0, (bits & 2) != 0);
            emitValidObject(p);
        }

        List<AudioDump.Playing> many = Arrays.asList(zero, max, min, neg, real, zero);
        emit("encode_playings", "", pl1(Collections.emptyList()));
        emit("decode_playings", pl1(Collections.emptyList()), pl1(Collections.emptyList()));
        List<String> pays = new ArrayList<>();
        for (AudioDump.Playing p : many) pays.add(payload(p));
        emit("encode_playings", String.join(RS, pays), pl1(many));
        emit("decode_playings", pl1(many), pl1(many));

        // Lists with n=0/1/many and equal-score main selection (strictly greater replaces).
        emitMain(Collections.emptyList());
        emitMain(Collections.singletonList(real));
        emitMain(many);
        AudioDump.Playing tieA = mk(0, 48000, 2, 3, 2, 111, 100, 1, 1, 1, 0x01000000, 3, 48000, 1, false, true);
        AudioDump.Playing tieB = mk(0, 48000, 2, 3, 2, 222, 100, 1, 2, 1, 0x01000000, 3, 48000, 1, false, true);
        emitMain(Arrays.asList(tieA, tieB));
        emitMain(Arrays.asList(tieB, tieA));
        emitMain(Arrays.asList(max, min, neg, zero, real));

        // Malformed P1: structure, canonical integers, range and booleans.
        Set<String> badP1 = new LinkedHashSet<>();
        String[] z = zeroFields();
        badP1.add("");
        badP1.add("P1");
        badP1.add(rawP1(Arrays.copyOf(z, 15)));
        String[] extra = Arrays.copyOf(z, 17);
        extra[16] = "0";
        badP1.add(rawP1(extra));
        badP1.add(rawP1(z) + FS);
        badP1.add("P2" + FS + String.join(FS, z));
        badP1.add("p1" + FS + String.join(FS, z));
        for (String bad : new String[]{"+0", "00", "01", "-0", " 0", "0 ", "", "2147483648", "-2147483649", "\u0661"}) {
            badP1.add(withField(0, bad));
            badP1.add(withField(12, bad));
        }
        for (String bad : new String[]{"9223372036854775808", "-9223372036854775809", "+0", "00", "-0", "01", " 1", ""}) {
            badP1.add(withField(3, bad));
            badP1.add(withField(4, bad));
            badP1.add(withField(11, bad));
        }
        for (String bad : new String[]{"TRUE", "FALSE", "True", "False", "yes", "1", ""}) {
            badP1.add(withField(14, bad));
            badP1.add(withField(15, bad));
        }
        badP1.add(withField(0, "0" + FS + "0"));
        badP1.add(withField(15, "false" + FS + "false"));
        for (String bad : badP1) {
            emit("decode_playing", bad, NULL);
            emit("key", bad, NULL);
        }

        // Malformed PL1: count syntax, mismatch/overflow, separator injection, bad inner record.
        Set<String> badPL1 = new LinkedHashSet<>();
        String zp = payload(zero);
        badPL1.add("");
        badPL1.add("PL1");
        badPL1.add("PL2" + FS + "0");
        badPL1.add("pl1" + FS + "0");
        badPL1.add("PL1" + FS);
        badPL1.add("PL1" + FS + "-1");
        badPL1.add("PL1" + FS + "-0");
        badPL1.add("PL1" + FS + "+0");
        badPL1.add("PL1" + FS + "00");
        badPL1.add("PL1" + FS + "01");
        badPL1.add("PL1" + FS + " 0");
        badPL1.add("PL1" + FS + "2147483648");
        badPL1.add("PL1" + FS + "4294967295");
        badPL1.add("PL1" + FS + "999999999999999999999999");
        badPL1.add("PL1" + FS + "0" + FS);
        badPL1.add(rawPl1("0", "0"));
        badPL1.add("PL1" + FS + "1");
        badPL1.add(rawPl1("2", zp));
        badPL1.add(rawPl1("1", zp, "0"));
        badPL1.add(rawPl1("1", zp, zp));
        badPL1.add(rawPl1("1", zp + FS + "0"));
        badPL1.add(rawPl1("1", withField(14, "TRUE").substring(3)));
        badPL1.add(rawPl1("1", withField(12, "2147483648").substring(3)));
        badPL1.add(rawPl1("1", withField(4, "9223372036854775808").substring(3)));
        badPL1.add(rawPl1("1", withField(0, "P1").substring(3)));
        badPL1.add("PL1" + FS + "1" + FS + rawP1(z));
        for (String bad : badPL1) {
            emit("decode_playings", bad, NULL);
            emit("main", bad, NULL);
        }

        // playerExclusive: original Java method is authority for every row.
        String[][] pe = {
            {null, "1234"}, {"", "1234"}, {" \n\r\n\t", "1234"},
            {"1234", "1234"}, {"1234\n1234\n", "1234"}, {" 1234 \r\n\t1234\t", "1234"},
            {"1234\n1235", "1234"}, {"1234\nabc", "1234"}, {"1234\n", "1235"},
            {"1234", "0"}, {"1234", "-1"}, {"00001234", "1234"}, {"0000001234", "1234"},
            {"123456789", "123456789"}, {"\u0661\u0662\u0663\u0664", "1234"},
            {"1234\n  ", "1234"}, {"1234\r\n1234", "1234"}, {"1234\f1234", "1234"},
            {"+1234", "1234"}, {"-1234", "-1234"}, {"1234\n1234\n1235", "1234"}
        };
        for (String[] c : pe) emitExclusive(c[0], Integer.parseInt(c[1]));

        // Reuse free-form inputs from the existing golden as dump corpus (never reuse its old expected encoding).
        Set<String> corpus = new LinkedHashSet<>();
        Set<String> kinds = new HashSet<>(Arrays.asList(
                "dumpParse", "key", "codecClients", "extractors", "bluetooth", "dumpBluetooth", "playerExclusive"));
        Path old = Paths.get("crates/dolby_app/tests/data/info_format_golden.tsv");
        for (String line : Files.readAllLines(old, StandardCharsets.UTF_8)) {
            String[] c = line.split("\t", -1);
            if (c.length >= 3 && kinds.contains(c[0])) {
                String h = c[1];
                if (!h.equals("-") && (h.length() & 1) == 0 && h.matches("[0-9a-fA-F]*")) {
                    corpus.add(new String(fromHex(h), StandardCharsets.UTF_8));
                }
            }
        }
        String dumpOne = "Output thread 0x7f12, name AudioOut_1A, tid 123, type 0 (MIXER)\n"
                + "  Sample rate: 48000\n  HAL format: 0x2\n  Channel mask: 0x3\n  Output devices: 0x2\n"
                + "  Tracks:\n  1 yes 1234/ 1001 42 0 A 0x1 01000000 00000003 48000 16 1 0 0.5\n";
        String dumpTwo = dumpOne + "  2 yes 2345/ 1002 43 1 B 0x1 02000000 00000003 48000 16 1 0 -inf\n";
        corpus.add(""); corpus.add("\n\n"); corpus.add("garbage"); corpus.add(dumpOne); corpus.add(dumpTwo);
        int nonEmpty = 0, multi = 0;
        for (String dump : corpus) {
            List<AudioDump.Playing> parsed = AudioDump.parse(dump);
            AudioDump.Playing best = AudioDump.main(parsed);
            if (!parsed.isEmpty()) nonEmpty++;
            if (parsed.size() > 1) multi++;
            emit("parse", hex(dump), pl1(parsed));
            emit("parseMain", hex(dump), best == null ? "-" : p1(best));
            emitMain(parsed);
        }
        if (nonEmpty == 0 || multi == 0) {
            throw new IllegalStateException("dump corpus lacks non-empty/multi coverage: " + nonEmpty + "/" + multi);
        }
        System.out.println("corpus=" + corpus.size() + " nonEmpty=" + nonEmpty + " multi=" + multi);
    }
}
