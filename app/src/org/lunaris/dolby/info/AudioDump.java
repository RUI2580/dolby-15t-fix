package org.lunaris.dolby.info;

import java.util.ArrayList;
import java.util.List;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/** 读懂系统音频服务的状态文字。不依赖安卓类，可以在电脑上测试。 */
public final class AudioDump {
    private AudioDump() {}

    /** 一路正在出声的声音，以及它所在的输出。 */
    public static final class Playing {
        public int threadType;      // 0 混音 1 直通 4 硬件解码 5 低延迟 7 空间音频 8 比特直出
        public int threadRate;      // 输出采样率
        public int halFormat;       // 输出位深格式
        public long halMask;        // 输出声道
        public long devices;        // 输出设备（音频服务的编号）
        public int pid, uid, session;
        public int id;              // 音轨在音频服务里的编号
        public int port;            // 混音口
        public int format;          // 这路声音的格式
        public long mask;           // 这路声音的声道
        public int rate;            // 这路声音的采样率
        public int usage;
        public boolean muted;
        public boolean dap;         // 这个输出上有没有杜比音效
    }

    private static final Pattern THREAD = Pattern.compile("^\\S[^\\n]*thread 0x[0-9a-f]+, name ([^,]+), tid \\d+, type (\\d+) \\((\\w+)\\)");
    private static final Pattern HEX = Pattern.compile("0x([0-9a-fA-F]+)");
    private static final Pattern TRACK = Pattern.compile("^\\s+(?:\\S{1,2}\\s+)?(\\d+)\\s+(yes|no)\\s+(\\d+)/\\s*(\\d+)\\s+(\\d+)\\s+(\\d+)\\s+(\\S+)\\s+0x([0-9a-fA-F]+)\\s+([0-9A-Fa-f]{8})\\s+([0-9A-Fa-f]{8})\\s+(\\d+)\\s+(\\d+)\\s+(\\d+)\\s+(\\d+)\\s+(\\S+)");

    public static List<Playing> parse(String dump) {
        List<Playing> out = new ArrayList<>();
        Playing cur = null;
        List<Playing> here = new ArrayList<>();
        boolean log = false;
        boolean dap = false;
        for (String line : dump.split("\n")) {
            Matcher t = THREAD.matcher(line);
            if (t.find()) {
                finish(out, here, cur, dap);
                cur = new Playing();
                cur.threadType = Integer.parseInt(t.group(2));
                log = false;
                dap = false;
                continue;
            }
            if (cur == null) continue;
            if (!line.isEmpty() && !Character.isWhitespace(line.charAt(0)) && line.contains(" thread 0x")) {
                finish(out, here, cur, dap);
                cur = null;
                continue;
            }
            String s = line.trim();
            if (s.startsWith("Local log")) log = true;
            if (s.startsWith("Sample rate: ")) cur.threadRate = number(s, 13);
            else if (s.startsWith("HAL format: ")) cur.halFormat = (int) hex(s);
            else if (s.startsWith("Channel mask: ")) cur.halMask = hex(s);
            else if (s.startsWith("Output devices: ")) cur.devices = hex(s);
            else if (s.equals("- name: DAP")) dap = true;
            else if (!log && (s.contains(" yes ") || s.startsWith("yes "))) {
                Matcher m = TRACK.matcher(line);
                if (m.find() && m.group(2).equals("yes")) {
                    Playing p = new Playing();
                    p.id = Integer.parseInt(m.group(1));
                    p.pid = Integer.parseInt(m.group(3));
                    p.uid = Integer.parseInt(m.group(4));
                    p.session = Integer.parseInt(m.group(5));
                    p.port = Integer.parseInt(m.group(6));
                    p.format = (int) Long.parseLong(m.group(9), 16);
                    p.mask = Long.parseLong(m.group(10), 16);
                    p.rate = Integer.parseInt(m.group(11));
                    p.usage = Integer.parseInt(m.group(13));
                    p.muted = m.group(15).equals("-inf");
                    here.add(p);
                }
            }
        }
        finish(out, here, cur, dap);
        return out;
    }

    private static void finish(List<Playing> out, List<Playing> here, Playing th, boolean dap) {
        if (th != null && th.threadType != 3 && th.threadType != 6) {
            for (Playing p : here) {
                p.threadType = th.threadType;
                p.threadRate = th.threadRate;
                p.halFormat = th.halFormat;
                p.halMask = th.halMask;
                p.devices = th.devices;
                p.dap = dap;
                out.add(p);
            }
        }
        here.clear();
    }

