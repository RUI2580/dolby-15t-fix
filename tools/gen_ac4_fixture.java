import java.io.IOException;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import org.lunaris.dolby.info.Ac4Dsi;
import org.lunaris.dolby.info.Ac4Probe;
import org.lunaris.dolby.info.AudioDump;

/**
 * Ac4Dsi / Ac4Probe / AudioDump(ac4Idle, dropIdleAc4) 黄金 fixture 生成器。
 *
 * 输出确定性 TSV：method \t args \t expected。不含时间戳/随机数，两次生成 SHA 一致。
 * 这些 Java 类都是纯逻辑、不依赖 Android，可直接在本机 JDK 上驱动。
 */
public class gen_ac4_fixture {
    private static final List<String> LINES = new ArrayList<>();

    private static String hex(byte[] b) {
        StringBuilder sb = new StringBuilder(b.length * 2);
        for (byte x : b) sb.append(String.format("%02x", x & 0xff));
        return sb.toString();
    }

    private static byte[] unhex(String s) {
        byte[] out = new byte[s.length() / 2];
        for (int i = 0; i < out.length; i++) {
            out[i] = (byte) Integer.parseInt(s.substring(i * 2, i * 2 + 2), 16);
        }
        return out;
    }

    private static String join(List<String> xs) {
        return String.join(",", xs);
    }

    private static List<String> split(String s) {
        return s.isEmpty() ? new ArrayList<>() : new ArrayList<>(Arrays.asList(s.split(",", -1)));
    }

    private static byte[] concat(byte[] a, byte[] b) {
        byte[] out = Arrays.copyOf(a, a.length + b.length);
        System.arraycopy(b, 0, out, a.length, b.length);
        return out;
    }

    private static void emit(String method, String args, String expected) {
        LINES.add(method + "\t" + args + "\t" + expected);
    }

    /** 内存版 Ac4Dsi.In：从 byte[] 读，pos 用 long，长度按实际数组。 */
    private static final class MemIn implements Ac4Dsi.In {
        final byte[] d;

        MemIn(byte[] d) { this.d = d; }

        @Override
        public int read(long pos, byte[] buf, int off, int len) throws IOException {
            if (pos < 0 || pos >= d.length) return 0;
            int n = Math.min(len, d.length - (int) pos);
            System.arraycopy(d, (int) pos, buf, off, n);
            return n;
        }
    }

    /** 脚本化 Asker：回答固定值或抛 IOException，记录调用次数。 */
    private static final class ScriptAsker implements Ac4Probe.Asker {
        final String answer;
        final boolean fail;
        int calls = 0;

        ScriptAsker(String answer, boolean fail) {
            this.answer = answer;
            this.fail = fail;
        }

        @Override
        public String ask() throws IOException {
            calls++;
            if (fail) throw new IOException("scripted fail");
            return answer;
        }
    }

    /** 构造完整 moov/trak/mdia/minf/stbl/stsd 盒（8 字节大端头 + type）。 */
    private static byte[] box(String type, byte[] payload) {
        ByteBuffer bb = ByteBuffer.allocate(8 + payload.length).order(ByteOrder.BIG_ENDIAN);
        bb.putInt(8 + payload.length);
        bb.put(type.getBytes(StandardCharsets.US_ASCII));
        bb.put(payload);
        return bb.array();
    }

    /** stsd FullBox：box 头 8 + version/flags 4 + entry_count 4 + entry boxes。 */
    private static byte[] stsd(byte[]... entries) {
        int entryTotal = 0;
        for (byte[] e : entries) entryTotal += e.length;
        int boxLen = 8 + 4 + 4 + entryTotal;
        ByteBuffer bb = ByteBuffer.allocate(boxLen).order(ByteOrder.BIG_ENDIAN);
        bb.putInt(boxLen);
        bb.put("stsd".getBytes(StandardCharsets.US_ASCII));
        bb.put((byte) 0);
        bb.put((byte) 0);
        bb.put((byte) 0);
        bb.put((byte) 0);
        bb.putInt(entries.length);
        for (byte[] e : entries) bb.put(e);
        return bb.array();
    }

