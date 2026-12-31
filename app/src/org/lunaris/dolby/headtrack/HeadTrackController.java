package org.lunaris.dolby.headtrack;

import android.app.Activity;
import android.app.Application;
import android.content.Context;
import android.content.SharedPreferences;
import android.hardware.Sensor;
import android.hardware.SensorEvent;
import android.hardware.SensorEventListener;
import android.hardware.SensorManager;
import android.media.AudioManager;
import android.media.Spatializer;
import android.net.LocalSocket;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;
import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.util.List;
import java.util.Locale;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import org.lunaris.dolby.info.AudioDump;
import org.lunaris.dolby.info.InfoClient;
import org.lunaris.dolby.info.PlaybackReader;
import org.lunaris.dolby.service.DolbyStateStore;

/**
 * 头部追踪全局控制器：
 * - 负责监听系统空间音频与头部追踪开关状态，驱动 Dock 第 4 项的显示/隐藏
 * - 仅在头部追踪页前台可见时才打开 Sensor.TYPE_HEAD_TRACKER(37) 与声道轮询，平时零耗电
 */
public final class HeadTrackController {
    private static final String TAG = "DolbyHeadTrack";
    public static final String PREF_ALWAYS_SHOW = "head_track_always_show";
    private static final String PREF_CAL_PREFIX = "head_track_cal_";
    private static final int TYPE_HEAD_TRACKER = 37;

    public interface UiObserver {
        void onDockVisibilityChanged(boolean visible);
        void onStatusChanged();
        void onPoseChanged(float w, float x, float y, float z, float yawDeg, float pitchDeg, float rollDeg);
    }

    /** 主动姿势校准监听器：接收未经校准的相对姿态 qRel，避免二次校准叠加。 */
    public interface RawPoseListener {
        void onRawRelativePose(float w, float x, float y, float z, long uptimeMs);
    }

    private static volatile HeadTrackController instance;

    public static HeadTrackController get(Context context) {
        if (instance == null) {
            synchronized (HeadTrackController.class) {
                if (instance == null) {
                    instance = new HeadTrackController(context.getApplicationContext());
                }
            }
        }
        return instance;
    }

    private final Context ctx;
    private final Handler main = new Handler(Looper.getMainLooper());
    private final ExecutorService bg = Executors.newSingleThreadExecutor(r -> {
        Thread t = new Thread(r, "dolby-headtrack");
        t.setDaemon(true);
        return t;
    });
    private final ExecutorService poseExec = Executors.newSingleThreadExecutor(r -> {
        Thread t = new Thread(r, "dolby-headpose");
        t.setDaemon(true);
        return t;
    });
    private final ExecutorService bridgeExec = Executors.newSingleThreadExecutor(r -> {
        Thread t = new Thread(r, "dolby-spatial-bridge");
        t.setDaemon(true);
        return t;
    });
    private final ExecutorService bridgeCmdExec = Executors.newSingleThreadExecutor(r -> {
        Thread t = new Thread(r, "dolby-spatial-cmd");
        t.setDaemon(true);
        return t;
    });
    private final SensorManager sm;
    private final AudioManager am;
    private final Spatializer spatializer;

    // 公开状态（主线程读取）
    private volatile boolean alwaysShow;
    private volatile boolean systemHeadTrackEnabled;
    private volatile boolean sensorStreaming;
    private volatile String sensorName = "";
    private volatile SpatialStatus spatialStatus = new SpatialStatus();
    private volatile long activeChannelMask = 0L;
    private volatile String activeCodec = null;
    private volatile boolean activeSpatialThread = false;
    private volatile boolean activityResumed = true;
    private volatile boolean screenVisible = false;
    private volatile boolean livePaused = false;

    // 实时四元数状态
    private final float[] qRaw = new float[] { 1f, 0f, 0f, 0f };
    private final float[] qRef = new float[] { 1f, 0f, 0f, 0f };
    private final float[] qRel = new float[] { 1f, 0f, 0f, 0f };
    private final float[] qSmooth = new float[] { 1f, 0f, 0f, 0f };
    private final float[] qStillAnchor = new float[] { 1f, 0f, 0f, 0f };
    private final float[] qRecenterTarget = new float[] { 1f, 0f, 0f, 0f };
    private final float[] eulerDeg = new float[3];
    private boolean hasRef = false;
    private boolean hasSample = false;
    private long stillSinceMs = 0L;
    private boolean autoRecentering = false;
    private long lastAutoRecenterMs = 0L;
    private String lastSystemRecenterEvent = "";

