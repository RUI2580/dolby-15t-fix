// Java-authoritative golden generator for 2H-7-11-4b CC1/EX1 D′ wire family.
// Independent canonical encoders here avoid self-certifying CodecClientsCodec/ExtractorsCodec.
// Compile: javac -encoding UTF-8 -d <tmp> -sourcepath app/src tools/gen_audiodump_object_fixture.java
// Run: java -Dfile.encoding=UTF-8 -Dfixture.out=<out.tsv> -cp <tmp> org.lunaris.dolby.info.gen_audiodump_object_fixture
// Columns: method<TAB>args<TAB>expected (RAW wire plaintext, never outer hex).
// "<null>" = Java null / Rust None; "-" = successful uniqueExtractor "no unique track".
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
import java.util.HashSet;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;

public final class gen_audiodump_object_fixture {
    private static final String FS = "\u0002";
    private static final String RS = "\u0003";
    private static final String GS = "\u001d";
    private static final String NULL = "<null>";
    private static final BufferedWriter OUT;
    private static final Map<String, Integer> COUNTS = new TreeMap<>();
    private static int rows = 0;

    private gen_audiodump_object_fixture() {}

    static {
        try {
            OUT = new BufferedWriter(new OutputStreamWriter(new FileOutputStream(
                    System.getProperty("fixture.out",
                            "crates/dolby_app/tests/data/audiodump_object_golden.tsv")),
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

    private static String cc1Wire(AudioDump.CodecClients c) {
        StringBuilder b = new StringBuilder("CC1").append(FS).append(c.names.size());
        for (String n : c.names) b.append(FS).append(hex(n));
        b.append(FS).append(hex(c.signature == null ? "" : c.signature));
        b.append(FS).append(c.foreignVendorAc4);
        return b.toString();
    }

    private static String ex1Wire(AudioDump.Extractors e) {
        StringBuilder b = new StringBuilder("EX1").append(FS).append(e.system)
                .append(FS).append(e.active.size());
        for (Map.Entry<Integer, List<AudioText.Source>> kv : new TreeMap<>(e.active).entrySet()) {
            b.append(FS).append(kv.getKey()).append(FS).append(kv.getValue().size());
            for (AudioText.Source s : kv.getValue()) b.append(FS).append(hex(SourceCodec.encode(s)));
        }
        return b.toString();
    }

    /** hex(UTF-8(n GS name0 RS name1 ... GS signature GS foreign)) */
    private static String ccEncodeArgs(List<String> names, String signature, int foreign) {
        StringBuilder b = new StringBuilder(Integer.toString(names.size())).append(GS);
        for (int i = 0; i < names.size(); i++) {
            if (i > 0) b.append(RS);
            b.append(names.get(i));
        }
        return hex(b.append(GS).append(signature).append(GS).append(foreign).toString());
    }

    /** hex(UTF-8(system GS ownerCount GS owner RS m RS sourceDprime... ...)) */
    private static String exEncodeArgs(int system, TreeMap<Integer, List<AudioText.Source>> active) {
        StringBuilder b = new StringBuilder(Integer.toString(system)).append(GS)
                .append(active.size()).append(GS);
        boolean firstOwner = true;
        for (Map.Entry<Integer, List<AudioText.Source>> kv : active.entrySet()) {
            if (!firstOwner) b.append(GS);
            firstOwner = false;
            b.append(kv.getKey()).append(RS).append(kv.getValue().size());
            for (AudioText.Source s : kv.getValue()) {
                b.append(RS).append(SourceCodec.encode(s));
            }
        }
        return hex(b.toString());
    }

    private static AudioText.Source src(String kind, int channels, int rate, int bits,
            long bitrate, boolean average, int objects, boolean header) {
        AudioText.Source s = new AudioText.Source();
        s.kind = kind; s.channels = channels; s.rate = rate; s.bits = bits;
        s.bitrate = bitrate; s.average = average; s.objects = objects; s.header = header;
        return s;
    }

    private static AudioDump.CodecClients cc(List<String> names, String signature, int foreign) {
        AudioDump.CodecClients c = new AudioDump.CodecClients();
        c.names.addAll(names);
        c.signature = signature;
        c.foreignVendorAc4 = foreign;
        return c;
    }

    private static AudioDump.Extractors ex(int system, TreeMap<Integer, List<AudioText.Source>> active) {
        AudioDump.Extractors e = new AudioDump.Extractors();
        e.system = system;
        e.active.putAll(active);
        return e;
    }

    private static void emitCc(String method, String args, AudioDump.CodecClients oracle) throws Exception {
        emit(method, args, oracle == null ? NULL : cc1Wire(oracle));
    }

    private static void emitEx(String method, String args, AudioDump.Extractors oracle) throws Exception {
        emit(method, args, oracle == null ? NULL : ex1Wire(oracle));
    }

    private static void ccCases() throws Exception {
        List<List<String>> nameSets = new ArrayList<>();
        nameSets.add(new ArrayList<>());
        nameSets.add(Arrays.asList(""));
        nameSets.add(Arrays.asList("", ""));
        nameSets.add(Arrays.asList("c2.dolby.ac4.decoder", "c2.dolby.ac4.decoder.secure", ""));
        nameSets.add(Arrays.asList("名字🎵", "a" + FS + "b\u0000\nc\r\td", "omx.google.aac.decoder"));
        String[] sigs = {"", "signature", "签名🎵" + FS + "\u0000\n"};
        int[] foreigns = {Integer.MIN_VALUE, -1, 0, 1, 2, Integer.MAX_VALUE};
        for (List<String> names : nameSets) {
            for (String sig : sigs) {
                for (int f : foreigns) {
                    AudioDump.CodecClients c = cc(names, sig, f);
                    String w = cc1Wire(c);
                    emit("encode_codec_clients", ccEncodeArgs(names, sig, f), w);
                    emit("decode_codec_clients", w, w);
                }
            }
        }
        // Invalid CC1 wires (must never decode on either side).
        String valid = cc1Wire(cc(Arrays.asList("a"), "s", 1));
        for (String bad : new String[]{
                "", "CC1", "CC1" + FS, "CC1" + FS + "0", "CC1" + FS + "0" + FS,
                "CC2" + FS + "1" + FS + "61" + FS + "73" + FS + "1",
                "cc1" + FS + "1" + FS + "61" + FS + "73" + FS + "1",
                valid + FS, valid + FS + "0",
                "CC1" + FS + "-1" + FS + FS + "0",
                "CC1" + FS + "-0" + FS + FS + "0",
                "CC1" + FS + "+1" + FS + "61" + FS + "73" + FS + "0",
                "CC1" + FS + "00" + FS + FS + "0",
                "CC1" + FS + "01" + FS + "61" + FS + "73" + FS + "0",
                "CC1" + FS + "2147483648" + FS + FS + "0",
                "CC1" + FS + "1" + FS + "61" + FS + "73" + FS + "2147483648",
                "CC1" + FS + "1" + FS + "61" + FS + "73" + FS + "-2147483649",
                "CC1" + FS + "1" + FS + "61" + FS + "73" + FS + "-0",
                "CC1" + FS + "1" + FS + "61" + FS + "73" + FS + "+1",
                "CC1" + FS + "1" + FS + "-" + FS + "73" + FS + "0",
                "CC1" + FS + "1" + FS + "6" + FS + "73" + FS + "0",
                "CC1" + FS + "1" + FS + "61" + FS + "FF" + FS + "0",
                "CC1" + FS + "1" + FS + "61" + FS + "66F" + FS + "0",
                "CC1" + FS + "1" + FS + "61" + FS + "73" + FS + "1" + FS,
                "CC1" + FS + "1" + FS + "61" + FS + "73" + FS + "1" + FS + "0",
                "CC1" + FS + "1" + FS + "61" + FS + "73" + FS + "\u0661",
        }) {
            emit("decode_codec_clients", bad, NULL);
        }
    }

    private static void exCases() throws Exception {
        AudioText.Source s1 = src("ac4", 6, 48000, 24, 768000L, true, 6, true);
        AudioText.Source s2 = src(null, -2147483648, 0, 0, Long.MIN_VALUE, false, 0, false);
        AudioText.Source s3 = src("名字🎵" + FS + "x\u0000", 2, 44100, 16, Long.MAX_VALUE,
                true, Integer.MAX_VALUE, false);
        List<TreeMap<Integer, List<AudioText.Source>>> activeSets = new ArrayList<>();
        activeSets.add(new TreeMap<>());
        TreeMap<Integer, List<AudioText.Source>> oneOwner = new TreeMap<>();
        oneOwner.put(-1, new ArrayList<>());
        activeSets.add(oneOwner);
        TreeMap<Integer, List<AudioText.Source>> many = new TreeMap<>();
        many.put(Integer.MIN_VALUE, Arrays.asList(s1, s2));
        many.put(0, new ArrayList<>());
        many.put(1234, Arrays.asList(s3, s1, s3));
        many.put(Integer.MAX_VALUE, Arrays.asList(s2));
        activeSets.add(many);
        for (int system : new int[]{Integer.MIN_VALUE, -1, 0, 1234, Integer.MAX_VALUE}) {
            for (TreeMap<Integer, List<AudioText.Source>> active : activeSets) {
                AudioDump.Extractors e = ex(system, active);
                String w = ex1Wire(e);
                emit("encode_extractors", exEncodeArgs(system, active), w);
                emit("decode_extractors", w, w);
                emit("system_has_active", w, Boolean.toString(AudioDump.systemHasActive(e)));
                Set<Integer> owners = new LinkedHashSet<>(active.keySet());
                owners.addAll(Arrays.asList(system, -99, 999, 1234));
                for (int owner : owners) {
                    AudioText.Source u = AudioDump.uniqueExtractor(e, owner);
                    emit("unique_extractor", w + FS + owner,
                            u == null ? "-" : SourceCodec.encode(u));
                }
            }
        }
        String valid = ex1Wire(ex(7, many));
        String srcHex = valid.split(FS, -1)[6];
        for (String bad : new String[]{
                "", "EX1", "EX1" + FS + "7", "EX1" + FS + "7" + FS,
                "EX2" + FS + "7" + FS + "0", "ex1" + FS + "7" + FS + "0",
                valid + FS, valid + FS + "0",
                "EX1" + FS + "+7" + FS + "0", "EX1" + FS + "7" + FS + "-1",
                "EX1" + FS + "7" + FS + "-0", "EX1" + FS + "7" + FS + "01",
                "EX1" + FS + "7" + FS + "2147483648",
                "EX1" + FS + "7" + FS + "2" + FS + "10" + FS + "1" + FS + srcHex,
                "EX1" + FS + "7" + FS + "2" + FS + "20" + FS + "0" + FS + "10" + FS + "0",
                "EX1" + FS + "7" + FS + "1" + FS + "10" + FS + "1" + FS + "-",
                "EX1" + FS + "7" + FS + "1" + FS + "10" + FS + "1" + FS + "FF",
                "EX1" + FS + "7" + FS + "1" + FS + "10" + FS + "1" + FS + "6" + FS,
                "EX1" + FS + "7" + FS + "1" + FS + "10" + FS + "0" + FS + "0",
                "EX1" + FS + "7" + FS + "1" + FS + "10" + FS + "1" + FS + srcHex + FS,
        }) {
            emit("decode_extractors", bad, NULL);
            emit("system_has_active", bad, "false");
            emit("unique_extractor", bad + FS + "1234", NULL);
        }
    }

    private static void dumpCases() throws Exception {
        // Reuse free-form dump inputs from the existing golden (never reuse its old expected output).
        Set<String> corpus = new LinkedHashSet<>();
        Set<String> kinds = new HashSet<>(Arrays.asList(
                "codecClients", "extractors", "dumpParse", "playerExclusive"));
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
        corpus.add("");
        corpus.add("garbage");
        corpus.add("Pid: 1234\n  Id: 12\n  Name: c2.dolby.ac4.decoder\n");
        corpus.add("mediaserver 1234\n  owner 1234: 1 source\n");
        for (String dump : corpus) {
            for (int pid : new int[]{-1, 0, 1234, 999}) {
                AudioDump.CodecClients c = AudioDump.codecClients(dump, pid);
                emitCc("encode_codec_clients", ccEncodeArgs(c.names, c.signature, c.foreignVendorAc4), c);
                emitCc("decode_codec_clients", cc1Wire(c), c);
            }
            AudioDump.Extractors e = AudioDump.extractors(dump);
            emitEx("encode_extractors", exEncodeArgs(e.system, new TreeMap<>(e.active)), e);
            emitEx("decode_extractors", ex1Wire(e), e);
            emit("system_has_active", ex1Wire(e), Boolean.toString(AudioDump.systemHasActive(e)));
            for (int owner : new LinkedHashSet<>(Arrays.asList(e.system, -1, 0, 1234, 999))) {
                AudioText.Source u = AudioDump.uniqueExtractor(e, owner);
                emit("unique_extractor", ex1Wire(e) + FS + owner,
                        u == null ? "-" : SourceCodec.encode(u));
            }
        }
        System.out.println("corpus=" + corpus.size() + " rows=" + rows + " methods=" + COUNTS);
    }

    public static void main(String[] args) throws Exception {
        ccCases();
        exCases();
        dumpCases();
        OUT.flush();
        OUT.close();
        System.out.println("generated=" + rows + " methods=" + COUNTS);
    }
}
