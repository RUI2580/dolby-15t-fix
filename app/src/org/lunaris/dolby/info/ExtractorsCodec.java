package org.lunaris.dolby.info;

import java.nio.ByteBuffer;
import java.nio.charset.CharacterCodingException;
import java.nio.charset.CodingErrorAction;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import java.util.TreeMap;

/**
 * Java mirror of EX1 (Extractors) in {@code crates/dolby_app/src/wire_format.md}.
 * Nested Source D′ is lower-case hex(UTF-8) once so its own FS cannot split the
 * outer record. Invalid input returns null; no exception escapes a decoder.
 */
final class ExtractorsCodec {
    private static final char FS = '\u0002';

    private ExtractorsCodec() {}

    private static boolean canonicalSigned(String s) {
        if (s == null || s.isEmpty()) return false;
        int i = s.charAt(0) == '-' ? 1 : 0;
        if (i == s.length()) return false;
        if (s.charAt(i) == '0' && (i == 1 || s.length() > i + 1)) return false;
        for (int k = i; k < s.length(); k++) {
            char c = s.charAt(k);
            if (c < '0' || c > '9') return false;
        }
        try {
            return String.valueOf(Integer.parseInt(s)).equals(s);
        } catch (NumberFormatException e) {
            return false;
        }
    }

    private static boolean canonicalCount(String s) {
        if (s == null || s.isEmpty()) return false;
        if (s.length() > 1 && s.charAt(0) == '0') return false;
        return canonicalSigned(s) && s.charAt(0) != '-';
    }

    private static String hexUtf8(String s) {
        if (s == null) return null;
        byte[] b = s.getBytes(StandardCharsets.UTF_8);
        char[] out = new char[b.length * 2];
        final char[] hex = "0123456789abcdef".toCharArray();
        for (int i = 0; i < b.length; i++) {
            int v = b[i] & 0xff;
            out[i * 2] = hex[v >>> 4];
            out[i * 2 + 1] = hex[v & 0x0f];
        }
        return new String(out);
    }

    private static String decHexUtf8(String s) {
        if (s == null || (s.length() & 1) != 0) return null;
        byte[] b = new byte[s.length() / 2];
        for (int i = 0; i < b.length; i++) {
            char chHi = s.charAt(i * 2), chLo = s.charAt(i * 2 + 1);
            if (!isLowerHex(chHi) || !isLowerHex(chLo)) return null;
            int hi = Character.digit(chHi, 16), lo = Character.digit(chLo, 16);
            b[i] = (byte) ((hi << 4) | lo);
        }
        try {
            return StandardCharsets.UTF_8.newDecoder()
                    .onMalformedInput(CodingErrorAction.REPORT)
                    .onUnmappableCharacter(CodingErrorAction.REPORT)
                    .decode(ByteBuffer.wrap(b)).toString();
        } catch (CharacterCodingException e) {
            return null;
        }
    }

    private static boolean isLowerHex(char c) {
        return (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f');
    }

    static String toWire(AudioDump.Extractors e) {
        if (e == null || e.active == null) return null;
        for (Integer key : e.active.keySet()) {
            if (key == null || e.active.get(key) == null) return null;
        }
        StringBuilder sb = new StringBuilder();
        sb.append("EX1").append(FS).append(e.system).append(FS).append(e.active.size());
        for (java.util.Map.Entry<Integer, List<AudioText.Source>> kv :
                new TreeMap<>(e.active).entrySet()) {
            sb.append(FS).append(kv.getKey()).append(FS).append(kv.getValue().size());
            for (AudioText.Source src : kv.getValue()) {
                String dprime = SourceCodec.encode(src);
                if (dprime == null || "-".equals(dprime)) return null;
                sb.append(FS).append(hexUtf8(dprime));
            }
        }
        return sb.toString();
    }

    static AudioDump.Extractors fromWire(String wire) {
        if (wire == null) return null;
        String[] t = wire.split(String.valueOf(FS), -1);
        if (t.length < 3 || !"EX1".equals(t[0])
                || !canonicalSigned(t[1]) || !canonicalCount(t[2])) return null;
        int ownerCount;
        try {
            ownerCount = Integer.parseInt(t[2]);
        } catch (NumberFormatException e) {
            return null;
        }
        int idx = 3;
        int prevOwner = 0;
        AudioDump.Extractors out = new AudioDump.Extractors();
        try {
            out.system = Integer.parseInt(t[1]);
            for (int i = 0; i < ownerCount; i++) {
                if (idx + 1 >= t.length) return null;
                if (!canonicalSigned(t[idx]) || !canonicalCount(t[idx + 1])) return null;
                int owner = Integer.parseInt(t[idx]);
                if (i > 0 && owner <= prevOwner) return null;
                prevOwner = owner;
                int m = Integer.parseInt(t[idx + 1]);
                idx += 2;
                if (m < 0 || m > t.length - idx) return null;
                List<AudioText.Source> list = new ArrayList<>(m);
                for (int j = 0; j < m; j++) {
                    String dprime = decHexUtf8(t[idx + j]);
                    if (dprime == null) return null;
                    AudioText.Source src = SourceCodec.decode(dprime);
                    if (src == null) return null;
                    list.add(src);
                }
                out.active.put(owner, list);
                idx += m;
            }
        } catch (NumberFormatException e) {
            return null;
        }
        return idx == t.length ? out : null;
    }
}