    private Sensor activeSensor;
    private boolean sensorRegistered = false;
    private volatile boolean poseLoopRunning = false;
    private volatile boolean bridgeLoopRunning = false;   // 只由主线程改：当前是否想要一条桥
    private volatile int bridgeGen = 0;                   // 会话编号：旧会话收尾时不会误清新会话的状态
    private volatile boolean bridgeConnected = false;
    private final Object bridgeIoLock = new Object();
    private LocalSocket bridgeSock;
    private OutputStream bridgeOut;
    private long lastSimPushMs = 0L;
    private final float[] simConjQ = new float[4];
    private final float[] simVec3 = new float[3];
    // 当前希望耳机保持的声场姿态（stageToHead）。null = 不改动系统声场。桥重连后自动重发。
    private float[] heldPose = null;
    private boolean trailingPushPosted = false;
    private final Runnable trailingPush = () -> {
        trailingPushPosted = false;
        sendHeldPose();
    };
    private boolean polling = false;
    private boolean lastDockVisible = false;
    private UiObserver observer;
    private volatile RawPoseListener rawPoseListener;
    private volatile AxisCalibration.Result activeCalibration;
    private String loadedCalKey = null;

    private volatile int pollGen = 0;      // 会话编号：离开/暂停后，旧一轮的结果直接丢

    private final Runnable pollTask = new Runnable() {
        @Override public void run() {
            if (!polling) return;
            refreshAudioAndSpatialAsync();   // 做完了它自己排下一次，单线程上不会堆
        }
    };

    private final SensorEventListener sensorListener = new SensorEventListener() {
        @Override
        public void onSensorChanged(SensorEvent event) {
            if (event == null || event.values == null || event.values.length < 3) return;
            applyHeadTrackerSample(event.values[0], event.values[1], event.values[2], 0.36f);
        }

        @Override
        public void onAccuracyChanged(Sensor sensor, int accuracy) {}
    };

    private final SensorManager.DynamicSensorCallback dynamicCb = new SensorManager.DynamicSensorCallback() {
        @Override
        public void onDynamicSensorConnected(Sensor sensor) {
            if (sensor != null && sensor.getType() == TYPE_HEAD_TRACKER) {
                main.post(() -> {
                    updateSensorName(sensor.getName() != null ? sensor.getName() : "");
                    refreshSpatialStatusAsync();
                    updateLiveSession();
                });
            }
        }

        @Override
        public void onDynamicSensorDisconnected(Sensor sensor) {
            if (sensor != null && sensor.getType() == TYPE_HEAD_TRACKER) {
                main.post(() -> {
                    stopSensor();
                    updateSensorName("");
                    refreshSpatialStatusAsync();
                });
            }
        }
    };

    private HeadTrackController(Context appCtx) {
        this.ctx = appCtx;
        this.sm = appCtx.getSystemService(SensorManager.class);
        this.am = appCtx.getSystemService(AudioManager.class);
        this.spatializer = am != null ? am.getSpatializer() : null;
        this.alwaysShow = prefs().getBoolean(PREF_ALWAYS_SHOW, false);

        registerLifecycle();
        registerSystemCallbacks();
        loadCalibrationForCurrentSensor();
        refreshSpatialStatusAsync();
    }

    private SharedPreferences prefs() {
        return DolbyStateStore.INSTANCE.preferences(ctx);
    }

    private void registerLifecycle() {
        if (!(ctx instanceof Application)) return;
        ((Application) ctx).registerActivityLifecycleCallbacks(new Application.ActivityLifecycleCallbacks() {
            @Override public void onActivityResumed(Activity a) {
                activityResumed = true;
                refreshSpatialStatusAsync();
                updateLiveSession();
            }
            @Override public void onActivityPaused(Activity a) {
                activityResumed = false;
                updateLiveSession();
            }
            @Override public void onActivityCreated(Activity a, Bundle b) {}
            @Override public void onActivityStarted(Activity a) {}
            @Override public void onActivityStopped(Activity a) {}
            @Override public void onActivitySaveInstanceState(Activity a, Bundle b) {}
            @Override public void onActivityDestroyed(Activity a) {}
        });
    }

    private void registerSystemCallbacks() {
        if (sm != null) {
            try {
                sm.registerDynamicSensorCallback(dynamicCb, main);
                Sensor s = findHeadTrackerSensor();
                if (s != null && s.getName() != null) sensorName = s.getName();
            } catch (Throwable t) {
                Log.w(TAG, "dynamic sensor cb", t);
            }
        }
        if (spatializer != null) {
            try {
                spatializer.addOnSpatializerStateChangedListener(main::post, new Spatializer.OnSpatializerStateChangedListener() {
                    @Override public void onSpatializerEnabledChanged(Spatializer spat, boolean isEnabled) {
                        refreshSpatialStatusAsync();
                    }
                    @Override public void onSpatializerAvailableChanged(Spatializer spat, boolean isAvailable) {
                        refreshSpatialStatusAsync();
                    }
                });
                spatializer.addOnHeadTrackerAvailableListener(main::post, (spat, available) -> refreshSpatialStatusAsync());
            } catch (Throwable t) {
                Log.w(TAG, "spatializer listener", t);
            }
        }
    }

