// Java 黄金 fixture 生成器：AudioNames / AudioText / PlaybackFormat / Playing.channels / AudioDump（含 parse）
// 环境依赖：JDK 17（已在 OpenJDK 17 实测；String.split/trim/Character.isWhitespace/Pattern 语义以 JDK 17 为准）。
// 编译：javac -d <tmp> -sourcepath app/src tools/gen_info_format_fixture.java
// 运行：java -Dfixture.out=<output.tsv> -cp <tmp> gen_info_format_fixture
//       （默认输出路径为 crates/dolby_app/tests/data/info_format_golden.tsv）
// 输出：kind\targs\texpected；字符串统一 hex(UTF-8)，null 为 "-"，列表项以 U+0001 分隔。
// 追加约定：第 7 节 AudioDump 行仅追加在既有 3290 行之后，不改动前 6 节的任何输出。

import java.io.BufferedWriter;
import java.io.FileOutputStream;
import java.io.OutputStreamWriter;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.lang.reflect.Constructor;
import java.lang.reflect.Method;

import org.lunaris.dolby.info.AudioDump;
import org.lunaris.dolby.info.AudioNames;
import org.lunaris.dolby.info.AudioText;
import org.lunaris.dolby.info.PlaybackFormat;

public final class gen_info_format_fixture {
    private static final String SEP1 = "\u0001";
    private static final String SEP2 = "\u0002";
    private static final BufferedWriter OUT;
    private static int lines = 0;

    private gen_info_format_fixture() {}

    private static String enc(String s) {
        if (s == null) return "-";
        byte[] b = s.getBytes(StandardCharsets.UTF_8);
        StringBuilder sb = new StringBuilder(b.length * 2);
        final char[] H = "0123456789abcdef".toCharArray();
        for (byte x : b) {
            sb.append(H[(x >>> 4) & 15]).append(H[x & 15]);
        }
        return sb.toString();
    }

    private static String encList(List<String> list) {
        if (list == null) return "-";
        return enc(String.join(SEP1, list));
    }

    private static String src(AudioText.Source s) {
        if (s == null) return "-";
        return enc(String.join(SEP2,
                enc(s.kind), "" + s.channels, "" + s.rate, "" + s.bits,
                "" + s.bitrate, "" + s.average, "" + s.objects, "" + s.header));
    }

    private static AudioText.Source decSrc(String t) {
        if (t.equals("-")) return null;
        String[] p = t.split(SEP2, -1);
        AudioText.Source s = new AudioText.Source();
        s.kind = p[0].equals("-") ? null : new String(fromHex(p[0]), StandardCharsets.UTF_8);
        s.channels = Integer.parseInt(p[1]);
        s.rate = Integer.parseInt(p[2]);
        s.bits = Integer.parseInt(p[3]);
        s.bitrate = Long.parseLong(p[4]);
        s.average = Boolean.parseBoolean(p[5]);
        s.objects = Integer.parseInt(p[6]);
        s.header = Boolean.parseBoolean(p[7]);
        return s;
    }

    private static String pf(PlaybackFormat f) {
        if (f == null) return "-";
        return enc(String.join(SEP2, enc(f.kind), enc(f.decoder), src(f.source), "" + f.inferred));
    }

    private static String playing(AudioDump.Playing p) {
        if (p == null) return "-";
        return enc(String.join(SEP2,
                "" + p.threadType, "" + p.threadRate, "" + p.halFormat, "" + p.halMask,
                "" + p.devices, "" + p.pid, "" + p.uid, "" + p.session, "" + p.id,
                "" + p.port, "" + p.format, "" + p.mask, "" + p.rate, "" + p.usage,
                "" + p.muted, "" + p.dap));
    }

    private static String text(AudioText t) {
        if (t == null) return "-";
        return enc(String.join(SEP2, t.title, t.summary, String.join(SEP1, t.lines)));
    }

    // PlaybackFormat 的若干辅助在 Java 里是 private，用反射取权威实现，不改 Java 源。
    private static Object callPf(String name, Class<?>[] types, Object... a) throws Exception {
        Method m = PlaybackFormat.class.getDeclaredMethod(name, types);
        m.setAccessible(true);
        return m.invoke(null, a);
    }

    private static PlaybackFormat newPf(String kind, String dec, AudioText.Source s, boolean inf)
            throws Exception {
        Constructor<PlaybackFormat> c = PlaybackFormat.class.getDeclaredConstructor(
                String.class, String.class, AudioText.Source.class, boolean.class);
        c.setAccessible(true);
        return c.newInstance(kind, dec, s, inf);
    }

    private static byte[] fromHex(String h) {
        byte[] b = new byte[h.length() / 2];
        for (int i = 0; i < b.length; i++) {
            b[i] = (byte) Integer.parseInt(h.substring(i * 2, i * 2 + 2), 16);
        }
        return b;
    }

    private static String dec(String h) {
        return h.equals("-") ? null : new String(fromHex(h), StandardCharsets.UTF_8);
    }