    /** 音频采样条目：28 字节 v0 AudioSampleEntry 头（版本 0）+ 内嵌配置盒。 */
    private static byte[] dac4Entry(byte[] config) {
        byte[] header = new byte[28];
        header[0] = 0; // version
        header[1] = 0; // flags
        return box("ac-4", concat(header, config));
    }

    private static byte[] moovWithStsd(byte[] stsdPayload) {
        byte[] trak = box("trak", box("mdia", box("minf", box("stbl", stsdPayload))));
        return box("moov", trak);
    }

    private static byte[] dac4(byte[] payload) {
        return box("dac4", payload);
    }

    private static byte[] imsBits(int firstVersion, int firstGroup, boolean firstPreVirtualized, boolean firstAjoc) {
        ByteBuffer bits = ByteBuffer.allocate(1024).order(ByteOrder.BIG_ENDIAN);
        int pos = 0;
        // header: version=1, bsv=0, r1, r4, npres=2
        pos = put(bits, pos, 3, 1);
        pos = put(bits, pos, 7, 0);
        pos = put(bits, pos, 1, 0);
        pos = put(bits, pos, 4, 0);
        pos = put(bits, pos, 9, 2);
        pos = put(bits, pos, 2, 0);
        pos += 32; pos += 32;
        pos = align(pos);
        pos = writePres(bits, pos, firstVersion, firstGroup, firstPreVirtualized, firstAjoc);
        // 第二 presentation：v1 兜底
        pos = writePres(bits, pos, 1, firstGroup, false, false);
        pos = align(pos);
        bits.position(pos);
        byte[] out = new byte[(pos + 7) / 8];
        bits.flip();
        bits.get(out);
        return out;
    }

    /** 完整写一个 presentation，字段顺序与 Ac4Dsi.presentation 逐位一致。 */
    private static int writePres(ByteBuffer bits, int pos, int version, int group, boolean preVirtualized, boolean ajoc) {
        int cfg = 0x1f; // 走 group() 分支
        pos = put(bits, pos, 5, cfg);
        pos = put(bits, pos, 3, 0);                 // mdcompat
        pos = put(bits, pos, 1, group >= 0 ? 1 : 0); // presentation_group_index
        if (group >= 0) pos = put(bits, pos, 5, group);
        pos = put(bits, pos, 2, 0);                 // frame rate multiplier
        pos = put(bits, pos, 2, 0);                 // frame rate fraction
        pos = put(bits, pos, 5, 0);                 // emdf_version
        pos = put(bits, pos, 10, 0);                // key_id
        // channel coded
        pos = put(bits, pos, 1, 1);
        pos = put(bits, pos, 5, 1);                 // chMode=1
        pos = put(bits, pos, 24, 0);                // channel mask
        // core differs
        pos = put(bits, pos, 1, 0);
        // filter
        pos = put(bits, pos, 1, 0);
        // cfg==0x1f -> group()
        pos = writeGroup(bits, pos, ajoc, 1);
        // preVirtualized
        pos = put(bits, pos, 1, preVirtualized ? 1 : 0);
        // add_emdf_substreams / bitrate_info / alternative
        pos = put(bits, pos, 1, 0);
        pos = put(bits, pos, 1, 0);
        pos = put(bits, pos, 1, 0);
        return pos;
    }

    /** 写一个 group：一个子流，cc=0，可指定 ajoc 与对象数。 */
    private static int writeGroup(ByteBuffer bits, int pos, boolean ajoc, int objects) {
        pos = put(bits, pos, 1, 1);                  // b_substreams_present
        pos = put(bits, pos, 1, 0);                  // b_hsf_ext
        pos = put(bits, pos, 1, 0);                  // b_channel_coded
        pos = put(bits, pos, 8, 1);                  // n=1
        pos = put(bits, pos, 2, 0);                  // dsi_sf_multiplier
        pos = put(bits, pos, 1, 0);                  // bitrate indicator
        if (ajoc) {
            pos = put(bits, pos, 1, 1);              // b_ajoc
            pos = put(bits, pos, 1, 1);              // 静态下混，不读 n_dmx
            pos = put(bits, pos, 6, objects - 1);    // objects
        } else {
            pos = put(bits, pos, 1, 0);              // b_ajoc=0
        }
        pos = put(bits, pos, 4, 0);                  // objects_assignment_mask
        pos = put(bits, pos, 1, 0);                  // b_content_type
        return pos;
    }