    public void setObserver(UiObserver obs) {
        this.observer = obs;
    }

    public void setRawPoseListener(RawPoseListener listener) {
        this.rawPoseListener = listener;
    }

    public AxisCalibration.Result getCalibration() {
        return activeCalibration;
    }

    public boolean hasCalibration() {
        return activeCalibration != null && activeCalibration.isOk();
    }

    /** 应用并按当前耳机持久化轴向校准四元数。 */
    public void setCalibration(AxisCalibration.Result res) {
        if (res == null || !res.isOk()) return;
        activeCalibration = res;
        String key = currentCalibrationKey();
        loadedCalKey = key;
        prefs().edit().putString(key,
                AxisCalibrationNative.encode(res.error, res.qCal, res.orthoDeg, res.residualDeg)).apply();
        hasSample = false;
        UiObserver obs = observer;
        if (obs != null) obs.onStatusChanged();
    }

    /** 清除当前耳机的轴向校准，恢复出厂原始映射。 */
    public void clearCalibration() {
        activeCalibration = null;
        String key = currentCalibrationKey();
        loadedCalKey = key;
        prefs().edit().remove(key).apply();
        hasSample = false;
        UiObserver obs = observer;
        if (obs != null) obs.onStatusChanged();
    }

    private String currentCalibrationKey() {
        String name = sensorName != null ? sensorName.trim() : "";
        return PREF_CAL_PREFIX + (name.isEmpty() ? "default" : name);
    }

    private void updateSensorName(String name) {
        String clean = name != null ? name.trim() : "";
        if (!clean.equals(sensorName)) {
            sensorName = clean;
            loadCalibrationForCurrentSensor();
        }
    }

    private void loadCalibrationForCurrentSensor() {
        String key = currentCalibrationKey();
        if (key.equals(loadedCalKey)) return;
        loadedCalKey = key;
        String raw = prefs().getString(key, null);
        // 首次拿到耳机名时若该耳机尚无独立记录，但存在未命名时期的默认记录，不强行覆盖，保持按耳机隔离
        // 2H-7-10c-3：JNI decode 返回 [w,x,y,z,orthoDeg,residualDeg]（Rust 与 Java decode
        // parity 逐位一致，q 已归一）。correctionDeg 原实现即 decode 时由恒等四元数与
        // q 的夹角算出，三个 spanDeg 恒 0，此处同法重建 Result，无字段丢失。
        float[] d = AxisCalibrationNative.decode(raw);
        activeCalibration = d == null ? null
                : new AxisCalibration.Result(AxisCalibration.ERR_OK,
                        new float[] { d[0], d[1], d[2], d[3] },
                        (float) Math.toDegrees(QuatMath.angleBetween(
                                new float[] { 1f, 0f, 0f, 0f }, new float[] { d[0], d[1], d[2], d[3] })),
                        d[4], d[5], 0f, 0f, 0f);
    }

    private void applyCalibrationIfNeeded(float[] qRelInOut) {
        AxisCalibration.Result cal = activeCalibration;
        if (cal != null && cal.isOk()) {
            QuatMath.conjugateTransform(cal.qCal, qRelInOut, qRelInOut);
        }
    }

    /**
     * 页面视图退出时调用：只有当前登记的就是它，才清空并停掉实时会话。
     * Compose 重建页面（例如切换深浅色）时新视图先登记、旧视图后脱离，旧视图不能把新视图的会话关掉。
     */
    public void releaseObserver(UiObserver obs) {
        if (observer != obs) return;
        observer = null;
        rawPoseListener = null;
        setScreenVisible(false);
    }

    public boolean isAlwaysShow() {
        return alwaysShow;
    }

    public void setAlwaysShow(boolean on) {
        if (this.alwaysShow == on) return;
        this.alwaysShow = on;
        prefs().edit().putBoolean(PREF_ALWAYS_SHOW, on).apply();
        notifyDockVisibility();
    }

    public boolean isSystemHeadTrackEnabled() {
        return systemHeadTrackEnabled;
    }

    public boolean isDockVisible() {
        return systemHeadTrackEnabled || alwaysShow;
    }

    public boolean isSensorStreaming() {
        return sensorStreaming;
    }

    public boolean isBridgeConnected() {
        return bridgeConnected;
    }