    private static void emit(String kind, String args, String expected) throws Exception {
        OUT.write(kind + "\t" + args + "\t" + expected + "\n");
        lines++;
    }

    private static void emitBool(String kind, String args, boolean v) throws Exception {
        emit(kind, args, v ? "true" : "false");
    }

    private static void emitEnc(String kind, String args, String v) throws Exception {
        emit(kind, args, enc(v));
    }

    private static String encPlayings(List<AudioDump.Playing> l) {
        if (l == null) return "-";
        if (l.isEmpty()) return "-";
        List<String> items = new ArrayList<>();
        for (AudioDump.Playing p : l) items.add(playing(p));
        return enc(String.join(SEP1, items));
    }

    private static String codecClientsStr(AudioDump.CodecClients cc) {
        return enc(String.join(SEP2, encList(cc.names), enc(cc.signature), "" + cc.foreignVendorAc4));
    }

    private static String extractorsStr(AudioDump.Extractors ex) {
        java.util.TreeMap<Integer, java.util.List<AudioText.Source>> sorted =
                new java.util.TreeMap<>(ex.active);
        List<String> entries = new ArrayList<>();
        for (Map.Entry<Integer, java.util.List<AudioText.Source>> e : sorted.entrySet()) {
            List<String> hs = new ArrayList<>();
            for (AudioText.Source s : e.getValue()) hs.add(src(s));
            entries.add(e.getKey() + "=" + String.join(",", hs));
        }
        return enc("" + ex.system + SEP2 + String.join(SEP1, entries));
    }

    private static AudioDump.Playing mkPlaying(int tt, int tr, int hf, long hm, long dev,
                                               int fmt, long mask, int rate, boolean dap) {
        AudioDump.Playing p = new AudioDump.Playing();
        p.threadType = tt; p.threadRate = tr; p.halFormat = hf; p.halMask = hm;
        p.devices = dev; p.pid = 1234; p.uid = 10361; p.session = 42;
        p.id = 7; p.port = 3; p.format = fmt; p.mask = mask; p.rate = rate;
        p.usage = 1; p.muted = false; p.dap = dap;
        return p;
    }

    private static AudioText.Source mkSrc(String kind, int ch, int rate, int bits,
                                          long bps, boolean avg, int objs, boolean header) {
        AudioText.Source s = new AudioText.Source();
        s.kind = kind; s.channels = ch; s.rate = rate; s.bits = bits;
        s.bitrate = bps; s.average = avg; s.objects = objs; s.header = header;
        return s;
    }

    static {
        try {
            OUT = new BufferedWriter(new OutputStreamWriter(
                    new FileOutputStream(System.getProperty("fixture.out", "crates/dolby_app/tests/data/info_format_golden.tsv")),
                    StandardCharsets.UTF_8));
        } catch (Exception e) {
            throw new RuntimeException(e);
        }
    }

    public static void main(String[] args) throws Exception {
        try {
            build();
        } finally {
            OUT.close();
        }
        System.out.println("generated=" + lines);
    }

