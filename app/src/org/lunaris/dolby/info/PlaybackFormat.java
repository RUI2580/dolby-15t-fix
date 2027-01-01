package org.lunaris.dolby.info;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;

/**
 * 把一路声音的三种证据（原生格式编号、解码器名单、文件/拆轨信息）合成一个“正在播什么”的结论。
 * 纯逻辑，不依赖安卓类，可以在电脑上测试。
 *
 * 规则（按顺序）：
 * - 原生压缩格式最可靠：直通/硬件解码时系统 codec 名单常常对不上，以原生编号为准；
 *   通用的原生家族（AC4、E-AC3）只许被同家族的积极证据加细（A-JOC、JOC），不许降级。
 * - IEC61937/未知编号只是运输方式，本身说明不了里面是什么；里面有独立证据才能点名。
 * - PCM：先把拆轨（活体）和文件（可能预热残留）按兼容性合成一份可靠提示，再拿它去匹配候选解码器集合；
 *   归因明确的拆轨证据优先，文件其次。几家候选又没有旁证就是“未知”（显示 PCM）。
 * - 明确冲突：拆轨和文件给出不同的具体子类型（如 IMS 对 A-JOC）以拆轨为准，另一份的对象数/码率绝不挂上；
 *   只是预先打开的文件和唯一解码器冲突时，留解码器、丢文件。
 */
public final class PlaybackFormat {
    /** 辨认出的格式；null = 原格式未知（PCM 输出）。 */
    public final String kind;
    /** 归因明确的解码器名字；直通/硬件解码或认不出来是 null。 */
    public final String decoder;
    /** 经过核对的文件/拆轨信息；对不上的一律 null，免得把别的歌的码率挂上来。 */
    public final AudioText.Source source;
    /** 严格条件下的“第一帧没对象”推断（只有 AC4 -> AC4 IMS 一种）；直接证据得出的结论一律 false。 */
    public final boolean inferred;

    private PlaybackFormat(String kind, String decoder, AudioText.Source source) {
        this(kind, decoder, source, false);
    }

    private PlaybackFormat(String kind, String decoder, AudioText.Source source, boolean inferred) {
        this.kind = kind;
        this.decoder = decoder;
        this.source = source;
        this.inferred = inferred;
    }

    /** 推断的 IMS 拷贝：除了名字换成 AC4 IMS、打上推断标记，解码器/来源都和原来一样。 */
    public static PlaybackFormat asInferredIms(PlaybackFormat f) {
        return new PlaybackFormat("AC4 IMS", f.decoder, f.source, true);
    }

    /**
     * 解码核心自己报告的节目类型（AC4 IMS / AC4 A-JOC / 普通声道的 AC4）：它说的就是正在解的这一路，以它为准，不算推断。
     * 文件/拆轨信息说的是同一种、或那边只知道是 AC4，就留着（码率、对象数还能用）；对不上说明那份不是正在放的，丢掉。
     */
    public static PlaybackFormat byDecoder(PlaybackFormat f, String kind) {
        AudioText.Source s = f.source;
        if (s != null && s.kind != null && !s.kind.equals(kind) && !"AC4".equals(s.kind)) s = null;
        return new PlaybackFormat(kind, f.decoder, s, false);
    }

    public String label() {
        return kind == null ? "PCM" : kind;
    }

    /**
     * 两个格式名是不是兼容的变体：完全相同，或通用家族名和它的子类型（AC4 对 AC4 IMS/A-JOC，
     * E-AC3 对 E-AC3 JOC，DTS 对 DTS-HD），或共用杜比名对 AC3/E-AC3 系。
     * AC4 IMS 和 AC4 A-JOC 互不兼容，AC3 和 E-AC3 互不兼容。
     */
    public static boolean compat(String a, String b) {
        if (a == null || b == null) return false;
        if (a.equals(b)) return true;
        if ("AC3 / E-AC3".equals(a)) return b.equals("AC3") || b.startsWith("E-AC3");
        if ("AC3 / E-AC3".equals(b)) return a.equals("AC3") || a.startsWith("E-AC3");
        if ("AC4".equals(a)) return b.startsWith("AC4 ");
        if ("AC4".equals(b)) return a.startsWith("AC4 ");
        if ("E-AC3".equals(a)) return b.equals("E-AC3 JOC");
        if ("E-AC3".equals(b)) return a.equals("E-AC3 JOC");
        if ("DTS".equals(a)) return b.equals("DTS-HD");
        if ("DTS".equals(b)) return a.equals("DTS-HD");
        return false;
    }

