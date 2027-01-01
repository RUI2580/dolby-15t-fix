package org.lunaris.dolby.info;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Objects;
import java.util.TreeMap;

/** Pure-Java unit tests for CC1/EX1 codecs and their canonical/failure rules. */
public final class AudioDumpObjectCodecTest {
    private static final String FS = "\u0002";
    private static int cases = 0;
    private static int asserts = 0;

    private static void eq(Object exp, Object got, String what) {
        if (!Objects.equals(exp, got)) {
            throw new AssertionError("FAIL " + what + "\n exp=" + exp + "\n got=" + got);
        }
        asserts++;
    }

    private static String hex(String s) {
        byte[] b = s.getBytes(java.nio.charset.StandardCharsets.UTF_8);
        char[] out = new char[b.length * 2];
        final char[] h = "0123456789abcdef".toCharArray();
        for (int i = 0; i < b.length; i++) {
            out[i * 2] = h[(b[i] & 0xff) >>> 4];
            out[i * 2 + 1] = h[b[i] & 0x0f];
        }
        return new String(out);
    }

    private static AudioDump.CodecClients cc(List<String> names, String sig, int foreign) {
        AudioDump.CodecClients c = new AudioDump.CodecClients();
        c.names.addAll(names);
        c.signature = sig;
        c.foreignVendorAc4 = foreign;
        return c;
    }

    private static AudioText.Source src(String kind, int ch, int rate, int bits, long bps,
            boolean avg, int obj, boolean header) {
        AudioText.Source s = new AudioText.Source();
        s.kind = kind; s.channels = ch; s.rate = rate; s.bits = bits;
        s.bitrate = bps; s.average = avg; s.objects = obj; s.header = header;
        return s;
    }

    private static AudioDump.Extractors ex(int system, TreeMap<Integer, List<AudioText.Source>> active) {
        AudioDump.Extractors e = new AudioDump.Extractors();
        e.system = system;
        e.active.putAll(active);
        return e;
    }

    private static void case01_ccEmptyAndDefaults() {
        AudioDump.CodecClients c = cc(new ArrayList<>(), "", 0);
        String w = CodecClientsCodec.toWire(c);
        eq("CC1" + FS + "0" + FS + FS + "0", w, "CC1 empty canonical");
        eq(w, CodecClientsCodec.toWire(CodecClientsCodec.fromWire(w)), "CC1 empty roundtrip");
        cases++;
    }

    private static void case02_ccNamesExtremesAndRoundtrip() {
        List<String> names = Arrays.asList("", "c2.dolby.ac4.decoder", "🎵名字" + FS + "\u0000\n", "");
        for (int f : new int[]{Integer.MIN_VALUE, -1, 0, 1, Integer.MAX_VALUE}) {
            AudioDump.CodecClients c = cc(names, "签名" + FS + "\u0000", f);
            String w = CodecClientsCodec.toWire(c);
            eq(w, CodecClientsCodec.toWire(CodecClientsCodec.fromWire(w)), "CC1 roundtrip foreign=" + f);
            AudioDump.CodecClients d = CodecClientsCodec.fromWire(w);
            eq(c.names, d.names, "CC1 names");
            eq(c.signature, d.signature, "CC1 signature");
            eq(c.foreignVendorAc4, d.foreignVendorAc4, "CC1 foreign");
        }
        cases++;
    }

    private static void case03_ccRejectBadStructure() {
        String w = CodecClientsCodec.toWire(cc(Arrays.asList("a"), "s", 1));
        for (String bad : new String[]{null, "", "CC1", "CC1" + FS, "CC2" + FS + "1" + FS + "61" + FS + "73" + FS + "1",
                w + FS, w + FS + "0", "CC1" + FS + "-1" + FS + FS + "0",
                "CC1" + FS + "2" + FS + "61" + FS + "73" + FS + "1"}) {
            eq(null, CodecClientsCodec.fromWire(bad), "bad CC1 " + bad);
        }
        cases++;
    }

    private static void case04_ccRejectNoncanonicalInts() {
        for (String bad : new String[]{"+0", "00", "01", "-0", " 0", "2147483648", "-2147483649", "\u0661"}) {
            eq(null, CodecClientsCodec.fromWire("CC1" + FS + bad + FS + FS + "0"), "count " + bad);
            eq(null, CodecClientsCodec.fromWire("CC1" + FS + "0" + FS + FS + bad), "foreign " + bad);
        }
        cases++;
    }

