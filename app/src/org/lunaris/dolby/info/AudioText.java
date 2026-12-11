package org.lunaris.dolby.info;

import java.util.ArrayList;
import java.util.List;

/** 把查到的信息排成通知里的文字。不依赖安卓类，可以在电脑上测试。 */
public final class AudioText {
    AudioText() {}

    /** 正在放的文件本身的信息；在线播放时没有。 */
    public static final class Source {
        public String kind;
        public int channels, rate, bits;
        public long bitrate;
        public boolean average;      // 码率是用文件大小除以时长算的
        public int objects;          // AC4 A-JOC 还原出的对象数（dac4 里写的）
        public boolean header;       // 这份信息是从文件头里读出来的（拆轨记录的没头， DRM 流的什么也读不到）
    }

    // 系统展开的通知最多 10 行，所以每一行都要尽量短
    public String title, summary;
    public List<String> lines = new ArrayList<>();

    /**
     * @param p       正在出声的那一路
     * @param codec   系统解码器名字，没有就是 null
     * @param src     文件信息，没有就是 null
     * @param device  设备名字
     * @param bt      蓝牙编码，没有就是 null
     * @param spat    空间音频标记：0 没开 1 开着没处理 2 耳机在处理 3 扬声器在处理
     * @param dolbyOn App 里的杜比开关
     * @param app     播放的应用名字
     */
    public static AudioText of(AudioDump.Playing p, String codec, Source src, String device, String bt, String spat, boolean dolbyOn, String app) {
        return of(p, codec, src, device, bt, spat, dolbyOn, app, null);
    }

    /** 老的单解码器写法：和通知走同一条合成路径。 */
    public static AudioText of(AudioDump.Playing p, String codec, Source src, String device, String bt, String spat, boolean dolbyOn, String app, String profile) {
        return of(p, PlaybackFormat.resolve(p.format, codec, src, null), device, bt, spat, dolbyOn, app, profile);
    }

