// Java 黄金 fixture 生成器：AudioNames / AudioText / PlaybackFormat / Playing.channels
// 编译：javac -d <tmp> -sourcepath app/src tools/gen_info_format_fixture.java
// 运行：java -cp <tmp> gen_info_format_fixture <output.tsv>
// 输出：kind\targs\texpected；字符串统一 hex(UTF-8)，null 为 "-"，列表项以 U+0001 分隔。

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
    }
}