    private static int put(ByteBuffer bb, int pos, int n, int v) {
        for (int i = n - 1; i >= 0; i--) {
            int b = (v >> i) & 1;
            int byteIdx = pos >> 3;
            int bit = 7 - (pos & 7);
            int cur = bb.get(byteIdx) & 0xff;
            bb.put(byteIdx, (byte) ((cur & ~(1 << bit)) | (b << bit)));
            pos++;
        }
        return pos;
    }

    private static int align(int pos) {
        return (pos + 7) & ~7;
    }

    private static void emitAc4Dsi() throws IOException {
        // dec3 样本。
        byte[] dec3Joc = new byte[] { 0x00, 0x02, 0x02, 0x00, 0x01, 0x05, 0x03 };
        byte[] dec3NoJoc = new byte[] { 0x00, 0x02, 0x02, 0x00, 0x00, 0x05, 0x03 };
        byte[] dec3BadBsid = new byte[] { 0x00, 0x02, 0x00, 0x00, 0x01, 0x05, 0x03 };
        byte[] dec3Trunc = new byte[] { 0x00, 0x02, 0x02, 0x00, 0x01 };
        byte[] dec3Empty = new byte[0];

        // 单 presentation IMS（v2 + group + chMode=1 + preVirtualized）。
        byte[] imsPayload = singlePres(2, true);
        // 单 presentation 非 IMS（v1，preVirtualized=0）。
        byte[] nonImsPayload = singlePres(1, false);
        // 单 presentation A-JOC（v1，cc=0，ajoc=1，objects=4）。
        byte[] ajocPayload = ajocSinglePres(4);

        // find：完整 moov，ac4 entry 内嵌 dec3，返回 dec3 内容。
        byte[] full = moovWithStsd(stsd(dac4Entry(dac4(dec3Joc))));
        byte[] got = Ac4Dsi.find(new MemIn(full), full.length, "ac-4", "dac4");
        emit("find", "ac-4|dac4|" + hex(full), got == null ? "-" : hex(got));

        // find：无 moov -> null。
        byte[] noMoov = box("junk", new byte[] { 0 });
        got = Ac4Dsi.find(new MemIn(noMoov), noMoov.length, "ac-4", "dac4");
        emit("find", "ac-4|dac4|" + hex(noMoov), got == null ? "-" : hex(got));

        // find：两个 ac4 目标 -> 不唯一，null。
        byte[] twoTargets = moovWithStsd(stsd(dac4Entry(dac4(dec3Joc)), dac4Entry(dac4(dec3Joc))));
        got = Ac4Dsi.find(new MemIn(twoTargets), twoTargets.length, "ac-4", "dac4");
        emit("find", "ac-4|dac4|" + hex(twoTargets), got == null ? "-" : hex(got));

        // find：同一 ac4 里两个 dec3 -> 畸形，null。
        byte[] twoConfig = dac4Entry(concat(dac4(dec3Joc), dac4(dec3Joc)));
        byte[] twoCfgMoov = moovWithStsd(stsd(twoConfig));
        got = Ac4Dsi.find(new MemIn(twoCfgMoov), twoCfgMoov.length, "ac-4", "dac4");
        emit("find", "ac-4|dac4|" + hex(twoCfgMoov), got == null ? "-" : hex(got));

        // find：没有目标条目 -> null。
        byte[] noTarget = moovWithStsd(stsd(box("hdv", new byte[] { 0 })));
        got = Ac4Dsi.find(new MemIn(noTarget), noTarget.length, "ac-4", "dac4");
        emit("find", "ac-4|dac4|" + hex(noTarget), got == null ? "-" : hex(got));

        // parse：IMS / 非 IMS / A-JOC / 空 / 短。
        Ac4Dsi.Info info = Ac4Dsi.parse(imsPayload);
        emit("parse", hex(imsPayload), info == null ? "-" : imsLine(info));
        info = Ac4Dsi.parse(nonImsPayload);
        emit("parse", hex(nonImsPayload), info == null ? "-" : imsLine(info));
        info = Ac4Dsi.parse(ajocPayload);
        emit("parse", hex(ajocPayload), info == null ? "-" : imsLine(info));
        emit("parse", hex(new byte[0]), "-");
        emit("parse", hex(new byte[] { 0x00 }), "-");

        // ims：直接入口。
        emit("ims", hex(imsPayload), Ac4Dsi.ims(imsPayload) ? "true" : "false");
        emit("ims", hex(nonImsPayload), Ac4Dsi.ims(nonImsPayload) ? "true" : "false");
        emit("ims", hex(ajocPayload), Ac4Dsi.ims(ajocPayload) ? "true" : "false");
        emit("ims", hex(new byte[0]), Ac4Dsi.ims(new byte[0]) ? "true" : "false");

        // dec3_joc 边界。
        emit("dec3_joc", hex(dec3Joc), Ac4Dsi.dec3Joc(dec3Joc) ? "true" : "false");
        emit("dec3_joc", hex(dec3NoJoc), Ac4Dsi.dec3Joc(dec3NoJoc) ? "true" : "false");
        emit("dec3_joc", hex(dec3BadBsid), Ac4Dsi.dec3Joc(dec3BadBsid) ? "true" : "false");
        emit("dec3_joc", hex(dec3Trunc), Ac4Dsi.dec3Joc(dec3Trunc) ? "true" : "false");
        emit("dec3_joc", hex(dec3Empty), Ac4Dsi.dec3Joc(dec3Empty) ? "true" : "false");
    }

