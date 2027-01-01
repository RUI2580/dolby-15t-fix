package org.lunaris.dolby.info;

import java.io.IOException;
import java.util.ArrayList;
import java.util.List;
import java.util.function.LongSupplier;

/**
 * 每次主动轮询时，把系统里这份播放的证据 fresh 地凑齐（音轨、解码器名单、拆轨、文件），合成一个 Snapshot。
 * 不依赖安卓类：证据由 Backend 给，测试里换假的。
 *
 * - 播放特征（pid/uid/session/id/port/格式/声道/采样率/线程/设备）一变，文件读取位置历史等全部重来；
 *   跨播放绝不套用旧答案。
 * - 文件读取结果按 属主+描述符+inode+大小 缓存；读取失败、描述符消失/说不清、列表失败都清缓存，下次重试。
 * - ac4 探测最多 1.2 秒：一是去掉备着不解码的 AC4；二是带回解码核心报告的节目类型（IMS / 对象 / 普通声道），
 *   只在归因明确（这个进程唯一的厂商 AC4、别的进程没有、恰好一个在解码）时用它定 AC4 的子类型。
 *   原生压缩格式权威、拆轨证据已经选中别的解码器、或文件和拆轨都指认当前 AC4 时根本不问。
 *   缓存范围限本次播放 + 当前进程音频客户端实例签名 + 文件/拆轨特征，TTL 约 2 秒。
 * - 拆轨和文件先问；media.player 只在系统播放服务确实有活跃证据、又需要fallback时才问。
 * - 完整快照按完成时间最多缓存 250 毫秒，合并几乎同时的界面读取。
 */
public final class PlaybackReader {
    public interface Backend {
        String text(String cmd) throws IOException;
        /** 读这个文件条目的格式信息；读不到返回 null 或抛异常（下次重试）。 */
        AudioText.Source read(AudioFiles.Entry e) throws IOException;
    }

    public static final class Snapshot {
        public final AudioDump.Playing playing;      // 没有正在播的就是 null
        public final PlaybackFormat format;          // playing 为 null 时也是 null

        Snapshot(AudioDump.Playing p, PlaybackFormat f) {
            playing = p;
            format = f;
        }
    }

    /** 系统上真正用的那份（懒初始化，测试里不碰）。 */
    public static final PlaybackReader SYSTEM = new PlaybackReader(new Backend() {
        @Override public String text(String cmd) throws IOException {
            return InfoClient.ask(cmd).text;
        }

        @Override public AudioText.Source read(AudioFiles.Entry e) throws IOException {
            InfoClient.Answer a = InfoClient.ask("open " + e.pid + " " + e.fd + " " + e.inode);
            try {
                if (a.file == null) return null;
                return PlaybackSources.read(a.file, e.size);
            } finally {
                InfoClient.close(a.file);
            }
        }
    }, android.os.SystemClock::elapsedRealtime);

    private static final long SNAP_TTL = 250;
    private static final long PROBE_TTL = 2000;

    private final Backend io;
    private final LongSupplier clock;
    private final Ac4Probe probe = new Ac4Probe(PROBE_TTL);

    private String lastKey;
    private List<AudioFiles.Entry> filesBefore = new ArrayList<>();
    private String readKey;
    private AudioText.Source readSource;
    private Snapshot snap;
    private long snapAt;

    public PlaybackReader(Backend io, LongSupplier clock) {
        this.io = io;
        this.clock = clock;
    }