    /** 一路播放的稳定特征：这些有一个变了就当另一段播放，缓存全部重来。 */
    public static String key(Playing p) {
        return p.pid + "/" + p.uid + "/" + p.session + "/" + p.id + "/" + p.port + "/" + p.format + "/" + p.mask + "/" + p.rate + "/" + p.threadType + "/" + p.devices;
    }

    /** 同时有好几路时，选最像在放音乐的那一路。 */
    public static Playing main(List<Playing> list) {
        Playing best = null;
        int score = -1;
        for (Playing p : list) {
            int s = 0;
            if (p.usage == 1) s += 8;            // 媒体
            else if (p.usage == 14) s += 4;      // 游戏
            else if (p.usage == 0) s += 2;       // 没说明用途
            else if (p.usage != 16) continue;    // 通知、提示音、通话等不管
            if (!p.muted) s += 16;
            if (p.threadType == 7) s += 2;
            if (channels(p.mask) > 2) s += 2;
            if (p.threadType == 1 || p.threadType == 4 || p.threadType == 8) s += 1;
            if (s > score) { score = s; best = p; }
        }
        return best;
    }

    public static int channels(long mask) {
        if (((mask >>> 30) & 3) == 2) mask &= 0x3fffffffL;   // 按编号排的声道
        return Long.bitCount(mask & 0x3fffffffL);
    }

    private static int number(String s, int from) {
        int v = 0;
        for (int i = from; i < s.length() && Character.isDigit(s.charAt(i)); i++) v = v * 10 + s.charAt(i) - '0';
        return v;
    }

    private static long hex(String s) {
        Matcher m = HEX.matcher(s);
        return m.find() ? Long.parseLong(m.group(1), 16) : 0;
    }

    private static final Pattern RM_PID = Pattern.compile("^\\s*Pid:\\s*(\\d+)");
    private static final Pattern RM_NAME = Pattern.compile("^\\s*Name:\\s*(\\S+)");

    /**
     * 系统播放器是不是只为这个应用服务：回答里出现的进程号全都是它（重复的行没关系）。
     * 有别人的进程号、或混着看不懂的行，系统播放服务开的文件、拆的格式都算不到它头上（宁可不信）。
     */
    public static boolean playerExclusive(String text, int pid) {
        if (text == null || pid <= 0) return false;
        boolean seen = false;
        for (String l : text.split("\n")) {
            l = l.trim();
            if (l.isEmpty()) continue;
            if (!l.chars().allMatch(Character::isDigit) || l.length() >= 10) return false;
            if (Integer.parseInt(l) != pid) return false;
            seen = true;
        }
        return seen;
    }

    /**
     * 辅助程序 ac4 命令的回答（"ac4 在解码的个数 日志里有没有记录"）：日志里有记录、却没有一个在解码，
     * 说明开着的 AC4 解码器只是备着的（Amazon 切到普通歌曲时会这样）。拿不准就返回 false。
     */
    public static boolean ac4Idle(String text) {
        if (text == null) return false;
        String[] w = text.trim().split("\\s+");
        return w.length >= 3 && w[0].equals("ac4") && w[1].equals("0") && w[2].equals("1");
    }

    /** ac4 回答是不是“恰好一个在忙、第一帧没对象”（ac4 1 1 1，后面带不带节目类型都行）：三字段旧回答、几个在忙、没扫到、有对象都不算。 */
    public static boolean ac4SoleNoObjects(String text) {
        if (text == null) return false;
        String[] w = text.trim().split("\\s+");
        return (w.length == 4 || w.length == 7) && w[0].equals("ac4") && w[1].equals("1") && w[3].equals("1");
    }

