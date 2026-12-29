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
        return box(type.getBytes(StandardCharsets.US_ASCII), payload);
    }

    /** 任意 4 字节 type 的盒，用于验证 US_ASCII 非 ASCII 字节 -> '?'。 */
    private static byte[] box(byte[] type4, byte[] payload) {
        ByteBuffer bb = ByteBuffer.allocate(8 + payload.length).order(ByteOrder.BIG_ENDIAN);
        bb.putInt(8 + payload.length);
        bb.put(type4);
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

    /** 大端位写入器：与 Ac4Dsi.Bits 的 MSB 优先顺序严格一致。 */
    private static final class BitWriter {
        final ByteBuffer bb;
        int pos;

        BitWriter(int bytes) {
            bb = ByteBuffer.allocate(bytes).order(ByteOrder.BIG_ENDIAN);
        }

        int put(int n, int v) {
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

        int align() {
            pos = (pos + 7) & ~7;
            return pos;
        }

        byte[] bytes() {
            int n = (pos + 7) / 8;
            byte[] out = new byte[n];
            bb.position(0);
            bb.get(out, 0, n);
            return out;
        }
    }

    /** 一个 presentation 的规格：对应 Ac4Dsi.parse 读到的 pv / pb / presentation 位流。 */
    private static final class Pres {
        final int version;
        final int group;
        final boolean preVirtualized;
        final boolean ajoc;
        final boolean enabled;
        final int objects;
        final boolean channelCoded;
        final int chMode;

        Pres(int version, int group, boolean preVirtualized, boolean ajoc, boolean enabled,
             int objects, boolean channelCoded, int chMode) {
            this.version = version;
            this.group = group;
            this.preVirtualized = preVirtualized;
            this.ajoc = ajoc;
            this.enabled = enabled;
            this.objects = objects;
            this.channelCoded = channelCoded;
            this.chMode = chMode;
        }
    }

    /** 按 Ac4Dsi.parse 的确切布局构造 dac4：12 字节头 + 每个 [pv(8) pb(8) presentation(pb 字节)]。 */
    private static byte[] dac4Bits(Pres... pres) {
        BitWriter h = new BitWriter(1024);
        h.put(3, 1);                 // ac4_dsi_version=1
        h.put(7, 0);                 // bsv
        h.put(1, 0);
        h.put(4, 0);
        h.put(9, pres.length);       // npres
        h.put(2, 0);
        h.align();                   // 26 bit -> 4 字节；余下 8 字节对应 skip(32)+skip(32) 全 0
        byte[] head = h.bytes();
        byte[] out = new byte[12];
        System.arraycopy(head, 0, out, 0, head.length);
        for (Pres p : pres) {
            byte[] body = writePres(p);
            out = concat(out, new byte[] { (byte) p.version, (byte) body.length });
            out = concat(out, body);
        }
        return out;
    }

    /** 完整写一个 presentation，字段顺序与 Ac4Dsi.presentation 逐位一致。 */
    private static byte[] writePres(Pres p) {
        BitWriter w = new BitWriter(512);
        int cfg = 0x1f; // 走 group() 分支
        w.put(5, cfg);
        w.put(3, 0);                                   // mdcompat
        w.put(1, p.group >= 0 ? 1 : 0);                // presentation_group_index
        if (p.group >= 0) w.put(5, p.group);
        w.put(2, 0);                                   // frame rate multiplier
        w.put(2, 0);                                   // frame rate fraction
        w.put(5, 0);                                   // emdf_version
        w.put(10, 0);                                  // key_id
        w.put(1, p.channelCoded ? 1 : 0);              // b_presentation_channel_coded
        if (p.channelCoded) {
            w.put(5, p.chMode);
            if (p.chMode >= 11 && p.chMode <= 14) { w.put(1, 0); w.put(2, 0); }
            w.put(24, 0);                              // presentation_channel_mask
        }
        w.put(1, 0);                                   // b_presentation_core_differs
        if (p.enabled) {
            w.put(1, 0);                               // 无 filter，enabled 默认 true
        } else {
            w.put(1, 1);                               // b_presentation_filter=1
            w.put(1, 0);                               // b_enable_presentation=0
            w.put(8, 0);                               // filter 跳过 0 字节
        }
        writeGroup(w, p);                              // cfg==0x1f -> group()
        w.put(1, p.preVirtualized ? 1 : 0);
        w.put(1, 0);                                   // b_add_emdf_substreams
        w.put(1, 0);                                   // b_presentation_bitrate_info
        w.put(1, 0);                                   // b_alternative
        w.align();
        return w.bytes();
    }

    /** 写一个 group：一个子流，可指定 cc、ajoc 与对象数。 */
    private static void writeGroup(BitWriter w, Pres p) {
        w.put(1, 1);                                   // b_substreams_present
        w.put(1, 0);                                   // b_hsf_ext
        boolean groupCc = !p.ajoc && p.channelCoded;   // group 内的 b_channel_coded 与 presentation 独立
        w.put(1, groupCc ? 1 : 0);                     // b_channel_coded
        w.put(8, 1);                                   // n=1
        w.put(2, 0);                                   // dsi_sf_multiplier
        w.put(1, 0);                                   // bitrate indicator
        if (groupCc) {
            w.put(24, 0);                              // channel mask
        } else if (p.ajoc) {
            w.put(1, 1);                               // b_ajoc
            w.put(1, 1);                               // 静态下混，不读 n_dmx
            w.put(6, p.objects - 1);                   // objects
            w.put(4, 0);                               // objects_assignment_mask
        } else {
            w.put(1, 0);                               // b_ajoc=0
            w.put(4, 0);                               // objects_assignment_mask
        }
        w.put(1, 0);                                   // b_content_type
    }

    /** 便捷：IMS / A-JOC 常用预设。 */
    private static Pres imsPres(int version, int group, boolean preVirtualized, boolean ajoc) {
        return new Pres(version, group, preVirtualized, ajoc, true, 1, true, 1);
    }

    private static Pres ajocPres(int version, int objects) {
        return new Pres(version, 0, false, true, true, objects, false, -1);
    }

    /** 通过 moov/stsd 包裹一段 dac4 payload 并调用 find，同时发 parse / ims / find 三行。 */
    private static void emitDac4Sample(String label, byte[] payload, String expected) throws IOException {
        emit("parse", hex(payload), expected);
        Ac4Dsi.Info i = Ac4Dsi.parse(payload);
        emit("ims", hex(payload), i != null && i.ims ? "true" : "false");
        byte[] full = moovWithStsd(stsd(dac4Entry(dac4(payload))));
        byte[] got = Ac4Dsi.find(new MemIn(full), full.length, "ac-4", "dac4");
        emit("find", "ac-4|dac4|" + hex(full), got == null ? "-" : hex(got));
        System.out.println("  dac4 sample " + label + " -> " + (i == null ? "null" : imsLine(i)));
    }

    private static void emitAc4Dsi() throws IOException {
        // dec3 样本。
        byte[] dec3Joc = new byte[] { 0x00, 0x02, 0x02, 0x00, 0x01, 0x05, 0x03 };
        byte[] dec3NoJoc = new byte[] { 0x00, 0x02, 0x02, 0x00, 0x00, 0x05, 0x03 };
        byte[] dec3BadBsid = new byte[] { 0x00, 0x02, 0x00, 0x00, 0x01, 0x05, 0x03 };
        byte[] dec3Trunc = new byte[] { 0x00, 0x02, 0x02, 0x00, 0x01 };
        byte[] dec3Empty = new byte[0];

        // ── dac4 v1/v2 主路径（先写 pv/pb 长度前缀，再写 presentation 位流） ──
        // IMS 单版本：pv=2 与 pv=1 各一，IMS 仅认 version==2。
        byte[] imsV2 = dac4Bits(imsPres(2, 0, true, false));
        byte[] imsV1 = dac4Bits(imsPres(1, 0, true, false));
        // A-JOC 单版本：objects>0，substreams=1 才报对象数。
        byte[] ajocV1 = dac4Bits(ajocPres(1, 4));
        byte[] ajocV2 = dac4Bits(ajocPres(2, 6));
        // v2 IMS + 同编号 v1 兜底（标准双版本）。
        byte[] imsPair = dac4Bits(imsPres(2, 3, true, false), imsPres(1, 3, false, false));
        // 双版本顺序反：v1 兜底在前、v2 IMS 在后 -> 不标。
        byte[] pairReversed = dac4Bits(imsPres(1, 3, false, false), imsPres(2, 3, true, false));
        // enabled=false（b_presentation_filter=1, b_enable_presentation=0）。
        byte[] disabled = dac4Bits(new Pres(2, 0, true, false, false, 1, true, 1));
        // ims+ajoc 自相矛盾（conclude 跳过该版本）。
        byte[] contradiction = dac4Bits(imsPres(2, 0, true, true));

        emitDac4Sample("ims-v2", imsV2, "1,0,0");
        emitDac4Sample("ims-v1-not-ims", imsV1, "0,0,0");
        emitDac4Sample("ajoc-v1-objects4", ajocV1, "0,1,4");
        emitDac4Sample("ajoc-v2-objects6", ajocV2, "0,1,6");
        emitDac4Sample("v2-ims-plus-v1-fallback", imsPair, "1,0,0");
        emitDac4Sample("pair-reversed", pairReversed, "0,0,0");
        emitDac4Sample("disabled", disabled, "0,0,0");
        emitDac4Sample("ims-ajoc-contradiction", contradiction, "0,0,0");

        // find：完整 moov，ac4 entry 内嵌 dac4，返回 dac4 内容。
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

        // parse：空 / 短（保留负向边界）。
        emit("parse", hex(new byte[0]), "-");
        emit("parse", hex(new byte[] { 0x00 }), "-");
        emit("ims", hex(new byte[0]), Ac4Dsi.ims(new byte[0]) ? "true" : "false");

        // dec3_joc：true 主路径 + false 边界。
        // b[1]&7 + 1 = 独立子流数；每子流 3 字节（dep!=0 多 1 字节）；
        // 随后扩展字节低位 1 且 complexity 1..16 才为 true。
        byte[][] dec3Cases = new byte[][] {
            // n=1, bsid=1, dep=0, ext=1, complexity=5 -> true
            { 0x00, 0x00, 0x02, 0x00, 0x00, 0x01, 0x05 },
            // n=1, bsid=16 (0x20), dep=0, ext=1, complexity=1 -> true
            { 0x00, 0x00, 0x20, 0x00, 0x00, 0x01, 0x01 },
            // n=1, bsid=1, dep=1 (0x02 at pos+2), 4 字节子流 -> true
            { 0x00, 0x00, 0x02, 0x00, 0x02, 0x00, 0x01, 0x03 },
            // n=2, 两条无 dep, ext=1, complexity=16 -> true
            { 0x00, 0x01, 0x02, 0x00, 0x00, 0x02, 0x00, 0x00, 0x01, 0x10 },
            // n=1, complexity=0 -> false
            { 0x00, 0x00, 0x02, 0x00, 0x00, 0x01, 0x00 },
            // n=1, complexity=17 -> false
            { 0x00, 0x00, 0x02, 0x00, 0x00, 0x01, 0x11 },
            // n=1, 扩展标记低位 0 -> false
            { 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x05 },
            // fscod=3 -> false
            { 0x00, 0x00, (byte) 0xc2, 0x00, 0x00, 0x01, 0x05 },
            dec3Joc, dec3NoJoc, dec3BadBsid, dec3Trunc, dec3Empty
        };
        for (byte[] d : dec3Cases) {
            emit("dec3_joc", hex(d), Ac4Dsi.dec3Joc(d) ? "true" : "false");
        }
    }

    private static void emitUsAsciiBoxTypes() throws IOException {
        byte[] q4 = new byte[] { (byte) 0x80, (byte) 0x80, (byte) 0x80, (byte) 0x80 };
        // Java US_ASCII 对 >=0x80 字节产出 U+FFFD（CharsetDecoder replacement，JDK 17 实测）。
        String repl = "\ufffd\ufffd\ufffd\ufffd";
        // 能找到：stsd 内 config 盒类型 0x80*4 -> Java US_ASCII 解码 4 个 U+FFFD。
        byte[] configPayload = new byte[] { 0x00, 0x02, 0x00, 0x01, 0x05, 0x03 };
        byte[] stsdCfg = stsd(dac4Entry(box(q4, configPayload)));
        byte[] moovCfg = moovWithStsd(stsdCfg);
        byte[] got = Ac4Dsi.find(new MemIn(moovCfg), moovCfg.length, "ac-4", repl);
        emit("find", "ac-4|" + repl + "|" + hex(moovCfg), got == null ? "-" : hex(got));
        // 找不到：顶层 moov 类型 0x80*4 -> 4 个 U+FFFD != "moov"。
        byte[] badMoov = box(q4, new byte[] { 0 });
        got = Ac4Dsi.find(new MemIn(badMoov), badMoov.length, repl, "dac4");
        emit("find", repl + "|dac4|" + hex(badMoov), got == null ? "-" : hex(got));
    }

    /** now/at 64 位回绕：Java 有符号 long 差值语义，逐组探针真伪由 Java 直接给出。 */
    private static void emitWrapFilterCases() throws IOException {
        long[][] pairs = new long[][] {
            { 0L, -1L },                       // now-at = 1
            { -1L, 0L },                       // now-at = -1（无符号比较会误判为过期）
            { Long.MIN_VALUE, Long.MAX_VALUE },// now-at = 1
            { Long.MAX_VALUE, Long.MIN_VALUE },// now-at = -1
            { 500L, 0L }                       // now-at = 500 < ttl
        };
        List<String> names = new ArrayList<>();
        names.add("c2.dolby.ac4.decoder");
        names.add("x");
        for (long[] pair : pairs) {
            emit("probe_new", "1000", "-");
            Ac4Probe p = new Ac4Probe(1000L);
            String out1 = join(p.filter(names, "k", pair[1], () -> "ac4 0 1"));
            emit("filter", "1000|c2.dolby.ac4.decoder,x|k|" + pair[1] + "|ac4 0 1|0",
                    "ac4 0 1|" + out1);
            String out2 = join(p.filter(names, "k", pair[0], () -> "ac4 1 1"));
            emit("filter", "1000|c2.dolby.ac4.decoder,x|k|" + pair[0] + "|ac4 1 1|0",
                    p.answer() + "|" + out2);
        }
    }

    private static void emitUnicodeCodecNames() {
        String[] names = new String[] {
            "C2.DOLBY.AC4.DECODER",
            "C2.DOLBY.AC4.DECODER.SECURE",
            "c2.dolby.ac4.decoder.\u0130",        // 土耳其语İ (U+0130)
            "c2.dolby.ac4.decoder.\u0131",        // 无点ı (U+0131)
            "c2.do\u00dfby.ac4.decoder",          // 德语ß
            "\uff32\uff24\uff2c\uff2f\uff2c\uff29\uff2c\uff21\uff23\uff34\uff2e\uff24\uff25\uff23\uff2f\uff24\uff25\uff32", // 全角
            "c2.do\u212aby.ac4.decoder"           // Kelvin 符号 K -> k
        };
        for (String n : names) {
            emit("probed_codec", n, Ac4Probe.probedCodec(n) ? "true" : "false");
        }
    }

    private static void emitSevenFieldAc4Idle() {
        String[] answers = new String[] {
            "ac4 0 0 0 0 0 0",
            "ac4 1 0 0 0 0 0",
            "ac4 0 0 1 0 0 0",
            "ac4 0 0 0 1 0 0",
            "ac4 0 0 0 0 1 0",
            "ac4 0 0 0 0 0 1",
            "ac4 0 1 0 0 0 0",
            "  ac4   0  1  0  0  0  0  "
        };
        for (String a : answers) {
            emit("ac4_idle", a, AudioDump.ac4Idle(a) ? "true" : "false");
        }
        emit("drop_idle_ac4", "c2.dolby.ac4.decoder,omx.dolby.ac4.decoder,x|ac4 0 1 0 0 0 0",
                join(AudioDump.dropIdleAc4(split("c2.dolby.ac4.decoder,omx.dolby.ac4.decoder,x"), "ac4 0 1 0 0 0 0")));
        emit("drop_idle_ac4", "c2.dolby.ac4.decoder,x|ac4 0 0 0 0 0 0",
                join(AudioDump.dropIdleAc4(split("c2.dolby.ac4.decoder,x"), "ac4 0 0 0 0 0 0")));
    }

    private static void emitAc4DsiLegacyDec3() throws IOException {
        byte[] dec3Joc = new byte[] { 0x00, 0x02, 0x02, 0x00, 0x01, 0x05, 0x03 };
        // 保留旧 find 负向样本（按序输出与旧 golden 兼容）。
        byte[] noMoov = box("junk", new byte[] { 0 });
        byte[] got = Ac4Dsi.find(new MemIn(noMoov), noMoov.length, "ac-4", "dac4");
        emit("find", "ac-4|dac4|" + hex(noMoov), got == null ? "-" : hex(got));
        byte[] twoTargets = moovWithStsd(stsd(dac4Entry(dac4(dec3Joc)), dac4Entry(dac4(dec3Joc))));
        got = Ac4Dsi.find(new MemIn(twoTargets), twoTargets.length, "ac-4", "dac4");
        emit("find", "ac-4|dac4|" + hex(twoTargets), got == null ? "-" : hex(got));
        byte[] twoConfig = dac4Entry(concat(dac4(dec3Joc), dac4(dec3Joc)));
        byte[] twoCfgMoov = moovWithStsd(stsd(twoConfig));
        got = Ac4Dsi.find(new MemIn(twoCfgMoov), twoCfgMoov.length, "ac-4", "dac4");
        emit("find", "ac-4|dac4|" + hex(twoCfgMoov), got == null ? "-" : hex(got));
        byte[] noTarget = moovWithStsd(stsd(box("hdv", new byte[] { 0 })));
        got = Ac4Dsi.find(new MemIn(noTarget), noTarget.length, "ac-4", "dac4");
        emit("find", "ac-4|dac4|" + hex(noTarget), got == null ? "-" : hex(got));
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
        emitUnicodeCodecNames();

        // ac4_idle 边界。
        emit("ac4_idle", "ac4 0 1", AudioDump.ac4Idle("ac4 0 1") ? "true" : "false");
        emit("ac4_idle", "ac4 0 0", AudioDump.ac4Idle("ac4 0 0") ? "true" : "false");
        emit("ac4_idle", "ac4 1 1", AudioDump.ac4Idle("ac4 1 1") ? "true" : "false");
        emit("ac4_idle", "ac4 0 2", AudioDump.ac4Idle("ac4 0 2") ? "true" : "false");
        emit("ac4_idle", "ac4", AudioDump.ac4Idle("ac4") ? "true" : "false");
        emit("ac4_idle", "", AudioDump.ac4Idle("") ? "true" : "false");
        emit("ac4_idle", "null", AudioDump.ac4Idle(null) ? "true" : "false");
        emitSevenFieldAc4Idle();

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
        emitAc4DsiLegacyDec3();
        emitUsAsciiBoxTypes();
        emitWrapFilterCases();
        emitAc4ProbeAndAudioDump();
        Path out = Path.of(args.length > 0 ? args[0] : "crates/dolby_app/tests/data/ac4_golden.tsv");
        Files.writeString(out, String.join("\n", LINES) + "\n", StandardCharsets.UTF_8);
        System.out.println("ac4 golden lines: " + LINES.size() + " -> " + out.toAbsolutePath());
    }
}
