package org.lunaris.dolby.info;

import android.media.MediaDataSource;
import android.media.MediaExtractor;
import android.media.MediaFormat;
import android.media.MediaMetadataRetriever;
import android.system.Os;
import android.util.Log;
import java.io.FileDescriptor;
import java.io.IOException;

/**
 * 打开播放应用开着的音频文件，读它本身的格式。只含安卓相关的 IO，判断逻辑都在纯 java 类里。
 *
 * 安全规则：
 * - MediaExtractor 枚举失败/中途出错，或音轨不是恰好一条，就当读不到（返回 null）：
 *   绝不拿第一条/整个文件的码率凑数，也不拿半截枚举结果；
 * - 有视频轨的文件不做整个文件（MediaMetadataRetriever/大小推算）的推断；
 *   MediaMetadataRetriever 只在恰好枚举出一条音轨、且没有视频之后才用；
 * - AC4/E-AC3 的子类型只从结构上有界的 stsd 配置（dac4/dec3）读，不信文件名、不信 PCM 声道布局。
 */
public final class PlaybackSources {
    private static final String TAG = "DolbyPlaybackSources";

    private PlaybackSources() { }

    private static MediaDataSource data(FileDescriptor fd, long size) {
        return new MediaDataSource() {
            @Override public int readAt(long pos, byte[] buf, int off, int len) throws IOException {
                if (len == 0) return 0;
                try {
                    int n = Os.pread(fd, buf, off, len, pos);
                    return n <= 0 ? -1 : n;
                } catch (android.system.ErrnoException e) {
                    throw new IOException(e);
                }
            }
            @Override public long getSize() { return size; }
            @Override public void close() { }
        };
    }

    /** 读一个打开的音频文件；枚举失败、音轨数不是恰好一条、说不清在放哪条，都返回 null。 */
    public static AudioText.Source read(FileDescriptor fd, long size) {
        boolean video = false;
        int audioTracks = 0;
        MediaFormat af = null;
        MediaExtractor x = new MediaExtractor();
        try {
            x.setDataSource(data(fd, size));
            int n = x.getTrackCount();
            for (int i = 0; i < n; i++) {
                MediaFormat f = x.getTrackFormat(i);
                String mime = f.getString(MediaFormat.KEY_MIME);
                if (mime == null) continue;
                if (mime.startsWith("video/")) video = true;
                else if (mime.startsWith("audio/")) { audioTracks++; af = f; }
            }
        } catch (Exception e) {
            Log.d(TAG, "extractor: " + e);
            return null;                                    // 枚举不可信：未知，绝不拿半截结果
        } finally {
            x.release();
        }
        if (audioTracks != 1 || af == null) return null;

        AudioText.Source s = new AudioText.Source();
        s.header = true;                                // 凡是读出来的都看过文件头
        s.kind = AudioNames.mimeKind(af.getString(MediaFormat.KEY_MIME));
        s.channels = af.getInteger(MediaFormat.KEY_CHANNEL_COUNT, 0);
        s.rate = af.getInteger(MediaFormat.KEY_SAMPLE_RATE, 0);
        s.bits = af.getInteger("bits-per-sample", 0);
        if (s.bits <= 0) s.bits = pcmBits(af.getInteger(MediaFormat.KEY_PCM_ENCODING, 0));
        s.bitrate = af.getInteger(MediaFormat.KEY_BIT_RATE, 0);
        long us = af.getLong(MediaFormat.KEY_DURATION, 0);

        // AC4/E-AC3 的子类型只从 stsd 里有界的配置盒子读
        if ("AC4".equals(s.kind) || "E-AC3".equals(s.kind)) {
            try {
                Ac4Dsi.In in = (pos, buf, off, len) -> {
                    try {
                        return Os.pread(fd, buf, off, len, pos);
                    } catch (android.system.ErrnoException e) {
                        throw new IOException(e);
                    }
                };
                if ("AC4".equals(s.kind)) {
                    byte[] d = Ac4Dsi.find(in, size, "ac-4", "dac4");
                    if (d != null) {
                        Ac4Dsi.Info i = Ac4Dsi.parse(d);
                        if (i.ims) s.kind = "AC4 IMS";
                        else if (i.ajoc) { s.kind = "AC4 A-JOC"; s.objects = i.objects; }
                    }
                } else {
                    byte[] d = Ac4Dsi.find(in, size, "ec-3", "dec3");
                    if (d != null && Ac4Dsi.dec3Joc(d)) s.kind = "E-AC3 JOC";
                }
            } catch (Exception e) {
                Log.d(TAG, "dac4/dec3: " + e);
            }
        }

        if (!video) {
            MediaMetadataRetriever r = new MediaMetadataRetriever();
            try {
                r.setDataSource(data(fd, size));
                if (s.bits <= 0) s.bits = num(r.extractMetadata(MediaMetadataRetriever.METADATA_KEY_BITS_PER_SAMPLE));
                if (s.rate <= 0) s.rate = num(r.extractMetadata(MediaMetadataRetriever.METADATA_KEY_SAMPLERATE));
                if (s.bitrate <= 0) s.bitrate = num(r.extractMetadata(MediaMetadataRetriever.METADATA_KEY_BITRATE));
                if (us <= 0) us = num(r.extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION)) * 1000L;
                String cm = AudioNames.mimeKind(r.extractMetadata(MediaMetadataRetriever.METADATA_KEY_MIMETYPE));
                if (s.kind == null) s.kind = cm;
                else if ("PCM".equals(s.kind) && "FLAC".equals(cm)) s.kind = "FLAC";   // MediaExtractor 把 FLAC 解成 PCM 递进来，MMR 还认得原格式
            } catch (Exception e) {
                Log.d(TAG, "retriever: " + e);
            } finally {
                try { r.release(); } catch (Exception ignored) { }
            }
            if (s.bitrate <= 0 && us > 0 && size > 0) {
                s.bitrate = size * 8000000L / us;
                s.average = true;
            }
        }
        return s.kind == null && s.bitrate <= 0 ? null : s;
    }

    private static int pcmBits(int encoding) {
        switch (encoding) {
            case 2: return 16;
            case 3: return 8;
            case 4: case 22: return 32;
            case 21: return 24;
            default: return 0;
        }
    }

    private static int num(String v) {
        try { return v == null ? 0 : Integer.parseInt(v.trim()); } catch (NumberFormatException e) { return 0; }
    }
}
