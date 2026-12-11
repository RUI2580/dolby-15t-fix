import org.lunaris.dolby.info.*;
import java.io.IOException;
import java.nio.file.*;
import java.util.*;

/** 用手机上录下的音频状态文字，检查解析和通知文字。用法见 tests/run_java.py。 */
public class AudioInfoTest {
    static int ok, bad;

    static void eq(String what, Object got, Object want) {
        if (Objects.equals(got, want)) ok++;
        else { bad++; System.out.println("不对  " + what + "：得到 " + got + "，应为 " + want); }
    }

    /** 一行大约有几个汉字宽，按真机截图估。 */
    static double width(String l) {
        double w = 0;
        for (char c : l.toCharArray()) w += c == ' ' ? 0.27 : c == '（' || c == '）' ? 0.6 : c == '→' ? 0.9 : c < 0x2000 ? 0.52 : 1;
        return w;
    }

    static String read(String f) throws Exception { return new String(Files.readAllBytes(Paths.get(f)), "UTF-8"); }

    /** 没有录音文件时用的小样本：字段和顺序与真机一致。 */
    static String thread(String name, int type, String kind, String rate, String hal, String mask, String dev, boolean dap, String... tracks) {
        StringBuilder b = new StringBuilder("Output thread 0xb4000079ce838900, name " + name + ", tid 4582, type " + type + " (" + kind + "):\n");
        b.append("  Standby: no\n  Sample rate: " + rate + " Hz\n  HAL format: " + hal + " (X)\n  Channel mask: " + mask + " (front)\n  Output devices: " + dev + " (Y)\n");
        if (dap) b.append("    1 effects:\n      - name: DAP\n");
        b.append("  Tracks of which are active\n");
        for (String t : tracks) b.append(t).append('\n');
        b.append("  Local log:\n   12-03 04:00:00 AT::add (0x1)     59    yes   20632/  10390     201      41 A  0x000 00000001 00000003  48000  3   1  2   -26\n");
        return b.toString();
    }

    static String track(int pid, int uid, String format, String mask, int rate, int usage, String vol) {
        return String.format("     59    yes   %d/ %d     201      41 A  0x000 %s %s  %d  3   %d  2   %s  0   0 ", pid, uid, format, mask, rate, usage, vol);
    }

    static String track(int id, int port, int pid, int uid, String format, String mask, int rate, int usage, String vol) {
        return String.format("     %d    yes   %d/ %d     201      %d A  0x000 %s %s  %d  3   %d  2   %s  0   0 ", id, pid, uid, port, format, mask, rate, usage, vol);
    }

    static byte[] hex(String h) {
        byte[] b = new byte[h.length() / 2];
        for (int i = 0; i < b.length; i++) b[i] = (byte) Integer.parseInt(h.substring(2 * i, 2 * i + 2), 16);
        return b;
    }

    static byte[] cat(byte[]... parts) {
        int n = 0;
        for (byte[] p : parts) n += p.length;
        byte[] r = new byte[n];
        int o = 0;
        for (byte[] p : parts) { System.arraycopy(p, 0, r, o, p.length); o += p.length; }
        return r;
    }

    static byte[] box(String type, byte[] body) {
        int n = 8 + body.length;
        byte[] h = {(byte) (n >> 24), (byte) (n >> 16), (byte) (n >> 8), (byte) n, (byte) type.charAt(0), (byte) type.charAt(1), (byte) type.charAt(2), (byte) type.charAt(3)};
        return cat(h, body);
    }

    /** 扩展长度（size=1）的盒子 */
    static byte[] boxX(String type, byte[] body) {
        long n = 16 + body.length;
        byte[] h = {0, 0, 0, 1, (byte) type.charAt(0), (byte) type.charAt(1), (byte) type.charAt(2), (byte) type.charAt(3),
                (byte) (n >> 56), (byte) (n >> 48), (byte) (n >> 40), (byte) (n >> 32), (byte) (n >> 24), (byte) (n >> 16), (byte) (n >> 8), (byte) n};
        return cat(h, body);
    }

    /** stsd 里的一个音轨条目：v0 声道头 28 字节 + 配置盒子 */
    static byte[] entry(String type, byte[] config) {
        return box(type, cat(new byte[28], config));
    }

    static byte[] stsd(byte[]... entries) {
        byte[] head = new byte[8];
        head[7] = (byte) entries.length;
        return box("stsd", cat(head, cat(entries)));
    }

    /** 声明的条目数和实际不一样的 stsd */
    static byte[] stsdCount(int count, byte[]... entries) {
        byte[] head = new byte[8];
        head[7] = (byte) count;
        return box("stsd", cat(head, cat(entries)));
    }

    static byte[] mp4With(byte[] stsd) {
        byte[] moov = box("moov", box("trak", box("mdia", box("minf", box("stbl", stsd)))));
        return cat(box("ftyp", new byte[8]), moov);
    }

    static Ac4Dsi.In inOf(byte[] file) {
        return (pos, buf, off, len) -> {
            int n = (int) Math.min(len, file.length - pos);
            if (n <= 0) return -1;
            System.arraycopy(file, (int) pos, buf, off, n);
            return n;
        };
    }

    static AudioDump.Playing one(String dump) { return AudioDump.main(AudioDump.parse(dump)); }

    /** 按字节拼 dac4：头（npres 是小数时 byte2 就是它）+ 每个版本 [pv, pb, 内容] */
    static byte[] dsi(int npres, byte[]... presentations) {
        byte[] head = hex("20ba00400000001fffffffe0");
        head[2] = (byte) npres;
        return cat(head, cat(presentations));
    }

    /** 从生产 dac4 里按字节切出第 index 个版本（含 pv/pb 两字节头）。生产 fixture 每个版本都是字节对齐的。 */
    static byte[] pres(byte[] fixture, int index) {
        int pos = 12;
        for (int i = 0; i <= index; i++) {
            int pv = fixture[pos] & 0xff, pb = fixture[pos + 1] & 0xff;
            if (i == index) {
                byte[] r = new byte[2 + pb];
                System.arraycopy(fixture, pos, r, 0, r.length);
                return r;
            }
            pos += 2 + pb;
        }
        throw new IllegalArgumentException();
    }

    /** 改版本号字节 */
    static byte[] withVersion(byte[] presentation, int pv) {
        byte[] r = presentation.clone();
        r[0] = (byte) pv;
        return r;
    }

    // ---------- 假的后台，给 PlaybackReader 用 ----------
    static final class FakeBackend implements PlaybackReader.Backend {
        final Map<String, String> texts = new HashMap<>();
        final Map<String, AudioText.Source> reads = new HashMap<>();
        final Set<String> failing = new HashSet<>();
        final List<String> asked = new ArrayList<>();
        int readCalls;

        @Override public String text(String cmd) throws IOException {
            asked.add(cmd);
            String r = texts.get(cmd);
            if (r == null) throw new IOException("没有这条命令 " + cmd);
            return r;
        }

        @Override public AudioText.Source read(AudioFiles.Entry e) throws IOException {
            readCalls++;
            String k = key(e);
            if (failing.contains(k)) throw new IOException("gone");
            AudioText.Source s = reads.get(k);
            if (s == null) throw new IOException("null");
            return s;
        }

        static String key(AudioFiles.Entry e) { return e.pid + "/" + e.fd + "/" + e.inode + "/" + e.size; }

        long ac4Asks() { return asked.stream().filter(c -> c.equals("ac4")).count(); }
        long asks(String cmd) { return asked.stream().filter(c -> c.equals(cmd)).count(); }
    }

    static AudioText.Source src(String kind, int channels, int rate, long bitrate) {
        AudioText.Source s = new AudioText.Source();
        s.kind = kind; s.channels = channels; s.rate = rate; s.bitrate = bitrate;
        return s;
    }

    static PlaybackFormat resolve(String formatHex, List<String> names, AudioText.Source local, AudioText.Source extracted) {
        return PlaybackFormat.resolve((int) Long.parseLong(formatHex, 16), names, local, extracted);
    }