    /** @param fmt 已经合成的格式结论 */
    public static AudioText of(AudioDump.Playing p, PlaybackFormat fmt, String device, String bt, String spat, boolean dolbyOn, String app, String profile) {
        AudioText t = new AudioText();
        String kind = fmt.kind;
        Source src = fmt.source;
        String by;
        if (fmt.decoder != null) {
            by = fmt.decoder.toLowerCase(java.util.Locale.ROOT).contains("dolby") ? "杜比解码器" : "系统解码器";
        } else if (AudioNames.compressed(p.format) != null) {
            by = p.threadType == 4 ? "硬件解码" : "直通，不在手机上解码";
        } else if (kind != null) {
            by = "解码器未知";
        } else {
            by = null;      // 原始编码未知，不断言是谁解的
        }
        String ch = AudioNames.channels(p.mask);
        int chN = AudioDump.channels(p.mask);

        // 标题：格式 · 声道 · 采样率
        List<String> head = new ArrayList<>();
        head.add(fmt.label());
        if (chN > 0) head.add(chN + " 声道");
        String hz = AudioNames.rate(src != null && src.rate > 0 ? src.rate : p.rate);
        boolean bitsKnown = src != null && src.bits > 0 && AudioNames.lossless(kind);
        if (bitsKnown && hz != null) head.add(src.bits + "bit/" + hz);
        else if (hz != null) head.add(hz);
        t.title = join(head, " · ");

        t.lines.add("设备：" + device + (bt != null ? "（" + bt + "）" : ""));
        t.lines.add("解码器：" + (kind != null && by != null ? kind + "（" + by + (fmt.inferred ? "，推断" : "") + "）" : by != null ? by : "原始编码未知"));

        StringBuilder c = new StringBuilder("声道：");
        // AC4 的 MP4 音轨头里声道数规定写 2，不代表内容（对象流也写 2），不显示
        boolean objs = src != null && src.objects > 0 && "AC4 A-JOC".equals(kind);
        // AC4_IMS=1：IMS 的双耳声放在 7.1.4 的前左右交给空间音频（模块设置），写成“2 → 7.1.4”
        boolean imsUp = "AC4 IMS".equals(kind) && chN > 2;
        if (objs) c.append(src.objects).append(" 对象 → ");
        else if (imsUp) c.append("2 → ");
        else if (src != null && src.channels > 0 && src.channels != chN && (kind == null || !kind.startsWith("AC4"))) c.append(src.channels).append(" → ");
        // 前面写了对象数时只写布局名（“7.1.4”），声道数标题里有，免得一行放不下
        if ((objs || imsUp) && ch != null && ch.indexOf('（') > 0 && ch.endsWith("）")) c.append(ch, ch.indexOf('（') + 1, ch.length() - 1);
        else c.append(ch != null ? ch : "未知");
        int out = AudioDump.channels(p.halMask);
        // 走空间音频的输出不等于被处理：双声道可能只是从那里经过，要看标记
        boolean spatial = p.threadType == 7 && (chN > 2 || "2".equals(spat) || "3".equals(spat));
        if (spatial) c.append(" → 空间音频 → ").append(out > 0 ? out : 2);
        else if (out > 0 && chN > out) c.append(" → 混成 ").append(out);
        t.lines.add(c.toString());

        String br = src != null ? AudioNames.kbps(src.bitrate) : null;
        if (br != null && src.average) br = "约 " + br;
        t.lines.add("码率：" + (br != null ? br : src == null ? "读不到（多为在线播放）" : "文件里没有写"));

        StringBuilder b = new StringBuilder("位深：");
        // 无损文件：文件 → 播放 → 输出；有损格式的文件没有位深，只写播放和输出
        String fb = bitsKnown ? src.bits + "bit" : null;
        String tb = AudioNames.bits(p.format), ob = AudioNames.bits(p.halFormat);
        List<String> bl = new ArrayList<>();
        if (fb != null) bl.add(fb);
        if (tb != null && !tb.equals(fb) && !tb.equals(ob)) bl.add(fb == null ? "播放 " + tb : tb);
        if (ob != null) bl.add("输出 " + ob);
        else if (tb != null && tb.equals(fb)) bl.add("播放 " + tb);
        b.append(bl.isEmpty() ? "未知" : join(bl, " → "));
        t.lines.add(b.toString());

        StringBuilder r = new StringBuilder("采样率：");
        boolean three = src != null && src.rate > 0 && src.rate != p.rate;
        if (three) r.append(AudioNames.rate(src.rate)).append(" → ");
        r.append(p.rate > 0 ? AudioNames.rate(p.rate) : "未知");
        if (p.threadRate > 0 && p.threadRate != p.rate) r.append(three ? " → " : " → 输出 ").append(AudioNames.rate(p.threadRate)).append(three ? "" : "（被转换）");
        t.lines.add(r.toString());

        String sp = null;
        if (spatial) sp = "处理中";
        else if (p.threadType == 7 || "1".equals(spat)) sp = "未处理";
        String path;
        switch (p.threadType) {
            case 1: path = "直通"; break;
            case 4: path = "硬件解码"; break;
            case 5: path = "低延迟"; break;
            case 8: path = "比特直出"; break;
            default: path = null;
        }
        List<String> fx = new ArrayList<>();
        fx.add(!dolbyOn ? "杜比关" : p.dap ? (profile != null ? "杜比开（" + profile + "）" : "杜比开") : "杜比未作用");
        if (sp != null && path == null) fx.add("空间音频" + sp);   // 直通、硬件解码等不经过空间音频
        if (path != null) fx.add(path);
        t.lines.add("处理：" + join(fx, " · "));
        if (app != null) t.lines.add("应用：" + app);

        List<String> s = new ArrayList<>();
        s.add(device);
        if (br != null) s.add(br);
        String lastBits = ob != null ? ob : tb;
        if (lastBits != null) s.add("输出 " + lastBits);
        if (spatial) s.add("空间音频");
        t.summary = join(s, " · ");
        return t;
    }

    private static String join(List<String> l, String sep) {
        StringBuilder b = new StringBuilder();
        for (String s : l) { if (b.length() > 0) b.append(sep); b.append(s); }
        return b.toString();
    }
}
