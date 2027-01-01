package org.lunaris.dolby.info;

import java.util.ArrayList;
import java.util.List;

/**
 * Java mirror of the D′ Playing object family v1. The normative grammar,
 * canonical integer/bool rules, null/failure contract and the three-layer
 * fixture-wire-nested encoding note live in
 * {@code crates/dolby_app/src/wire_format.md}; this class implements P1/PL1
 * directly (hand-written wire, no JSON/serde, no outer hex).
 *
 * Package-private on purpose: only PlaybackReader and same-package tests use it.
 * Invalid input returns null; no exception escapes a decoder.
 */
final class PlayingCodec {
    private static final char FS = '\u0002';

    private PlayingCodec() {}

    private static boolean canonicalSigned(String s) {
        if (s == null || s.isEmpty()) return false;
        int i = s.charAt(0) == '-' ? 1 : 0;
        if (i == s.length()) return false;
        // Reject -0 and leading zeros; zero itself is the single digit "0".
        if (s.charAt(i) == '0' && (i == 1 || s.length() > i + 1)) return false;
        for (int k = i; k < s.length(); k++) {
            char c = s.charAt(k);
            if (c < '0' || c > '9') return false;
        }
        return true;
    }

    private static boolean canonicalCount(String s) {
        if (s == null || s.isEmpty()) return false;
        if (s.length() > 1 && s.charAt(0) == '0') return false;
        for (int k = 0; k < s.length(); k++) {
            char c = s.charAt(k);
            if (c < '0' || c > '9') return false;
        }
        return true;
    }

    private static int parseIntToken(String s) {
        if (!canonicalSigned(s)) throw new NumberFormatException();
        return Integer.parseInt(s);
    }

    private static long parseLongToken(String s) {
        if (!canonicalSigned(s)) throw new NumberFormatException();
        return Long.parseLong(s);
    }

    private static boolean parseBoolToken(String s) {
        if ("true".equals(s)) return true;
        if ("false".equals(s)) return false;
        throw new NumberFormatException();
    }

    /** t[off..off+15] are the 16 canonical Playing fields, in AudioDump.Playing order. */
    private static AudioDump.Playing decodeFields(String[] t, int off) {
        AudioDump.Playing p = new AudioDump.Playing();
        p.threadType = parseIntToken(t[off]);
        p.threadRate = parseIntToken(t[off + 1]);
        p.halFormat = parseIntToken(t[off + 2]);
        p.halMask = parseLongToken(t[off + 3]);
        p.devices = parseLongToken(t[off + 4]);
        p.pid = parseIntToken(t[off + 5]);
        p.uid = parseIntToken(t[off + 6]);
        p.session = parseIntToken(t[off + 7]);
        p.id = parseIntToken(t[off + 8]);
        p.port = parseIntToken(t[off + 9]);
        p.format = parseIntToken(t[off + 10]);
        p.mask = parseLongToken(t[off + 11]);
        p.rate = parseIntToken(t[off + 12]);
        p.usage = parseIntToken(t[off + 13]);
        p.muted = parseBoolToken(t[off + 14]);
        p.dap = parseBoolToken(t[off + 15]);
        return p;
    }

    /** Decode P1 plaintext wire to a new Playing; malformed or null returns null. */
    static AudioDump.Playing fromWire(String p1) {
        if (p1 == null) return null;
        String[] t = p1.split("\u0002", -1);
        if (t.length != 17 || !"P1".equals(t[0])) return null;
        try {
            return decodeFields(t, 1);
        } catch (NumberFormatException e) {
            return null;
        }
    }

    /** Decode PL1 plaintext wire to an ordered List; malformed or null returns null. */
    static List<AudioDump.Playing> listFromWire(String pl1) {
        if (pl1 == null) return null;
        String[] t = pl1.split("\u0002", -1);
        if (t.length < 2 || !"PL1".equals(t[0]) || !canonicalCount(t[1])) return null;
        final int n;
        try {
            n = Integer.parseInt(t[1]);
        } catch (NumberFormatException e) {
            return null;
        }
        if (n < 0 || t.length != 2L + 16L * n) return null;
        try {
            List<AudioDump.Playing> out = new ArrayList<>(n);
            for (int i = 0; i < n; i++) out.add(decodeFields(t, 2 + 16 * i));
            return out;
        } catch (NumberFormatException e) {
            return null;
        }
    }

    private static void appendFields(StringBuilder b, AudioDump.Playing p) {
        b.append(FS).append(p.threadType);
        b.append(FS).append(p.threadRate);
        b.append(FS).append(p.halFormat);
        b.append(FS).append(p.halMask);
        b.append(FS).append(p.devices);
        b.append(FS).append(p.pid);
        b.append(FS).append(p.uid);
        b.append(FS).append(p.session);
        b.append(FS).append(p.id);
        b.append(FS).append(p.port);
        b.append(FS).append(p.format);
        b.append(FS).append(p.mask);
        b.append(FS).append(p.rate);
        b.append(FS).append(p.usage);
        b.append(FS).append(p.muted ? "true" : "false");
        b.append(FS).append(p.dap ? "true" : "false");
    }

    /** Canonical P1 encoder used by tests/golden and as a production fallback helper. */
    static String toWire(AudioDump.Playing p) {
        if (p == null) return null;
        StringBuilder b = new StringBuilder("P1");
        appendFields(b, p);
        return b.toString();
    }

    /** Canonical PL1 encoder for tests/golden; null list/null element returns null. */
    static String listToWire(List<AudioDump.Playing> list) {
        if (list == null) return null;
        StringBuilder b = new StringBuilder("PL1").append(FS).append(list.size());
        for (AudioDump.Playing p : list) {
            if (p == null) return null;
            appendFields(b, p);
        }
        return b.toString();
    }
}