    private static void build() throws Exception {
        // 1. codecKind
        String[] codecs = {
            null, "", "c2.dolby.eac3.decoder", "C2.DOLBY.EAC3.DECODER",
            "c2.dolby.eac3.decoder.ac3", "c2.dolby.eac3.decoder.eac3",
            "c2.dolby.eac3.decoder.eac3-joc", "c2.dolby.eac3.decoder.eac3_joc.secure",
            "c2.dolby.eac3.decoder.secure", "c2.dolby.eac3.decoder_extra",
            "c2.dolby.eac3.encoder", "c2.dolby.eac3.decoder.other",
            "omx.google.eac3.decoder", "omx.google.eac3-joc.decoder",
            "omx.google.ac3.decoder", "omx.google.ac4.decoder", "c2.dolby.ac4.decoder",
            "c2.dolby.ac4.decoder.IMS", "omx.google.flac.decoder", "omx.google.alac.decoder",
            "omx.google.aac.decoder", "omx.google.xaac.decoder", "omx.google.mp3.decoder",
            "omx.google.opus.decoder", "omx.google.vorbis.decoder", "omx.google.ape.decoder",
            "omx.google.dsd.decoder", "omx.google.mpegh.decoder", "omx.google.amr.decoder",
            "omx.google.amrnb.decoder", "omx.google.amrwb.decoder", "omx.google.wma.decoder",
            "omx.google.dts.decoder", "omx.google.dts.hd.decoder", "omx.google.iamf.decoder",
            "omx.google.raw.decoder", "omx.google.video.decoder", "unknown.decoder",
            "İ.AAC.DECODER", "ＡＡＣ.decoder", "ß.eac3.decoder",
            "decoder.eac3.joc", "eac3.joc.aac", "ac4", "ac3.eac3"
        };
        for (String c : codecs) {
            emitEnc("codecKind", enc(c), AudioNames.codecKind(c));
        }

        // 2. mimeKind / lossless
        String[] mimes = {
            null, "", " ", "audio/ac4", " AUDIO/AC4 ; codecs=x ", "audio/ac-4",
            "audio/eac3", "audio/e-ac-3", "audio/eac3-joc", "audio/ac3", "audio/flac",
            "audio/alac", "audio/aac", "audio/mp4a-latm", "audio/mpeg", "audio/opus",
            "audio/vorbis", "audio/raw", "audio/x-wav", "audio/wav", "audio/vnd.wave",
            "audio/x-flac", "audio/vnd.dts", "audio/vnd.dts.hd", "audio/true-hd",
            "audio/x-ape", "audio/x-ms-wma", "audio/amr-wb", "audio/mp4",
            "audio/x-weird", "video/mp4", "audio/\tAC4\t", "audio/AAC;codecs=mp4a"
        };
        for (String m : mimes) {
            emitEnc("mimeKind", enc(m), AudioNames.mimeKind(m));
        }
        String[] kinds = {
            null, "", "AC4", "AC4 IMS", "AC4 A-JOC", "E-AC3", "E-AC3 JOC",
            "FLAC", "ALAC", "PCM", "APE", "DSD", "TrueHD", "AAC", "MP3", "DTS-HD"
        };
        for (String k : kinds) {
            emitBool("lossless", enc(k), AudioNames.lossless(k));
        }

        // 3. compressed / bits / rate / kbps / channels / device / bluetooth
        int[] formats = {
            0, 0x01000000, 0x02000000, 0x03000000, 0x04000000, 0x05000000,
            0x06000000, 0x07000000, 0x08000000, 0x09000000, 0x0a000000,
            0x0a000001, 0x0b000000, 0x0c000000, 0x0d000000, 0x0e000000,
            0x14000000, 0x15000000, 0x16000000, 0x17000000, 0x18000000,
            0x1a000000, 0x1b000000, 0x1c000000, 0x1d000000, 0x1e000000,
            0x22000000, 0x24000000, 0x25000000, 0x2c000000, 0xff000000,
            -1, Integer.MIN_VALUE
        };
        for (int f : formats) emitEnc("compressed", "" + f, AudioNames.compressed(f));
        for (int f : new int[]{0, 1, 2, 3, 4, 5, 6, 99, -1}) {
            emitEnc("bits", "" + f, AudioNames.bits(f));
        }
        for (int hz : new int[]{-1000, 0, 1, 10, 125, 8000, 11025, 44100, 48000, 96000,
                                192000, 44050, 96005, 2675, 1000000, Integer.MAX_VALUE}) {
            emitEnc("rate", "" + hz, AudioNames.rate(hz));
        }
        for (long bps : new long[]{-1, 0, 1, 500, 501, 192_500, 768_000, 1_000_000_000L}) {
            emitEnc("kbps", "" + bps, AudioNames.kbps(bps));
        }
        long[] masks = {
            0, 0x1, 0x3, 0x4, 0x8, 0x30, 0x3f, 0x3ff, 0x3fff_ffffL,
            0x8000_0000L | 3, 0x4000_0000L | 3, 0x8000_0008L,
            (1L << 40) | 0x8000_0008L, -1L, 0x000f_f800L, Long.MIN_VALUE
        };
        for (long m : masks) {
            emitEnc("channels", "" + m, AudioNames.channels(m));
            emit("playingChannels", "" + m, "" + AudioDump.channels(m));
        }
        long[] devs = {
            0, 0x1, 0x2, 0x4, 0x8, 0x10, 0x20, 0x40, 0x80, 0x100, 0x200,
            0x400, 0x2000, 0x4000, 0x400_0000, 0x2000_0000, 0x2000_0001,
            0x2000_0002, 0x800_0000, 0x3, 0x2000_0080L, -1L
        };
        for (long d : devs) {
            Object[] r = AudioNames.device(d);
            emit("device", "" + d, r == null ? "-" : (r[0] + "|" + enc((String) r[1])));
            emitBool("bluetooth", "" + d, AudioNames.bluetooth(d));
        }

        // 4. PlaybackFormat helpers
        String[] pfKinds = {null, "PCM", "FLAC", "AC3", "E-AC3", "E-AC3 JOC",
                            "AC3 / E-AC3", "AC4", "AC4 IMS", "AC4 A-JOC", "DTS", "DTS-HD"};
        for (String a : pfKinds) {
            for (String b : pfKinds) {
                emitBool("compat", enc(a) + "\t" + enc(b), PlaybackFormat.compat(a, b));
                emitBool("carries", enc(a) + "\t" + enc(b),
                        (Boolean) callPf("carries", new Class<?>[]{String.class, String.class}, a, b));
                if (a != null && b != null) {
                    emitEnc("refine", enc(a) + "\t" + enc(b),
                            (String) callPf("refine", new Class<?>[]{String.class, String.class}, a, b));
                    emitEnc("concrete", enc(a) + "\t" + enc(b),
                            (String) callPf("concrete", new Class<?>[]{String.class, String.class}, a, b));
                }
            }
        }

        AudioText.Source[] srcs = {
            null, mkSrc(null, 0, 0, 0, 0, false, 0, false),
            mkSrc("AC4", 2, 48000, 0, 0, false, 0, false),
            mkSrc("AC4 IMS", 2, 48000, 0, 768_000, false, 0, true),
            mkSrc("AC4 A-JOC", 2, 48000, 0, 768_000, true, 16, true),
            mkSrc("FLAC", 2, 44100, 24, 1024_000, false, 0, true),
            mkSrc("E-AC3 JOC", 6, 48000, 0, 448_000, false, 0, true),
            mkSrc("E-AC3", 6, 48000, 0, 448_000, false, 0, false),
            mkSrc("DTS-HD", 8, 48000, 24, 3000_000, false, 0, true),
            mkSrc("PCM", 2, 48000, 16, 1536_000, false, 0, false),
        };
        for (AudioText.Source ex : srcs) {
            for (AudioText.Source lo : srcs) {
                emit("hint", src(ex) + "\t" + src(lo), src((AudioText.Source) callPf("hint",
                        new Class<?>[]{AudioText.Source.class, AudioText.Source.class}, ex, lo)));
            }
        }

        // asInferredIms / byDecoder
        for (AudioText.Source s : srcs) {
            PlaybackFormat base = newPf("AC4", "c2.dolby.ac4.decoder", s, false);
            emit("asInferredIms", pf(base), pf(PlaybackFormat.asInferredIms(base)));
            emit("byDecoder", pf(base) + "\t" + enc("AC4 A-JOC"),
                 pf(PlaybackFormat.byDecoder(base, "AC4 A-JOC")));
            emit("byDecoder", pf(base) + "\t" + enc("AC4"),
                 pf(PlaybackFormat.byDecoder(base, "AC4")));
        }

        // 5. resolve（保序 LinkedHashMap/LinkedHashSet 路径、单解码器 / 多解码器 / 旁证冲突）
        String[][] nameSets = {
            null, {},
            {"c2.dolby.ac4.decoder"},
            {"c2.dolby.ac4.decoder", "c2.dolby.ac4.decoder", "omx.google.flac.decoder"},
            {"omx.google.flac.decoder", "c2.dolby.ac4.decoder"},
            {"omx.google.eac3.decoder", "c2.dolby.eac3.decoder.ac3"},
            {"omx.google.eac3-joc.decoder", "omx.google.eac3.decoder"},
            {"omx.google.dts.decoder", "omx.google.dts.hd.decoder"},
            {"omx.google.aac.decoder", "omx.google.mp3.decoder"},
            {"unknown.decoder"},
            {"c2.dolby.eac3.decoder", "c2.dolby.eac3.decoder.eac3-joc.secure"},
        };
        int[] rFormats = {0, 0x0a000001, 0x0d000000, 0x22000000, 0x09000000, 0x1b000000, 0xff000000};
        for (int f : rFormats) {
            for (String[] ns : nameSets) {
                List<String> names = ns == null ? null : Arrays.asList(ns);
                for (AudioText.Source lo : new AudioText.Source[]{null, srcs[4], srcs[5], srcs[6]}) {
                    for (AudioText.Source ex : new AudioText.Source[]{null, srcs[3], srcs[5]}) {
                        emit("resolve", f + "\t" + encList(names) + "\t" + src(lo) + "\t" + src(ex),
                             pf(PlaybackFormat.resolve(f, names, lo, ex)));
                    }
                }
            }
        }
        // matchCandidates 直接覆盖（构造按保序插入的去重表）
        for (String[] ns : nameSets) {
            if (ns == null || ns.length == 0) continue;
            Map<String, List<String>> byKind = new LinkedHashMap<>();
            for (String n : ns) {
                String k = AudioNames.codecKind(n);
                if (k == null) continue;
                List<String> l = byKind.computeIfAbsent(k, x -> new ArrayList<>());
                if (!l.contains(n)) l.add(n);
            }
            StringBuilder bk = new StringBuilder();
            for (Map.Entry<String, List<String>> e : byKind.entrySet()) {
                if (bk.length() > 0) bk.append(SEP2);
                bk.append(e.getKey()).append('=').append(String.join(SEP1, e.getValue()));
            }
            for (String hk : pfKinds) {
                for (AudioText.Source s : new AudioText.Source[]{null, srcs[4], srcs[5], srcs[6]}) {
                    emit("matchCandidates", enc(bk.toString()) + "\t" + enc(hk) + "\t" + src(s),
                         pf((PlaybackFormat) callPf("matchCandidates",
                                 new Class<?>[]{Map.class, String.class, AudioText.Source.class},
                                 byKind, hk, s)));
                }
            }
        }

        // 6. AudioText.of 三个重载（标题/摘要/逐行严格逐字）
        AudioDump.Playing[] plays = {
            mkPlaying(0, 0, 0, 0, 0, 0, 0, 0, false),
            mkPlaying(4, 48000, 5, 0x3, 0x2, 0x22000000, 0x3, 48000, true),
            mkPlaying(7, 48000, 5, 0x3, 0x400, 0x0a000001, 0x3fff_ffffL, 48000, true),
            mkPlaying(1, 44100, 4, 0x3, 0x80, 0x0a000000, 0x3, 44100, false),
            mkPlaying(5, 96000, 5, 0x3ff, 0x2000, 0x1b000000, 0x3, 96000, true),
            mkPlaying(8, 48000, 5, 0x3, 0x2, 0, 0x3, 48000, false),
            mkPlaying(0, 0, 1, 0x3, 0x1, 0, 0x8000_0003L, 48000, true),
        };
        String[] devices = {"手机扬声器", "HDMI", "蓝牙耳机", ""};
        String[] bts = {null, "杜比全景声", "LDAC"};
        String[] spats = {null, "0", "1", "2", "3"};
        String[] apps = {null, "MXPlayer", ""};
        String[] profiles = {null, "电影", "音乐"};
        for (AudioDump.Playing p : plays) {
            for (AudioText.Source s : new AudioText.Source[]{null, srcs[4], srcs[5]}) {
                String codec = "c2.dolby.ac4.decoder";
                AudioText t1 = AudioText.of(p, codec, s, "手机扬声器", null, null, true, "MXPlayer");
                emit("textOf", playing(p) + "\t" + enc(codec) + "\t" + src(s)
                        + "\t" + enc("手机扬声器") + "\t-\t-\ttrue\t" + enc("MXPlayer"),
                     text(t1));
                for (String bt : bts) {
                    for (String spat : spats) {
                        for (String prof : profiles) {
                            AudioText t2 = AudioText.of(p, codec, s, devices[0], bt, spat,
                                    p.dap, apps[0], prof);
                            emit("textOfProfile", playing(p) + "\t" + enc(codec) + "\t" + src(s)
                                    + "\t" + enc(devices[0]) + "\t" + enc(bt) + "\t" + enc(spat)
                                    + "\t" + p.dap + "\t" + enc(apps[0]) + "\t" + enc(prof),
                                 text(t2));
                        }
                    }
                }
            }
        }
        // textOfFormat 直接喂 PlaybackFormat
        for (AudioDump.Playing p : new AudioDump.Playing[]{plays[1], plays[2], plays[4]}) {
            for (String[] ns : new String[][]{{"c2.dolby.eac3.decoder"}, {"c2.dolby.ac4.decoder", "omx.google.flac.decoder"}}) {
                PlaybackFormat f = PlaybackFormat.resolve(p.format, Arrays.asList(ns), srcs[4], null);
                for (String d : devices) {
                    for (String app : apps) {
                        AudioText t = AudioText.of(p, f, d, "LDAC", "2", true, app, "电影");
                        emit("textOfFormat", playing(p) + "\t" + pf(f) + "\t" + enc(d)
                                + "\t" + enc("LDAC") + "\t" + enc("2") + "\ttrue\t"
                                + enc(app) + "\t" + enc("电影"), text(t));
                    }
                }
            }
        }
        buildAudioDump();
    }