    public boolean hasHeadTrackerSensor() {
        return findHeadTrackerSensor() != null
                || sensorStreaming
                || !sensorName.isEmpty()
                || (spatialStatus != null && spatialStatus.headSensorHandle > 0);
    }

    public String getSensorName() {
        return sensorName;
    }

    public SpatialStatus getSpatialStatus() {
        return spatialStatus;
    }

    public long getActiveChannelMask() {
        return activeChannelMask;
    }

    public String getActiveCodec() {
        return activeCodec;
    }

    public boolean isActiveSpatialThread() {
        return activeSpatialThread;
    }

    public boolean isAudioPlaying() {
        boolean music = false;
        try {
            if (am != null) music = am.isMusicActive();
        } catch (Throwable ignored) {
        }
        return music || activeChannelMask != 0L || (spatialStatus != null && spatialStatus.activeTracks > 0);
    }

    public void setScreenVisible(boolean visible) {
        if (this.screenVisible == visible) return;
        this.screenVisible = visible;
        if (visible) {
            hasRef = false;
            hasSample = false;
        }
        updateLiveSession();    // 轮询由 updateLiveSession 统一排，不重复提交
    }

    /** 将当前头部朝向归零设为正前方（0°, 0°, 0°），Root 桥在线时同步调用系统 recenterHeadTracker() 归正耳机真实声场。 */
    public void recenter() {
        autoRecentering = false;
        stillSinceMs = android.os.SystemClock.uptimeMillis();
        if (bridgeConnected) {
            sendBridgeCommand("R\n");
            QuatMath.identity(qSmooth);
            eulerDeg[0] = 0f; eulerDeg[1] = 0f; eulerDeg[2] = 0f;
            UiObserver obs = observer;
            if (obs != null) obs.onPoseChanged(1f, 0f, 0f, 0f, 0f, 0f, 0f);
            return;
        }
        if (sensorStreaming) {
            System.arraycopy(qRaw, 0, qRef, 0, 4);
            System.arraycopy(qRaw, 0, qStillAnchor, 0, 4);
            QuatMath.identity(qSmooth);
            eulerDeg[0] = 0f; eulerDeg[1] = 0f; eulerDeg[2] = 0f;
            hasRef = true;
            UiObserver obs = observer;
            if (obs != null) obs.onPoseChanged(1f, 0f, 0f, 0f, 0f, 0f, 0f);
        } else {
            hasRef = false;
        }
    }

    /**
     * 将模拟的头部姿态（世界系 stageToHead 四元数）推送给系统 Spatializer，实时旋转耳机真实声场。
     * 约 30Hz 节流；被节流掉的最后一帧会补发，保证停手/锁定后耳机停在画面上的同一角度。
     */
    public void pushSimulatedPose(float w, float x, float y, float z) {
        if (heldPose == null) heldPose = new float[4];
        heldPose[0] = w; heldPose[1] = x; heldPose[2] = y; heldPose[3] = z;
        if (!bridgeConnected) return;
        long now = android.os.SystemClock.uptimeMillis();
        long wait = 30L - (now - lastSimPushMs);
        if (wait > 0L) {
            if (!trailingPushPosted) {
                trailingPushPosted = true;
                main.postDelayed(trailingPush, wait);
            }
            return;
        }
        sendHeldPose();
    }

    private void sendHeldPose() {
        float[] q = heldPose;
        if (q == null || !bridgeConnected) return;
        lastSimPushMs = android.os.SystemClock.uptimeMillis();
        // 画面模拟的是 stageToHead；系统 GlobalTransform 需要 headToStage = conj(stageToHead)
        simConjQ[0] = q[0]; simConjQ[1] = -q[1]; simConjQ[2] = -q[2]; simConjQ[3] = -q[3];
        QuatMath.normalize(simConjQ);
        QuatMath.toHeadTrackerVec(simConjQ, simVec3);
        sendBridgeCommand(String.format(Locale.ROOT, "G %.4f %.4f %.4f\n",
                simVec3[0], simVec3[1], simVec3[2]));
    }

    /** 立即清零系统 Spatializer 的 GlobalTransform，恢复耳机原始声场。 */
    public void clearSimulatedPose() {
        lastSimPushMs = 0L;
        main.removeCallbacks(trailingPush);
        trailingPushPosted = false;
        if (heldPose == null) return;
        heldPose = null;
        if (bridgeConnected) {
            sendBridgeCommand("C\n");
        }
    }

    private void sendBridgeCommand(String cmd) {
        bridgeCmdExec.execute(() -> {
            synchronized (bridgeIoLock) {
                if (bridgeOut == null) return;
                try {
                    bridgeOut.write(cmd.getBytes(StandardCharsets.US_ASCII));
                    bridgeOut.flush();
                } catch (Throwable ignored) {
                }
            }
        });
    }