    public static void main(String[] a) throws Exception {
        // 1. 12 声道 E-AC3 走空间音频
        AudioDump.Playing p = one(thread("AudioOut_5D", 7, "SPATIALIZER", "48000", "0x6", "0x00000003", "0x80", true, track(20632, 10390, "00000005", "0002D63F", 48000, 1, "-26")));
        eq("12 声道", AudioDump.channels(p.mask), 12);
        eq("12 声道写法", AudioNames.channels(p.mask), "12（7.1.4）");
        eq("空间音频线程", p.threadType, 7);
        eq("有杜比音效", p.dap, true);
        eq("音轨编号/混音口", p.id + "/" + p.port, "59/41");
        AudioText t = AudioText.of(p, "c2.dolby.eac3.decoder.eac3-joc", null, "蓝牙耳机", "LDAC 24bit/96kHz", "2", true, "播放器");
        eq("标题", t.title, "E-AC3 JOC · 12 声道 · 48kHz");
        eq("声道行", t.lines.get(2), "声道：12（7.1.4） → 空间音频 → 2");
        eq("码率行", t.lines.get(3), "码率：读不到（多为在线播放）");
        // 1b. 双声道 AC4 从空间音频的输出经过，但没被处理（真机 2026-12-03：标记 1，系统的活动数 0）
        p = one(thread("AudioOut_CD", 7, "SPATIALIZER", "192000", "0x6", "0x00000003", "0x80", false, track(29607, 10678, "00000001", "00000003", 48000, 1, "-1.5")));
        t = AudioText.of(p, "c2.dolby.ac4.decoder", null, "蓝牙耳机", "LHDC V5 24bit/192kHz", "1", true, "播放器");
        eq("没处理：声道行", t.lines.get(2), "声道：2（立体声）");
        eq("没处理：处理行", t.lines.get(6), "处理：杜比未作用 · 空间音频未处理");
        eq("没处理：摘要", t.summary, "蓝牙耳机 · 输出 24bit");
        t = AudioText.of(p, "c2.dolby.ac4.decoder", null, "蓝牙耳机", null, "2", true, "播放器");
        eq("双声道在处理：声道行", t.lines.get(2), "声道：2（立体声） → 空间音频 → 2");
        // 2. 本地 AC4：系统解码器 + 文件信息
        p = one(thread("AudioOut_25", 0, "MIXER", "48000", "0x6", "0x00000003", "0x2", true, track(20632, 10390, "00000001", "00000003", 48000, 1, "-26")));
        AudioText.Source s = src("AC4", 2, 48000, 256000);
        t = AudioText.of(p, "c2.dolby.ac4.decoder", s, "手机扬声器", null, "0", true, "播放器");
        eq("AC4 标题", t.title, "AC4 · 2 声道 · 48kHz");
        eq("AC4 解码器", t.lines.get(1), "解码器：AC4（杜比解码器）");
        eq("AC4 码率", t.lines.get(3), "码率：256 kbps");
        eq("AC4 位深", t.lines.get(4), "位深：播放 16bit → 输出 24bit");
        eq("杜比开", t.lines.get(6), "处理：杜比开");
        // 2b. AC4 解成 12 声道走空间音频：文件头写的 2 不显示
        AudioDump.Playing p12 = one(thread("AudioOut_B5", 7, "SPATIALIZER", "192000", "0x6", "0x00000003", "0x80", false, track(20632, 10390, "00000001", "0002D63F", 48000, 1, "-1.5")));
        eq("AC4 12 声道：声道行", AudioText.of(p12, "c2.dolby.ac4.decoder", s, "蓝牙耳机", null, "2", true, "播放器").lines.get(2), "声道：12（7.1.4） → 空间音频 → 2");
        // 2c. AC4 IMS：dac4 里有预虚拟化的 v2 版本 + 同编号 v1 立体声兜底（QQ音乐 下载的 Cruel Summer，2026-12-06 解出）
        byte[] ims = hex("20ba02400000001fffffffe0020ff880000042000002501000000308c0010ff88000004200000250100000030080");
        byte[] plain = hex("20ba01400000001fffffffe0010ff88000004200000250100000030080");   // 同一个去掉 IMS 版本，只剩普通立体声
        eq("dac4：IMS", Ac4Dsi.ims(ims), true);
        eq("dac4：普通立体声不是 IMS", Ac4Dsi.ims(plain), false);
        eq("dac4：截断不是 IMS", Ac4Dsi.ims(Arrays.copyOf(ims, 14)), false);
        eq("dac4：尾巴截掉不是 IMS", Ac4Dsi.ims(Arrays.copyOf(ims, ims.length - 2)), false);
        eq("dac4：空", Ac4Dsi.ims(null), false);
        // 单独的 v2 IMS 版本也算；版本号降到 1 的“预虚拟化”不算 IMS
        byte[] imsV2 = pres(ims, 0), imsV1 = pres(ims, 1);
        eq("dac4：单个 v2 IMS 版本", Ac4Dsi.ims(dsi(1, imsV2)), true);
        eq("dac4：v1 预虚拟化不是 IMS", Ac4Dsi.ims(dsi(1, withVersion(imsV2, 1))), false);
        eq("dac4：v1 预虚拟化 + v1 兜底也不是 IMS", Ac4Dsi.ims(dsi(2, withVersion(imsV2, 1), imsV1)), false);
        // v0 / 不认识的版本号：布局不同或不支持，绝不按 v1 布局猜
        eq("dac4：v0 版本不按 v1 猜", Ac4Dsi.parse(dsi(1, withVersion(imsV2, 0))).ims, false);
        eq("dac4：v3 不认识不标", Ac4Dsi.parse(dsi(1, withVersion(imsV2, 3))).ims, false);
        eq("dac4：v3 混在 IMS 对里整体不标", Ac4Dsi.parse(dsi(2, withVersion(imsV2, 3), imsV1)).ims, false);
        // 版本顺序反过来（v1 在前 v2 在后）不是标准组合
        eq("dac4：顺序反过来不标 IMS", Ac4Dsi.ims(dsi(2, imsV1, imsV2)), false);
        // b_enable_presentation = 0 的版本不加细；enable = 1 的对照仍算
        byte[] presDis = hex("0210f8800000420000028028080000018460");
        byte[] presEn = hex("0210f880000042000002c028080000018460");
        eq("dac4：filter enable=1 对照仍算 IMS", Ac4Dsi.ims(dsi(1, presEn)), true);
        eq("dac4：filter enable=0 停用不算 IMS", Ac4Dsi.ims(dsi(1, presDis)), false);
        // pres_bytes 失真：写小了读不全、写大了冲出 dac4，都不能标
        byte[] shortPb = imsV2.clone();
        shortPb[1] = 5;
        eq("dac4：pres_bytes 写小不标", Ac4Dsi.parse(dsi(1, shortPb)).ims, false);
        byte[] bigPb = dsi(1, imsV2);
        bigPb[13] = (byte) 200;      // pres_bytes 200，后面没那么多数据
        eq("dac4：pres_bytes 越界不标", Ac4Dsi.parse(bigPb).ims, false);
        byte[] overPb = imsV2.clone();
        overPb[1] = 20;              // 20 字节：多读了下一版本的内容， parse 不得崩也不得误标
        Ac4Dsi.Info overInfo = Ac4Dsi.parse(dsi(2, overPb, imsV1));
        eq("dac4：pres_bytes 偏大不误标 IMS", overInfo.ims, false);
        // 2d. AC4 A-JOC：还原 20 个对象（QQ音乐 的 Ed Sheeran - Perfect [mqms2]，2026-12-07 解出；Salt 那首同样结构）
        byte[] ajoc = hex("20ba01400000001fffffffe0010bfc8000000802264d2000c0");
        Ac4Dsi.Info ia = Ac4Dsi.parse(ajoc), ii = Ac4Dsi.parse(ims);
        eq("dac4：A-JOC 阳性", ia.ajoc, true);
        eq("dac4：A-JOC 对象数", ia.objects, 20);
        eq("dac4：A-JOC 不是 IMS", ia.ims, false);
        eq("dac4：IMS 不是 A-JOC", ii.ajoc, false);
        eq("dac4：IMS 没有对象", ii.objects, 0);
        eq("dac4：截断的 A-JOC 不报对象", Ac4Dsi.parse(Arrays.copyOf(ajoc, 13)).objects, 0);
        eq("dac4：截断的 A-JOC 不报阳性", Ac4Dsi.parse(Arrays.copyOf(ajoc, 13)).ajoc, false);
        // 两条子流对象数不一样（20 对 12）：说不清，不报数但仍是 A-JOC；绝不取最小/最大凑
        byte[] ajocConflict = hex("20ba01400000001fffffffe0010efc8000000804264d04c5a4001800");
        Ac4Dsi.Info ic = Ac4Dsi.parse(ajocConflict);
        eq("dac4：对象数矛盾仍是 A-JOC", ic.ajoc, true);
        eq("dac4：对象数矛盾不报数", ic.objects, 0);
        // 两条子流对象数一样（都是 20）也不是全篇统一计数：多于一条子流就不报数
        byte[] ajocTwo = hex("20ba01400000001fffffffe0010efc8000000804264d04c9a4001800");
        Ac4Dsi.Info itwo = Ac4Dsi.parse(ajocTwo);
        eq("dac4：两条相同 A-JOC 子流仍是 A-JOC", itwo.ajoc, true);
        eq("dac4：两条相同 A-JOC 子流不报数", itwo.objects, 0);
        // 同一个版本又 IMS 又 A-JOC：自相矛盾，什么也不标
        byte[] contra = hex("020cf8800000420000004011a608");
        Ac4Dsi.Info icontra = Ac4Dsi.parse(dsi(1, contra));
        eq("dac4：矛盾版本不标 IMS", icontra.ims, false);
        eq("dac4：矛盾版本不标 A-JOC", icontra.ajoc, false);
        eq("dac4：矛盾版本不报对象", icontra.objects, 0);
        // IMS 版本和 A-JOC 版本混在一起：说不清，不标也不挂对象数
        Ac4Dsi.Info mixed = Ac4Dsi.parse(dsi(2, pres(ims, 0), pres(ajoc, 0)));
        eq("dac4：IMS+A-JOC 混着不标 IMS", mixed.ims, false);
        eq("dac4：IMS+A-JOC 混着不是 A-JOC", mixed.ajoc, false);
        eq("dac4：IMS+A-JOC 混着不报对象", mixed.objects, 0);
        Ac4Dsi.Info mixed2 = Ac4Dsi.parse(dsi(3, pres(ims, 0), pres(ims, 1), pres(ajoc, 0)));
        eq("dac4：IMS 对 + A-JOC 什么也不标", !mixed2.ims && !mixed2.ajoc && mixed2.objects == 0, true);
        eq("dac4：三个版本超出保守范围", !Ac4Dsi.parse(dsi(3, pres(ims, 0), pres(ims, 1), pres(ajoc, 0))).ims, true);
        // 从 MP4 里按结构找 dac4：要在 stsd 的 ac-4 条目里才算，free 里的诱饵不算
        byte[] dac4 = Arrays.copyOfRange(ims, 0, ims.length);
        byte[] mp4 = mp4With(stsd(entry("ac-4", box("dac4", dac4))));
        eq("dac4：从 MP4 里找到", Arrays.equals(Ac4Dsi.find(inOf(mp4), mp4.length, "ac-4", "dac4"), dac4), true);
        byte[] decoy = cat(box("ftyp", new byte[8]), box("free", box("dac4", dac4)), mp4With(stsd(entry("ac-4", new byte[0]))));
        eq("dac4：free 里的诱饵不算", Ac4Dsi.find(inOf(decoy), decoy.length, "ac-4", "dac4"), null);
        // free 藏在 moov 里面也不算
        byte[] decoyIn = cat(box("ftyp", new byte[8]), box("moov", cat(box("free", box("dac4", dac4)), box("trak", box("mdia", box("minf", box("stbl", stsd(entry("ac-4", new byte[0])))))))));
        eq("dac4：moov 里 free 的诱饵不算", Ac4Dsi.find(inOf(decoyIn), decoyIn.length, "ac-4", "dac4"), null);
        // 配置在别的条目类型里不算；enca（加密的）不认
        byte[] wrongEntry = mp4With(stsd(entry("ec-3", box("dac4", dac4))));
        eq("dac4：ec-3 条目里的 dac4 不算", Ac4Dsi.find(inOf(wrongEntry), wrongEntry.length, "ac-4", "dac4"), null);
        byte[] enca = mp4With(stsd(entry("enca", box("dac4", dac4))));
        eq("dac4：enca 条目里的不算", Ac4Dsi.find(inOf(enca), enca.length, "ac-4", "dac4"), null);
        // 扩展长度盒子、两个 dac4（说不清）、条目数对不上、兄弟条目截断、太大的 moov
        byte[] mp4x = cat(box("ftyp", new byte[8]), boxX("moov", box("trak", box("mdia", box("minf", box("stbl", stsd(entry("ac-4", boxX("dac4", dac4)))))))));
        eq("dac4：扩展长度盒子也能找", Arrays.equals(Ac4Dsi.find(inOf(mp4x), mp4x.length, "ac-4", "dac4"), dac4), true);
        byte[] mp4XEntry = mp4With(stsd(boxX("ac-4", cat(new byte[28], box("dac4", dac4)))));
        eq("dac4：扩展长度条目也能找", Arrays.equals(Ac4Dsi.find(inOf(mp4XEntry), mp4XEntry.length, "ac-4", "dac4"), dac4), true);
        byte[] mp4two = mp4With(stsd(entry("ac-4", cat(box("dac4", dac4), box("dac4", dac4)))));
        eq("dac4：两个配置说不清", Ac4Dsi.find(inOf(mp4two), mp4two.length, "ac-4", "dac4"), null);
        eq("dac4：没有 moov", Ac4Dsi.find(inOf(new byte[16]), 16, "ac-4", "dac4"), null);
        byte[] mismatch = mp4With(stsdCount(1, entry("ac-4", box("dac4", dac4)), entry("ac-4", box("dac4", dac4))));
        eq("dac4：声明 1 实际 2 不认", Ac4Dsi.find(inOf(mismatch), mismatch.length, "ac-4", "dac4"), null);
        // 有效第一条 + 截断的兄弟条目：整棵树不可信
        byte[] goodEntry = entry("ac-4", box("dac4", dac4));
        byte[] trunc = Arrays.copyOf(goodEntry, goodEntry.length - 3);
        byte[] truncMp4 = mp4With(stsdCount(2, goodEntry, trunc));
        eq("dac4：兄弟条目截断不认", Ac4Dsi.find(inOf(truncMp4), truncMp4.length, "ac-4", "dac4"), null);
        // stsd 有效但 stbl 里后面还跟着个畸形兄弟：整棵树不可信
        byte[] stblBad = cat(stsd(entry("ac-4", box("dac4", dac4))), new byte[]{0, 0, 0, (byte) 0xff, 'f', 'r', 'e', 'e'});
        byte[] mp4BadSib = cat(box("ftyp", new byte[8]), box("moov", box("trak", box("mdia", box("minf", box("stbl", stblBad))))));
        eq("dac4：stsd 后畸形兄弟不认", Ac4Dsi.find(inOf(mp4BadSib), mp4BadSib.length, "ac-4", "dac4"), null);
        // 同一 stsd 里 mp4a 备选 + ac-4：不知道哪个在用，不报子类型
        byte[] alt = mp4With(stsd(entry("mp4a", new byte[0]), entry("ac-4", box("dac4", dac4))));
        eq("dac4：备选条目说不清不报", Ac4Dsi.find(inOf(alt), alt.length, "ac-4", "dac4"), null);
        // 几千个小 free 盒子把 moov 挤到预算外：不看，不空转
        byte[] manyFree = new byte[9000 * 8];
        for (int i = 0; i < 9000; i++) {
            manyFree[i * 8 + 3] = 8;
            manyFree[i * 8 + 4] = 'f'; manyFree[i * 8 + 5] = 'r'; manyFree[i * 8 + 6] = 'e'; manyFree[i * 8 + 7] = 'e';
        }
        byte[] crowded = cat(manyFree, mp4);
        eq("dac4：碎 free 海不看", Ac4Dsi.find(inOf(crowded), crowded.length, "ac-4", "dac4"), null);
        // 声明超过 8 MiB 的 moov：不看，绝不拿半截当完整
        byte[] hugeMoov = cat(box("ftyp", new byte[8]), new byte[]{0x00, (byte) 0x90, 0x00, 0x10, 'm', 'o', 'o', 'v'});
        eq("dac4：超大 moov 不看", Ac4Dsi.find(inOf(hugeMoov), 10L * 1024 * 1024, "ac-4", "dac4"), null);
        // dec3：E-AC3 的 JOC 扩展
        byte[] dec3j = hex("1800200f000110");                  // PJZ110 真机 ec-3 条目里的 dec3（1 条独立子流，扩展标记 1，复杂度 16）
        eq("dec3：JOC", Ac4Dsi.dec3Joc(dec3j), true);
        eq("dec3：零标记不是 JOC", Ac4Dsi.dec3Joc(hex("0000" + "601800" + "0009")), false);
        eq("dec3：截断不是 JOC", Ac4Dsi.dec3Joc(hex("0000" + "601800" + "01")), false);
        eq("dec3：bsid 太大不是 JOC", Ac4Dsi.dec3Joc(hex("00006218000109")), false);
        eq("dec3：fscod 3 不是 JOC", Ac4Dsi.dec3Joc(hex("0000" + "e01800" + "0109")), false);
        eq("dec3：空", Ac4Dsi.dec3Joc(null), false);
        byte[] mp4e = mp4With(stsd(entry("ec-3", box("dec3", dec3j))));
        eq("dec3：从 MP4 ec-3 条目找到", Ac4Dsi.dec3Joc(Ac4Dsi.find(inOf(mp4e), mp4e.length, "ec-3", "dec3")), true);
        byte[] mp4eWrong = mp4With(stsd(entry("ac-4", box("dec3", dec3j))));
        eq("dec3：ac-4 条目里的 dec3 不算", Ac4Dsi.find(inOf(mp4eWrong), mp4eWrong.length, "ec-3", "dec3"), null);
        // 2e. 文件里的 IMS / A-JOC 展示
        AudioText.Source si = src("AC4 IMS", 2, 48000, 0);
        AudioDump.Playing pi = one(thread("AudioOut_10D", 7, "SPATIALIZER", "192000", "0x6", "0x00000003", "0x80", false, track(19307, 10619, "00000001", "00000003", 48000, 1, "-1.5")));
        AudioText ti = AudioText.of(pi, "c2.dolby.ac4.decoder", si, "OPPO Enco X3", "LHDC V5 24bit/192kHz", "1", true, "QQ音乐");
        eq("IMS 标题", ti.title, "AC4 IMS · 2 声道 · 48kHz");
        eq("IMS 解码器", ti.lines.get(1), "解码器：AC4 IMS（杜比解码器）");
        eq("IMS 声道行", ti.lines.get(2), "声道：2（立体声）");
        AudioText.Source sa = src("AC4 A-JOC", 21, 48000, 0);
        sa.objects = 20;
        AudioText ta = AudioText.of(p12, "c2.dolby.ac4.decoder", sa, "OPPO Enco X3", "LHDC V5 24bit/192kHz", "2", true, "Salt");
        eq("A-JOC 标题", ta.title, "AC4 A-JOC · 12 声道 · 48kHz");
        eq("A-JOC 解码器", ta.lines.get(1), "解码器：AC4 A-JOC（杜比解码器）");
        eq("A-JOC 声道行", ta.lines.get(2), "声道：20 对象 → 7.1.4 → 空间音频 → 2");
        eq("A-JOC 声道行一行放得下", width(ta.lines.get(2)) <= 18.0, true);
        // AC4_IMS=1：IMS 放进 7.1.4 的前左右交给空间音频
        AudioText.Source sq = src("AC4 IMS", 2, 48000, 0);
        AudioText tq = AudioText.of(p12, "c2.dolby.ac4.decoder", sq, "OPPO Enco X3", "LHDC V5 24bit/192kHz", "2", true, "QQ音乐");
        eq("IMS 交给空间音频：标题", tq.title, "AC4 IMS · 12 声道 · 48kHz");
        eq("IMS 交给空间音频：声道行", tq.lines.get(2), "声道：2 → 7.1.4 → 空间音频 → 2");
        eq("IMS 原样双声道：声道行不变", AudioText.of(pi, "c2.dolby.ac4.decoder", sq, "OPPO Enco X3", null, "1", true, "QQ音乐").lines.get(2), "声道：2（立体声）");
        // 2f. Amazon 这种读不到文件的 AC4：不再猜 IMS，就显示 AC4
        AudioDump.Playing pa = one(thread("AudioOut_10D", 7, "SPATIALIZER", "192000", "0x6", "0x00000003", "0x80", false, track(377, 10390, "00000005", "00000003", 192000, 1, "-1.5")));
        AudioText tam = AudioText.of(pa, "c2.dolby.ac4.decoder", null, "OPPO Enco X3", null, "1", true, "Amazon Music");
        eq("Amazon AC4 标题", tam.title, "AC4 · 2 声道 · 192kHz");
        eq("Amazon AC4 解码器", tam.lines.get(1), "解码器：AC4（杜比解码器）");
        AudioText.Source e = src("FLAC", 6, 48000, 0);
        AudioDump.Playing p2 = one(thread("AudioOut_25", 0, "MIXER", "48000", "0x6", "0x00000003", "0x2", true, track(20632, 10390, "00000001", "00000003", 48000, 1, "-26")));
        eq("别的格式文件声道仍显示", AudioText.of(p2, null, e, "手机扬声器", null, "0", true, "播放器").lines.get(2), "声道：6 → 2（立体声）");
        eq("杜比开带场景", AudioText.of(p, "c2.dolby.ac4.decoder", s, "手机扬声器", null, "0", true, "播放器", "音乐").lines.get(6), "处理：杜比开（音乐）");
        eq("杜比关不带场景", AudioText.of(p, "c2.dolby.ac4.decoder", s, "手机扬声器", null, "0", false, "播放器", "音乐").lines.get(6), "处理：杜比关");
        // 3. 播放器自己解 FLAC，没有系统解码器：格式照显示，但不断言是谁解的
        s = src("FLAC", 2, 96000, 2900000);
        s.bits = 24; s.average = true;
        p = one(thread("AudioOut_25", 0, "MIXER", "48000", "0x6", "0x00000003", "0x4000", true, track(20632, 10390, "00000005", "00000003", 96000, 1, "-26")));
        t = AudioText.of(p, null, s, "USB 设备", null, "0", false, null);
        eq("FLAC 标题", t.title, "FLAC · 2 声道 · 24bit/96kHz");
        eq("FLAC 解码器不断言", t.lines.get(1), "解码器：FLAC（解码器未知）");
        eq("FLAC 码率", t.lines.get(3), "码率：约 2900 kbps");
        eq("FLAC 位深", t.lines.get(4), "位深：24bit → 32位浮点 → 输出 24bit");
        eq("被转换", t.lines.get(5), "采样率：96kHz → 输出 48kHz（被转换）");
        eq("杜比关", t.lines.get(6), "处理：杜比关");
        // 4. 文件格式和在用的解码器对不上，就不采用
        t = AudioText.of(p, "c2.android.aac.decoder", s, "手机扬声器", null, "0", true, null);
        eq("对不上不采用", t.lines.get(3), "码率：读不到（多为在线播放）");
        // 5. 5.1 混成双声道，直通
        p = one(thread("AudioOut_2D", 0, "MIXER", "48000", "0x1", "0x00000003", "0x2", false, track(5, 6, "00000001", "0000003F", 48000, 1, "0")));
        t = AudioText.of(p, "c2.dolby.eac3.decoder.eac3", null, "手机扬声器", null, "0", true, null);
        eq("5.1 混成 2", t.lines.get(2), "声道：6（5.1） → 混成 2");
        eq("没作用", t.lines.get(6), "处理：杜比未作用");
        p = one(thread("AudioOut_3D", 1, "DIRECT", "48000", "0x9000000", "0x00000003", "0x400", false, track(5, 6, "09000000", "0000003F", 48000, 1, "0")));
        t = AudioText.of(p, null, null, "HDMI", null, "0", true, null);
        eq("直通 AC3", t.lines.get(1), "解码器：AC3（直通，不在手机上解码）");
        // 6. 通知声不算；停止后没有
        eq("提示音不算", one(thread("AudioOut_D", 0, "MIXER", "48000", "0x6", "0x3", "0x2", false, track(5, 6, "00000001", "00000003", 48000, 5, "0"))), null);
        eq("没在放", one(thread("AudioOut_D", 0, "MIXER", "48000", "0x6", "0x3", "0x2", false)), null);
        // 7. 同时两路：选没静音的、媒体用途的
        p = one(thread("AudioOut_D", 0, "MIXER", "48000", "0x6", "0x3", "0x2", false, track(7, 8, "00000001", "00000003", 48000, 1, "-inf"), track(5, 6, "00000001", "00000003", 44100, 1, "-3")));
        eq("选没静音的", p.pid, 5);
        // 8. 在用的解码器
        String rm = "  Processes:\n    Pid: 100\n      Client:\n        Name: c2.dolby.ac4.decoder\n    Pid: 200\n      Client:\n        Name: c2.android.aac.decoder\n        Name: c2.android.avc.decoder\n";
        eq("解码器 100", AudioDump.codecs(rm, 100), Arrays.asList("c2.dolby.ac4.decoder"));
        eq("解码器 200 不含视频", AudioDump.codecs(rm, 200), Arrays.asList("c2.android.aac.decoder"));
        // 8b. 客户端实例签名：Id 变了签名就变，别的进程/视频不影响
        String rmIds = "  Processes:\n    Pid: 100\n      Client:\n        Id: 4294967312\n        Name: c2.dolby.ac4.decoder\n        Id: -755\n        Name: c2.android.aac.decoder\n    Pid: 200\n      Client:\n        Id: 999\n        Name: c2.dolby.ac4.decoder\n";
        AudioDump.CodecClients cc = AudioDump.codecClients(rmIds, 100);
        eq("签名名单", cc.names, Arrays.asList("c2.dolby.ac4.decoder", "c2.android.aac.decoder"));
        String sig1 = cc.signature;
        eq("签名含实例 id", sig1.contains("4294967312:c2.dolby.ac4.decoder") && sig1.contains("-755:c2.android.aac.decoder"), true);
        eq("别的进程不影响签名", sig1.contains("999"), false);
        AudioDump.CodecClients cc2 = AudioDump.codecClients(rmIds.replace("4294967312", "4294967313"), 100);
        eq("实例换了签名就变", cc2.signature.equals(sig1), false);
        eq("实例不变签名不变", AudioDump.codecClients(rmIds, 100).signature.equals(sig1), true);
        // 8c. 解码器名字辨认
        eq("名字：通用杜比", AudioNames.codecKind("c2.dolby.eac3.decoder"), "AC3 / E-AC3");
        eq("名字：通用杜比 secure", AudioNames.codecKind("c2.dolby.eac3.decoder.secure"), "AC3 / E-AC3");
        eq("名字：不认识的后缀还是共用", AudioNames.codecKind("c2.dolby.eac3.decoder.foo"), "AC3 / E-AC3");
        eq("名字：前缀碰巧相同不算", AudioNames.codecKind("c2.dolby.eac3.decoderx"), null);
        eq("名字：.ac3 后缀", AudioNames.codecKind("c2.dolby.eac3.decoder.ac3"), "AC3");
        eq("名字：.eac3 后缀", AudioNames.codecKind("c2.dolby.eac3.decoder.eac3"), "E-AC3");
        eq("名字：.eac3-joc 后缀", AudioNames.codecKind("c2.dolby.eac3.decoder.eac3-joc"), "E-AC3 JOC");
        eq("名字：下划线写法", AudioNames.codecKind("c2.dolby.eac3.decoder_eac3_joc"), "E-AC3 JOC");
        eq("名字：普通 eac3 不当 AC3", AudioNames.codecKind("c2.android.eac3.decoder"), "E-AC3");
        eq("名字：xaac", AudioNames.codecKind("c2.dolby.xaac.decoder"), "AAC");
        eq("名字：amrnb", AudioNames.codecKind("c2.android.amrnb.decoder"), "AMR");
        eq("名字：amrwb", AudioNames.codecKind("c2.android.amrwb.decoder"), "AMR");
        eq("名字：mp3", AudioNames.codecKind("c2.android.mp3.decoder"), "MP3");
        eq("名字：视频不算", AudioNames.codecKind("c2.android.avc.decoder"), null);
        eq("名字：编码器不算", AudioNames.codecKind("c2.android.aac.encoder"), null);
        eq("名字：编码器大写也不算", AudioNames.codecKind("OMX.qcom.audio.encoder.aac"), null);
        eq("名字：null", AudioNames.codecKind(null), null);
        // 8d. MIME 辨认
        eq("MIME：ac-3", AudioNames.mimeKind("audio/ac-3"), "AC3");
        eq("MIME：e-ac-3 带参数", AudioNames.mimeKind("audio/e-ac-3; codec_data=x"), "E-AC3");
        eq("MIME：eac3-joc", AudioNames.mimeKind("audio/eac3-joc"), "E-AC3 JOC");
        eq("MIME：ac-4", AudioNames.mimeKind("audio/ac-4"), "AC4");
        eq("MIME：mp4a-latm", AudioNames.mimeKind("audio/mp4a-latm"), "AAC");
        eq("MIME：true-hd", AudioNames.mimeKind("audio/true-hd"), "TrueHD");
        eq("MIME：mp4 容器不是 AAC", AudioNames.mimeKind("audio/mp4"), null);
        eq("MIME：大写空格", AudioNames.mimeKind(" Audio/AC3 "), "AC3");
        eq("MIME：视频不是音频", AudioNames.mimeKind("video/avc"), null);
        // 8e. 原生格式编号
        eq("编号：E-AC3 JOC", AudioNames.compressed(0x0a000001), "E-AC3 JOC");
        eq("编号：MAT 不是 TrueHD", AudioNames.compressed(0x24000000), "MAT");
        eq("编号：TrueHD", AudioNames.compressed(0x0e000000), "TrueHD");
        eq("编号：AC4 L4 不是 IMS", AudioNames.compressed(0x22000001), "AC4");
        eq("编号：AAC LC", AudioNames.compressed(0x04000002), "AAC");
        eq("编号：AAC ADTS", AudioNames.compressed(0x1e000002), "AAC");
        eq("编号：AAC LATM", AudioNames.compressed(0x25000002), "AAC");
        eq("编号：PCM 是 null", AudioNames.compressed(1), null);
        // 9. PlaybackFormat 合成规则
        eq("合成：通用杜比 + AC3 文件 -> AC3", resolve("00000001", Arrays.asList("c2.dolby.eac3.decoder"), src("AC3", 6, 48000, 640000), null).kind, "AC3");
        PlaybackFormat cf3 = resolve("00000001", Arrays.asList("c2.dolby.eac3.decoder.ac3"), src("E-AC3", 6, 48000, 448000), null);
        eq("合成：.ac3 后缀不听 EAC3 文件", cf3.kind, "AC3");
        eq("合成：.ac3 后缀不挂错码率", cf3.source, null);
        eq("合成：eac3-joc 后缀", resolve("00000001", Arrays.asList("c2.dolby.eac3.decoder.eac3-joc"), null, null).kind, "E-AC3 JOC");
        eq("合成：原生 JOC 编号", resolve("0a000001", Arrays.asList("c2.dolby.eac3.decoder"), null, null).kind, "E-AC3 JOC");
        eq("合成：原生 JOC 不被普通 EAC3 文件降级", resolve("0a000001", new ArrayList<>(), src("E-AC3", 6, 48000, 0), null).kind, "E-AC3 JOC");
        eq("合成：原生 AC3 压倒过期 AAC/AC4", resolve("09000000", Arrays.asList("c2.android.aac.decoder", "c2.dolby.ac4.decoder"), null, null).kind, "AC3");
        eq("合成：通用 EAC3 + JOC 文件加细", resolve("00000001", Arrays.asList("c2.dolby.eac3.decoder"), src("E-AC3 JOC", 12, 48000, 0), null).kind, "E-AC3 JOC");
        eq("合成：具体 AC3 不被 EAC3 文件覆盖", resolve("00000001", Arrays.asList("c2.qti.ac3.decoder"), src("E-AC3", 6, 48000, 0), null).kind, "AC3");
        // 共用杜比 + 明确 AC3 都开着，拆轨证据 AC3：两家收敛到同一个答案 AC3
        PlaybackFormat both = resolve("00000001", Arrays.asList("c2.dolby.eac3.decoder", "c2.dolby.eac3.decoder.ac3"), null, src("AC3", 2, 48000, 0));
        eq("合成：共用+明确 AC3 收敛", both.kind, "AC3");
        // 混合候选 + 拆轨通用 AC4 + 文件 A-JOC：加细保留 20 个对象
        AudioText.Source ajLocal = src("AC4 A-JOC", 2, 48000, 768000);
        ajLocal.objects = 20;
        PlaybackFormat mix = resolve("00000001", Arrays.asList("c2.android.aac.decoder", "c2.dolby.ac4.decoder"), ajLocal, src("AC4", 2, 48000, 256000));
        eq("合成：通用拆轨+具体文件 -> A-JOC", mix.kind, "AC4 A-JOC");
        eq("合成：加细保留 20 对象", mix.source != null ? mix.source.objects : 0, 20);
        // 预热残留的旧 AC4 文件 + 活跃 AAC 拆轨：AAC，解码器是 AAC 那个（不是杜比）
        PlaybackFormat live = resolve("00000001", Arrays.asList("c2.dolby.ac4.decoder", "c2.android.aac.decoder"), src("AC4", 2, 48000, 256000), src("AAC", 2, 44100, 128000));
        eq("合成：旧 AC4 文件 + 活 AAC -> AAC", live.kind, "AAC");
        eq("合成：AAC 解码器归因不是杜比", live.decoder, "c2.android.aac.decoder");
        eq("合成：活 AAC 码率还在", live.source != null ? live.source.bitrate : 0, 128000L);
        // 文件 A-JOC 对拆轨 IMS：以拆轨为准，不挂文件的对象数
        PlaybackFormat imsx = resolve("00000001", Arrays.asList("c2.dolby.ac4.decoder"), ajLocal, src("AC4 IMS", 2, 48000, 0));
        eq("合成：活 IMS 胜旧 A-JOC", imsx.kind, "AC4 IMS");
        eq("合成：不挂对面子类型的对象数", imsx.source != null ? imsx.source.objects : -1, 0);
        // 打架的旧文件抹不掉正确的拆轨/原生信息
        PlaybackFormat keep = resolve("00000001", Arrays.asList("c2.android.flac.decoder"), src("MP3", 2, 44100, 320000), src("FLAC", 2, 96000, 1500000));
        eq("合成：打架文件不抹拆轨", keep.kind, "FLAC");
        eq("合成：拆轨码率还在", keep.source != null ? keep.source.bitrate : 0, 1500000L);
        PlaybackFormat keepNative = resolve("0a000001", new ArrayList<>(), src("AC3", 6, 48000, 640000), null);
        eq("合成：打架文件不抹原生 JOC", keepNative.kind, "E-AC3 JOC");
        eq("合成：打架文件不挂", keepNative.source, null);
        // 采样率都是正的还不一样：不是同一份内容，丢文件
        AudioText.Source exLive = src("FLAC", 2, 96000, 1500000);
        PlaybackFormat rateClash = resolve("00000001", new ArrayList<>(), src("FLAC", 2, 44100, 700000), exLive);
        eq("合成：采样率打架按拆轨", rateClash.source != null ? rateClash.source.rate : 0, 96000);
        eq("合成：采样率打架不混文件码率", rateClash.source != null ? rateClash.source.bitrate : 0, 1500000L);
        // 同名重复实例仍算一个，品牌能归因；两个不同名才不行
        PlaybackFormat dup = resolve("00000001", Arrays.asList("c2.dolby.ac4.decoder", "c2.dolby.ac4.decoder"), null, null);
        eq("合成：重复实例仍归因", dup.decoder, "c2.dolby.ac4.decoder");
        PlaybackFormat twoAac = resolve("00000001", Arrays.asList("c2.android.aac.decoder", "OMX.google.aac.decoder"), null, null);
        eq("合成：两个不同名 AAC 还是一家", twoAac.kind, "AAC");
        eq("合成：两个不同名不归因", twoAac.decoder, null);
        // 注册解码器没一个对得上活体拆轨证据：按拆轨证据来，不指认另一个解码器
        PlaybackFormat orphan = resolve("00000001", Arrays.asList("c2.android.aac.decoder"), null, src("FLAC", 2, 96000, 1500000));
        eq("合成：拆轨证据孤儿也按它", orphan.kind, "FLAC");
        eq("合成：不指认另一个解码器", orphan.decoder, null);
        // E-AC3 和 E-AC3 JOC 两家候选收敛不到一起：按拆轨的通用 E-AC3，码率照挂，不指认解码器
        PlaybackFormat nc = resolve("00000001", Arrays.asList("c2.android.eac3.decoder", "c2.dolby.eac3.decoder.eac3-joc"), null, src("E-AC3", 6, 48000, 448000));
        eq("合成：不收敛候选按拆轨通用格式", nc.kind, "E-AC3");
        eq("合成：不收敛不归因", nc.decoder, null);
        eq("合成：不收敛仍挂拆轨码率", nc.source != null ? nc.source.bitrate : 0, 448000L);
        // raw 直通解码器（PCM 外壳）载着 FLAC：媒体服务拆出来的 FLAC 能归到它头上
        AudioText.Source flac24 = src("FLAC", 2, 48000, 0);
        flac24.bits = 24;
        PlaybackFormat rf = resolve("00000005", Arrays.asList("c2.android.raw.decoder"), null, flac24);
        eq("合成：raw 载 FLAC 是 FLAC", rf.kind, "FLAC");
        eq("合成：raw 载 FLAC 归因 raw", rf.decoder, "c2.android.raw.decoder");
        AudioDump.Playing praw = one(thread("AudioOut_25", 0, "MIXER", "48000", "0x6", "0x00000003", "0x2", true, track(20632, 10390, "00000005", "00000003", 48000, 1, "-26")));
        AudioText traw = AudioText.of(praw, rf, "手机扬声器", null, "0", true, "播放器", null);
        eq("合成：raw FLAC 解码器行", traw.lines.get(1), "解码器：FLAC（系统解码器）");
        eq("合成：raw FLAC 标题", traw.title, "FLAC · 2 声道 · 24bit/48kHz");
        // 拆轨说是 PCM、文件是 FLAC（可能预热残留）：不兼容以拆轨为准，不挂 FLAC 码率
        PlaybackFormat rp = resolve("00000005", Arrays.asList("c2.android.raw.decoder"), src("FLAC", 2, 48000, 900000), src("PCM", 2, 48000, 0));
        eq("合成：raw PCM 不被旧 FLAC 文件盖", rp.kind, "PCM");
        eq("合成：PCM 不挂 FLAC 码率", rp.source == null || rp.source.bitrate != 900000, true);
        // 预热顺序各种排列，实际活跃 AAC -> AAC
        String[] ac4aac = {"c2.dolby.ac4.decoder", "c2.android.aac.decoder"};
        List<List<String>> perms = Arrays.asList(
                Arrays.asList(ac4aac[0], ac4aac[1]),
                Arrays.asList(ac4aac[1], ac4aac[0]));
        for (List<String> perm : perms) {
            eq("合成：AAC+AC4 有 AAC 拆轨证据 -> AAC（" + perm.get(0) + " 先）", resolve("00000001", perm, null, src("AAC", 2, 44100, 0)).kind, "AAC");
            eq("合成：AAC+AC4 没证据 -> 未知（" + perm.get(0) + " 先）", resolve("00000001", perm, null, null).kind, null);
        }
        eq("合成：未知 PCM label 是 PCM", resolve("00000001", Arrays.asList(ac4aac), null, null).label(), "PCM");
        eq("合成：没有解码器、文件清楚 -> 文件的", resolve("00000001", new ArrayList<>(), src("FLAC", 2, 96000, 0), null).kind, "FLAC");
        // 选中的 AAC 不被标成“应用自己解码”
        AudioDump.Playing paac = one(thread("AudioOut_25", 0, "MIXER", "48000", "0x6", "0x00000003", "0x2", true, track(20632, 10390, "00000001", "00000003", 48000, 1, "-26")));
        AudioText taac = AudioText.of(paac, live, "手机扬声器", null, "0", true, "播放器", null);
        eq("合成：选中的 AAC 标系统解码器", taac.lines.get(1), "解码器：AAC（系统解码器）");
        // 10. 挑文件
        List<AudioFiles.Entry> n1 = AudioFiles.parse("100 20 5 1000 10\n100 21 6 2000 0\n"), n2 = AudioFiles.parse("100 20 5 1000 400\n100 21 6 2000 0\n");
        eq("两个都没动：不猜", AudioFiles.pick(n1, n1, 100, -1), null);
        eq("在读的那个", AudioFiles.pick(n2, n1, 100, -1).inode, 5L);
        eq("切歌后只有一个", AudioFiles.pick(AudioFiles.parse("100 21 6 2000 5\n"), n2, 100, -1).inode, 6L);
        eq("空", AudioFiles.pick(new ArrayList<>(), n1, 100, -1), null);
        eq("格式不对的行忽略", AudioFiles.parse("x y z\n1 2 3 4\n").size(), 0);
        // 几个都在动、或都没动：即使上次有选择也不退回
        List<AudioFiles.Entry> n3 = AudioFiles.parse("100 20 5 1000 400\n100 21 6 2000 300\n");
        eq("几个都在动不猜", AudioFiles.pick(n3, n1, 100, -1), null);
        // 同一 inode 开了两个描述符：只算一个文件
        List<AudioFiles.Entry> dupFd = AudioFiles.parse("100 20 5 1000 10\n100 21 5 1000 10\n100 22 6 2000 0\n");
        List<AudioFiles.Entry> dupFd2 = AudioFiles.parse("100 20 5 1000 400\n100 21 5 1000 400\n100 22 6 2000 0\n");
        eq("同一 inode 两个 fd 算一个", AudioFiles.pick(dupFd2, dupFd, 100, -1).inode, 5L);
        // HeyTap 这种：应用捏着几个读完不动的旧文件（wav/m4a/flac 双描述符/mp3），真在放的在 mediaserver 手里
        List<AudioFiles.Entry> hy0 = AudioFiles.parse("100 20 11 5000 5000\n100 21 12 6000 6000\n100 22 13 7000 7000\n100 23 13 7000 7000\n100 24 14 8000 8000\n300 81 7 8839527 1000\n");
        eq("挑文件：应用一堆静态旧文件不挡系统的", AudioFiles.pick(hy0, new ArrayList<>(), 100, 300).inode, 7L);
        List<AudioFiles.Entry> hy1 = AudioFiles.parse("100 20 11 5000 5000\n100 21 12 6000 6000\n100 22 13 7000 7000\n100 24 14 8000 8000\n300 81 7 8839527 1000\n");
        List<AudioFiles.Entry> hy2 = AudioFiles.parse("100 20 11 5000 5000\n100 21 12 6000 6000\n100 22 13 7000 7000\n100 24 14 8000 8000\n300 81 7 8839527 1400\n");
        eq("挑文件：系统的在动应用的静态 -> 系统的", AudioFiles.pick(hy2, hy1, 100, 300).inode, 7L);
        List<AudioFiles.Entry> hy3 = AudioFiles.parse("100 20 11 5000 5000\n300 81 7 8839527 1000\n");
        List<AudioFiles.Entry> hy4 = AudioFiles.parse("100 20 11 5000 5400\n300 81 7 8839527 1000\n");
        eq("挑文件：应用的在动系统的静态 -> 应用的", AudioFiles.pick(hy4, hy3, 100, 300).inode, 11L);
        List<AudioFiles.Entry> hy5 = AudioFiles.parse("100 20 11 5000 5400\n300 81 7 8839527 1400\n");
        eq("挑文件：两边都在动不猜", AudioFiles.pick(hy5, hy3, 100, 300), null);
        List<AudioFiles.Entry> hy6 = AudioFiles.parse("100 20 11 5000 5000\n300 81 7 8839527 1000\n300 82 8 9000000 2000\n");
        eq("挑文件：系统两个 inode 都不动不猜，也不退回应用的", AudioFiles.pick(hy6, new ArrayList<>(), 100, 300), null);
        List<AudioFiles.Entry> hy7 = AudioFiles.parse("100 20 11 5000 5000\n100 21 12 6000 6000\n");
        eq("挑文件：没许可时应用几个静态不猜", AudioFiles.pick(hy7, new ArrayList<>(), 100, -1), null);
        // 10b. Salt 用系统播放器放 AC4 后暂停，去 B 站看视频：系统播放服务还开着 Salt 那首
        eq("系统播放器：独占", AudioDump.playerExclusive("25329\n", 25329), true);
        eq("系统播放器：重复同一行仍独占", AudioDump.playerExclusive("25329\n25329\n", 25329), true);
        eq("系统播放器：有别人就不独占", AudioDump.playerExclusive("25329\n6326\n", 25329), false);
        eq("系统播放器：空的不独占", AudioDump.playerExclusive("", 25329), false);
        eq("系统播放器：非数字行 fail closed", AudioDump.playerExclusive("pid 6326\n", 6326), false);
        eq("系统播放器：混着看不懂的行 fail closed", AudioDump.playerExclusive("25329\nabc\n", 25329), false);
        List<AudioFiles.Entry> svc = AudioFiles.parse("3564 81 7 8839527 5000\n");
        eq("B 站：不拿系统播放服务开的文件", AudioFiles.pick(svc, svc, 6326, -1), null);
        eq("不相干的 mediaextractor 进程不借", AudioFiles.pick(AudioFiles.parse("999 81 7 8839527 5000\n"), svc, 6326, 3564), null);
        eq("Salt：自己没开文件，用系统播放服务开的", AudioFiles.pick(svc, svc, 25329, 3564).inode, 7L);
        eq("Salt：mediaserver 号不对不借", AudioFiles.pick(svc, svc, 25329, 9999), null);
        java.util.List<String> amz = java.util.Arrays.asList("c2.android.flac.decoder", "c2.dolby.ac4.decoder");
        eq("AC4 只是备着：去掉", AudioDump.dropIdleAc4(amz, "ac4 0 1\n"), java.util.Arrays.asList("c2.android.flac.decoder"));
        eq("AC4 只是备着（四项回答）：去掉", AudioDump.dropIdleAc4(amz, "ac4 0 1 0\n"), java.util.Arrays.asList("c2.android.flac.decoder"));
        eq("AC4 在解码：留着", AudioDump.dropIdleAc4(amz, "ac4 1 1\n"), amz);
        eq("没有日志：拿不准就留着", AudioDump.dropIdleAc4(amz, "ac4 0 0\n"), amz);
        eq("旧的辅助程序不认这条命令：留着", AudioDump.dropIdleAc4(amz, ""), amz);
        eq("ac4 唯一没对象：是", AudioDump.ac4SoleNoObjects("ac4 1 1 1"), true);
        eq("ac4 唯一没对象：有对象不算", AudioDump.ac4SoleNoObjects("ac4 1 1 0"), false);
        eq("ac4 唯一没对象：几个在忙不算", AudioDump.ac4SoleNoObjects("ac4 2 1 2"), false);
        eq("ac4 唯一没对象：没在忙不算", AudioDump.ac4SoleNoObjects("ac4 0 1 0"), false);
        eq("ac4 唯一没对象：三字段旧回答不算", AudioDump.ac4SoleNoObjects("ac4 1 1"), false);
        eq("ac4 唯一没对象：空不算", AudioDump.ac4SoleNoObjects(""), false);
        eq("ac4 唯一没对象：七项回答也认", AudioDump.ac4SoleNoObjects("ac4 1 1 1 0 0 0\n"), true);
        eq("ac4 唯一没对象：五项的怪回答不算", AudioDump.ac4SoleNoObjects("ac4 1 1 1 0"), false);
        // 解码核心报告的节目类型（七项回答的后三个数：IMS / 对象 / 普通声道各几个）
        eq("ac4 核心类型：IMS", AudioDump.ac4DecoderKind("ac4 1 1 1 1 0 0\n"), "AC4 IMS");
        eq("ac4 核心类型：对象内容", AudioDump.ac4DecoderKind("ac4 1 1 0 0 1 0"), "AC4 A-JOC");
        eq("ac4 核心类型：普通声道", AudioDump.ac4DecoderKind("ac4 1 1 1 0 0 1"), "AC4");
        eq("ac4 核心类型：还不知道", AudioDump.ac4DecoderKind("ac4 1 1 1 0 0 0"), null);
        eq("ac4 核心类型：几个在解码不认", AudioDump.ac4DecoderKind("ac4 2 1 1 1 1 0"), null);
        eq("ac4 核心类型：没在解码不认", AudioDump.ac4DecoderKind("ac4 0 1 0 0 0 0"), null);
        eq("ac4 核心类型：旧的四项回答不认", AudioDump.ac4DecoderKind("ac4 1 1 1"), null);
        eq("ac4 核心类型：数对不上不认", AudioDump.ac4DecoderKind("ac4 1 1 1 1 1 0"), null);
        eq("ac4 核心类型：不是数字不认", AudioDump.ac4DecoderKind("ac4 1 1 1 x 0 0"), null);
        eq("ac4 核心类型：负数不认", AudioDump.ac4DecoderKind("ac4 1 1 1 2 -1 0"), null);
        eq("ac4 核心类型：空", AudioDump.ac4DecoderKind(null), null);
        // 10c. 拆轨记录：自己 active、音轨也 active 才算
        String ex = "mediaserver 3588\nRecent extractors, most recent first:\n"
            + "  12-03 12:37:10: OggExtractor for mime NULL, pid 3588: deleted\n    track {srte: (int32_t) 48000, mime: (char*) audio/vorbis, #chn: (int32_t) 2, brte: (int32_t) 224000} : deleted\n"
            + "  12-03 12:36:00: FLACExtractor for mime NULL, pid 3588: active\n    track {srte: (int32_t) 96000, mime: (char*) audio/flac, bits: (int32_t) 24, #chn: (int32_t) 2} : active\n";
        AudioDump.Extractors exs = AudioDump.extractors(ex);
        eq("拆文件：mediaserver 进程号", exs.system, 3588);
        AudioText.Source sfx = AudioDump.uniqueExtractor(exs, 3588);
        eq("拆文件：系统播放服务那条", sfx.kind + sfx.rate + sfx.bits, "FLAC9600024");
        eq("拆文件：系统播放服务有活跃", AudioDump.systemHasActive(exs), true);
        eq("拆文件：不是自己的 pid 没有", AudioDump.uniqueExtractor(exs, 999), null);
        String exDel = "mediaserver 3588\n  12-03 12:36:00: FLACExtractor for mime NULL, pid 999: active\n    track {srte: (int32_t) 96000, mime: (char*) audio/flac, bits: (int32_t) 24, #chn: (int32_t) 2} : deleted\n";
        eq("拆文件：active 拆轨器里 deleted 的音轨不算", AudioDump.uniqueExtractor(AudioDump.extractors(exDel), 999), null);
        String exClosed = "mediaserver 3588\n  12-03 12:36:00: FLACExtractor for mime NULL, pid 999: deleted\n    track {srte: (int32_t) 96000, mime: (char*) audio/flac, bits: (int32_t) 24, #chn: (int32_t) 2} : active\n";
        eq("拆文件：deleted 拆轨器里 active 的音轨也不算", AudioDump.uniqueExtractor(AudioDump.extractors(exClosed), 999), null);
        String exTwo = "mediaserver 3588\n  12-03 12:36:00: FLACExtractor for mime NULL, pid 999: active\n    track {srte: (int32_t) 96000, mime: (char*) audio/flac, #chn: (int32_t) 2} : active\n"
            + "  12-03 12:36:01: AacExtractor for mime NULL, pid 999: active\n    track {srte: (int32_t) 44100, mime: (char*) audio/aac, #chn: (int32_t) 2} : active\n";
        eq("拆文件：同一应用两条活跃轨说不清", AudioDump.uniqueExtractor(AudioDump.extractors(exTwo), 999), null);
        String exAc4 = "mediaserver 3564\nRecent extractors, most recent first:\n  12-07 01:07:31: MPEG4Extractor for mime NULL, pid 3564: active\n    track {trID: (int32_t) 1, srte: (int32_t) 48000, mime: (char*) audio/ac4, #chn: (int32_t) 2} : active\n";
        eq("拆文件：系统播放服务拆的 AC4", AudioDump.uniqueExtractor(AudioDump.extractors(exAc4), 3564).kind, "AC4");
        // 行尾锚定：pid 字样出现在行中间不算属主头
        String exMid = "mediaserver 3588\n  note pid 999: active trailing\n    track {srte: (int32_t) 96000, mime: (char*) audio/flac, #chn: (int32_t) 2} : active\n";
        eq("拆文件：行中间的 pid 不算", AudioDump.extractors(exMid).active.isEmpty(), true);
        // 系统播放服务拆 FLAC：MIME 是 audio/raw，按拆轨器名字认回 FLAC（真机 HeyTap 放 FLAC 就是这样）
        String exFlac = "mediaserver 300\n  12-08 10:00:00: FLACExtractor for mime NULL, pid 300: active\n    track {srte: (int32_t) 48000, sbit: (int32_t) 24, mime: (char*) audio/raw, inpS: (int32_t) 32768, dura: (int64_t) 226073812, bits: (int32_t) 24, PCMe: (int32_t) 4, #chn: (int32_t) 2, #bps: (int32_t) 24} : active\n";
        AudioText.Source sfl = AudioDump.uniqueExtractor(AudioDump.extractors(exFlac), 300);
        eq("拆文件：FLACExtractor 的 raw 是 FLAC", sfl.kind, "FLAC");
        eq("拆文件：FLAC 位深", sfl.bits, 24);
        eq("拆文件：FLAC 采样率", sfl.rate, 48000);
        String exWav = "mediaserver 300\n  12-08 10:00:00: WAVExtractor for mime NULL, pid 300: active\n    track {srte: (int32_t) 44100, mime: (char*) audio/raw, bits: (int32_t) 16, #chn: (int32_t) 2} : active\n";
        eq("拆文件：WAVExtractor 的 raw 还是 PCM", AudioDump.uniqueExtractor(AudioDump.extractors(exWav), 300).kind, "PCM");
        // 11. 蓝牙
        eq("蓝牙", AudioDump.bluetooth("mCodecConfig: {codecName:LDAC,mCodecType:4,mCodecPriority:1000000,mSampleRate:0x8(96000),mBitsPerSample:0x2(24),mChannelMode:0x2(STEREO)}"), "LDAC 24bit/96kHz");
        eq("蓝牙没连", AudioDump.bluetooth("nothing here"), null);
        // 11a. AC4 IMS / 调音实时配置解析
        eq("ac4cfg 正常：IMS=0 TUNE=2 MC=1", java.util.Arrays.toString(AudioDump.parseAc4Cfg("ac4cfg 0 2 1\n")), "[0, 2, 1]");
        eq("ac4cfg 正常：IMS=1 TUNE=3 MC=0", java.util.Arrays.toString(AudioDump.parseAc4Cfg("ac4cfg 1 3 0")), "[1, 3, 0]");
        eq("hrircfg 正常：设置 2、生效 0", java.util.Arrays.toString(AudioDump.parseHrirCfg("hrircfg 2 0\n")), "[2, 0]");
        eq("hrircfg 正常：FABIAN（3）", java.util.Arrays.toString(AudioDump.parseHrirCfg("hrircfg 3 3")), "[3, 3]");
        eq("hrircfg 越界/非法/后台不知道：返回 null", AudioDump.parseHrirCfg("hrircfg 4 0") == null && AudioDump.parseHrirCfg("hrircfg ? ?") == null && AudioDump.parseHrirCfg("ac4cfg 0 2 1") == null && AudioDump.parseHrirCfg(null) == null, true);
        eq("ac4cfg 越界/非法：返回 null", AudioDump.parseAc4Cfg("ac4cfg 2 2 1") == null && AudioDump.parseAc4Cfg("ac4cfg 0 4 1") == null && AudioDump.parseAc4Cfg("") == null, true);
        // 11b. 展开的通知最多 10 行（真机截图量出每行约 18 个汉字宽）：各种长的情况都不能超
        String[] devs = {"OPPO Enco X3", "手机扬声器", "Sony WH-1000XM5 Headphones"};
        String[] bts = {"LHDC V5 24bit/192kHz", "AptX Adaptive 24bit/96kHz", null};
        int worst = 0;
        Map<String, Integer> longs = new TreeMap<>();
        for (int tt : new int[]{0, 1, 4, 5, 7, 8}) for (String mask : new String[]{"00000003", "0000003F", "0002D63F"}) for (String fmt : new String[]{"00000001", "00000005", "09000000"})
            for (String dv : devs) for (String bb : bts) for (String sp : new String[]{"0", "1", "2"}) for (String cd : new String[]{null, "c2.dolby.eac3.decoder.eac3", "c2.android.flac.decoder"}) for (int k = 0; k < 4; k++) {
                AudioText.Source q = null;
                if (k > 0) { q = src(k == 1 ? "FLAC" : k == 2 ? "E-AC3 JOC" : "DSD", 6, k == 3 ? 2822400 : 44100, 9216000); q.bits = 24; q.average = true; }
                p = one(thread("AudioOut_D", tt, "X", "192000", "0x6", "0x3", "0x80", false, track(5, 6, fmt, mask, 48000, 1, "-1.5")));
                t = AudioText.of(p, cd, q, dv, bb, sp, true, "Salt Player");
                int n = 0;
                for (String l : t.lines) { int m = (int) Math.ceil(width(l) / 18.0); n += m; if (m > 1) longs.merge(l.replaceAll("（.*", "").replaceAll("[0-9]+", "#"), 1, Integer::sum); }
                if (n > worst) worst = n;
                if (n > 10) { eq("超过 10 行：" + t.lines, n, 10); }
            }
        eq("最长的情况不超过 10 行", worst <= 10, true);
        eq("截图里那行刚好一行", width("处理：杜比音效没作用到这路声音，空间") <= 18.0 && width("采样率：48kHz → 输出 192kHz（被转换）") <= 18.0, true);
        eq("截图里那行要两行", width("设备：OPPO Enco X3（LHDC V5 24bit/192kHz）") > 18.0, true);
        System.out.println("最多 " + worst + " 行，会折成两行的：" + longs.keySet());

        // 12. PlaybackReader：假后台 + 假时间
        readerTests();

        // 13. 录下的真机数据
        for (String f : a) {
            String d = read(f);
            List<AudioDump.Playing> l = AudioDump.parse(d);
            int yes = 0;
            for (String line : d.split("\n")) if (line.matches("^\\s+(?:\\S{1,2}\\s+)?\\d+\\s+yes\\s+\\d+/.*")) yes++;
            AudioDump.Playing m = AudioDump.main(l);
            System.out.println(f.replaceAll(".*[/\\\\]", "") + "：活动 " + l.size() + " 路（文件里标 yes 的共 " + yes + " 行），主 = " + (m == null ? "没有" : "线程类型 " + m.threadType + " 格式 " + m.format + " 声道 " + AudioNames.channels(m.mask) + " 采样率 " + m.rate + " 设备 0x" + Long.toHexString(m.devices) + " DAP " + m.dap));
        }
        System.out.println("通过 " + ok + "，失败 " + bad);
        System.exit(bad);
    }