    private static void case05_ccRejectBadHexAndUtf8() {
        for (String bad : new String[]{"-", "6", "61F", "FF", "C3", "E0A0", "EDA080"}) {
            eq(null, CodecClientsCodec.fromWire("CC1" + FS + "1" + FS + bad + FS + "73" + FS + "0"), "name hex " + bad);
            eq(null, CodecClientsCodec.fromWire("CC1" + FS + "0" + FS + bad + FS + "0"), "signature hex " + bad);
        }
        cases++;
    }

    private static void case06_ccNullInput() {
        eq(null, CodecClientsCodec.toWire(null), "toWire(null)");
        eq(null, CodecClientsCodec.fromWire(null), "fromWire(null)");
        cases++;
    }

    private static void case07_exEmptyAndNoOwners() {
        AudioDump.Extractors e = ex(Integer.MIN_VALUE, new TreeMap<>());
        String w = ExtractorsCodec.toWire(e);
        eq("EX1" + FS + Integer.MIN_VALUE + FS + "0", w, "EX1 empty canonical");
        eq(w, ExtractorsCodec.toWire(ExtractorsCodec.fromWire(w)), "EX1 empty roundtrip");
        eq(false, AudioDump.systemHasActive(ExtractorsCodec.fromWire(w)), "empty systemHasActive");
        eq(null, AudioDump.uniqueExtractor(ExtractorsCodec.fromWire(w), 0), "empty unique");
        cases++;
    }

    private static void case08_exManyOwnersOrderAndSources() {
        AudioText.Source s1 = src("ac4", 6, 48000, 24, 768000L, true, 6, true);
        AudioText.Source s2 = src(null, -2147483648, 0, 0, Long.MIN_VALUE, false, 0, false);
        AudioText.Source s3 = src("名字🎵" + FS + "x\u0000", 2, 44100, 16, Long.MAX_VALUE, true,
                Integer.MAX_VALUE, false);
        TreeMap<Integer, List<AudioText.Source>> active = new TreeMap<>();
        active.put(Integer.MIN_VALUE, Arrays.asList(s1, s2));
        active.put(0, new ArrayList<>());
        active.put(1234, Arrays.asList(s3, s1, s3));
        active.put(Integer.MAX_VALUE, Arrays.asList(s2));
        AudioDump.Extractors e = ex(7, active);
        String w = ExtractorsCodec.toWire(e);
        eq(w, ExtractorsCodec.toWire(ExtractorsCodec.fromWire(w)), "EX1 many roundtrip");
        List<Integer> owners = new ArrayList<>(ExtractorsCodec.fromWire(w).active.keySet());
        java.util.Collections.sort(owners);
        eq(Arrays.asList(Integer.MIN_VALUE, 0, 1234, Integer.MAX_VALUE), owners, "owner set preserved");
        // Wire order is strictly ascending by owner index (t[3], t[5], ...).
        String[] t = w.split(FS, -1);
        int prev = Integer.MIN_VALUE;
        for (int idx = 3; idx < t.length; ) {
            int owner = Integer.parseInt(t[idx]);
            isTrueAscending(prev, owner, idx);
            prev = owner;
            int m = Integer.parseInt(t[idx + 1]);
            idx += 2 + m;
        }
        asserts++;
        eq(AudioDump.systemHasActive(e),
                AudioDump.systemHasActive(ExtractorsCodec.fromWire(w)), "many systemHasActive");
        TreeMap<Integer, List<AudioText.Source>> withSystem = new TreeMap<>(active);
        withSystem.put(7, Arrays.asList(s1));
        eq(true, AudioDump.systemHasActive(ExtractorsCodec.fromWire(
                ExtractorsCodec.toWire(ex(7, withSystem)))), "system owner active");
        eq(SourceCodec.encode(AudioDump.uniqueExtractor(e, 1234)),
                SourceCodec.encode(AudioDump.uniqueExtractor(ExtractorsCodec.fromWire(w), 1234)),
                "multi-source owner unique oracle");
        eq(null, AudioDump.uniqueExtractor(ExtractorsCodec.fromWire(w), 1234),
                "multi-source owner has no unique track");
        eq(SourceCodec.encode(AudioDump.uniqueExtractor(e, Integer.MIN_VALUE)),
                SourceCodec.encode(AudioDump.uniqueExtractor(ExtractorsCodec.fromWire(w), Integer.MIN_VALUE)),
                "two-source owner unique oracle");
        eq(SourceCodec.encode(s2),
                SourceCodec.encode(AudioDump.uniqueExtractor(ExtractorsCodec.fromWire(w), Integer.MAX_VALUE)),
                "single-source owner unique ac4");
        cases++;
    }