    private void beginSmoothRecenter(long nowMs) {
        if (!hasRef) return;
        System.arraycopy(qRaw, 0, qRecenterTarget, 0, 4);
        System.arraycopy(qRaw, 0, qStillAnchor, 0, 4);
        autoRecentering = true;
        stillSinceMs = nowMs;
        lastAutoRecenterMs = nowMs;
    }

    private void syncSystemRecenter(SpatialStatus st) {
        if (st == null || st.lastRecenterEvent == null || st.lastRecenterEvent.isEmpty()) return;
        if (lastSystemRecenterEvent.isEmpty()) {
            lastSystemRecenterEvent = st.lastRecenterEvent;
            return;
        }
        if (!st.lastRecenterEvent.equals(lastSystemRecenterEvent)) {
            lastSystemRecenterEvent = st.lastRecenterEvent;
            long now = android.os.SystemClock.uptimeMillis();
            if (sensorStreaming && hasRef && (now - lastAutoRecenterMs > 2200L)
                    && QuatMath.angleBetween(qRef, qRaw) > 0.045f) {
                beginSmoothRecenter(now);
            }
        }
    }

    public void setLivePaused(boolean paused) {
        if (this.livePaused == paused) return;
        this.livePaused = paused;
        updateLiveSession();
    }

    private void updateLiveSession() {
        boolean want = screenVisible && activityResumed;
        if (want) {
            startSpatialBridge();
            if (!livePaused && !bridgeConnected) {
                startSensor();
                if (!sensorRegistered) startPosePolling();
            } else {
                stopSensor();
                stopPosePolling();
            }
            if (!polling) {
                polling = true;
                pollGen++;
                main.removeCallbacks(pollTask);
                main.post(pollTask);
            }
        } else {
            stopSpatialBridge();
            stopSensor();
            stopPosePolling();
            polling = false;
            pollGen++;
            main.removeCallbacks(pollTask);
        }
    }

    private void startSpatialBridge() {
        if (bridgeLoopRunning) return;
        bridgeLoopRunning = true;
        final int gen = ++bridgeGen;
        bridgeExec.execute(() -> {
            LocalSocket sock = null;
            try {
                if (gen != bridgeGen) return;
                sock = InfoClient.openStream("spatial_bridge");
                OutputStream os = sock.getOutputStream();
                BufferedReader br = new BufferedReader(new InputStreamReader(sock.getInputStream(), StandardCharsets.US_ASCII));
                String first = br.readLine();
                if (first == null || !first.startsWith("OK")) {
                    throw new java.io.IOException("bridge handshake failed: " + first);
                }
                synchronized (bridgeIoLock) {
                    if (gen != bridgeGen) return;   // 握手期间页面已切走：直接收尾，不接管
                    bridgeSock = sock;
                    bridgeOut = os;
                    bridgeConnected = true;
                }
                // 原生 60Hz 桥已接管，停止耗电的 dumpsys sensorservice 轮询
                stopPosePolling();
                main.post(() -> {
                    if (gen != bridgeGen) return;
                    sendHeldPose();   // 重连后把锁定/模拟的声场姿态补回去
                    UiObserver obs = observer;
                    if (obs != null) obs.onStatusChanged();
                });
                // 若尚未拿到耳机名称，单次查询一次名称展示用（不持续轮询）
                if (sensorName.isEmpty()) {
                    fetchSensorNameOnceAsync();
                }

                String line;
                while (gen == bridgeGen && (line = br.readLine()) != null) {
                    if (line.length() > 2 && line.charAt(0) == 'P' && line.charAt(1) == ' ') {
                        if (livePaused) continue; // 模拟/演示中忽略回调，避免与 GlobalTransform 反馈环
                        String[] p = line.substring(2).trim().split("\\s+");
                        if (p.length >= 3) {
                            try {
                                final float rx = Float.parseFloat(p[0]);
                                final float ry = Float.parseFloat(p[1]);
                                final float rz = Float.parseFloat(p[2]);
                                main.post(() -> applyNativeHeadToStageSample(rx, ry, rz));
                            } catch (NumberFormatException ignored) {
                            }
                        }
                    }
                }
            } catch (Throwable t) {
                Log.d(TAG, "spatial_bridge ended: " + t.getMessage());
            } finally {
                synchronized (bridgeIoLock) {
                    if (bridgeSock == sock && sock != null) {
                        bridgeOut = null;
                        bridgeSock = null;
                        bridgeConnected = false;
                    }
                }
                if (sock != null) {
                    try {
                        sock.getOutputStream().write("C\nQ\n".getBytes(StandardCharsets.US_ASCII));
                        sock.getOutputStream().flush();
                    } catch (Throwable ignored) {}
                    try { sock.close(); } catch (Throwable ignored) {}
                }
                // 只有本会话仍是当前会话（桥意外断开）时才改状态；被 stop 掉的旧会话什么都不碰
                main.post(() -> {
                    if (gen != bridgeGen) return;
                    bridgeLoopRunning = false;
                    UiObserver obs = observer;
                    if (obs != null) obs.onStatusChanged();
                    // 若页面仍在前台且非暂停，无缝回退到 headpose 轮询兜底
                    if (screenVisible && activityResumed && !livePaused && !bridgeConnected) {
                        startSensor();
                        if (!sensorRegistered) startPosePolling();
                    }
                });
            }
        });
    }