    private static byte[] singlePres(int version, boolean preVirtualized) {
        ByteBuffer bits = ByteBuffer.allocate(1024).order(ByteOrder.BIG_ENDIAN);
        int pos = 0;
        pos = put(bits, pos, 3, 1);
        pos = put(bits, pos, 7, 0);
        pos = put(bits, pos, 1, 0);
        pos = put(bits, pos, 4, 0);
        pos = put(bits, pos, 9, 1);
        pos = put(bits, pos, 2, 0);
        pos += 32; pos += 32;
        pos = align(pos);
        pos = writePres(bits, pos, version, 0, preVirtualized, false);
        pos = align(pos);
        bits.position(pos);
        byte[] out = new byte[(pos + 7) / 8];
        bits.flip();
        bits.get(out);
        return out;
    }

    private static byte[] ajocSinglePres(int objects) {
        ByteBuffer bits = ByteBuffer.allocate(1024).order(ByteOrder.BIG_ENDIAN);
        int pos = 0;
        pos = put(bits, pos, 3, 1);
        pos = put(bits, pos, 7, 0);
        pos = put(bits, pos, 1, 0);
        pos = put(bits, pos, 4, 0);
        pos = put(bits, pos, 9, 1);
        pos = put(bits, pos, 2, 0);
        pos += 32; pos += 32;
        pos = align(pos);
        // 写一个 cc=0 的 presentation：手写字段，避免 cc=1 的 channel mask 路径。
        int cfg = 0x1f;
        pos = put(bits, pos, 5, cfg);
        pos = put(bits, pos, 3, 0);
        pos = put(bits, pos, 1, 1);
        pos = put(bits, pos, 5, 0);
        pos = put(bits, pos, 2, 0);
        pos = put(bits, pos, 2, 0);
        pos = put(bits, pos, 5, 0);
        pos = put(bits, pos, 10, 0);
        pos = put(bits, pos, 1, 0);  // b_presentation_channel_coded=0
        pos = put(bits, pos, 1, 0);  // core differs
        pos = put(bits, pos, 1, 0);  // filter
        pos = writeGroup(bits, pos, true, objects);
        pos = put(bits, pos, 1, 0);  // preVirtualized=0
        pos = put(bits, pos, 1, 0);
        pos = put(bits, pos, 1, 0);
        pos = align(pos);
        bits.position(pos);
        byte[] out = new byte[(pos + 7) / 8];
        bits.flip();
        bits.get(out);
        return out;
    }