    /** 取一次当前播放的合成结果。只许在工作线程里调（有 socket/文件 IO）。 */
    public synchronized Snapshot sample() throws IOException {
        long now = clock.getAsLong();
        if (snap != null && now - snapAt <= SNAP_TTL) return snap;

        // 2H-7-11-4a：parseMain 一次 JNI 返回 P1，保留该原始 wire 供 :87 key 直接使用，
        // 避免 Playing→P1 往返。null/非法 wire 或对象重建失败时完整退回 Java 原路径。
        String flinger = io.text("flinger");
        String playingWire = AudioDumpNative.parseMain(flinger);
        AudioDump.Playing p = playingWire == null ? null : PlayingCodec.fromWire(playingWire);
        if (p == null) {
            p = AudioDump.main(AudioDump.parse(flinger));
            playingWire = null;
        }
        if (p == null) {
            reset();
            snap = new Snapshot(null, null);
            snapAt = clock.getAsLong();
            return snap;
        }
        String key = playingWire == null ? null : AudioDumpNative.key(playingWire);
        if (key == null) key = AudioDump.key(p);
        if (!key.equals(lastKey)) {
            reset();
            lastKey = key;
        }

        // 解码器名单 + 实例签名（拿不到就当没有，不影响其它证据）
        AudioDump.CodecClients clients = new AudioDump.CodecClients();
        try {
            String codecsText = io.text("codecs");
            String ccWire = AudioDumpNative.codecClients(codecsText, p.pid);
            AudioDump.CodecClients nativeClients = ccWire == null ? null : CodecClientsCodec.fromWire(ccWire);
            clients = nativeClients != null ? nativeClients : AudioDump.codecClients(codecsText, p.pid);
        } catch (IOException ignored) { }
        List<String> names = clients.names;

        // 拆轨记录和文件列表先问（各自独立降级）；helper 的 files 一次就列出应用+mediaserver+mediaextractor
        AudioDump.Extractors ex = null;
        String exWire = null;
        try {
            String exText = io.text("extractor");
            exWire = AudioDumpNative.extractors(exText);
            ex = exWire == null ? null : ExtractorsCodec.fromWire(exWire);
            if (ex == null) {
                ex = AudioDump.extractors(exText);
                exWire = null;
            }
        } catch (IOException ignored) { }
        List<AudioFiles.Entry> entries = null;
        boolean listingFailed = false;
        try {
            entries = AudioFiles.parse(io.text("files " + p.pid));
        } catch (IOException e) {
            listingFailed = true;
        }
        if (listingFailed) {                    // 列表都拿不到：位置历史和读缓存都不可信
            filesBefore = new ArrayList<>();
            readKey = null;
            readSource = null;
        }

        AudioText.Source mine = ex == null ? null : uniqueFromWireOrJava(exWire, ex, p.pid);
        boolean hasOwnTracks = ex != null && ex.active.containsKey(p.pid);
        boolean appFiles = false, sysFiles = false;
        if (entries != null) {
            for (AudioFiles.Entry e : entries) {
                if (e.pid == p.pid) appFiles = true;
                if (ex != null && ex.system > 0 && e.pid == ex.system) sysFiles = true;
            }
        }

        // 自己名下有活跃拆轨音轨（哪怕好几条说不清）就绝不去借系统播放服务的；
        // media.player 只在系统播放服务确实有活跃证据、又需要 fallback 时才问
        boolean exclusive = false;
        if (!hasOwnTracks) {
            boolean sysActive = false;
            if (ex != null) {
                if (exWire == null) {
                    sysActive = AudioDump.systemHasActive(ex);
                } else {
                    sysActive = AudioDumpNative.systemHasActive(exWire);
                    // false 可能是合法结果也可能是 JNI 降级：纯内存复核一次即可
                    if (!sysActive) sysActive = AudioDump.systemHasActive(ex);
                }
            }
            boolean systemEvidence = (sysActive || sysFiles) && ex != null;
            boolean needFallback = mine == null || !appFiles;
            if (systemEvidence && needFallback) {
                try {
                    String playerText = io.text("player");
                    exclusive = AudioDumpNative.playerExclusive(playerText, p.pid);
                    // boolean 无法用 null 表示调用失败：false 既可能是合法结果也可能是 JNI 降级，
                    // 因此统一用 Java 原函数复核（纯字符串判定，无额外 IO）；true 不必复核。
                    if (!exclusive) exclusive = AudioDump.playerExclusive(playerText, p.pid);
                } catch (IOException ignored) { }
            }
        }
        AudioText.Source extracted = mine;
        if (!hasOwnTracks && extracted == null && exclusive && ex != null) {
            extracted = uniqueFromWireOrJava(exWire, ex, ex.system);
        }

        // 文件证据：应用自己的优先，独占系统播放器时才借系统播放服务开的
        AudioText.Source local = null;
        AudioFiles.Entry picked = null;
        if (entries != null) {
            picked = AudioFiles.pick(entries, filesBefore, p.pid, !hasOwnTracks && exclusive && ex != null ? ex.system : -1);
            filesBefore = entries;
            if (picked == null) {               // 消失/说不清：缓存的读取结果对不上号了
                readKey = null;
                readSource = null;
            } else {
                String rk = picked.pid + "/" + picked.fd + "/" + picked.inode + "/" + picked.size;
                if (rk.equals(readKey)) {
                    local = readSource;
                } else {
                    AudioText.Source r = null;
                    boolean failed = false;
                    try {
                        r = io.read(picked);
                    } catch (IOException e) {
                        failed = true;
                    }
                    if (r != null) {            // 只缓存成功的；失败下次重试
                        local = r;
                        readKey = rk;
                        readSource = r;
                    } else {
                        failed = true;
                    }
                    if (failed) {               // 读失败：描述符可能换过，位置历史和缓存都作废
                        filesBefore = new ArrayList<>();
                        readKey = null;
                        readSource = null;
                    }
                }
            }
        }

        // ac4 探测：只作消极证据，而且只对厂商那颗受探测的解码器有意义
        boolean hadVendorAc4 = false;
        for (String n : names) if (Ac4ProbeNative.probedCodec(n)) { hadVendorAc4 = true; break; }
        boolean authoritative = AudioNames.compressed(p.format) != null;
        boolean decided = false;
        if (extracted != null && extracted.kind != null && !extracted.kind.startsWith("AC4")) {
            for (String n : names) {
                String k = AudioNamesNative.codecKind(n);
                if (k != null && AudioFormatNative.compat(k, extracted.kind)) { decided = true; break; }
            }
        }
        // 文件和拆轨都指认当前 AC4、子类型不打架、采样率也不矛盾：corroborated，不问
        boolean rateClash = local != null && extracted != null
                && local.rate > 0 && extracted.rate > 0 && local.rate != extracted.rate;
        boolean corroborated = local != null && local.kind != null && local.kind.startsWith("AC4")
                && extracted != null && extracted.kind != null && extracted.kind.startsWith("AC4")
                && AudioFormatNative.compat(extracted.kind, local.kind) && !rateClash;
        // 任何一种 bypass（权威、拆轨已定、文件拆轨互证、没有可探测的厂商 AC4）都把缓存清掉：
        // 中间插过一段不需要探测的播放之后，回来必须重问
        if (authoritative || decided || corroborated || !hadVendorAc4) probe.reset();
        boolean idle = false;
        boolean probed = false;
        if (hadVendorAc4 && !authoritative && !decided && !corroborated) {
            String probeKey = key + "|" + clients.signature + "|" + (picked == null ? "-" : picked.inode + "/" + picked.size)
                    + "|" + (extracted == null ? "-" : extracted.kind);
            names = probe.filter(names, probeKey, now, () -> io.text("ac4"));
            probed = true;
            idle = true;
            for (String n : names) if (Ac4ProbeNative.probedCodec(n)) { idle = false; break; }
        }

        // 厂商那颗确定没解码、而且名单里再没有任何 AC4 候选时，
        // AC4 的拆轨/文件证据才是开着没用的残留；还有别的 AC4 候选在就绝不能动它们
        if (idle) {
            boolean anyAc4 = false;
            for (String n : names) {
                String k = AudioNamesNative.codecKind(n);
                if (k != null && k.startsWith("AC4")) { anyAc4 = true; break; }
            }
            if (!anyAc4) {
                if (extracted != null && extracted.kind != null && extracted.kind.startsWith("AC4")) extracted = null;
                if (local != null && local.kind != null && local.kind.startsWith("AC4")) local = null;
            }
        }

        // 2H-7-10c-5b：resolve 走 Native（Source 以 D' 编码串过 JNI，结果 String[4] 经
        // SourceCodec/fromNative 重建）；JNI 极端异常（env null / panic）返回 null 数组时
        // 退回原 Java 实现防崩（正常路径永不触发）。
        PlaybackFormat fmt = SourceCodec.fromNative(AudioFormatNative.resolveFull(p.format,
                names.toArray(new String[0]), SourceCodec.encode(local), SourceCodec.encode(extracted)));
        if (fmt == null) {
            fmt = PlaybackFormat.resolve(p.format, names, local, extracted);
        }

        // 解码器自己的证据（Amazon 的加密在线流那种什么头都读不到的也有）。前提：归因的就是厂商那颗、
        // 别的进程没有厂商 AC4、这次真的问过探测。
        // - 核心报告了节目类型（恰好一个在解码）：按它定 AC4 IMS / AC4 A-JOC / 普通 AC4，是直接证据；
        // - 旧的解码库不报类型：通用 AC4 + 没读过当前流的头 + “恰好一个在忙、第一帧没对象”才推断 IMS，并打上推断标记。
        if (fmt.kind != null && fmt.kind.startsWith("AC4")
                && fmt.decoder != null && Ac4ProbeNative.probedCodec(fmt.decoder)
                && clients.foreignVendorAc4 == 0 && probed) {
            String byCore = AudioDump.ac4DecoderKind(probe.answer());
            if (byCore != null) {
                fmt = PlaybackFormat.byDecoder(fmt, byCore);
            } else if ("AC4".equals(fmt.kind) && (fmt.source == null || !fmt.source.header)
                    && AudioDump.ac4SoleNoObjects(probe.answer())) {
                fmt = PlaybackFormat.asInferredIms(fmt);
            }
        }
        snap = new Snapshot(p, fmt);
        snapAt = clock.getAsLong();             // 按完成时间算，慢 IO 之后也能合并接下来的重复读
        return snap;
    }

    /** 清掉全部记忆（不做 IO）：停播、息屏、安静到期时调，免得暂停中的监听者复用旧文件/探测结论。 */
    public synchronized void invalidate() {
        reset();
    }

    private void reset() {
        lastKey = null;
        filesBefore = new ArrayList<>();
        readKey = null;
        readSource = null;
        probe.reset();
        snap = null;
        snapAt = 0;
    }

    /** 4b：优先直接用 4a/4b 已 decode 过的 EX1 wire 取唯一拆轨；失败/降级时用 Java 原实现。 */
    private static AudioText.Source uniqueFromWireOrJava(
            String exWire, AudioDump.Extractors ex, int owner) {
        if (exWire == null) return AudioDump.uniqueExtractor(ex, owner);
        String srcWire = AudioDumpNative.uniqueExtractor(exWire, owner);
        return srcWire == null ? AudioDump.uniqueExtractor(ex, owner) : SourceCodec.decode(srcWire);
    }
}
