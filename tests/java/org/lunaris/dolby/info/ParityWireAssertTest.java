package org.lunaris.dolby.info;

import java.util.ArrayList;
import java.util.List;
import java.util.Objects;

/** Pure-Java self-test of ParityWireAssert normalization helpers (no JNI required). */
public final class ParityWireAssertTest {
    private static int asserts = 0;

    private static void eq(Object exp, Object got) {
        if (!Objects.equals(exp, got)) {
            throw new AssertionError("exp=" + exp + " got=" + got);
        }
        asserts++;
    }

    private static void expectAssertion(Runnable r) {
        boolean threw = false;
        try {
            r.run();
        } catch (AssertionError e) {
            threw = true;
        }
        eq(true, threw);
    }

    public static void main(String[] args) {
        AudioDump.Playing p = new AudioDump.Playing();
        p.pid = 1234; p.uid = 10361; p.rate = 48000; p.mask = 3;
        AudioDump.Playing q = new AudioDump.Playing();
        q.pid = 4321; q.muted = true;

        eq(null, ParityWireAssert.playingToWire(null));
        eq(PlayingCodec.toWire(p), ParityWireAssert.playingToWire(p));
        eq("-", ParityWireAssert.mainOrDash(null));
        eq(PlayingCodec.toWire(p), ParityWireAssert.mainOrDash(p));
        eq(null, ParityWireAssert.fromMainOrDash("-"));
        eq(PlayingCodec.toWire(p), PlayingCodec.toWire(ParityWireAssert.fromMainOrDash(PlayingCodec.toWire(p))));

        eq(null, ParityWireAssert.listToPl1(null));
        List<AudioDump.Playing> list = new ArrayList<>();
        list.add(p);
        list.add(q);
        String pl1 = ParityWireAssert.listToPl1(list);
        eq(pl1, ParityWireAssert.listToPl1(ParityWireAssert.listFromPl1(pl1)));
        eq(null, ParityWireAssert.javaKey(null));
        eq(AudioDump.key(p), ParityWireAssert.javaKey(p));

        ParityWireAssert.assertMainOrParseMain("ok", ParityWireAssert.mainOrDash(p), p);
        ParityWireAssert.assertMainOrParseMain("ok-dash", "-", null);
        expectAssertion(() -> ParityWireAssert.assertMainOrParseMain("null-vs-dash", null, null));
        expectAssertion(() -> ParityWireAssert.assertMainOrParseMain("wrong", ParityWireAssert.mainOrDash(q), p));
        ParityWireAssert.assertKey("key-ok", AudioDump.key(p), p);
        expectAssertion(() -> ParityWireAssert.assertKey("key-bad", "wrong", p));

        ParityWireAssert.assertResolveV1("v1", new String[]{"AC3", "c2.x", "1"}, "AC3", "c2.x", true);
        expectAssertion(() -> ParityWireAssert.assertResolveV1("4slot-into-3", new String[]{"a", "b", "c", "d"}, "a", "b", false));
        expectAssertion(() -> ParityWireAssert.assertResolveV1("bool-token-mix", new String[]{"AC3", "c2.x", "true"}, "AC3", "c2.x", true));

        ParityWireAssert.assertResolveFullShape("full-ok", new String[]{"a", "b", "s", "false"});
        expectAssertion(() -> ParityWireAssert.assertResolveFullShape("full-badbool", new String[]{"a", "b", "s", "1"}));
        expectAssertion(() -> ParityWireAssert.assertResolveFullShape("full-3slot", new String[]{"a", "b", "s"}));

        eq("true", ParityWireAssert.normalizeBool("tf", "true", ParityWireAssert.BoolFormat.TRUE_FALSE));
        eq("0", ParityWireAssert.normalizeBool("10", "0", ParityWireAssert.BoolFormat.ONE_ZERO));
        expectAssertion(() -> ParityWireAssert.normalizeBool("strict", "true", ParityWireAssert.BoolFormat.ONE_ZERO));

        System.out.println("ParityWireAssertTest passed asserts=" + asserts);
    }
}