    private void stopSpatialBridge() {
        bridgeLoopRunning = false;
        bridgeGen++;
        final LocalSocket sock;
        final OutputStream out;
        synchronized (bridgeIoLock) {
            bridgeConnected = false;
            sock = bridgeSock;
            out = bridgeOut;
            bridgeSock = null;
            bridgeOut = null;
        }
        if (sock == null) return;
        // 写和关都放到命令线程，不在主线程做 socket I/O；关掉后读线程的 readLine 立即返回
        bridgeCmdExec.execute(() -> {
            try {
                out.write("C\nQ\n".getBytes(StandardCharsets.US_ASCII));
                out.flush();
            } catch (Throwable ignored) {}
            try { sock.close(); } catch (Throwable ignored) {}
        });
    }

    private void fetchSensorNameOnceAsync() {
        bg.execute(() -> {
            try {
                String resp = InfoClient.ask("headpose").text;
                if (resp != null) {
                    for (String line : resp.split("\n")) {
                        if (line.startsWith("name=")) {
                            final String fn = line.substring(5).trim();
                            if (!fn.isEmpty()) {
                                main.post(() -> {
                                    updateSensorName(fn);
                                    UiObserver obs = observer;
                                    if (obs != null) obs.onStatusChanged();
                                });
                            }
                            break;
                        }
                    }
                }
            } catch (Throwable ignored) {
            }
        });
    }

    /** 消费来自 SpatializerPoseController 的 60Hz 原生 HeadToStage 旋转向量（自带系统自动回正）。 */
    private void applyNativeHeadToStageSample(float rx, float ry, float rz) {
        if (livePaused) return;
        // 系统回调给出的是 HeadToStage，取反即为我们的 StageToHead（头部相对声场姿态）
        QuatMath.fromHeadTrackerVec(-rx, -ry, -rz, qRel);
        RawPoseListener rl = rawPoseListener;
        if (rl != null) {
            rl.onRawRelativePose(qRel[0], qRel[1], qRel[2], qRel[3], android.os.SystemClock.uptimeMillis());
        }
        applyCalibrationIfNeeded(qRel);
        if (!hasSample) {
            System.arraycopy(qRel, 0, qSmooth, 0, 4);
            hasSample = true;
        } else {
            QuatMath.slerp(qSmooth, qRel, 0.55f, qSmooth);
        }
        QuatMath.toEulerDeg(qSmooth, eulerDeg);
        boolean firstStream = !sensorStreaming;
        sensorStreaming = true;
        UiObserver obs = observer;
        if (obs != null) {
            if (firstStream) obs.onStatusChanged();
            obs.onPoseChanged(qSmooth[0], qSmooth[1], qSmooth[2], qSmooth[3],
                    eulerDeg[0], eulerDeg[1], eulerDeg[2]);
        }
    }

    private void startPosePolling() {
        if (poseLoopRunning) return;
        poseLoopRunning = true;
        poseExec.execute(() -> {
            double lastTs = -1.0;
            while (poseLoopRunning && screenVisible && activityResumed && !livePaused && !sensorRegistered && !bridgeConnected) {
                long t0 = android.os.SystemClock.elapsedRealtime();
                try {
                    String resp = InfoClient.ask("headpose").text;
                    if (resp != null && !resp.isEmpty()) {
                        String foundName = null;
                        double ts = -1.0;
                        float rx = 0f, ry = 0f, rz = 0f;
                        boolean gotPose = false;
                        for (String line : resp.split("\n")) {
                            if (line.startsWith("name=")) {
                                foundName = line.substring(5).trim();
                            } else if (line.startsWith("pose=")) {
                                String[] p = line.substring(5).trim().split("\\s+");
                                if (p.length >= 4) {
                                    ts = Double.parseDouble(p[0]);
                                    rx = Float.parseFloat(p[1]);
                                    ry = Float.parseFloat(p[2]);
                                    rz = Float.parseFloat(p[3]);
                                    gotPose = true;
                                }
                            }
                        }
                        if (foundName != null && !foundName.isEmpty() && !foundName.equals(sensorName)) {
                            final String fn = foundName;
                            main.post(() -> {
                                updateSensorName(fn);
                                UiObserver obs = observer;
                                if (obs != null) obs.onStatusChanged();
                            });
                        }
                        if (gotPose && (ts != lastTs || !sensorStreaming || autoRecentering)) {
                            lastTs = ts;
                            final float frx = rx, fry = ry, frz = rz;
                            main.post(() -> applyHeadTrackerSample(frx, fry, frz, 0.48f));
                        }
                    }
                } catch (Throwable ignored) {
                }
                long dt = android.os.SystemClock.elapsedRealtime() - t0;
                long wait = 36L - dt;
                if (wait > 4L) {
                    try { Thread.sleep(wait); } catch (InterruptedException e) { break; }
                }
            }
            poseLoopRunning = false;
        });
    }