    /** 编一套假后台回答：pid 100 在放 PCM，名单/拆轨/文件随意配 */
    static final class Rig {
        final FakeBackend io = new FakeBackend();
        final long[] now = {0};
        final PlaybackReader reader = new PlaybackReader(io, () -> now[0]);

        Rig() {
            io.texts.put("player", "");
            io.texts.put("extractor", "mediaserver 300\n");
            io.texts.put("files 100", "");
        }

        void play(String formatHex, String trackLine) {
            io.texts.put("flinger", thread("AudioOut_25", 0, "MIXER", "48000", "0x6", "0x00000003", "0x2", true, trackLine));
        }

        void playPcm() {
            play("00000001", track(100, 10390, "00000001", "00000003", 48000, 1, "-26"));
        }

        void codecs(String... names) {
            StringBuilder b = new StringBuilder("  Processes:\n    Pid: 100\n      Client:\n");
            for (String n : names) b.append("        Name: ").append(n).append('\n');
            io.texts.put("codecs", b.toString());
        }

        /** 带实例 Id 的名单：每对 [id, 名字] */
        void codecsIds(Object... pairs) {
            StringBuilder b = new StringBuilder("  Processes:\n    Pid: 100\n      Client:\n");
            for (int i = 0; i + 1 < pairs.length; i += 2) {
                b.append("        Id: ").append(pairs[i]).append('\n');
                b.append("        Name: ").append(pairs[i + 1]).append('\n');
            }
            io.texts.put("codecs", b.toString());
        }

