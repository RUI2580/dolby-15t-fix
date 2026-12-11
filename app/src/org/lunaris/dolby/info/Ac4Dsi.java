package org.lunaris.dolby.info;

import java.io.IOException;

/**
 * 读 MP4 里 AC-4 音轨的 dac4（ETSI TS 103 190-2 附录 E.6）和 E-AC3 音轨的 dec3，分出几类全景声：
 *
 * - IMS（沉浸式立体声）：dac4 里版本 2、带节目编号、声道模式为立体声且 b_pre_virtualized = 1 的节目版本
 *   （常和同一编号的普通立体声 v1 版本成对出现，例如 QQ音乐 的 Cruel Summer）。通知里写“AC4 IMS”。
 * - A-JOC：非声道编码组里 b_ajoc = 1；对象数 n_umx_objects_minus1 + 1 只在全篇唯一且无矛盾时给出。
 *   通知里写“AC4 A-JOC”，有对象数才写对象数。
 * - E-AC3 JOC：dec3 里带扩展标记和合法复杂度。
 *
 * 保守范围：只认 ac4_dsi_version 1、版本 1/2、不超过两个节目版本；结构不对（截断、越界、
 * 版本混杂、声明长度与实际不符、moov 超过上限）一律不加细，只当普通 AC4/E-AC3。
 */
public final class Ac4Dsi {
    private Ac4Dsi() { }

    /** 按位置读文件 */
    public interface In {
        int read(long pos, byte[] buf, int off, int len) throws IOException;
    }

    private static final int MAX_MOOV = 8 << 20;

    /**
     * 在文件里找 moov/trak/mdia/minf/stbl/stsd 下唯一一个 entryType 类型的 v0 音轨条目，
     * 返回它直接包含的唯一一个 configType 配置盒子的内容。结构不对、找不到、多于一个、
     * moov 超过 8 MiB，都返回 null（调用方按通用格式处理）。
     */
    public static byte[] find(In in, long size, String entryType, String configType) throws IOException {
        byte[] h = new byte[16];
        long pos = 0;
        int budget = 8192;                              // 顶层盒子再多也有个限度，不给一堆碎 free 空转
        while (size - pos >= 8 && budget-- > 0) {
            if (!full(in, pos, h, 0, 8)) return null;
            long len = u32(h, 0);
            int hd = 8;
            if (len == 1) {
                if (!full(in, pos + 8, h, 8, 8)) return null;
                len = u32(h, 8) << 32 | u32(h, 12);
                hd = 16;
            } else if (len == 0) {
                len = size - pos;
            }
            if (len < hd || len > size - pos) return null;
            if (h[4] == 'm' && h[5] == 'o' && h[6] == 'o' && h[7] == 'v') {
                if (len - hd > MAX_MOOV) return null;       // 太大不看，绝不拿半截当完整
                byte[] m = new byte[(int) (len - hd)];
                if (!full(in, pos + hd, m, 0, m.length)) return null;
                return scanMoov(m, entryType, configType);
            }
            pos += len;
        }
        return null;
    }

    /** {类型四字节的位置, 内容起点, 盒子终点}；无效返回 null。size=0 表示延伸到容器尾。 */
    private static int[] boxAt(byte[] m, int pos, int end) {
        if (pos < 0 || end > m.length || pos + 8 > end) return null;
        long len = u32(m, pos);
        int hd = 8;
        if (len == 1) {
            if (pos + 16 > end) return null;
            len = (u32(m, pos + 8) << 32) | u32(m, pos + 12);
            hd = 16;
        } else if (len == 0) {
            len = end - pos;
        }
        if (len < hd || len > end - pos) return null;
        return new int[]{pos + 4, pos + hd, (int) (pos + len)};
    }

    private static String type4(byte[] m, int typePos) {
        return new String(new byte[]{m[typePos], m[typePos + 1], m[typePos + 2], m[typePos + 3]}, java.nio.charset.StandardCharsets.US_ASCII);
    }

    /** 一次 moov 扫描的状态：budget 是整棵树还能看的盒子数；targets 记目标条目数，lo/hi 记唯一配置的位置。 */
    private static final class Scan {
        final String entry, config;
        int budget = 8192, targets, lo = -1, hi;
        boolean invalid;

        Scan(String entry, String config) {
            this.entry = entry;
            this.config = config;
        }
    }

    private static final String[] PATH = {"trak", "mdia", "minf", "stbl", "stsd"};