    private void stopPosePolling() {
        poseLoopRunning = false;
    }

    private void applyHeadTrackerSample(float rx, float ry, float rz, float slerpAlpha) {
        long now = android.os.SystemClock.uptimeMillis();
        QuatMath.fromHeadTrackerVec(rx, ry, rz, qRaw);
        if (!hasRef) {
            System.arraycopy(qRaw, 0, qRef, 0, 4);
            System.arraycopy(qRaw, 0, qStillAnchor, 0, 4);
            QuatMath.identity(qSmooth);
            stillSinceMs = now;
            autoRecentering = false;
            hasRef = true;
        } else {
            // 与 Android HeadTrackingProcessor 一致的静止窗口自动回正检测（默认 6000ms / 0.183 rad ≈ 10.5°）
            SpatialStatus st = spatialStatus;
            long winMs = (st != null && st.autoRecenterWindowMs >= 1000L) ? st.autoRecenterWindowMs : 6000L;
            float thrRad = (st != null && st.autoRecenterThresholdRad > 0.02f) ? st.autoRecenterThresholdRad : 0.18326f;
            if (QuatMath.angleBetween(qStillAnchor, qRaw) > thrRad) {
                System.arraycopy(qRaw, 0, qStillAnchor, 0, 4);
                stillSinceMs = now;
                // 若正在平滑回正中用户又大幅转头，立即停止旧回正以免拉扯
                if (autoRecentering && QuatMath.angleBetween(qRecenterTarget, qRaw) > thrRad) {
                    autoRecentering = false;
                }
            } else if (!autoRecentering && (now - stillSinceMs) >= winMs) {
                if (QuatMath.angleBetween(qRef, qRaw) > 0.052f) { // > 3°
                    beginSmoothRecenter(now);
                } else {
                    stillSinceMs = now;
                }
            }

            // 平滑漂移 qRef 到新基准（约 1.1 秒丝滑回正，与耳机内空间声场自动回正同步）
            if (autoRecentering) {
                QuatMath.slerp(qRef, qRecenterTarget, 0.11f, qRef);
                if (QuatMath.angleBetween(qRef, qRecenterTarget) < 0.008f) {
                    System.arraycopy(qRecenterTarget, 0, qRef, 0, 4);
                    autoRecentering = false;
                    stillSinceMs = now;
                }
            }
        }
        QuatMath.relative(qRef, qRaw, qRel);
        RawPoseListener rl = rawPoseListener;
        if (rl != null) {
            rl.onRawRelativePose(qRel[0], qRel[1], qRel[2], qRel[3], now);
        }
        applyCalibrationIfNeeded(qRel);
        if (!hasSample) {
            System.arraycopy(qRel, 0, qSmooth, 0, 4);
            hasSample = true;
        } else {
            QuatMath.slerp(qSmooth, qRel, slerpAlpha, qSmooth);
        }
        QuatMath.toEulerDeg(qSmooth, eulerDeg);
        boolean firstStream = !sensorStreaming;
        sensorStreaming = true;
        UiObserver obs = observer;
        if (obs != null) {
            if (firstStream) obs.onStatusChanged();
            obs.onPoseChanged(qSmooth[0], qSmooth[1], qSmooth[2], qSmooth[3],
                    eulerDeg[0], eulerDeg[1], eulerDeg[2]);
        }
    }

    private Sensor findHeadTrackerSensor() {
        if (sm == null) return null;
        try {
            List<Sensor> list = sm.getDynamicSensorList(TYPE_HEAD_TRACKER);
            if (list != null && !list.isEmpty()) return list.get(0);
            return sm.getDefaultSensor(TYPE_HEAD_TRACKER);
        } catch (Throwable t) {
            return null;
        }
    }

