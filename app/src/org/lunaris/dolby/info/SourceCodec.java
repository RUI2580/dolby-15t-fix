package org.lunaris.dolby.info;

/**
 * 2H-7-10c-5b：AudioText.Source 的 D' 编码载体。
 *
 * <p>格式与 info_format_golden.tsv 的 src() 序列化逐字符一致：
 * "-" = null；非 null = hex(kind)|"-" ␂ channels ␂ rate ␂ bits ␂ bitrate ␂ average ␂ objects ␂ header
 * （␂ = U+0002，数字十进制，bool 为 "true"/"false"，kind 用 hex(UTF-8)）。
 * golden 的 924 条 resolve 行即此格式，对拍零转换。
 */
final class SourceCodec {
    private static final String SEP = "\u0002";

    private SourceCodec() {
    }

    /** 字符串 → hex(UTF-8)；null → "-"。 */
    static String encStr(String s) {
        if (s == null) {
            return "-";
        }
        byte[] b = s.getBytes(java.nio.charset.StandardCharsets.UTF_8);
        StringBuilder sb = new StringBuilder(b.length * 2);
        char[] h = "0123456789abcdef".toCharArray();
        for (byte x : b) {
            sb.append(h[(x >>> 4) & 15]).append(h[x & 15]);
        }
        return sb.toString();
    }

    /** hex(UTF-8) → 字符串；"-" 或 null → null。 */
    static String decStr(String v) {
        if (v == null || v.equals("-")) {
            return null;
        }
        byte[] b = new byte[v.length() / 2];
        for (int i = 0; i < b.length; i++) {
            b[i] = (byte) Integer.parseInt(v.substring(i * 2, i * 2 + 2), 16);
        }
        return new String(b, java.nio.charset.StandardCharsets.UTF_8);
    }

    /** Source → D' 编码串；null → "-"。 */
    static String encode(AudioText.Source s) {
        if (s == null) {
            return "-";
        }
        return String.join(SEP,
                encStr(s.kind), "" + s.channels, "" + s.rate, "" + s.bits,
                "" + s.bitrate, "" + s.average, "" + s.objects, "" + s.header);
    }

    /** D' 编码串 → Source；"-" 或 null → null。 */
    static AudioText.Source decode(String enc) {
        if (enc == null || enc.equals("-")) {
            return null;
        }
        String[] p = enc.split(SEP, -1);
        if (p.length != 8) {
            return null;
        }
        AudioText.Source s = new AudioText.Source();
        s.kind = decStr(p[0]);
        try {
            s.channels = Integer.parseInt(p[1]);
            s.rate = Integer.parseInt(p[2]);
            s.bits = Integer.parseInt(p[3]);
            s.bitrate = Long.parseLong(p[4]);
            s.objects = Integer.parseInt(p[6]);
        } catch (NumberFormatException e) {
            return null;
        }
        s.average = Boolean.parseBoolean(p[5]);
        s.header = Boolean.parseBoolean(p[7]);
        return s;
    }

    /**
     * AudioFormatNative.resolveFull 返回的 String[4] = {hex(kind)|"-", hex(decoder)|"-",
     * sourceEnc|"-", "true"/"false"} → PlaybackFormat（package-private 工厂重建）。
     * 数组为 null 或长度不对（JNI 极端异常路径）时返回 null，调用方退回原 Java resolve。
     */
    static PlaybackFormat fromNative(String[] r) {
        if (r == null || r.length != 4) {
            return null;
        }
        return PlaybackFormat.ofNative(decStr(r[0]), decStr(r[1]), decode(r[2]),
                "true".equals(r[3]));
    }
}
