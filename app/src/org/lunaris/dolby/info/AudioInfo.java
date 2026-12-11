package org.lunaris.dolby.info;

import android.Manifest;
import android.app.Activity;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.ContextWrapper;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.SharedPreferences;
import android.content.pm.PackageManager;
import android.graphics.drawable.Icon;
import android.media.AudioAttributes;
import android.media.AudioDeviceInfo;
import android.media.AudioManager;
import android.media.AudioPlaybackConfiguration;
import android.os.Handler;
import android.os.HandlerThread;
import android.os.PowerManager;
import android.os.SystemClock;
import android.provider.Settings;
import android.util.Log;
import java.io.IOException;
import java.util.List;
import org.lunaris.dolby.R;
import org.lunaris.dolby.service.DolbyEffectService;
import org.lunaris.dolby.service.DolbyStateStore;
import org.lunaris.dolby.ui.DolbyActivity;

/** 播放时在通知栏显示当前音频信息。只在开关打开、有声音在放、屏幕亮着时才去查。 */
public final class AudioInfo {
    private static final String TAG = "DolbyAudioInfo";
    private static final String PREF = "audio_info_notification";
    private static final String PREF_ASKED = "audio_info_asked";
    private static final String PREF_QUIET = "audio_info_keepalive_hidden";
    private static final String CHANNEL = "dolby_audio_info";
    private static final int ID = 3702;
    private static final long TICK = 2000;          // 亮屏播放时多久看一次
    private static final long TIMEOUT = 25000;      // 本程序意外退出时，通知多久后自己消失
    private static final long QUIET = 2500;         // 停止多久后收起通知，避免切歌时闪

    private static volatile AudioInfo running;

    public static boolean isEnabled(Context c) {
        return prefs(c).getBoolean(PREF, false);
    }

    private static SharedPreferences prefs(Context c) {
        return DolbyStateStore.INSTANCE.preferences(c);
    }

    /** 开关被点了一下。 */
    public static void setEnabled(Context c, boolean on) {
        prefs(c).edit().putBoolean(PREF, on).apply();
        if (on && !canNotify(c)) requestPermission(c);
        if (on) start(c);
        else stop();
        // 让后台服务按新的开关决定要不要留在前台
        DolbyEffectService.Companion.ensureRunning(c.getApplicationContext(), "audio-info", false);
    }

    public static boolean canNotify(Context c) {
        return c.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED
                && c.getSystemService(NotificationManager.class).areNotificationsEnabled();
    }

    /** 第一次弹系统的询问框；已经问过还没允许，就打开系统的通知设置。 */
    private static void requestPermission(Context c) {
        Context a = c;
        while (!(a instanceof Activity) && a instanceof ContextWrapper) a = ((ContextWrapper) a).getBaseContext();
        try {
            if (a instanceof Activity && !prefs(c).getBoolean(PREF_ASKED, false)) {
                prefs(c).edit().putBoolean(PREF_ASKED, true).apply();
                ((Activity) a).requestPermissions(new String[]{Manifest.permission.POST_NOTIFICATIONS}, ID);
            } else {
                c.startActivity(new Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS)
                        .putExtra(Settings.EXTRA_APP_PACKAGE, c.getPackageName()).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
            }
        } catch (RuntimeException e) {
            Log.w(TAG, "request permission", e);
        }
    }

    /** 后台服务启动时调用。 */
    public static void start(Context c) {
        if (!isEnabled(c)) return;
        synchronized (AudioInfo.class) {
            if (running != null) return;
            AudioInfo a = new AudioInfo(c.getApplicationContext());
            try {
                a.open();
                running = a;
            } catch (RuntimeException e) {
                // 这个功能出错不能连累杜比后台服务
                Log.e(TAG, "start", e);
            }
        }
    }

    public static void stop() {
        synchronized (AudioInfo.class) {
            if (running != null) running.close();
            running = null;
        }
    }

    /** 从系统的通知询问框或设置回来时调用。 */
    public static void resumed() {
        AudioInfo a;
        synchronized (AudioInfo.class) {
            a = running;
        }
        if (a != null) a.h.post(() -> {
            if (!a.closed) {
                a.hideKeepAlive();
                a.kick(300);
            }
        });
    }

    /** 杜比关着但本功能开着时，后台服务也要留在前台。 */
    public static boolean keep(Context c, boolean dolbyOn) {
        return dolbyOn || isEnabled(c);
    }

    private final Context ctx;
    private final AudioManager audio;
    private final NotificationManager nm;
    private final PowerManager power;
    private final HandlerThread thread = new HandlerThread("dolby-audio-info");
    private Handler h;
    private volatile boolean closed;
    private boolean playing, shown;
    private long quietSince;
    private String lastText;
    private long btAt, btDevice, shownAt, failures, quietTries;
    private long nextTickAt = -1;       // 已经排上的 tick 什么时候到点；-1 没有；只在 handler 线程读写
    private String bt;
    private int lastUid = -1;           // 应用名字只记最近一个 uid
    private String lastApp;
    private final PlaybackReader reader = PlaybackReader.SYSTEM;