        void tick(long ms) throws IOException { now[0] += ms; }

        PlaybackReader.Snapshot sample() throws IOException { return reader.sample(); }
    }

    static void readerTests() throws IOException {
        // A. 同一播放特征下解码器换了几轮（预热 AC4 -> 真放 AAC -> 又切回）：每次都按当前名单，不留旧答案
        Rig r = new Rig();
        r.playPcm();
        r.codecs("c2.dolby.ac4.decoder");
        PlaybackReader.Snapshot sn = r.sample();
        eq("reader：预热 AC4 时是 AC4", sn.format.kind, "AC4");
        r.tick(1000);
        r.codecs("c2.dolby.ac4.decoder", "c2.android.aac.decoder");
        r.io.texts.put("extractor", "mediaserver 300\n  12-03 12:36:00: AacExtractor for mime NULL, pid 100: active\n    track {srte: (int32_t) 44100, mime: (char*) audio/aac, #chn: (int32_t) 2} : active\n");
        sn = r.sample();
        eq("reader：AAC+AC4 候选有活跃 AAC 拆轨 -> AAC", sn.format.kind, "AAC");
        eq("reader：AAC 归因系统解码器", sn.format.decoder, "c2.android.aac.decoder");
        r.tick(1000);
        r.io.texts.put("extractor", "mediaserver 300\n");
        sn = r.sample();
        eq("reader：证据没了，两家候选 -> 未知", sn.format.kind, null);
        eq("reader：PCM label", sn.format.label(), "PCM");
        r.tick(1000);
        r.codecs("c2.android.aac.decoder");
        sn = r.sample();
        eq("reader：只剩 AAC -> AAC", sn.format.kind, "AAC");

        // B. 备着的 AC4 被去掉后，预打开的 AC4 文件不能复活它
        r = new Rig();
        r.playPcm();
        r.codecs("c2.dolby.ac4.decoder", "c2.android.aac.decoder");
        r.io.texts.put("ac4", "ac4 0 1 0\n");
        r.io.texts.put("files 100", "100 20 5 1000 10\n");
        r.io.reads.put("100/20/5/1000", src("AC4", 2, 48000, 256000));
        sn = r.sample();
        eq("reader：idle AC4 去掉后剩 AAC", sn.format.kind, "AAC");
        eq("reader：预打开的 AC4 文件不挂", sn.format.source == null || sn.format.source.kind == null || !sn.format.source.kind.startsWith("AC4"), true);

        // C. 权威的原生压缩格式：根本不问 ac4（不堵 1.2 秒）
        r = new Rig();
        r.io.texts.put("flinger", thread("AudioOut_3D", 1, "DIRECT", "48000", "0x9000000", "0x00000003", "0x400", false, track(100, 10390, "0a000001", "0000003F", 48000, 1, "0")));
        r.codecs("c2.dolby.ac4.decoder");
        sn = r.sample();
        eq("reader：原生 JOC 编号 -> E-AC3 JOC", sn.format.kind, "E-AC3 JOC");
        eq("reader：权威路径不问 ac4", r.io.ac4Asks(), 0L);

        // D. 文件读取失败下次重试；成功之前不挂旧码率
        r = new Rig();
        r.playPcm();
        r.codecs();
        r.io.texts.put("files 100", "100 20 5 1000 10\n");
        r.io.failing.add("100/20/5/1000");
        sn = r.sample();
        eq("reader：读失败没有文件信息", sn.format.source, null);
        int calls = r.io.readCalls;
        r.tick(1000);
        r.io.failing.clear();
        r.io.reads.put("100/20/5/1000", src("FLAC", 2, 96000, 1500000));
        sn = r.sample();
        eq("reader：重试读到 FLAC", sn.format.kind, "FLAC");
        eq("reader：确实重试了", r.io.readCalls > calls, true);
        eq("reader：FLAC 码率挂上", sn.format.source != null && sn.format.source.bitrate == 1500000, true);

        // E. 同一个文件只读一次（缓存按 属主+fd+inode+大小）
        r.tick(1000);
        sn = r.sample();
        eq("reader：同一份文件不重复读", r.io.readCalls, calls + 1);

        // F. 音轨 id/port 换了（pid/session/格式/采样率都没变）：算另一段播放，文件移动历史重来
        r = new Rig();
        r.playPcm();
        r.codecs();
        r.io.texts.put("files 100", "100 20 5 1000 10\n100 21 6 2000 0\n");
        r.io.reads.put("100/20/5/1000", src("FLAC", 2, 96000, 1500000));
        sn = r.sample();
        eq("reader：两个文件都没动不猜", sn.format.source, null);
        r.tick(1000);
        r.io.texts.put("files 100", "100 20 5 1000 400\n100 21 6 2000 0\n");
        sn = r.sample();
        eq("reader：在动的那个被挑中", sn.format.kind, "FLAC");
        // 音轨替换（id 59 -> 60），文件位置从此不动：历史重置，没有移动证据就不再挑，也不退回上次
        r.tick(1000);
        r.io.texts.put("flinger", thread("AudioOut_25", 0, "MIXER", "48000", "0x6", "0x00000003", "0x2", true, track(60, 41, 100, 10390, "00000001", "00000003", 48000, 1, "-26")));
        sn = r.sample();
        r.tick(1000);
        sn = r.sample();
        eq("reader：换了音轨后文件不动就不猜", sn.format.source == null || sn.format.source.bitrate != 1500000, true);
        eq("reader：换了音轨不留旧对象/码率", sn.format.source == null || sn.format.source.objects == 0, true);

        // G. 停下来再播：空闲重置，跨播放不套旧答案
        r = new Rig();
        r.playPcm();
        r.codecs();
        r.io.texts.put("files 100", "100 20 5 1000 10\n");
        r.io.reads.put("100/20/5/1000", src("FLAC", 2, 96000, 1500000));
        sn = r.sample();
        eq("reader：播 FLAC", sn.format.kind, "FLAC");
        r.tick(1000);
        r.io.texts.put("flinger", thread("AudioOut_25", 0, "MIXER", "48000", "0x6", "0x00000003", "0x2", true));
        sn = r.sample();
        eq("reader：停了就没有", sn.playing, null);
        r.tick(1000);
        r.playPcm();
        r.io.texts.put("files 100", "");
        r.io.reads.clear();
        sn = r.sample();
        eq("reader：重播没有文件不留旧 FLAC", sn.format.kind, null);

        // H. 250ms 内的重复读取合并成一次快照
        r = new Rig();
        r.playPcm();
        r.codecs("c2.android.aac.decoder");
        sn = r.sample();
        int n = r.io.asked.size();
        r.tick(100);
        sn = r.sample();
        eq("reader：250ms 内合并快照", r.io.asked.size(), n);
        r.tick(1000);
        sn = r.sample();
        eq("reader：过了 250ms 重新问", r.io.asked.size() > n, true);

        // I. 通知和 App 用同一个结论：label 一致
        r = new Rig();
        r.playPcm();
        r.codecs("c2.dolby.ac4.decoder");
        r.io.texts.put("files 100", "100 20 5 1000 10\n");
        AudioText.Source aj = src("AC4 A-JOC", 2, 48000, 768000);
        aj.objects = 20;
        r.io.reads.put("100/20/5/1000", aj);
        sn = r.sample();
        eq("reader：A-JOC 加细", sn.format.kind, "AC4 A-JOC");
        AudioText notif = AudioText.of(sn.playing, sn.format, "手机扬声器", null, "0", true, "Salt", null);
        eq("通知标题和 App label 一致", notif.title.startsWith(sn.format.label()), true);
        eq("通知里对象数", notif.lines.get(2).contains("20 对象"), true);

        // J. 没有系统证据：只问一次 files（没有第二次 files 300），根本不问 player
        r = new Rig();
        r.playPcm();
        r.codecs("c2.android.aac.decoder");
        sn = r.sample();
        eq("reader：只问一次 files", r.io.asks("files 100"), 1L);
        eq("reader：没有第二次 files 请求", r.io.asked.stream().filter(c -> c.startsWith("files ") && !c.equals("files 100")).count(), 0L);
        eq("reader：没系统证据不问 player", r.io.asks("player"), 0L);

        // K. 系统播放服务拆着 Salt 的 AC4（B 站占用时拿不到）：独占才借
        r = new Rig();
        r.playPcm();
        r.codecs();
        r.io.texts.put("extractor", "mediaserver 300\n  12-07 01:07:31: MPEG4Extractor for mime NULL, pid 300: active\n    track {trID: (int32_t) 1, srte: (int32_t) 48000, mime: (char*) audio/ac4, #chn: (int32_t) 2} : active\n");
        r.io.texts.put("files 100", "300 81 7 8839527 5000\n");
        r.io.reads.put("300/81/7/8839527", src("AC4", 2, 48000, 256000));
        r.io.texts.put("player", "6326\n");     // 别人在用系统播放器：不借
        sn = r.sample();
        eq("reader：问了 player", r.io.asks("player"), 1L);
        eq("reader：别人在用不借系统证据", sn.format.kind, null);
        r.tick(1000);
        r.io.texts.put("player", "100\n100\n");
        sn = r.sample();
        eq("reader：独占就借系统拆轨证据", sn.format.kind, "AC4");
        eq("reader：独占借到系统开的文件", sn.format.source != null && sn.format.source.bitrate == 256000, true);

        // L. ac4 探测缓存：实例 Id 换了（同一条音轨、不到 2 秒）要重问；没变不重问
        r = new Rig();
        r.playPcm();
        r.codecsIds(1111L, "c2.dolby.ac4.decoder");
        r.io.texts.put("ac4", "ac4 0 1 0\n");
        sn = r.sample();
        eq("reader：idle 时 AC4 去掉成未知", sn.format.kind, null);
        eq("reader：问过一次 ac4", r.io.ac4Asks(), 1L);
        r.tick(500);
        sn = r.sample();
        eq("reader：实例没变不重问", r.io.ac4Asks(), 1L);
        r.tick(500);
        r.codecsIds(2222L, "c2.dolby.ac4.decoder");   // 实例换了：可能真在解码了
        r.io.texts.put("ac4", "ac4 1 1 0\n");
        sn = r.sample();
        eq("reader：实例换了不到 2 秒也重问", r.io.ac4Asks(), 2L);
        eq("reader：换实例后在解码就是 AC4", sn.format.kind, "AC4");
        // AC4 消失再出现：缓存作废，重问
        r.tick(300);
        r.codecs("c2.android.aac.decoder");
        sn = r.sample();
        r.tick(300);
        r.codecsIds(2222L, "c2.dolby.ac4.decoder");
        r.io.texts.put("ac4", "ac4 0 1 0\n");
        sn = r.sample();
        eq("reader：AC4 消失再出现要重问", r.io.ac4Asks(), 3L);
        // 文件和拆轨都指认当前 AC4：不问探测
        r = new Rig();
        r.playPcm();
        r.codecs("c2.dolby.ac4.decoder");
        r.io.texts.put("extractor", "mediaserver 300\n  12-07 01:07:31: MPEG4Extractor for mime NULL, pid 100: active\n    track {trID: (int32_t) 1, srte: (int32_t) 48000, mime: (char*) audio/ac4, #chn: (int32_t) 2} : active\n");
        r.io.texts.put("files 100", "100 20 5 1000 10\n");
        r.io.reads.put("100/20/5/1000", src("AC4", 2, 48000, 256000));
        sn = r.sample();
        eq("reader：文件+拆轨 corroborate 不问 ac4", r.io.ac4Asks(), 0L);
        eq("reader：corroborate 就是 AC4", sn.format.kind, "AC4");
        // 活跃 AAC 拆轨证据选中 AAC 时也不问
        r = new Rig();
        r.playPcm();
        r.codecs("c2.dolby.ac4.decoder", "c2.android.aac.decoder");
        r.io.texts.put("extractor", "mediaserver 300\n  12-03 12:36:00: AacExtractor for mime NULL, pid 100: active\n    track {srte: (int32_t) 44100, mime: (char*) audio/aac, #chn: (int32_t) 2} : active\n");
        sn = r.sample();
        eq("reader：活跃 AAC 选中不问 ac4", r.io.ac4Asks(), 0L);
        eq("reader：活跃 AAC 是 AAC", sn.format.kind, "AAC");

        // M. invalidate()：记忆清空， invalidate 之后重新看
        r = new Rig();
        r.playPcm();
        r.codecs();
        r.io.texts.put("files 100", "100 20 5 1000 10\n");
        r.io.reads.put("100/20/5/1000", src("FLAC", 2, 96000, 1500000));
        sn = r.sample();
        eq("reader：invalidate 前 FLAC", sn.format.kind, "FLAC");
        r.reader.invalidate();
        r.io.texts.put("files 100", "");
        r.io.reads.clear();
        sn = r.sample();
        eq("reader：invalidate 后不留旧 FLAC", sn.format.kind, null);

        // N. 第三方 AC4 候选：厂商那颗 idle 也绝不动它，AC4 文件证据也不剥
        r = new Rig();
        r.playPcm();
        r.codecs("c2.dolby.ac4.decoder", "c2.android.ac4.decoder");
        r.io.texts.put("ac4", "ac4 0 1 0\n");
        r.io.texts.put("files 100", "100 20 5 1000 10\n");
        r.io.reads.put("100/20/5/1000", src("AC4", 2, 48000, 256000));
        sn = r.sample();
        eq("reader：第三方 AC4 候选不动", sn.format.kind, "AC4");
        eq("reader：第三方解码器归因", sn.format.decoder, "c2.android.ac4.decoder");
        eq("reader：AC4 文件证据留着", sn.format.source != null && sn.format.source.bitrate == 256000, true);

        // O. 探测缓存被中间 decisive 播放作废：插一段活跃 AAC 拆轨证据后，回来不到 2 秒也要重问
        r = new Rig();
        r.playPcm();
        r.codecsIds(1111L, "c2.dolby.ac4.decoder", 2222L, "c2.android.aac.decoder");
        r.io.texts.put("ac4", "ac4 0 1 0\n");
        sn = r.sample();
        eq("reader：混合名单第一次问 ac4", r.io.ac4Asks(), 1L);
        r.tick(300);
        r.io.texts.put("extractor", "mediaserver 300\n  12-03 12:36:00: AacExtractor for mime NULL, pid 100: active\n    track {srte: (int32_t) 44100, mime: (char*) audio/aac, #chn: (int32_t) 2} : active\n");
        sn = r.sample();
        eq("reader：decisive 播放是 AAC", sn.format.kind, "AAC");
        eq("reader：decisive 不问 ac4", r.io.ac4Asks(), 1L);
        r.tick(300);
        r.io.texts.put("extractor", "mediaserver 300\n");
        sn = r.sample();
        eq("reader：decisive 插过后缓存作废要重问", r.io.ac4Asks(), 2L);

        // P. 自己名下两条活跃拆轨轨说不清：绝不借系统播放服务的，也不问 player
        r = new Rig();
        r.playPcm();
        r.codecs();
        r.io.texts.put("extractor", "mediaserver 300\n"
            + "  12-03 12:36:00: FlacExtractor for mime NULL, pid 100: active\n    track {srte: (int32_t) 96000, mime: (char*) audio/flac, #chn: (int32_t) 2} : active\n"
            + "  12-03 12:36:01: AacExtractor for mime NULL, pid 100: active\n    track {srte: (int32_t) 44100, mime: (char*) audio/aac, #chn: (int32_t) 2} : active\n"
            + "  12-07 01:07:31: MPEG4Extractor for mime NULL, pid 300: active\n    track {trID: (int32_t) 1, srte: (int32_t) 48000, mime: (char*) audio/ac4, #chn: (int32_t) 2} : active\n");
        r.io.texts.put("files 100", "300 81 7 8839527 5000\n");
        r.io.reads.put("300/81/7/8839527", src("AC4", 2, 48000, 256000));
        r.io.texts.put("player", "100\n");
        sn = r.sample();
        eq("reader：自己两条活跃轨不问 player", r.io.asks("player"), 0L);
        eq("reader：自己两条活跃轨不借系统 AC4", sn.format.kind, null);

        // Q. 文件和拆轨采样率打架：不算 corroborated，探测照问
        r = new Rig();
        r.playPcm();
        r.codecs("c2.dolby.ac4.decoder");
        r.io.texts.put("ac4", "ac4 1 1 0\n");
        r.io.texts.put("extractor", "mediaserver 300\n  12-07 01:07:31: MPEG4Extractor for mime NULL, pid 100: active\n    track {trID: (int32_t) 1, srte: (int32_t) 48000, mime: (char*) audio/ac4, #chn: (int32_t) 2} : active\n");
        r.io.texts.put("files 100", "100 20 5 1000 10\n");
        r.io.reads.put("100/20/5/1000", src("AC4", 2, 44100, 256000));
        sn = r.sample();
        eq("reader：采样率打架仍问 ac4", r.io.ac4Asks(), 1L);

        // R. HeyTap 放 AC4 A-JOC：应用捏着几个静态旧文件，真在放的在 mediaserver 手里（独占系统播放器）
        r = new Rig();
        r.playPcm();
        r.codecs("c2.dolby.ac4.decoder");
        r.io.texts.put("ac4", "ac4 1 1 0\n");
        r.io.texts.put("extractor", "mediaserver 300\n  12-08 10:00:00: MPEG4Extractor for mime NULL, pid 300: active\n    track {trID: (int32_t) 1, srte: (int32_t) 48000, mime: (char*) audio/ac4, #chn: (int32_t) 2} : active\n");
        r.io.texts.put("files 100", "100 20 11 5000 5000\n100 21 12 6000 6000\n100 22 13 7000 7000\n100 23 13 7000 7000\n100 24 14 8000 8000\n300 81 7 8839527 1000\n");
        AudioText.Source ajoc20 = src("AC4 A-JOC", 2, 48000, 768000);
        ajoc20.objects = 20;
        r.io.reads.put("300/81/7/8839527", ajoc20);
        r.io.texts.put("player", "100\n");
        sn = r.sample();
        eq("reader：HeyTap 借到系统的在放文件", sn.format.kind, "AC4 A-JOC");
        eq("reader：HeyTap 对象数 20", sn.format.source != null ? sn.format.source.objects : 0, 20);
        eq("reader：HeyTap 归因杜比 AC4", sn.format.decoder, "c2.dolby.ac4.decoder");
        // 不独占就不借：只剩拆轨的通用 AC4
        r = new Rig();
        r.playPcm();
        r.codecs("c2.dolby.ac4.decoder");
        r.io.texts.put("ac4", "ac4 1 1 0\n");
        r.io.texts.put("extractor", "mediaserver 300\n  12-08 10:00:00: MPEG4Extractor for mime NULL, pid 300: active\n    track {trID: (int32_t) 1, srte: (int32_t) 48000, mime: (char*) audio/ac4, #chn: (int32_t) 2} : active\n");
        r.io.texts.put("files 100", "100 20 11 5000 5000\n100 21 12 6000 6000\n300 81 7 8839527 1000\n");
        r.io.reads.put("300/81/7/8839527", ajoc20);
        r.io.texts.put("player", "100\n200\n");
        sn = r.sample();
        eq("reader：不独占不借只有通用 AC4", sn.format.kind, "AC4");
        eq("reader：不独占不挂对象数", sn.format.source == null || sn.format.source.objects == 0, true);

        // S. Amazon 式 DRM 流：读不到任何头，只有厂商 AC4 在忙、第一帧没对象 -> 严格推断 IMS
        r = new Rig();
        r.io.texts.put("flinger", thread("AudioOut_25", 0, "MIXER", "48000", "0x6", "0x00000003", "0x2", true, track(100, 10390, "00000005", "00000003", 48000, 1, "-26")));
        r.codecs("c2.dolby.ac4.decoder");
        r.io.texts.put("ac4", "ac4 1 1 1\n");
        sn = r.sample();
        eq("reader：Amazon 推断 IMS", sn.format.kind, "AC4 IMS");
        eq("reader：Amazon 打了推断标记", sn.format.inferred, true);
        eq("reader：Amazon 归因厂商", sn.format.decoder, "c2.dolby.ac4.decoder");
        AudioText tin = AudioText.of(sn.playing, sn.format, "OPPO Enco X3", "LHDC V5 24bit/192kHz", "2", true, "Amazon Music", null);
        eq("reader：推断解码器行", tin.lines.get(1), "解码器：AC4 IMS（杜比解码器，推断）");
        eq("reader：推断解码器行一行放得下", width(tin.lines.get(1)) <= 18.0, true);
        eq("reader：推断标题", tin.title, "AC4 IMS · 2 声道 · 48kHz");
        // 第一帧有对象/说不准：不推断
        r = new Rig();
        r.io.texts.put("flinger", thread("AudioOut_25", 0, "MIXER", "48000", "0x6", "0x00000003", "0x2", true, track(100, 10390, "00000005", "00000003", 48000, 1, "-26")));
        r.codecs("c2.dolby.ac4.decoder");
        r.io.texts.put("ac4", "ac4 1 1 0\n");
        sn = r.sample();
        eq("reader：没扫到没对象不推断", sn.format.kind, "AC4");
        eq("reader：没扫到没对象没标记", sn.format.inferred, false);
        // 几个在忙：不推断
        r = new Rig();
        r.io.texts.put("flinger", thread("AudioOut_25", 0, "MIXER", "48000", "0x6", "0x00000003", "0x2", true, track(100, 10390, "00000005", "00000003", 48000, 1, "-26")));
        r.codecs("c2.dolby.ac4.decoder");
        r.io.texts.put("ac4", "ac4 2 1 2\n");
        sn = r.sample();
        eq("reader：几个在忙不推断", sn.format.kind, "AC4");
        eq("reader：几个在忙没标记", sn.format.inferred, false);
        // 别的进程也开着厂商 AC4：探测是共享核心，不能归到这份播放，不推断
        r = new Rig();
        r.io.texts.put("flinger", thread("AudioOut_25", 0, "MIXER", "48000", "0x6", "0x00000003", "0x2", true, track(100, 10390, "00000005", "00000003", 48000, 1, "-26")));
        r.codecs("c2.dolby.ac4.decoder");
        r.io.texts.put("codecs", "  Processes:\n    Pid: 100\n      Client:\n        Name: c2.dolby.ac4.decoder\n    Pid: 200\n      Client:\n        Name: c2.dolby.ac4.decoder\n");
        r.io.texts.put("ac4", "ac4 1 1 1\n");
        sn = r.sample();
        eq("reader：别人也有厂商 AC4 不推断", sn.format.kind, "AC4");
        eq("reader：别人也有厂商 AC4 没标记", sn.format.inferred, false);
        // 读到文件头（通用 AC4）：有头就不是“什么也读不到”，不推断
        r = new Rig();
        r.io.texts.put("flinger", thread("AudioOut_25", 0, "MIXER", "48000", "0x6", "0x00000003", "0x2", true, track(100, 10390, "00000005", "00000003", 48000, 1, "-26")));
        r.codecs("c2.dolby.ac4.decoder");
        r.io.texts.put("ac4", "ac4 1 1 1\n");
        r.io.texts.put("files 100", "100 20 5 1000 10\n");
        AudioText.Source gen = src("AC4", 2, 48000, 256000);
        gen.header = true;
        r.io.reads.put("100/20/5/1000", gen);
        sn = r.sample();
        eq("reader：有文件头不推断", sn.format.kind, "AC4");
        eq("reader：有文件头没标记", sn.format.inferred, false);
        // 文件头说是 A-JOC：直接证据，不是推断
        r = new Rig();
        r.io.texts.put("flinger", thread("AudioOut_25", 0, "MIXER", "48000", "0x6", "0x00000003", "0x2", true, track(100, 10390, "00000005", "00000003", 48000, 1, "-26")));
        r.codecs("c2.dolby.ac4.decoder");
        r.io.texts.put("ac4", "ac4 1 1 1\n");
        r.io.texts.put("files 100", "100 20 5 1000 10\n");
        AudioText.Source aj5 = src("AC4 A-JOC", 2, 48000, 768000);
        aj5.header = true;
        aj5.objects = 20;
        r.io.reads.put("100/20/5/1000", aj5);
        sn = r.sample();
        eq("reader：文件 A-JOC 不是推断", sn.format.kind, "AC4 A-JOC");
        eq("reader：文件 A-JOC 没标记", sn.format.inferred, false);
        // HeyTap 冷启动：只有系统拆轨的通用 AC4（拆轨记录没有“头”），独占 + 唯一在忙没对象 -> 也推断
        r = new Rig();
        r.io.texts.put("flinger", thread("AudioOut_25", 0, "MIXER", "48000", "0x6", "0x00000003", "0x2", true, track(100, 10390, "00000005", "00000003", 48000, 1, "-26")));
        r.codecs("c2.dolby.ac4.decoder");
        r.io.texts.put("ac4", "ac4 1 1 1\n");
        r.io.texts.put("extractor", "mediaserver 300\n  12-08 10:00:00: MPEG4Extractor for mime NULL, pid 300: active\n    track {trID: (int32_t) 1, srte: (int32_t) 48000, mime: (char*) audio/ac4, #chn: (int32_t) 2} : active\n");
        r.io.texts.put("player", "100\n");
        sn = r.sample();
        eq("reader：系统拆轨通用 AC4 也推断", sn.format.kind, "AC4 IMS");
        eq("reader：系统拆轨推断标记", sn.format.inferred, true);
        // 原生 AC4 编号：权威路径根本不问探测，不推断
        r = new Rig();
        r.io.texts.put("flinger", thread("AudioOut_3D", 1, "DIRECT", "48000", "0x22000000", "0x00000003", "0x400", false, track(100, 10390, "22000000", "00000003", 48000, 1, "0")));
        r.codecs("c2.dolby.ac4.decoder");
        r.io.texts.put("ac4", "ac4 1 1 1\n");
        sn = r.sample();
        eq("reader：原生 AC4 不问探测", r.io.ac4Asks(), 0L);
        eq("reader：原生 AC4 不推断", sn.format.inferred, false);
        // 只有第三方 AC4：探测对厂商核心有意义，第三方的不问也不推断
        r = new Rig();
        r.io.texts.put("flinger", thread("AudioOut_25", 0, "MIXER", "48000", "0x6", "0x00000003", "0x2", true, track(100, 10390, "00000005", "00000003", 48000, 1, "-26")));
        r.codecs("c2.android.ac4.decoder");
        r.io.texts.put("ac4", "ac4 1 1 1\n");
        sn = r.sample();
        eq("reader：第三方 AC4 不问探测", r.io.ac4Asks(), 0L);
        eq("reader：第三方 AC4 不推断", sn.format.inferred, false);

        // T. 解码核心自己报告节目类型（新的解码库每个解码器第一帧都报）：直接证据，不算推断
        String pcm = thread("AudioOut_25", 0, "MIXER", "48000", "0x6", "0x00000003", "0x2", true, track(100, 10390, "00000005", "00000003", 48000, 1, "-26"));
        r = coreRig(pcm, "ac4 1 1 1 1 0 0\n");
        sn = r.sample();
        eq("reader：核心说 IMS", sn.format.kind, "AC4 IMS");
        eq("reader：核心说 IMS 不是推断", sn.format.inferred, false);
        AudioText tco = AudioText.of(sn.playing, sn.format, "OPPO Enco X3", "LHDC V5 24bit/192kHz", "2", true, "Amazon Music", null);
        eq("reader：核心说 IMS 解码器行不带推断", tco.lines.get(1), "解码器：AC4 IMS（杜比解码器）");
        // 扬声器上没有第一帧记录（没对象的个数是 0），核心照样报
        sn = coreRig(pcm, "ac4 1 1 0 1 0 0\n").sample();
        eq("reader：没有第一帧记录也认核心说的 IMS", sn.format.kind + "/" + sn.format.inferred, "AC4 IMS/false");
        // 对象内容：标 A-JOC，没有文件头就没有对象数
        sn = coreRig(pcm, "ac4 1 1 0 0 1 0\n").sample();
        eq("reader：核心说对象内容", sn.format.kind + "/" + sn.format.inferred, "AC4 A-JOC/false");
        tco = AudioText.of(sn.playing, sn.format, "手机扬声器", null, "0", true, "Amazon Music", null);
        eq("reader：核心说对象内容：解码器行", tco.lines.get(1), "解码器：AC4 A-JOC（杜比解码器）");
        eq("reader：核心说对象内容：没有对象数", tco.lines.get(2), "声道：2（立体声）");
        // 普通声道：就是 AC4，第一帧没对象也不再推断成 IMS
        sn = coreRig(pcm, "ac4 1 1 1 0 0 1\n").sample();
        eq("reader：核心说普通声道，不推断 IMS", sn.format.kind + "/" + sn.format.inferred, "AC4/false");
        // 旧的解码库不报类型（后三个数都是 0）：退回第一帧没对象的推断
        sn = coreRig(pcm, "ac4 1 1 1 0 0 0\n").sample();
        eq("reader：核心没报类型，退回推断", sn.format.kind + "/" + sn.format.inferred, "AC4 IMS/true");
        // 两个在解码：分不清哪个是这份播放的，不认
        sn = coreRig(pcm, "ac4 2 1 1 1 1 0\n").sample();
        eq("reader：两个在解码不认核心类型", sn.format.kind + "/" + sn.format.inferred, "AC4/false");
        // 别的进程也开着厂商 AC4：不认
        r = coreRig(pcm, "ac4 1 1 1 1 0 0\n");
        r.io.texts.put("codecs", "  Processes:\n    Pid: 100\n      Client:\n        Name: c2.dolby.ac4.decoder\n    Pid: 200\n      Client:\n        Name: c2.dolby.ac4.decoder\n");
        sn = r.sample();
        eq("reader：别人也有厂商 AC4 不认核心类型", sn.format.kind + "/" + sn.format.inferred, "AC4/false");
        // 读到文件头只知道是 AC4：核心说 IMS 就是 IMS，文件的码率留着
        AudioText.Source genK = src("AC4", 2, 48000, 256000);
        genK.header = true;
        sn = coreRig(pcm, "ac4 1 1 1 1 0 0\n", genK).sample();
        eq("reader：文件头通用 AC4 + 核心 IMS", sn.format.kind + "/" + sn.format.inferred, "AC4 IMS/false");
        eq("reader：文件码率留着", sn.format.source != null ? sn.format.source.bitrate : 0, 256000L);
        // 文件头说 A-JOC、核心也说对象内容：对象数留着
        AudioText.Source ajK = src("AC4 A-JOC", 2, 48000, 768000);
        ajK.header = true;
        ajK.objects = 20;
        sn = coreRig(pcm, "ac4 1 1 0 0 1 0\n", ajK).sample();
        eq("reader：文件 A-JOC + 核心对象内容", sn.format.kind, "AC4 A-JOC");
        eq("reader：对象数留着", sn.format.source != null ? sn.format.source.objects : 0, 20);
        // 文件头说 IMS、核心说对象内容：文件不是正在放的那个，按核心的，文件信息丢掉
        AudioText.Source imsK = src("AC4 IMS", 2, 48000, 305000);
        imsK.header = true;
        sn = coreRig(pcm, "ac4 1 1 0 0 1 0\n", imsK).sample();
        eq("reader：文件 IMS 对核心对象内容，按核心", sn.format.kind, "AC4 A-JOC");
        eq("reader：对不上的文件信息丢掉", sn.format.source, null);
        // 文件头说 A-JOC、核心说普通声道：同样按核心，不挂对象数
        sn = coreRig(pcm, "ac4 1 1 0 0 0 1\n", ajK).sample();
        eq("reader：文件 A-JOC 对核心普通声道，按核心", sn.format.kind, "AC4");
        eq("reader：不挂对不上的对象数", sn.format.source, null);
        // HeyTap 冷启动：只有系统拆轨的通用 AC4，独占系统播放器，核心说对象内容 -> A-JOC（不用等文件）
        r = coreRig(pcm, "ac4 1 1 0 0 1 0\n");
        r.io.texts.put("extractor", "mediaserver 300\n  12-08 10:00:00: MPEG4Extractor for mime NULL, pid 300: active\n    track {trID: (int32_t) 1, srte: (int32_t) 48000, mime: (char*) audio/ac4, #chn: (int32_t) 2} : active\n");
        r.io.texts.put("player", "100\n");
        sn = r.sample();
        eq("reader：冷启动只有系统拆轨 + 核心对象内容", sn.format.kind + "/" + sn.format.inferred, "AC4 A-JOC/false");
        // 文件和拆轨已经互相印证：不问探测，按文件头
        r = coreRig(pcm, "ac4 1 1 0 0 0 1\n", ajK);
        r.io.texts.put("extractor", "mediaserver 300\n  12-08 10:00:00: MPEG4Extractor for mime NULL, pid 100: active\n    track {trID: (int32_t) 1, srte: (int32_t) 48000, mime: (char*) audio/ac4, #chn: (int32_t) 2} : active\n");
        sn = r.sample();
        eq("reader：文件和拆轨互证时不问探测", r.io.ac4Asks(), 0L);
        eq("reader：互证时按文件头", sn.format.kind, "AC4 A-JOC");
        // 原生 AC4 编号、第三方 AC4：都不问探测，核心类型用不上
        r = coreRig(thread("AudioOut_3D", 1, "DIRECT", "48000", "0x22000000", "0x00000003", "0x400", false, track(100, 10390, "22000000", "00000003", 48000, 1, "0")), "ac4 1 1 1 1 0 0\n");
        sn = r.sample();
        eq("reader：原生 AC4 不问探测也不加细", r.io.ac4Asks() + "/" + sn.format.kind, "0/AC4");
        r = coreRig(pcm, "ac4 1 1 1 1 0 0\n");
        r.codecs("c2.android.ac4.decoder");
        sn = r.sample();
        eq("reader：第三方 AC4 不认核心类型", r.io.ac4Asks() + "/" + sn.format.kind, "0/AC4");
    }

    /** 厂商 AC4 解码器在放、辅助程序的 ac4 回答是 answer；给了 file 就当应用开着这个文件 */
    static Rig coreRig(String flinger, String answer, AudioText.Source... file) {
        Rig r = new Rig();
        r.io.texts.put("flinger", flinger);
        r.codecs("c2.dolby.ac4.decoder");
        r.io.texts.put("ac4", answer);
        if (file.length > 0) {
            r.io.texts.put("files 100", "100 20 5 1000 10\n");
            r.io.reads.put("100/20/5/1000", file[0]);
        }
        return r;
    }
}
