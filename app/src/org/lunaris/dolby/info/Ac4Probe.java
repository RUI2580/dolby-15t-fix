package org.lunaris.dolby.info;

import java.io.IOException;
import java.util.ArrayList;
import java.util.List;

/**
 * 系统资源管理列着的 AC4 解码器是不是真在解码（Amazon 切到普通歌曲时会建一个 AC4 解码器备着、一帧不解）。
 * 回答有两个用处：把备着的 AC4 从名单里去掉；带回解码核心报告的节目类型（AudioDump.ac4DecoderKind，由 PlaybackReader 在归因明确时用）。
 * 问后台小程序的 ac4 命令；它最多要看 1.2 秒，而且小程序一次只答一个，所以结果缓存一阵：
 * 播放特征 + 名单 + 文件/拆轨特征变了就重问，否则过了 ttl 才再问。不依赖安卓类，可以在电脑上测试。
 */
public final class Ac4Probe {
    /** 问小程序（测试里换成假的）。 */
    public interface Asker {
        String ask() throws IOException;
    }

    private final long ttl;
    private String key;
    private long at;
    private String answer;

    public Ac4Probe(long ttlMs) {
        ttl = ttlMs;
    }

    /** 当前缓存的回答原文（没问过是 null）。 */
    public synchronized String answer() {
        return answer;
    }

    /** 缓存作废：播放停了/换了、原生格式已经权威、或 AC4 从名单里消失时调。 */
    public synchronized void reset() {
        key = null;
        answer = null;
        at = 0;
    }

    /**
     * 这个名字是不是受探测的那颗厂商 AC4 解码器（mio-dolby-codec 服务里只跑它）：
     * 精确的 c2.dolby.ac4.decoder / OMX.dolby.ac4.decoder（大小写不敏感，最多带个 .secure 尾巴）。
     * 第三方/别的 AC4 解码器不算——探测结果对它们毫无意义，绝不能凭它动那些候选。
     */
    public static boolean probedCodec(String n) {
        if (n == null) return false;
        String x = n.toLowerCase(java.util.Locale.ROOT);
        if (x.endsWith(".secure")) x = x.substring(0, x.length() - ".secure".length());
        return x.equals("c2.dolby.ac4.decoder") || x.equals("omx.dolby.ac4.decoder");
    }

    /**
     * @param names 这个应用开着的解码器（AudioDump.codecs 的结果）
     * @param key   解码器名单原文 + 这路声音的特征；变了就重问
     * @return 去掉只是备着的 AC4 之后的名单；没有 AC4 就原样返回、不问
     */
    public synchronized List<String> filter(List<String> names, String key, long now, Asker asker) {
        boolean vendor = false;
        for (String n : names) if (probedCodec(n)) { vendor = true; break; }
        if (!vendor) {
            this.key = null;
            answer = null;
            return names;
        }
        if (answer == null || !key.equals(this.key) || now - at >= ttl) {
            try {
                answer = asker.ask();
            } catch (IOException e) {
                answer = "";
            }
            this.key = key;
            at = now;
        }
        return AudioDump.dropIdleAc4(new ArrayList<>(names), answer);
    }
}