    /**
     * 整棵 moov 严格走一遍：任何一节畸形、同一层关键路径盒子重复、条目数对不上、目标条目不是 v0、
     * 目标条目总共不是恰好一个、配置不是恰好一个，都返回 null。全程只在结构验证完之后拷贝一次配置字节。
     */
    private static byte[] scanMoov(byte[] m, String entryType, String configType) {
        Scan s = new Scan(entryType, configType);
        walk(m, 0, m.length, 0, s);
        if (s.invalid || s.targets != 1 || s.lo < 0) return null;
        byte[] out = new byte[s.hi - s.lo];
        System.arraycopy(m, s.lo, out, 0, out.length);
        return out;
    }

    /**
     * 走一个容器层的 direct 子盒子，沿 PATH 逐层下钻到 stsd；不匹配的兄弟只按长度跳过但也要个个有效，
     * 不允许第一个命中就不管后面的畸形/重复兄弟。moov 里多个 trak 正常（每条都走），
     * 更深层里路径盒子在同一父盒子里出现两次就算畸形。work 总量由 budget 限制。
     */
    private static void walk(byte[] m, int pos, int end, int depth, Scan s) {
        String want = PATH[depth];
        int seen = 0;
        while (end - pos >= 8) {
            int[] b = boxAt(m, pos, end);
            if (b == null || --s.budget < 0) { s.invalid = true; return; }
            pos = b[2];
            if (!type4(m, b[0]).equals(want)) continue;
            seen++;
            if (seen > 1 && depth > 0) { s.invalid = true; return; }
            if (depth == PATH.length - 1) scanStsd(m, b[1], b[2], s);
            else walk(m, b[1], b[2], depth + 1, s);
            if (s.invalid) return;
        }
        if (pos != end) s.invalid = true;                           // 尾部碎片也是畸形
    }

    /**
     * 一个 stsd：条目总数必须和声明一致、刚好走完。目标条目必须是 v0 音轨条目，直接子盒子里
     * config 出现第二个就算畸形，一个都没有就只记个数。同一个 stsd 里目标之外还有别的备选条目时
     * 没法确定哪个在用：目标只记进歧义计数，不取配置。
     */
    private static void scanStsd(byte[] m, int start, int end, Scan s) {
        int p = start;
        if (p + 8 > end || m[p] != 0) { s.invalid = true; return; }     // FullBox 版本必须 0
        long count = u32(m, p + 4);
        if (count < 1 || count > 64) { s.invalid = true; return; }
        p += 8;
        int entries = 0, targetsHere = 0, lo = -1, hi = 0;
        for (long i = 0; i < count; i++) {
            int[] e = boxAt(m, p, end);
            if (e == null || --s.budget < 0) { s.invalid = true; return; }
            p = e[2];
            entries++;
            if (!type4(m, e[0]).equals(s.entry)) continue;
            targetsHere++;
            s.targets++;
            int q = e[1], qe = e[2];
            if (qe - q < 28 || m[q + 8] != 0 || m[q + 9] != 0) { s.invalid = true; return; }   // v0 AudioSampleEntry 头 28 字节、版本 0
            int cfgs = 0;
            int c = q + 28;
            while (qe - c >= 8) {
                int[] b = boxAt(m, c, qe);
                if (b == null || --s.budget < 0) { s.invalid = true; return; }
                c = b[2];
                if (!type4(m, b[0]).equals(s.config)) continue;
                cfgs++;
                if (cfgs > 1) { s.invalid = true; return; }         // 第二个配置：畸形
                lo = b[1];
                hi = b[2];
            }
            if (c != qe) { s.invalid = true; return; }
        }
        if (p != end) { s.invalid = true; return; }
        if (targetsHere > 0 && entries == targetsHere && lo >= 0 && s.lo < 0) {
            s.lo = lo;                                              // 先记位置，整棵树验证完才拷贝
            s.hi = hi;
        }
    }

    /** 解析结果：ims 有符合 IMS 的版本；ajoc 确认是 A-JOC（对象数可能数不清）；objects 无矛盾时的对象数 */
    public static final class Info {
        public boolean ims, ajoc;
        public int objects;
    }

    public static boolean ims(byte[] d) {
        return parse(d).ims;
    }

    /** 一个节目版本里和结论有关的字段。 */
    private static final class Presentation {
        int version, group = -1, chMode = -1;
        boolean preVirtualized, enabled = true, ajoc;
        int substreams, objects;

        boolean imsShape() {
            return version == 2 && group >= 0 && chMode == 1 && preVirtualized;
        }
    }