    private void startSensor() {
        if (sensorRegistered || sm == null) return;
        Sensor s = findHeadTrackerSensor();
        if (s == null) {
            sensorStreaming = false;
            return;
        }
        activeSensor = s;
        if (s.getName() != null) updateSensorName(s.getName());
        try {
            sensorRegistered = sm.registerListener(sensorListener, s, 16667, main);
            if (!sensorRegistered) {
                sensorRegistered = sm.registerListener(sensorListener, s, SensorManager.SENSOR_DELAY_GAME, main);
            }
        } catch (Throwable t) {
            Log.w(TAG, "register head tracker", t);
            sensorRegistered = false;
        }
        UiObserver obs = observer;
        if (obs != null) obs.onStatusChanged();
    }

    private void stopSensor() {
        if (sensorRegistered && sm != null) {
            try {
                sm.unregisterListener(sensorListener);
            } catch (Throwable ignored) {
            }
        }
        sensorRegistered = false;
        sensorStreaming = false;
        activeSensor = null;
    }

    public void refreshSpatialStatusAsync() {
        bg.execute(() -> {
            SpatialStatus st = querySpatialStatus();
            boolean enabled = st.shouldShowDock();
            main.post(() -> {
                spatialStatus = st;
                systemHeadTrackEnabled = enabled;
                syncSystemRecenter(st);
                notifyDockVisibility();
                UiObserver obs = observer;
                if (obs != null) obs.onStatusChanged();
                if (screenVisible && activityResumed && !livePaused && !sensorRegistered && !bridgeConnected) {
                    startSensor();
                }
            });
        });
    }

    private void refreshAudioAndSpatialAsync() {
        final int gen = pollGen;
        bg.execute(() -> {
            if (!polling || gen != pollGen) return;      // 排队期间页面走了/换了一轮：这次 IO 就不做了
            SpatialStatus st = querySpatialStatus();
            long mask = 0L;
            String codec = null;
            boolean spatThread = false;
            try {
                PlaybackReader.Snapshot snap = PlaybackReader.SYSTEM.sample();
                AudioDump.Playing p = snap.playing;
                if (p != null && snap.format != null) {
                    mask = p.mask;
                    spatThread = p.threadType == 7;
                    codec = snap.format.label();
                }
            } catch (Throwable ignored) {
            }
            final long fMask = mask;
            final String fCodec = codec;
            final boolean fSpat = spatThread;
            main.post(() -> {
                if (!polling || gen != pollGen) return;      // 页面走了/换了一轮，旧结果直接丢
                spatialStatus = st;
                systemHeadTrackEnabled = st.shouldShowDock();
                syncSystemRecenter(st);
                activeChannelMask = fMask;
                activeCodec = fCodec;
                activeSpatialThread = fSpat;
                notifyDockVisibility();
                UiObserver obs = observer;
                if (obs != null) obs.onStatusChanged();
                // 这一轮做完了才排下一次，单线程执行器里不会越堆越多
                if (polling && gen == pollGen) {
                    main.removeCallbacks(pollTask);
                    main.postDelayed(pollTask, 2000L);
                }
            });
        });
    }

    private SpatialStatus querySpatialStatus() {
        // 优先走 audioinfo root 服务读 dumpsys media.audio_policy（能精确区分 Desired/Actual）
        try {
            String text = InfoClient.ask("spatial").text;
            if (text != null && text.contains("Spatializer:")) {
                return SpatialStatus.parse(text);
            }
        } catch (Throwable ignored) {
        }
        // 兜底：若 audioinfo 未就绪，退回到公开 Spatializer API + 动态传感器检查
        SpatialStatus fallback = new SpatialStatus();
        if (spatializer != null) {
            try {
                fallback.spatialEnabled = spatializer.isAvailable() && spatializer.isEnabled();
                fallback.headTrackingSupported = spatializer.isHeadTrackerAvailable();
                fallback.headTrackingEnabled = fallback.spatialEnabled && fallback.headTrackingSupported
                        && findHeadTrackerSensor() != null;
                fallback.desiredMode = fallback.headTrackingEnabled ? "WORLD_RELATIVE" : "DISABLED";
                fallback.actualMode = fallback.headTrackingEnabled ? "RELATIVE_WORLD" : "DISABLED";
            } catch (Throwable ignored) {
            }
        }
        return fallback;
    }

    private void notifyDockVisibility() {
        boolean vis = isDockVisible();
        if (vis != lastDockVisible) {
            lastDockVisible = vis;
            HeadTrackNav.onVisibilityChanged(vis);
            UiObserver obs = observer;
            if (obs != null) obs.onDockVisibilityChanged(vis);
        }
    }
}