    /** 候选格式能不能承载这份提示：兼容，或 raw 直通解码器（PCM 外壳）载着 FLAC 数据。 */
    private static boolean carries(String candidate, String hint) {
        return compat(candidate, hint) || "PCM".equals(candidate) && "FLAC".equals(hint);
    }

    /** 通用家族名 + 积极的子类型证据 -> 加细；已经具体的绝不降级。 */
    private static String refine(String kind, String srcKind) {
        if (srcKind == null) return kind;
        if ("PCM".equals(kind) && "FLAC".equals(srcKind)) return srcKind;
        if ("E-AC3".equals(kind) && "E-AC3 JOC".equals(srcKind)) return srcKind;
        if ("AC4".equals(kind) && (srcKind.equals("AC4 A-JOC") || srcKind.equals("AC4 IMS"))) return srcKind;
        if ("DTS".equals(kind) && "DTS-HD".equals(srcKind)) return srcKind;
        if ("AC3 / E-AC3".equals(kind) && ("AC3".equals(srcKind) || srcKind.startsWith("E-AC3"))) return srcKind;
        return kind;
    }

    /** 两个兼容的格式名里更具体的那个。 */
    private static String concrete(String a, String b) {
        if (a.equals(b)) return a;
        if ("AC3 / E-AC3".equals(a)) return b;
        if ("AC3 / E-AC3".equals(b)) return a;
        if ("AC4".equals(a) || "E-AC3".equals(a) || "DTS".equals(a)) return b;
        return a;
    }

    /**
     * 把拆轨（活体、归因明确）和文件（可能只是预先打开）合成一份可靠提示：
     * - 不兼容（具体子类型打架、格式完全不同）：以拆轨为准，文件整个丢掉；
     * - 兼容但采样率都是正的还不一样：不是同一份内容，丢文件；
     * - 兼容：合一合，活体非零字段优先，子类型/对象数取更具体的那份。
     */
    private static AudioText.Source hint(AudioText.Source extracted, AudioText.Source local) {
        if (extracted == null || extracted.kind == null) return local;
        if (local == null || local.kind == null) return extracted;
        if (!compat(extracted.kind, local.kind)) return extracted;
        if (extracted.rate > 0 && local.rate > 0 && extracted.rate != local.rate) return extracted;
        AudioText.Source m = new AudioText.Source();
        m.kind = concrete(extracted.kind, local.kind);
        m.channels = extracted.channels > 0 ? extracted.channels : local.channels;
        m.rate = extracted.rate > 0 ? extracted.rate : local.rate;
        m.bits = extracted.bits > 0 ? extracted.bits : local.bits;
        m.bitrate = extracted.bitrate > 0 ? extracted.bitrate : local.bitrate;
        m.average = extracted.bitrate > 0 ? extracted.average : local.average;
        m.objects = extracted.objects > 0 ? extracted.objects : local.objects;
        m.header = extracted.header || local.header;
        return m;
    }