    /**
     * 严格按 E.6 读 dac4：只认 ac4_dsi_version 1、一到两个节目版本、版本 1/2。
     * 每个版本限定在自己的 pres_bytes 里，读坏了、版本不认识、配置不支持，整体都不加细。
     * 只有“就一个版本”或“v2 IMS 在前 + 同编号 v1 普通立体声兜底在后”这种明确组合才下结论。
     */
    public static Info parse(byte[] d) {
        Info empty = new Info();
        if (d == null || d.length < 3) return empty;
        java.util.List<Presentation> pres = new java.util.ArrayList<>();
        try {
            Bits b = new Bits(d);
            int ver = b.r(3);
            int bsv = b.r(7);
            b.r(1); b.r(4);
            int npres = b.r(9);
            if (ver != 1 || npres < 1 || npres > 2) return empty;
            if (bsv > 1 && b.r(1) == 1) {
                b.r(16);
                if (b.r(1) == 1) b.skip(128);
            }
            b.r(2); b.skip(32); b.skip(32);
            b.align();
            for (int k = 0; k < npres; k++) {
                int pv = b.r(8), pb = b.r(8);
                if (pb == 255) pb += b.r(16);
                if (pv != 1 && pv != 2) return empty;       // v0 布局不同、更高的不认识：不猜
                int start = b.pos;
                if (start + pb * 8 > d.length * 8) return empty;
                Presentation one = presentation(new Bits(d, start, start + pb * 8), pv);
                if (one == null) return empty;
                pres.add(one);
                b.pos = start + pb * 8;
            }
        } catch (IndexOutOfBoundsException e) {
            return empty;
        }
        return conclude(pres);
    }

    private static Info conclude(java.util.List<Presentation> pres) {
        Info info = new Info();
        java.util.List<Presentation> on = new java.util.ArrayList<>();
        for (Presentation p : pres) {
            if (!p.enabled) continue;
            if (p.imsShape() && p.ajoc) continue;           // 又 IMS 又 A-JOC 自相矛盾：这条整个不算
            on.add(p);
        }
        if (on.size() == 1) {
            Presentation p = on.get(0);
            if (p.imsShape()) { info.ims = true; return info; }
            if (p.ajoc) {
                info.ajoc = true;
                info.objects = p.substreams == 1 ? p.objects : 0;   // 多条子流不算全篇统一计数，不报数
            }
            return info;
        }
        if (on.size() == 2) {
            Presentation a = on.get(0), c = on.get(1);
            // 标准组合：v2 IMS 在前，同编号的 v1 普通立体声兜底在后；顺序不对或其它组合不标
            if (a.version == 2 && c.version == 1 && a.imsShape() && !a.ajoc
                    && c.group == a.group && c.chMode == 1 && !c.preVirtualized && !c.ajoc) {
                info.ims = true;
            }
        }
        return info;
    }

    /** 读一个节目版本；结构不对返回 null（整体作废）。Bit 读者的范围已经限定在这个版本内。 */
    private static Presentation presentation(Bits b, int pv) {
        try {
            Presentation out = new Presentation();
            out.version = pv;
            int cfg = b.r(5);
            if (cfg == 6 || cfg > 5 && cfg != 0x1f) return null;    // EMDF/保留配置：布局不同，不支持
            b.r(3);                                  // mdcompat
            if (b.r(1) == 1) out.group = b.r(5);     // presentation_group_index
            b.r(2);                                  // dsi_frame_rate_multiply_info
            b.r(2);                                  // dsi_frame_rate_fraction_info（版本 1/2 都有）
            b.r(5); b.r(10);                         // emdf_version, key_id
            if (b.r(1) == 1) {                       // b_presentation_channel_coded
                out.chMode = b.r(5);
                if (out.chMode >= 11 && out.chMode <= 14) { b.r(1); b.r(2); }
                b.r(24);                             // presentation_channel_mask
            }
            if (b.r(1) == 1) {                       // b_presentation_core_differs
                if (b.r(1) == 1) b.r(2);
            }
            if (b.r(1) == 1) {                       // b_presentation_filter
                out.enabled = b.r(1) == 1;           // b_enable_presentation：关掉的不加细
                b.skip(8 * b.r(8));
            }
            if (cfg == 0x1f) {
                group(b, out);
            } else {
                b.r(1);                              // b_multi_pid
                int n = cfg <= 2 ? 2 : cfg <= 4 ? 3 : b.r(3) + 2;
                for (int i = 0; i < n; i++) group(b, out);
            }
            out.preVirtualized = b.r(1) == 1;
            if (b.r(1) == 1) {                       // b_add_emdf_substreams
                int emdf = b.r(7);
                for (int i = 0; i < emdf; i++) { b.r(5); b.r(10); }
            }
            if (b.r(1) == 1) {                       // b_presentation_bitrate_info
                b.r(2); b.skip(32); b.skip(32);
            }
            if (b.r(1) == 1) {                       // b_alternative
                b.align();
                b.skip(8 * b.r(16));
                b.skip(11 * b.r(5));
            }
            b.align();
            return out;
        } catch (IndexOutOfBoundsException e) {
            return null;
        }
    }

