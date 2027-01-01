package org.lunaris.dolby.info;

import java.nio.ByteBuffer;
import java.nio.charset.CharacterCodingException;
import java.nio.charset.CodingErrorAction;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;

/**
 * Java mirror of CC1 (CodecClients) in {@code crates/dolby_app/src/wire_format.md}.
 * Raw D′ plaintext (no outer hex); strict canonical integers/hex/UTF-8.
 * Invalid input returns null; no exception escapes a decoder.
 */
final class CodecClientsCodec {
    private static final char FS = '\u0002';

    private CodecClientsCodec() {}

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
            int v = Integer.parseInt(s);
            return String.valueOf(v).equals(s);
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

    static String toWire(AudioDump.CodecClients c) {
        if (c == null || c.names == null || c.signature == null) return null;
        StringBuilder sb = new StringBuilder();
        sb.append("CC1").append(FS).append(c.names.size());
        for (String name : c.names) {
            String h = hexUtf8(name);
            if (h == null) return null;
            sb.append(FS).append(h);
        }
        sb.append(FS).append(hexUtf8(c.signature));
        sb.append(FS).append(c.foreignVendorAc4);
        return sb.toString();
    }

    static AudioDump.CodecClients fromWire(String wire) {
        if (wire == null) return null;
        String[] t = wire.split(String.valueOf(FS), -1);
        if (t.length < 4 || !"CC1".equals(t[0]) || !canonicalCount(t[1])) return null;
        int n;
        try {
            n = Integer.parseInt(t[1]);
        } catch (NumberFormatException e) {
            return null;
        }
        if (n < 0 || n + 4 != t.length) return null;
        List<String> names = new ArrayList<>(n);
        for (int i = 0; i < n; i++) {
            String name = decHexUtf8(t[2 + i]);
            if (name == null) return null;
            names.add(name);
        }
        String signature = decHexUtf8(t[2 + n]);
        if (signature == null || !canonicalSigned(t[3 + n])) return null;
        AudioDump.CodecClients out = new AudioDump.CodecClients();
        out.names.addAll(names);
        out.signature = signature;
        try {
            out.foreignVendorAc4 = Integer.parseInt(t[3 + n]);
        } catch (NumberFormatException e) {
            return null;
        }
        return out;
    }
}