    /**
     * @param format    这路声音的原生格式编号
     * @param names     这个进程名下的解码器（已去掉备着不解码的；顺序不可靠，当集合看）
     * @param local     本地文件读出来的信息，没有 null
     * @param extracted 归因到这份播放的拆轨信息，没有 null
     */
    public static PlaybackFormat resolve(int format, List<String> names, AudioText.Source local, AudioText.Source extracted) {
        String nativeKind = AudioNames.compressed(format);

        // 1. 原生压缩格式：直通/硬件解码时它最可靠。两份来源各自先过兼容性，再合；打架的进不来
        if (nativeKind != null && !"IEC61937".equals(nativeKind) && !"压缩格式".equals(nativeKind)) {
            AudioText.Source ex = extracted != null && compat(nativeKind, extracted.kind) ? extracted : null;
            AudioText.Source lo = local != null && compat(nativeKind, local.kind) ? local : null;
            AudioText.Source src = hint(ex, lo);
            String kind = refine(nativeKind, src == null ? null : src.kind);
            return new PlaybackFormat(kind, null, src != null && compat(kind, src.kind) ? src : null);
        }
        // 2. 运输格式：里面有独立证据才能点名
        if (nativeKind != null) {
            AudioText.Source src = hint(extracted, local);
            if (src != null && src.kind != null) return new PlaybackFormat(src.kind, null, src);
            return new PlaybackFormat(nativeKind, null, null);
        }

        // 3. PCM：候选解码器当集合看（同名重复实例算一个）
        Map<String, List<String>> byKind = new LinkedHashMap<>();
        if (names != null) {
            for (String n : names) {
                String k = AudioNames.codecKind(n);
                if (k == null) continue;
                List<String> l = byKind.computeIfAbsent(k, x -> new ArrayList<>());
                if (!l.contains(n)) l.add(n);
            }
        }

        // 3a. 拆轨证据先匹配候选集合；匹配上的候选如果收敛到同一个答案就是它
        if (extracted != null && extracted.kind != null && !byKind.isEmpty()) {
            PlaybackFormat r = matchCandidates(byKind, extracted.kind, hint(extracted, local));
            if (r != null) return r;
            // 没一个对得上、或几家候选收敛不到同一个答案：拆轨证据是活体，按它来，但不指认任何解码器
            AudioText.Source src = hint(extracted, local);
            return new PlaybackFormat(src.kind, null, src);
        }

        // 3b. 文件证据匹配候选集合
        if (local != null && local.kind != null && !byKind.isEmpty()) {
            PlaybackFormat r = matchCandidates(byKind, local.kind, local);
            if (r != null) return r;
        }

        // 3c. 候选全是一家：定那家；冲突的文件/拆轨信息不挂
        if (byKind.size() == 1) {
            String k = byKind.keySet().iterator().next();
            AudioText.Source src = hint(extracted, local);
            String kind = refine(k, src != null && carries(k, src.kind) ? src.kind : null);
            List<String> l = byKind.get(k);
            return new PlaybackFormat(kind, l.size() == 1 ? l.get(0) : null,
                    src != null && compat(kind, src.kind) ? src : null);
        }

        // 3d. 几家候选又没有旁证：未知
        if (!byKind.isEmpty()) return new PlaybackFormat(null, null, null);

        // 4. 没有可归因的解码器：来源不模糊就按它（解码者不明，不断言是谁）
        AudioText.Source src = hint(extracted, local);
        if (src != null && src.kind != null) return new PlaybackFormat(src.kind, null, src);
        return new PlaybackFormat(null, null, null);
    }

    /**
     * 拿提示格式匹配候选集合：匹配上的候选各自加细后收敛到同一个答案才作数
     * （共用杜比 + 明确 AC3 都在、拆轨证据是 AC3 -> 两家都给 AC3，收敛）。
     * 解码器品牌：匹配到的候选种类里不同名只有一个才归因（同名重复实例仍算一个）。
     */
    private static PlaybackFormat matchCandidates(Map<String, List<String>> byKind, String hintKind, AudioText.Source src) {
        Set<String> resolved = new LinkedHashSet<>();
        Set<String> decoders = new LinkedHashSet<>();
        for (Map.Entry<String, List<String>> e : byKind.entrySet()) {
            if (!carries(e.getKey(), hintKind)) continue;
            resolved.add(refine(e.getKey(), src == null ? hintKind : src.kind));
            decoders.addAll(e.getValue());
        }
        if (resolved.size() != 1) return null;
        String kind = resolved.iterator().next();
        return new PlaybackFormat(kind, decoders.size() == 1 ? decoders.iterator().next() : null,
                src != null && compat(kind, src.kind) ? src : null);
    }

    /** 给老的单 codec 写法用：和通知同一条合成路径。 */
    public static PlaybackFormat resolve(int format, String codec, AudioText.Source local, AudioText.Source extracted) {
        List<String> names = new ArrayList<>();
        if (codec != null) names.add(codec);
        return resolve(format, names, local, extracted);
    }

    /**
     * 2H-7-10c-5b：JNI 路径专用工厂——AudioFormatNative.resolveFull 的 String[4] 经
     * SourceCodec 解码后由这里重建对象（package-private，包外不可见；不改原构造器可见性）。
     */
    static PlaybackFormat ofNative(String kind, String decoder, AudioText.Source source, boolean inferred) {
        return new PlaybackFormat(kind, decoder, source, inferred);
    }
}