    /** 一个子流组：子流数累进 out.substreams；b_ajoc 阳性记 out.ajoc，对象数直接记（只有全篇单条子流才用）。 */
    private static void group(Bits b, Presentation out) {
        b.r(1);                                      // b_substreams_present
        b.r(1);                                      // b_hsf_ext
        int cc = b.r(1);                             // b_channel_coded
        int n = b.r(8);
        if (n == 0 || n > 64) throw new IndexOutOfBoundsException();
        out.substreams += n;
        for (int i = 0; i < n; i++) {
            b.r(2);                                  // dsi_sf_multiplier
            if (b.r(1) == 1) b.r(5);                 // bitrate indicator
            if (cc == 1) {
                b.r(24);                             // channel mask
            } else {
                if (b.r(1) == 1) {                   // b_ajoc
                    out.ajoc = true;
                    if (b.r(1) == 0) b.r(4);         // 非静态下混：n_dmx_objects_minus1
                    out.objects = b.r(6) + 1;
                }
                b.r(4);                              // objects_assignment_mask
            }
        }
        if (b.r(1) == 1) {                           // b_content_type
            b.r(3);                                  // content_classifier
            if (b.r(1) == 1) {                       // b_language_indicator
                int nl = b.r(6);
                if (nl < 2 || nl >= 42) throw new IndexOutOfBoundsException();
                b.skip(8 * nl);
            }
        }
    }

    /**
     * dec3（EC3SpecificBox 内容）里有没有 JOC 扩展：有返回 true；截断/没有/零标记返回 false。
     * 头 2 字节后 n = (b[1] & 7) + 1 条独立子流；每条至少 3 字节，fscod != 3、bsid 1..16 才作数，
     * 依赖性子流（dep != 0）多 1 字节。扩展标记低位为 1 且后面复杂度在 1..16 就是 JOC。
     */
    public static boolean dec3Joc(byte[] b) {
        if (b == null || b.length < 5) return false;
        int n = (b[1] & 7) + 1;
        int pos = 2;
        for (int i = 0; i < n; i++) {
            if (pos + 3 > b.length) return false;
            int fscod = (b[pos] & 0xff) >> 6;
            int bsid = (b[pos] >> 1) & 0x1f;
            if (fscod == 3 || bsid > 16 || bsid == 0) return false;
            int dep = (b[pos + 2] >> 1) & 15;
            pos += 3 + (dep != 0 ? 1 : 0);
        }
        if (pos + 2 > b.length) return false;
        if ((b[pos] & 1) != 1) return false;
        int complexity = b[pos + 1] & 0xff;
        return complexity >= 1 && complexity <= 16;
    }

    private static boolean full(In in, long pos, byte[] buf, int off, int len) throws IOException {
        int got = 0;
        while (got < len) {
            int n = in.read(pos + got, buf, off + got, len - got);
            if (n <= 0) return false;
            got += n;
        }
        return true;
    }

    private static long u32(byte[] b, int i) {
        return (b[i] & 0xffL) << 24 | (b[i + 1] & 0xffL) << 16 | (b[i + 2] & 0xffL) << 8 | (b[i + 3] & 0xffL);
    }

    private static final class Bits {
        final byte[] d;
        int pos;
        final int end;

        Bits(byte[] d) { this(d, 0, d.length * 8); }

        Bits(byte[] d, int pos, int end) { this.d = d; this.pos = pos; this.end = end; }

        int r(int n) {
            if (pos + n > end) throw new IndexOutOfBoundsException();
            int v = 0;
            for (int i = 0; i < n; i++, pos++)
                v = v << 1 | (d[pos >> 3] >> (7 - (pos & 7)) & 1);
            return v;
        }

        void skip(int n) {
            if (n < 0 || pos + n > end) throw new IndexOutOfBoundsException();
            pos += n;
        }

        void align() {
            int a = (pos + 7) & ~7;
            if (a > end) throw new IndexOutOfBoundsException();
            pos = a;
        }
    }
}