    private static void isTrueAscending(int prev, int owner, int idx) {
        if (idx > 3 && owner <= prev) {
            throw new AssertionError("FAIL wire owner not ascending at token " + idx);
        }
    }

    private static void case09_exRejectBadStructureAndOrder() {
        String d = hex(SourceCodec.encode(src("ac4", 2, 48000, 16, 0, false, 0, true)));
        for (String bad : new String[]{
                "", "EX1", "EX1" + FS + "0", "EX2" + FS + "0" + FS + "0",
                "EX1" + FS + "0" + FS + "0" + FS,
                "EX1" + FS + "0" + FS + "1" + FS + "10" + FS + "1" + FS + "10" + FS + "0" + FS + "1" + FS + "0" + FS + d,
                "EX1" + FS + "0" + FS + "2" + FS + "20" + FS + "0" + FS + "10" + FS + "0",
                "EX1" + FS + "0" + FS + "1" + FS + "10" + FS + "0" + FS + "0",
                "EX1" + FS + "0" + FS + "1" + FS + "10" + FS + "1" + FS + "-",
                "EX1" + FS + "0" + FS + "1" + FS + "10" + FS + "1" + FS + "61" + FS,
        }) {
            eq(null, ExtractorsCodec.fromWire(bad), "bad EX1 " + bad);
        }
        cases++;
    }

    private static void case10_exRejectNoncanonicalIntsAndHex() {
        for (String bad : new String[]{"+0", "00", "01", "-0", " 0", "2147483648", "-2147483649", "\u0661"}) {
            eq(null, ExtractorsCodec.fromWire("EX1" + FS + bad + FS + "0"), "system " + bad);
            eq(null, ExtractorsCodec.fromWire("EX1" + FS + "0" + FS + bad), "ownerCount " + bad);
            eq(null, ExtractorsCodec.fromWire("EX1" + FS + "0" + FS + "1" + FS + bad + FS + "0"), "owner " + bad);
        }
        cases++;
    }

    private static void case11_exNullInputs() {
        eq(null, ExtractorsCodec.toWire(null), "toWire(null)");
        eq(null, ExtractorsCodec.fromWire(null), "fromWire(null)");
        AudioDump.Extractors broken = new AudioDump.Extractors();
        broken.active.put(null, new ArrayList<>());
        eq(null, ExtractorsCodec.toWire(broken), "toWire null key");
        cases++;
    }

    private static void case12_exOracleFromDump() {
        String dump = "Pid: 1234\n  Id: 12\n  Name: c2.dolby.ac4.decoder\n";
        for (String d : new String[]{"", "garbage", dump}) {
            AudioDump.Extractors e = AudioDump.extractors(d);
            String w = ExtractorsCodec.toWire(e);
            String decoded = ExtractorsCodec.toWire(ExtractorsCodec.fromWire(w));
            eq(w, decoded, "oracle EX1 roundtrip dump=" + d);
            eq(AudioDump.systemHasActive(e),
                    AudioDump.systemHasActive(ExtractorsCodec.fromWire(w)), "oracle systemHasActive");
        }
        cases++;
    }

    private static void case13_ccOracleFromDump() {
        String dump = "Pid: 1234\n  Id: 12\n  Name: c2.dolby.ac4.decoder\n";
        for (String d : new String[]{"", "garbage", dump}) {
            AudioDump.CodecClients c = AudioDump.codecClients(d, 1234);
            String w = CodecClientsCodec.toWire(c);
            eq(w, CodecClientsCodec.toWire(CodecClientsCodec.fromWire(w)), "oracle CC1 roundtrip");
            eq(c.names, CodecClientsCodec.fromWire(w).names, "oracle CC1 names");
        }
        cases++;
    }

    public static void main(String[] args) {
        case01_ccEmptyAndDefaults();
        case02_ccNamesExtremesAndRoundtrip();
        case03_ccRejectBadStructure();
        case04_ccRejectNoncanonicalInts();
        case05_ccRejectBadHexAndUtf8();
        case06_ccNullInput();
        case07_exEmptyAndNoOwners();
        case08_exManyOwnersOrderAndSources();
        case09_exRejectBadStructureAndOrder();
        case10_exRejectNoncanonicalIntsAndHex();
        case11_exNullInputs();
        case12_exOracleFromDump();
        case13_ccOracleFromDump();
        System.out.println("AudioDumpObjectCodecTest passed cases=" + cases + " asserts=" + asserts);
    }
}