    /**
     * ac4 回答里解码核心报告的节目类型（七项："ac4 在解码的个数 找没找到线程 没对象的个数 IMS 的个数 对象的个数 普通声道的个数"）。
     * 恰好一个在解码、而且它的种类知道：返回 "AC4 IMS"、"AC4 A-JOC"（对象内容）或 "AC4"（普通声道）。
     * 旧的四项回答、几个在解码、种类还不知道（旧的解码库不报），都返回 null。
     */
    public static String ac4DecoderKind(String text) {
        if (text == null) return null;
        String[] w = text.trim().split("\\s+");
        if (w.length != 7 || !w[0].equals("ac4") || !w[1].equals("1")) return null;
        try {
            int ims = Integer.parseInt(w[4]), obj = Integer.parseInt(w[5]), chan = Integer.parseInt(w[6]);
            if (ims < 0 || obj < 0 || chan < 0 || ims + obj + chan != 1) return null;
            return ims == 1 ? "AC4 IMS" : obj == 1 ? "AC4 A-JOC" : "AC4";
        } catch (NumberFormatException e) {
            return null;
        }
    }

    /**
     * 解析后台小程序 ac4cfg 命令的回答（"ac4cfg <ims 0|1> <tune 0..3> <mc 0|1>"）。
     * 格式不对返回 null。
     */
    public static int[] parseAc4Cfg(String text) {
        if (text == null) return null;
        String[] w = text.trim().split("\\s+");
        if (w.length < 4 || !w[0].equals("ac4cfg")) return null;
        try {
            int ims = Integer.parseInt(w[1]);
            int tune = Integer.parseInt(w[2]);
            int mc = Integer.parseInt(w[3]);
            if ((ims != 0 && ims != 1) || tune < 0 || tune > 3 || (mc != 0 && mc != 1)) return null;
            return new int[]{ims, tune, mc};
        } catch (NumberFormatException e) {
            return null;
        }
    }

    /** 解析 “hrircfg <设置> <生效>”，各是 0~3；不认识就返回 null。 */
    public static int[] parseHrirCfg(String text) {
        if (text == null) return null;
        String[] w = text.trim().split("\\s+");
        if (w.length < 3 || !w[0].equals("hrircfg")) return null;
        try {
            int want = Integer.parseInt(w[1]);
            int now = Integer.parseInt(w[2]);
            if (want < 0 || want > 3 || now < 0 || now > 3) return null;
            return new int[]{want, now};
        } catch (NumberFormatException e) {
            return null;
        }
    }

    /** 把只是备着、没在解码的 AC4 解码器从名单里去掉。 */
    public static List<String> dropIdleAc4(List<String> names, String ac4Answer) {
        if (!ac4Idle(ac4Answer)) return names;
        List<String> out = new ArrayList<>();
        for (String n : names) if (!Ac4Probe.probedCodec(n)) out.add(n);
        return out;
    }

    /** 某个应用正在用的音频解码器：名字列表 + 实例签名（排好序的 id:名字，变了说明实例换过）。 */
    public static final class CodecClients {
        public final List<String> names = new ArrayList<>();
        public String signature = "";
        public int foreignVendorAc4;    // 别的进程名下的厂商 AC4 解码器个数（探测是一家一个核心，别人也有就不能凭它推断）
    }

    private static final Pattern RM_ID = Pattern.compile("^\\s*Id:\\s*(-?\\d+)");

    /** 一遍扫出这个进程的音频解码器：视频、别的进程、历史记录都不算。Id 行在 Name 前行内配对，没有 Id 用序号。 */
    public static CodecClients codecClients(String dump, int pid) {
        CodecClients out = new CodecClients();
        List<String> pairs = new ArrayList<>();
        int cur = -1, seq = 0;
        long curId = Long.MIN_VALUE;
        for (String line : dump.split("\n")) {
            if (line.contains("Events logs")) break;
            Matcher m = RM_PID.matcher(line);
            if (m.find()) { cur = Integer.parseInt(m.group(1)); curId = Long.MIN_VALUE; continue; }
            m = RM_ID.matcher(line);
            if (m.find()) { curId = Long.parseLong(m.group(1)); continue; }
            m = RM_NAME.matcher(line);
            if (m.find()) {
                String n = m.group(1);
                if (cur != pid) {
                    if (Ac4Probe.probedCodec(n)) out.foreignVendorAc4++;
                    continue;
                }
                if (AudioNames.codecKind(n) == null || n.contains("encoder")) continue;
                out.names.add(n);
                long id = curId != Long.MIN_VALUE ? curId : --seq;
                pairs.add(id + ":" + n);
                curId = Long.MIN_VALUE;
            }
        }
        java.util.Collections.sort(pairs);
        out.signature = String.join("|", pairs);
        return out;
    }

    /** 某个应用正在用的音频解码器名字。 */
    public static List<String> codecs(String dump, int pid) {
        return codecClients(dump, pid).names;
    }

