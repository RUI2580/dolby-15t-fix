package org.lunaris.dolby.info;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Objects;
import java.util.TreeMap;

/** Host JNI parity: Java AudioDump authority vs AudioDumpNative for 4b's 4 functions. */
public final class AudioDumpObjectNativeTest {
    private static int asserts = 0;

    private static void eq(Object exp, Object got, String what) {
        if (!Objects.equals(exp, got)) {
            throw new AssertionError("FAIL " + what + "\n exp=" + exp + "\n got=" + got);
        }
        asserts++;
    }

    private static AudioText.Source src(String kind, int ch, int rate, int bits, long bps,
            boolean avg, int obj, boolean header) {
        AudioText.Source s = new AudioText.Source();
        s.kind = kind; s.channels = ch; s.rate = rate; s.bits = bits;
        s.bitrate = bps; s.average = avg; s.objects = obj; s.header = header;
        return s;
    }

    private static void cc(String dump, int pid) {
        AudioDump.CodecClients exp = AudioDump.codecClients(dump, pid);
        String w = AudioDumpNative.codecClients(dump, pid);
        eq(CodecClientsCodec.toWire(exp), w, "codecClients dump/pid");
        eq(w == null || CodecClientsCodec.fromWire(w) != null, true, "native CC1 decodable");
    }

    private static void ex(String dump, int owner) {
        AudioDump.Extractors exp = AudioDump.extractors(dump);
        String w = AudioDumpNative.extractors(dump);
        eq(ExtractorsCodec.toWire(exp), w, "extractors dump");
        eq(AudioDump.systemHasActive(exp),
                AudioDumpNative.systemHasActive(w), "systemHasActive");
        AudioText.Source u = AudioDump.uniqueExtractor(exp, owner);
        String expSrc = u == null ? "-" : SourceCodec.encode(u);
        eq(expSrc, AudioDumpNative.uniqueExtractor(w, owner), "uniqueExtractor owner=" + owner);
    }

    public static void main(String[] args) {
        for (String dump : new String[]{"", "garbage",
                "Pid: 1234\n  Id: 12\n  Name: c2.dolby.ac4.decoder\n  Name: c2.dolby.ac4.decoder.secure\n",
                "Pid: 999\n  Id: -9223372036854775808\n  Name: omx.google.aac.decoder\n"}) {
            cc(dump, 1234);
            cc(dump, 999);
            ex(dump, 1234);
            ex(dump, -1);
        }
        eq(null, AudioDumpNative.codecClients(null, 1234), "codecClients null");
        eq(null, AudioDumpNative.extractors(null), "extractors null");
        eq(null, AudioDumpNative.uniqueExtractor(null, 1), "uniqueExtractor null wire");
        eq(false, AudioDumpNative.systemHasActive(null), "systemHasActive null wire");
        eq("-", AudioDumpNative.uniqueExtractor("EX1\u00020\u00020", 0), "uniqueExtractor empty EX1 => dash");
        eq("-", AudioDumpNative.uniqueExtractor(ExtractorsCodec.toWire(AudioDump.extractors("")), 999),
                "valid EX1 no unique => dash");
        AudioDump.CodecClients ccObj = new AudioDump.CodecClients();
        ccObj.names.add("名字🎵\u0002");
        ccObj.names.add("");
        ccObj.signature = "s\u0000\n";
        ccObj.foreignVendorAc4 = Integer.MIN_VALUE;
        String ccWire = CodecClientsCodec.toWire(ccObj);
        eq(ccWire, CodecClientsCodec.toWire(CodecClientsCodec.fromWire(ccWire)), "CC1 extreme roundtrip");
        TreeMap<Integer, List<AudioText.Source>> active = new TreeMap<>();
        active.put(-1, Arrays.asList(
                src("ac4", 6, 48000, 24, 768000L, true, 6, true),
                src("名字🎵\u0002", 2, 44100, 16, Long.MAX_VALUE, false, 0, false)));
        active.put(1234, new ArrayList<>());
        AudioDump.Extractors exObj = new AudioDump.Extractors();
        exObj.system = 1234;
        exObj.active.putAll(active);
        String exWire = ExtractorsCodec.toWire(exObj);
        eq(exWire, ExtractorsCodec.toWire(ExtractorsCodec.fromWire(exWire)), "EX1 extreme roundtrip");
        eq(SourceCodec.encode(AudioDump.uniqueExtractor(exObj, -1)),
                AudioDumpNative.uniqueExtractor(exWire, -1), "uniqueExtractor multi-source oracle");
        eq("-", AudioDumpNative.uniqueExtractor(exWire, -1), "uniqueExtractor multi-source => dash");
        eq(false, AudioDumpNative.systemHasActive(exWire), "systemHasActive extreme (empty owner list)");
        System.out.println("AudioDumpObjectNativeTest passed asserts=" + asserts);
    }
}