    private AudioInfo(Context c) {
        ctx = c;
        audio = c.getSystemService(AudioManager.class);
        nm = c.getSystemService(NotificationManager.class);
        power = c.getSystemService(PowerManager.class);
    }

    private final AudioManager.AudioPlaybackCallback playback = new AudioManager.AudioPlaybackCallback() {
        @Override public void onPlaybackConfigChanged(List<AudioPlaybackConfiguration> configs) {
            update(configs);
        }
    };

    private final BroadcastReceiver screen = new BroadcastReceiver() {
        @Override public void onReceive(Context c, Intent i) { kick(0); }
    };

    private final Runnable tick = this::run;

    private void open() {
        NotificationChannel ch = new NotificationChannel(CHANNEL, zh() ? "当前音频信息" : "Current audio info", NotificationManager.IMPORTANCE_LOW);
        ch.setShowBadge(false);
        ch.setSound(null, null);
        ch.enableVibration(false);
        ch.setLockscreenVisibility(Notification.VISIBILITY_PUBLIC);
        nm.createNotificationChannel(ch);
        thread.start();
        h = new Handler(thread.getLooper());
        audio.registerAudioPlaybackCallback(playback, h);
        ctx.registerReceiver(screen, new IntentFilter(Intent.ACTION_SCREEN_ON), null, h, Context.RECEIVER_NOT_EXPORTED);
        h.post(() -> update(audio.getActivePlaybackConfigurations()));
        Log.d(TAG, "started");
    }

    private void close() {
        closed = true;
        audio.unregisterAudioPlaybackCallback(playback);
        try { ctx.unregisterReceiver(screen); } catch (RuntimeException ignored) { }
        h.removeCallbacksAndMessages(null);     // nextTickAt 只归 handler 线程管，这里不碰
        h.post(() -> { nm.cancel(ID); thread.quitSafely(); });
        Log.d(TAG, "stopped");
    }

    private void update(List<AudioPlaybackConfiguration> configs) {
        boolean now = false;
        for (AudioPlaybackConfiguration c : configs) {
            int u = c.getAudioAttributes().getUsage();
            if (u == AudioAttributes.USAGE_MEDIA || u == AudioAttributes.USAGE_GAME || u == AudioAttributes.USAGE_UNKNOWN) now = true;
        }
        if (now) {
            quietSince = 0;
            playing = true;
            kick(300);
        } else if (playing) {
            if (quietSince == 0) quietSince = SystemClock.elapsedRealtime();
            // 安静计时只排剩下的宽限，别把已经排上的更早 tick 推后
            kick(Math.max(0, QUIET - (SystemClock.elapsedRealtime() - quietSince)));
        }
    }

    /** 排下一次查看：已经有更早的排上了就不动（反复的回调不能把 tick 一直往后推）。只在 handler 线程改。 */
    private void kick(long delay) {
        if (closed || h == null) return;
        long want = SystemClock.uptimeMillis() + delay;
        if (nextTickAt >= 0 && nextTickAt <= want) return;
        h.removeCallbacks(tick);
        h.postAtTime(tick, want);
        nextTickAt = want;
    }

    private void run() {
        nextTickAt = -1;
        if (closed) return;
        if (quietSince != 0) {
            if (SystemClock.elapsedRealtime() - quietSince >= QUIET - 50) {
                playing = false;
                hide();
                reader.invalidate();      // 暂停期间攒下的文件/探测记忆作废，恢复时重新看
                return;
            }
            kick(Math.max(0, QUIET - (SystemClock.elapsedRealtime() - quietSince)));
            return;
        }
        if (!playing) return;
        // 灭屏时不查、也不定时唤醒；亮屏的广播会再叫一次
        if (!power.isInteractive()) { hide(); reader.invalidate(); return; }
        try {
            refresh();
        } catch (Throwable e) {
            Log.w(TAG, "refresh: " + e);
            problem();
        }
        kick(TICK);
    }

    private void hide() {
        if (shown) nm.cancel(ID);
        shown = false;
        lastText = null;
    }

    private void refresh() throws Exception {
        if (!canNotify(ctx)) return;
        PlaybackReader.Snapshot snap = reader.sample();
        AudioDump.Playing p = snap.playing;
        if (p == null || snap.format == null) { hide(); return; }
        long now = SystemClock.elapsedRealtime();
        if (!AudioNames.bluetooth(p.devices)) bt = null;
        else if (btDevice != p.devices || now - btAt > 60000) {
            bt = AudioDump.bluetooth(InfoClient.ask("bluetooth").text);
            btAt = now;
        }
        btDevice = p.devices;
        boolean dolby = DolbyStateStore.INSTANCE.isEnabled(ctx);
        show(AudioText.of(p, snap.format, device(p.devices), bt, spat(), dolby, app(p.uid),
                dolby ? profileName(DolbyStateStore.INSTANCE.currentProfile(ctx)) : null));
        failures = 0;
        hideKeepAlive();
    }