    private static final Pattern EX_PID = Pattern.compile(", pid (\\d+): (active|deleted)\\s*$");
    private static final Pattern EX_OWNER = Pattern.compile("(\\w+)Extractor for mime");
    private static final Pattern EX_INT = Pattern.compile("(#chn|srte|brte|bits): \\(int32_t\\) (\\d+)");
    private static final Pattern EX_MIME = Pattern.compile("mime: \\(char\\*\\) ([\\w/.+-]+)");

    /** 拆轨记录一遍扫完：第一行 mediaserver 进程号 + 每个属主活跃拆轨器里的活跃音轨。删除过的不算。 */
    public static final class Extractors {
        public int system = -1;
        public final java.util.Map<Integer, java.util.List<AudioText.Source>> active = new java.util.HashMap<>();
    }

    public static Extractors extractors(String dump) {
        Extractors out = new Extractors();
        int owner = -1;
        boolean ownerActive = false;
        String ownerClass = "";
        for (String line : dump.split("\n")) {
            if (line.startsWith("mediaserver ")) { out.system = number(line, 12); continue; }
            Matcher m = EX_PID.matcher(line);
            if (m.find()) {
                owner = Integer.parseInt(m.group(1));
                ownerActive = m.group(2).equals("active");
                Matcher cm = EX_OWNER.matcher(line);
                ownerClass = cm.find() ? cm.group(1) : "";
                continue;
            }
            if (!ownerActive || !line.contains("track {") || !line.trim().endsWith(": active")) continue;
            m = EX_MIME.matcher(line);
            if (!m.find() || !m.group(1).startsWith("audio/")) continue;
            AudioText.Source s = new AudioText.Source();
            s.kind = AudioNames.mimeKind(m.group(1));
            // 系统播放服务拆 FLAC 这类 PCM 封装的格式时 MIME 只写 audio/raw：按拆轨器名字认回 FLAC
            if ("audio/raw".equals(m.group(1)) && "FLAC".equals(ownerClass)) s.kind = "FLAC";
            m = EX_INT.matcher(line);
            while (m.find()) {
                int v = Integer.parseInt(m.group(2));
                switch (m.group(1)) {
                    case "#chn": s.channels = v; break;
                    case "srte": s.rate = v; break;
                    case "brte": s.bitrate = v; break;
                    default: s.bits = v;
                }
            }
            out.active.computeIfAbsent(owner, k -> new ArrayList<>()).add(s);
        }
        return out;
    }

    /** 这个属主恰好只有一条活跃音轨才认；两条以上说不清，不认。 */
    public static AudioText.Source uniqueExtractor(Extractors ex, int owner) {
        java.util.List<AudioText.Source> l = ex.active.get(owner);
        return l != null && l.size() == 1 ? l.get(0) : null;
    }

    /** 系统播放服务名下有没有活跃音轨（决定要不要问 player）。 */
    public static boolean systemHasActive(Extractors ex) {
        java.util.List<AudioText.Source> l = ex.active.get(ex.system);
        return l != null && !l.isEmpty();
    }

    private static final Pattern BT = Pattern.compile("codecName:\\s*([^,}]+)");

    /** 当前蓝牙耳机实际用的编码，拿不到就返回 null。 */
    public static String bluetooth(String dump) {
        for (String line : dump.split("\n")) {
            int i = line.indexOf("mCodecConfig:");
            if (i < 0) continue;
            String part = line.substring(i);
            int e = part.indexOf('}');
            if (e > 0) part = part.substring(0, e);
            Matcher m = BT.matcher(part);
            if (!m.find()) continue;
            String name = m.group(1).trim();
            if (name.equals("INVALID CODEC")) continue;
            StringBuilder b = new StringBuilder(name);
            Matcher r = Pattern.compile("mSampleRate:0x[0-9a-f]+\\((\\d+)\\)").matcher(part);
            Matcher d = Pattern.compile("mBitsPerSample:0x[0-9a-f]+\\((\\d+)\\)").matcher(part);
            String bits = d.find() ? d.group(1) + "bit" : null;
            String rate = r.find() ? AudioNames.rate(Integer.parseInt(r.group(1))) : null;
            if (bits != null || rate != null) b.append(' ').append(bits == null ? rate : rate == null ? bits : bits + "/" + rate);
            return b.toString();
        }
        return null;
    }
}