    private static String imsLine(Ac4Dsi.Info i) {
        return (i.ims ? "1" : "0") + "," + (i.ajoc ? "1" : "0") + "," + i.objects;
    }

    private static void emitAc4ProbeAndAudioDump() {
        // probed_codec 边界。
        emit("probed_codec", "c2.dolby.ac4.decoder", Ac4Probe.probedCodec("c2.dolby.ac4.decoder") ? "true" : "false");
        emit("probed_codec", "OMX.dolby.ac4.decoder", Ac4Probe.probedCodec("OMX.dolby.ac4.decoder") ? "true" : "false");
        emit("probed_codec", "Omx.Dolby.Ac4.Decoder.secure", Ac4Probe.probedCodec("Omx.Dolby.Ac4.Decoder.secure") ? "true" : "false");
        emit("probed_codec", "c2.dolby.ac4.decoder.other", Ac4Probe.probedCodec("c2.dolby.ac4.decoder.other") ? "true" : "false");
        emit("probed_codec", "null", Ac4Probe.probedCodec(null) ? "true" : "false");

        // ac4_idle 边界。
        emit("ac4_idle", "ac4 0 1", AudioDump.ac4Idle("ac4 0 1") ? "true" : "false");
        emit("ac4_idle", "ac4 0 0", AudioDump.ac4Idle("ac4 0 0") ? "true" : "false");
        emit("ac4_idle", "ac4 1 1", AudioDump.ac4Idle("ac4 1 1") ? "true" : "false");
        emit("ac4_idle", "ac4 0 2", AudioDump.ac4Idle("ac4 0 2") ? "true" : "false");
        emit("ac4_idle", "ac4", AudioDump.ac4Idle("ac4") ? "true" : "false");
        emit("ac4_idle", "", AudioDump.ac4Idle("") ? "true" : "false");
        emit("ac4_idle", "null", AudioDump.ac4Idle(null) ? "true" : "false");

        // drop_idle_ac4：直接给定 answer。
        emit("drop_idle_ac4", "ac4 0 1,omx.dolby.ac4.decoder|ac4 0 1",
                join(AudioDump.dropIdleAc4(split("ac4 0 1,omx.dolby.ac4.decoder"), "ac4 0 1")));
        emit("drop_idle_ac4", "c2.dolby.ac4.decoder,omx.dolby.ac4.decoder|ac4 0 0",
                join(AudioDump.dropIdleAc4(split("c2.dolby.ac4.decoder,omx.dolby.ac4.decoder"), "ac4 0 0")));
        emit("drop_idle_ac4", "x,y|ac4 1 1", join(AudioDump.dropIdleAc4(split("x,y"), "ac4 1 1")));
        emit("drop_idle_ac4", "a,b|", join(AudioDump.dropIdleAc4(split("a,b"), "")));
        emit("drop_idle_ac4", "a,b|null", join(AudioDump.dropIdleAc4(split("a,b"), null)));

        // Ac4Probe 状态序列：filter / answer / reset。
        // filter：没有 AC4 不问，原样返回。
        emit("probe_new", "1000", "-");
        Ac4Probe p = new Ac4Probe(1000);
        ScriptAsker a0 = new ScriptAsker("ac4 0 1", false);
        List<String> out0 = p.filter(split("c2.other,omx.dolby.ac4.decoder"), "k1", 0, a0);
        emit("filter", "1000|c2.other,omx.dolby.ac4.decoder|k1|0|ac4 0 1|0",
                p.answer() + "|" + join(out0));

        // filter：有 AC4，首问。
        emit("probe_new", "1000", "-");
        p = new Ac4Probe(1000);
        a0 = new ScriptAsker("ac4 0 1", false);
        out0 = p.filter(split("c2.dolby.ac4.decoder,x"), "k1", 10, a0);
        emit("filter", "1000|c2.dolby.ac4.decoder,x|k1|10|ac4 0 1|0",
                p.answer() + "|" + join(out0));

        // filter：同一 key、ttl 内不重问（answer 保留）。
        emit("probe_new", "1000", "-");
        p = new Ac4Probe(1000);
        ScriptAsker a1 = new ScriptAsker("ac4 0 1", false);
        List<String> names = split("c2.dolby.ac4.decoder,x");
        List<String> first = p.filter(names, "k1", 10, a1);
        ScriptAsker a2 = new ScriptAsker("ac4 1 1", false);
        List<String> second = p.filter(names, "k1", 20, a2);
        emit("filter", "1000|c2.dolby.ac4.decoder,x|k1|10|ac4 0 1|0",
                p.answer() + "|" + join(first));
        emit("filter", "1000|c2.dolby.ac4.decoder,x|k1|20|ac4 1 1|0",
                p.answer() + "|" + join(second));

        // filter：key 变了重问。
        emit("probe_new", "1000", "-");
        p = new Ac4Probe(1000);
        a0 = new ScriptAsker("ac4 0 1", false);
        p.filter(split("c2.dolby.ac4.decoder,x"), "k1", 10, a0);
        a1 = new ScriptAsker("ac4 1 1", false);
        List<String> afterKeyChange = p.filter(split("c2.dolby.ac4.decoder,x"), "k2", 20, a1);
        emit("filter", "1000|c2.dolby.ac4.decoder,x|k2|20|ac4 1 1|0",
                p.answer() + "|" + join(afterKeyChange));

        // filter：ttl 到期重问。
        emit("probe_new", "1000", "-");
        p = new Ac4Probe(1000);
        a0 = new ScriptAsker("ac4 0 1", false);
        p.filter(split("c2.dolby.ac4.decoder,x"), "k1", 10, a0);
        a1 = new ScriptAsker("ac4 1 1", false);
        List<String> afterTtl = p.filter(split("c2.dolby.ac4.decoder,x"), "k1", 1010, a1);
        emit("filter", "1000|c2.dolby.ac4.decoder,x|k1|1010|ac4 1 1|0",
                p.answer() + "|" + join(afterTtl));

        // filter：ask 抛 IOException -> answer=""。
        emit("probe_new", "1000", "-");
        p = new Ac4Probe(1000);
        ScriptAsker fail = new ScriptAsker(null, true);
        List<String> ioOut = p.filter(split("OMX.dolby.ac4.decoder,x"), "k1", 0, fail);
        emit("filter", "1000|OMX.dolby.ac4.decoder,x|k1|0|null|1",
                p.answer() + "|" + join(ioOut));

        // filter：回答为 idle，非 AC4 不丢。
        emit("probe_new", "1000", "-");
        p = new Ac4Probe(1000);
        a0 = new ScriptAsker("ac4 0 1", false);
        List<String> idleOut = p.filter(split("c2.dolby.ac4.decoder,omx.dolby.ac4.decoder"), "k1", 0, a0);
        emit("filter", "1000|c2.dolby.ac4.decoder,omx.dolby.ac4.decoder|k1|0|ac4 0 1|0",
                p.answer() + "|" + join(idleOut));

        // answer/reset 状态序列。
        emit("probe_init", "1000", "-");
        emit("probe_new", "1000", "-");
        p = new Ac4Probe(1000);
        a0 = new ScriptAsker("ac4 0 1", false);
        List<String> ansFilterOut = p.filter(split("c2.dolby.ac4.decoder,x"), "k1", 10, a0);
        emit("filter", "1000|c2.dolby.ac4.decoder,x|k1|10|ac4 0 1|0",
                p.answer() + "|" + join(ansFilterOut));
        emit("answer", "-", p.answer() == null ? "-" : p.answer());
        p.reset();
        emit("reset", "-", "-");
        emit("answer", "-", p.answer() == null ? "-" : p.answer());
    }

    public static void main(String[] args) throws Exception {
        emitAc4Dsi();
        emitAc4ProbeAndAudioDump();
        Path out = Path.of(args.length > 0 ? args[0] : "crates/dolby_app/tests/data/ac4_golden.tsv");
        Files.writeString(out, String.join("\n", LINES) + "\n", StandardCharsets.UTF_8);
        System.out.println("ac4 golden lines: " + LINES.size() + " -> " + out.toAbsolutePath());
    }
}