    // 7. AudioDump 全量剩余公开方法 + parse（只追加在文件末尾，不动前 6 节）
    private static void buildAudioDump() throws Exception {
        String tHead0 = "Playback thread 0x12345, name playback, tid 2345, type 0 (MIXER)\n";
        String tMeta = "  Sample rate: 48000\n  HAL format: 0x5\n  Channel mask: 0x3\n  Output devices: 0x2\n";
        String tDap = "  - name: DAP\n";
        String tTrk1 = "    7    yes    1234/ 10361   42    3    AUDIO_FORMAT_AC4   0x1234    0a000001    00000003    48000    2    1    0    -inf\n";
        String tTrk2 = "  ab 12   yes   1234/10361   43    4   AUDIO_FORMAT_EAC3   0xabcd    00000003    000003ff    44100    9    14    0    -12.5dB\n";
        String tTrkNo = "    8    no     999/1000   99    5   AUDIO_FORMAT_AAC   0x1    00000001    00000003    44100    0    1    0    0dB\n";
        String tTrk3 = "    9    yes    777/10361   44    6   AUDIO_FORMAT_AAC   0x1    0d000000    00000003    48000    0    16    0    -inf\n";

        String dumpMulti = tHead0 + tMeta + tDap + tTrk1 + tTrkNo + tTrk2
                + "  Local log output:\n  Local log line with yes inside\n" + tTrk3
                + "Other thread 0x999, name off, tid 1, type 1 (DIRECT)\n"
                + "  Sample rate: 96000\n  HAL format: 0x1\n  Channel mask: 0x3fff\n  Output devices: 0x40\n"
                + "Other thread 0x998, name x, tid 2, type 3 (DUPLICATE)\n" + tMeta + tTrk1
                + "Mix thread 0x997, name y, tid 3, type 6 (SPATIALIZER)\n" + tMeta + tDap + tTrk1
                + "Mix thread 0x996, name z, tid 4, type 7 (SPATIAL)\n  Sample rate: 48000\n" + tDap + tTrk3;
        // 测试：非空白开头含 " thread 0x" 的坏头行会 finish 并把 cur 置 null
        String dumpAbort = tHead0 + tMeta + tTrk1
                + "  LeadingSpace thread 0xabc but starts with space stays cur\n"
                + tTrk2
                + "BROKEN thread 0xfoo not a valid header line\n"
                + tTrk3
                + "Another thread 0x111, name n, tid 9, type 4 (OFFLOAD)\n"
                + tMeta + tTrk2.replace("1234/", "555/");

        String[] parseDumps = {
            "", "\n", "\n\n", "plain text only\n", tHead0, tHead0 + tMeta,
            dumpMulti, dumpMulti + "\n\n", dumpMulti.replace("\n", "\r\n"),
            dumpAbort, dumpAbort.replace("\n", "\r\n"),
            " \u00A0 thread 0x1, name nbsp, tid 1, type 1 (X)\nSample rate: 12345\n" + tTrk1,
            tHead0 + "  Output devices: 0x4000000000000000\n  Channel mask: 0x80000003\n  HAL format: 0x80000005\n" + tTrk1,
            tHead0 + "  Output devices: nohex\n  Channel mask: none\n  HAL format: none\n" + tTrk1,
            tHead0 + tMeta + "    1  yes 1/2 3 4 f 0x1 00000000 00000000 8000 0 0 0 -inf  EXTRA TRAILING WORDS\n",
            tHead0 + tMeta + "  a 1 yes 1/2 3 4 f 0x1 00000000 00000003 8000 0 14 0 -inf\n",
            tHead0 + tMeta + "  abc 1 yes 1/2 3 4 f 0x1 00000000 00000003 8000 0 14 0 -inf\n",
            tHead0 + tMeta + tTrk1.replace(" yes ", "  yes  ") + "no log\n",
            tHead0 + tMeta + "    Local log first\n" + tTrk1,
        };
        for (String d : parseDumps) {
            emit("dumpParse", enc(d), encPlayings(AudioDump.parse(d)));
        }

        // key
        AudioDump.Playing[] keyPs = {
            mkPlaying(0, 48000, 5, 0x3, 2, 0x0a000001, 0x3, 48000, false),
            mkPlaying(8, 96000, 1, 0x3ff, -2L, -1, 0x3fff_ffffL, 192000, true),
            mkPlaying(-1, 0, 0, 0, Long.MIN_VALUE, Integer.MIN_VALUE, Long.MAX_VALUE, 0, false),
        };
        for (AudioDump.Playing p : keyPs) {
            emit("key", playing(p), enc(AudioDump.key(p)));
        }

        // main
        List<List<AudioDump.Playing>> mainLists = new ArrayList<>();
        mainLists.add(new ArrayList<AudioDump.Playing>());
        AudioDump.Playing media = mkPlaying(0, 48000, 5, 0x3, 2, 1, 0x3, 48000, false);
        media.usage = 1;
        AudioDump.Playing game = mkPlaying(4, 48000, 5, 0x3, 2, 1, 0x3, 48000, false);
        game.usage = 14;
        AudioDump.Playing unk = mkPlaying(7, 48000, 5, 0x3, 2, 1, 0x3ff, 48000, false);
        unk.usage = 0;
        AudioDump.Playing alarm = mkPlaying(0, 48000, 5, 0x3, 2, 1, 0x3, 48000, false);
        alarm.usage = 16;
        AudioDump.Playing notif = mkPlaying(0, 48000, 5, 0x3, 2, 1, 0x3, 48000, false);
        notif.usage = 5;
        AudioDump.Playing gameHigh = mkPlaying(1, 48000, 5, 0x3, 2, 1, 0x3ff, 48000, false);
        gameHigh.usage = 14;
        List<AudioDump.Playing> l1 = new ArrayList<>(Arrays.asList(notif, game, unk, media, alarm));
        mainLists.add(l1);
        mainLists.add(new ArrayList<>(Arrays.asList(notif, alarm)));
        mainLists.add(new ArrayList<>(Arrays.asList(notif, media, game)));
        List<AudioDump.Playing> tie = new ArrayList<>(Arrays.asList(game, gameHigh));
        mainLists.add(tie);
        mainLists.add(new ArrayList<>(Arrays.asList(gameHigh, game)));
        AudioDump.Playing u0a = mkPlaying(0, 0, 0, 0, 0, 0, 0x3, 0, false);
        u0a.usage = 0; u0a.muted = true;
        AudioDump.Playing u16a = mkPlaying(8, 0, 0, 0, 0, 0, 0x3, 0, false);
        u16a.usage = 16; u16a.muted = false;
        mainLists.add(new ArrayList<>(Arrays.asList(u0a, u16a)));
        mainLists.add(new ArrayList<>(Arrays.asList(u16a, u0a)));
        mainLists.add(new ArrayList<>(Arrays.asList(media, media, gameHigh)));
        for (List<AudioDump.Playing> l : mainLists) {
            emit("mainPick", encPlayings(l), playing(AudioDump.main(l)));
        }

        // playerExclusive
        String[][] peCases = {
            {null, "1234"}, {"", "1234"}, {"   \n\n ", "1234"},
            {"1234", "1234"}, {"1234\n1234\n", "1234"}, {"  1234 \n\t1234\t ", "1234"},
            {"1234\n5678", "1234"}, {"1234\nabc", "1234"}, {"1234\n12a", "1234"},
            {"1234567890", "1234567890"}, {"123456789", "123456789"},
            {"1234", "0"}, {"1234", "-1"}, {"-1", "-1"}, {"+1234", "1234"},
            {"\u00A01234", "1234"}, {"١٢٣\n١٢٣", "123"}, {"١٢٣", "123"},
            {"2147483647", "2147483647"}, {"999999999", "999999999"},
        };
        for (String[] c : peCases) {
            int pid = Integer.parseInt(c[1]);
            emitBool("playerExclusive", enc(c[0]) + "\t" + pid, AudioDump.playerExclusive(c[0], pid));
        }

        // ac4SoleNoObjects / ac4DecoderKind / parseAc4Cfg / parseHrirCfg
        String[] texts = {
            null, "", "   ", "ac4 1 0 1", "ac4 1 2 1", "ac4 1 1 1", "ac4 0 1 1", "ac4 1 0 0",
            "ac4 1 0 1 0 1 0", "ac4 1 1 1 1 0 0", "ac4 1 1 1 0 1 0", "ac4 1 1 1 0 0 1",
            "ac4 1 0 1 1 0 0 extra", "  ac4\t1\n0\r1  ", "ac4\u00A01\u00A00\u00A01",
            "ac4 1 1 1 2 0 0", "ac4 1 1 1 -1 0 2", "ac4 1 1 1 0 2 -1", "ac4 1 1 1 +1 0 0",
            "ac4 1 1 1 01 0 0", "ac4 1 1 1 abc 0 0", "ac4 1 1 1 99999999999 0 0", "ac4 0 1 1 1 0 0",
            "ac4cfg 1 2 1", "ac4cfg 0 0 0 extra", "ac4cfg 2 0 0", "ac4cfg 1 3 0", "ac4cfg 1 4 0",
            "ac4cfg 1 -1 0", "ac4cfg 1 0 2", "ac4cfg 1 0", "ac4cfg +1 03 +0", "ac4cfg 1 1 0",
            "ac4cfg abc 1 0", "ac4cfg 1 99999999999 0", "other 1 2 1",
            "hrircfg 0 0", "hrircfg 3 2", "hrircfg 3 1 extra", "hrircfg 4 0", "hrircfg 0 4",
            "hrircfg -1 0", "hrircfg 0 -1", "hrircfg 01 +2", "hrircfg 1", "hrircfg a b", "hrircfg 3 3",
        };
        for (String s : texts) {
            emitBool("ac4SoleNoObjects", enc(s), AudioDump.ac4SoleNoObjects(s));
            emitEnc("ac4DecoderKind", enc(s), AudioDump.ac4DecoderKind(s));
            int[] cfg = AudioDump.parseAc4Cfg(s);
            emit("parseAc4Cfg", enc(s), cfg == null ? "-" : cfg[0] + "," + cfg[1] + "," + cfg[2]);
            int[] hc = AudioDump.parseHrirCfg(s);
            emit("parseHrirCfg", enc(s), hc == null ? "-" : hc[0] + "," + hc[1]);
        }

        // codecClients / codecs
        String dumpCodecs1 = ""
                + "Pid: 1234\n"
                + "  Id: 12\n  Name: c2.dolby.ac4.decoder\n"
                + "  Id: 5\n  Name: c2.dolby.eac3.decoder\n"
                + "  Name: omx.google.aac.decoder\n"
                + "  Name: omx.google.flac.decoder\n"
                + "  Name: c2.dolby.eac3.encoder\n"
                + "  Name: com.vendor.customthing\n"
                + "  Id: -7\n  Name: omx.google.mp3.decoder\n"
                + "Pid: 999\n"
                + "  Id: 99\n  Name: c2.dolby.ac4.decoder\n"
                + "  Name: c2.dolby.ac4.decoder.secure\n"
                + "  Name: c2.dolby.eac3.decoder\n"
                + "Pid: 1234\n"
                + "  Id: 8\n  Name: omx.google.aac.decoder\n"
                + "  Id: 3\n  Name: OMX.google.eac3.decoder\n"
                + "Events logs start here\n"
                + "Pid: 1234\n  Id: 1\n  Name: c2.dolby.ac4.decoder\n";
        String dumpCodecs2 = ""
                + "  Pid:   55\n  Name: c2.dolby.ac4.decoder\n"
                + "  Id:   -9223372036854775807\n  Name: c2.dolby.eac3.decoder.eac3\n"
                + "  Name: OMX.google.aac.decoder\n"
                + "  Pid: 66\n  Id: 1\n  Name: c2.dolby.ac4.decoder\n"
                + "  Pid: 55\n  Name: c2.dolby.eac3.decoder\n"
                + "  Pid: 55\n  Id: 0\n  Name: c2.dolby.ac4.decoder.ims\n";
        for (String[] dp : new String[][]{{dumpCodecs1, "1234"}, {dumpCodecs2, "55"}, {dumpCodecs1, "999"}, {dumpCodecs1, "-1"}, {"", "1234"}, {"Events logs", "1234"}}) {
            int pid = Integer.parseInt(dp[1]);
            AudioDump.CodecClients cc = AudioDump.codecClients(dp[0], pid);
            emit("codecClients", enc(dp[0]) + "\t" + pid, codecClientsStr(cc));
            emit("codecs", enc(dp[0]) + "\t" + pid, encList(AudioDump.codecs(dp[0], pid)));
        }

        // extractors / uniqueExtractor / systemHasActive
        String exD1 = ""
                + "mediaserver 2345\n"
                + "FLACExtractor for mime, pid 2345: active\n"
                + "  entry track { id: 1, mime: (char*) audio/raw, #chn: (int32_t) 2, srte: (int32_t) 96000, brte: (int32_t) 4608000, bits: (int32_t) 24 } : active\n"
                + "  entry track { id: 2, mime: (char*) video/avc } : active\n"
                + "  entry track { id: 3, mime: (char*) audio/raw, #chn: (int32_t) 1, #chn: (int32_t) 6, srte: (int32_t) 48000 } : deleted\n"
                + "FooExtractor for mime, pid 1111: deleted\n"
                + "  entry track { id: 4, mime: (char*) audio/ac4 } : active\n"
                + "MediaCodecExtractor for mime, pid 1234: active\n"
                + "  entry track { mime: (char*) audio/mp4a-latm, #chn: (int32_t) 2 } : active\n"
                + "  entry track { mime: (char*) audio/x-aac, #chn: (int32_t) 1, srte: (int32_t) 44100 } : active\n"
                + "OtherExtractor for mime, pid 5678: active\n"
                + "  track { mime: (char*) audio/x-ac4 } : active\n";
        String exD2 = "mediaserver 888\nFooExtractor for mime, pid 1: active\n"
                + "track { mime: (char*) audio/unknown-sub } : active\n"
                + "track { mime: (char*) audio/x-he-aac } : active\r\n";
        String exD3 = "mediaserver 1234\nFLACExtractor for mime, pid 1234: active\n"
                + "track { mime: (char*) audio/raw, bits: (int32_t) 16, bits: (int32_t) 32, brte: (int32_t) 1411200 } : active\n"
                + "WeirdExtractor for mime, pid -5: active\n"
                + "track { mime: (char*) audio/3gpp } : active";
        String[] exDumps = {exD1, exD2, exD3, "", "mediaserver 0\n", "mediaserver abc\n"};
        for (String d : exDumps) {
            AudioDump.Extractors ex = AudioDump.extractors(d);
            emit("extractors", enc(d), extractorsStr(ex));
            for (int owner : new int[]{2345, 1234, 5678, 1111, 1, -5, 888, 999, ex.system}) {
                emit("uniqueExtractor", enc(d) + "\t" + owner, src(AudioDump.uniqueExtractor(ex, owner)));
            }
            emitBool("systemHasActive", enc(d), AudioDump.systemHasActive(ex));
        }

        // bluetooth(dump)
        String[] btDumps = {
            "",
            "no codec config here",
            "mCodecConfig: {codecName: LDAC, mSampleRate:0x1234(96000), mBitsPerSample:0x4(32)}",
            "mCodecConfig: {codecName:  LHDC  , mSampleRate:0x0(48000), mBitsPerSample:0x0(24)}",
            "mCodecConfig: {codecName: aptX, mSampleRate:0xabc(044100)}",
            "mCodecConfig: {codecName: SBC, mBitsPerSample:0x0(016)}",
            "mCodecConfig: {codecName: AAC}",
            "mCodecConfig: {codecName: AAC} trailing codecName: FAKE",
            "mCodecConfig: prefix } codecName: AFTER_BRACE",
            "mCodecConfig: {codecName: INVALID CODEC, mSampleRate:0x1(48000)}\nmCodecConfig: {codecName: LDAC, mBitsPerSample:0x1(24)}",
            "mCodecConfig: {codecName: INVALID CODEC}",
            "mCodecConfig: {mSampleRate:0x1(48000)}\nmCodecConfig: {codecName: LC3, mSampleRate:0xab(0)}",
            "mCodecConfig: {codecName: 多字节编码 , mSampleRate:0xabcdefABCDEF(44100), mBitsPerSample:0xABCDEF(24)}\n",
        };
        for (String d : btDumps) {
            emitEnc("dumpBluetooth", enc(d), AudioDump.bluetooth(d));
        }
    }
}