    /** 音效场景编号对应的名字（和主页轮播用的同一组文字，跟着系统语言）；找不到返回 null。 */
    private String profileName(int profile) {
        try {
            android.content.res.Resources r = ctx.getResources();
            String pkg = ctx.getPackageName();
            String[] names = r.getStringArray(r.getIdentifier("dolby_profile_entries", "array", pkg));
            String[] values = r.getStringArray(r.getIdentifier("dolby_profile_values", "array", pkg));
            for (int i = 0; i < values.length && i < names.length; i++) {
                if (Integer.parseInt(values[i].trim()) == profile) return names[i];
            }
        } catch (Throwable ignored) {
        }
        return null;
    }

    private String device(long d) {
        Object[] known = AudioNames.device(d);
        if (known == null) {
            // 同时往几个设备出声
            StringBuilder b = new StringBuilder();
            for (long bit = 1; bit <= 0x8000000L; bit <<= 1) {
                if ((d & bit) == 0 || AudioNames.device(bit) == null) continue;
                if (b.length() > 0) b.append(" + ");
                b.append(device(bit));
            }
            return b.length() > 0 ? b.toString() : "未知设备";
        }
        int type = (Integer) known[0];
        if (type == AudioDeviceInfo.TYPE_BUILTIN_SPEAKER || type == AudioDeviceInfo.TYPE_BUILTIN_EARPIECE) return (String) known[1];
        for (AudioDeviceInfo i : audio.getDevices(AudioManager.GET_DEVICES_OUTPUTS)) {
            if (i.getType() != type) continue;
            CharSequence n = i.getProductName();
            if (n != null && n.length() > 0 && !n.toString().equals(android.os.Build.MODEL)) return n.toString();
        }
        return (String) known[1];
    }

    private String app(int uid) {
        if (uid == lastUid) return lastApp;
        PackageManager pm = ctx.getPackageManager();
        String[] names = pm.getPackagesForUid(uid);
        if (names == null || names.length == 0) return null;
        try {
            String label = pm.getApplicationLabel(pm.getApplicationInfo(names[0], 0)).toString();
            lastUid = uid;
            lastApp = label;
            return label;
        } catch (PackageManager.NameNotFoundException e) {
            return null;
        }
    }

    private static String spat() {
        try {
            return (String) Class.forName("android.os.SystemProperties").getMethod("get", String.class).invoke(null, "debug.mio.dolby.spat");
        } catch (ReflectiveOperationException e) {
            return "";
        }
    }

    /** 打开通知权限后，原来看不见的“杜比后台服务”通知会冒出来，请小程序把它关掉。只做一次。 */
    private void hideKeepAlive() {
        if (quietTries >= 3 || !canNotify(ctx) || prefs(ctx).getBoolean(PREF_QUIET, false)) return;
        quietTries++;
        try {
            if (InfoClient.ask("quiet").text.startsWith("ok")) prefs(ctx).edit().putBoolean(PREF_QUIET, true).apply();
        } catch (IOException e) {
            Log.w(TAG, "quiet: " + e);
        }
    }

    private void problem() {
        if (++failures < 2) return;      // 偶尔一次不算
        AudioText t = new AudioText();
        t.title = "读不到当前音频信息";
        t.summary = "模块的后台小程序没有回应";
        t.lines.add("请在 KernelSU 里点这个模块的“操作”，看“音频信息”一行。");
        show(t);
    }

    private void show(AudioText t) {
        long now = SystemClock.elapsedRealtime();
        String all = t.title + "\n" + t.summary + "\n" + String.join("\n", t.lines);
        // 内容没变也要隔一会儿再发一次，好把“自动消失”的时间往后推
        if (shown && all.equals(lastText) && now - shownAt < TIMEOUT / 2) return;
        lastText = all;
        PendingIntent pi = PendingIntent.getActivity(ctx, ID, new Intent(ctx, DolbyActivity.class)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_SINGLE_TOP | Intent.FLAG_ACTIVITY_CLEAR_TOP), PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
        nm.notify(ID, new Notification.Builder(ctx, CHANNEL)
                .setSmallIcon(Icon.createWithResource(ctx, R.drawable.ic_dolby_qs))
                .setContentTitle(t.title)
                .setContentText(t.summary)
                .setStyle(new Notification.BigTextStyle().bigText(String.join("\n", t.lines)))
                .setContentIntent(pi)
                .setOngoing(true)
                .setOnlyAlertOnce(true)
                .setShowWhen(false)
                .setCategory(Notification.CATEGORY_STATUS)
                .setVisibility(Notification.VISIBILITY_PUBLIC)
                .setTimeoutAfter(TIMEOUT)
                .build());
        shown = true;
        shownAt = now;
    }

    public static boolean zh() {
        return "zh".equals(java.util.Locale.getDefault().getLanguage());
    }
}
