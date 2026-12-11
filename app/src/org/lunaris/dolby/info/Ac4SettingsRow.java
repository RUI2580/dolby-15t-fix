package org.lunaris.dolby.info;

import android.content.Context;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.os.Handler;
import android.os.Looper;
import android.view.Gravity;
import android.view.HapticFeedbackConstants;
import android.view.ViewGroup;
import android.widget.LinearLayout;
import android.widget.TextView;
import androidx.compose.foundation.DarkThemeKt;
import androidx.compose.foundation.layout.SizeKt;
import androidx.compose.material.icons.Icons;
import androidx.compose.material.icons.filled.GraphicEqKt;
import androidx.compose.material.icons.filled.SpatialTrackingKt;
import androidx.compose.material3.ColorScheme;
import androidx.compose.material3.MaterialTheme;
import androidx.compose.runtime.Composer;
import androidx.compose.runtime.MutableState;
import androidx.compose.runtime.SnapshotStateKt;
import androidx.compose.runtime.internal.ComposableLambdaKt;
import androidx.compose.ui.Modifier;
import androidx.compose.ui.viewinterop.AndroidView_androidKt;
import java.lang.reflect.Method;
import java.util.HashMap;
import java.util.Map;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import kotlin.Unit;
import kotlin.jvm.functions.Function1;
import kotlin.jvm.functions.Function3;
import org.lunaris.dolby.ui.components.ModernComponentsKt;

/**
 * 杜比 App「高级」页里的 AC4 IMS 实时设置卡片：
 *   1) AC4_IMS 开关：默认关（0 = 原样双声道直通），开（1 = 交 7.1.4 给空间音频，切歌生效）
 *   2) AC4_TUNE 4 档调音（仅对无对象 IMS 生效，播放中约 0.5 秒实时生效，不影响有对象的 7.1.4 A-JOC）
 * 每次切换都通过 audioinfo 后台小程序即时 setprop 并同步持久化到模块 config.conf。
 */
public final class Ac4SettingsRow {
    private static final Handler MAIN = new Handler(Looper.getMainLooper());
    private static final ExecutorService WORKER = Executors.newSingleThreadExecutor(r -> {
        Thread t = new Thread(r, "ac4-cfg");
        t.setDaemon(true);
        return t;
    });
    private static final Map<String, Method> colorMethods = new HashMap<>();

    private static MutableState<Boolean> imsState;
    private static MutableState<Integer> tuneState;
    private static MutableState<Boolean> availState;
    private static boolean initialized = false;

    private Ac4SettingsRow() {}

    /** 向后台小程序异步同步当前实时属性状态。 */
    public static void refresh() {
        WORKER.execute(() -> {
            int[] cfg = null;
            try {
                InfoClient.Answer a = InfoClient.ask("ac4cfg");
                cfg = AudioDump.parseAc4Cfg(a.text);
            } catch (Exception ignored) {
            }
            final int[] res = cfg;
            MAIN.post(() -> {
                if (availState != null) availState.setValue(res != null);
                if (res != null) {
                    if (imsState != null) imsState.setValue(res[0] == 1);
                    if (tuneState != null) tuneState.setValue(res[1]);
                }
            });
        });
    }

    private static void sendCmd(String cmd) {
        WORKER.execute(() -> {
            boolean ok = false;
            try {
                InfoClient.Answer a = InfoClient.ask(cmd);
                ok = a.text != null && a.text.trim().equals("ok");
            } catch (Exception ignored) {
            }
            final boolean fOk = ok;
            MAIN.post(() -> {
                if (availState != null) availState.setValue(fOk);
            });
        });
    }

    private static final Function1<Boolean, Unit> IMS_CHANGE = on -> {
        boolean v = Boolean.TRUE.equals(on);
        if (imsState != null) imsState.setValue(v);
        sendCmd(v ? "set_ac4ims 1" : "set_ac4ims 0");
        return Unit.INSTANCE;
    };

    private static void onTuneSelect(int mode) {
        if (mode < 0 || mode > 3) return;
        if (tuneState != null) tuneState.setValue(mode);
        sendCmd("set_ac4tune " + mode);
    }

    private static String tuneDesc(int mode, boolean zh, boolean avail) {
        String s;
        switch (mode) {
            case 1:
                s = zh ? "清澈均衡：+6 dB 响度，低频饱满、中频去闷" : "Clear: +6 dB loudness, clean mids";
                break;
            case 2:
                s = zh ? "贴近杜比（推荐）：+7.5 dB 响度，对齐动态均衡" : "Dolby-like (default): +7.5 dB, matches stereo FLAC";
                break;
            case 3:
                s = zh ? "高响厚实：+9 dB 响度，更强低频与厚度（软限幅）" : "Rich: +9 dB loudness, heavier bass (soft-limited)";
                break;
            default:
                s = zh ? "原声直通，不做额外均衡与增益" : "Off: raw passthrough";
                break;
        }
        if (!avail) {
            s += zh ? "（后台服务未响应，请确认 AUDIO_INFO=1）" : " (helper unavailable, check AUDIO_INFO=1)";
        }
        return s;
    }

    private static final class TunePickerView extends LinearLayout {
        private final float dp;
        private final TextView titleView;
        private final TextView descView;
        private final LinearLayout track;
        private final TextView[] btns = new TextView[4];
        private int selected = 2;

        TunePickerView(Context context) {
            super(context);
            this.dp = getResources().getDisplayMetrics().density;
            setOrientation(VERTICAL);
            setLayoutParams(new ViewGroup.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));
            setPadding(dp(2), dp(8), dp(2), dp(4));

            titleView = new TextView(context);
            titleView.setTextSize(15f);
            titleView.setTypeface(Typeface.DEFAULT_BOLD);
            addView(titleView);

            descView = new TextView(context);
            descView.setTextSize(12.5f);
            descView.setPadding(0, dp(2), 0, dp(10));
            addView(descView);

            track = new LinearLayout(context);
            track.setOrientation(HORIZONTAL);
            track.setPadding(dp(4), dp(4), dp(4), dp(4));
            track.setLayoutParams(new LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));
            addView(track);

            for (int i = 0; i < 4; i++) {
                final int mode = i;
                TextView b = new TextView(context);
                LayoutParams lp = new LayoutParams(0, dp(38), 1f);
                if (i > 0) lp.setMarginStart(dp(4));
                b.setLayoutParams(lp);
                b.setGravity(Gravity.CENTER);
                b.setTextSize(12.5f);
                b.setSingleLine(true);
                b.setOnClickListener(v -> {
                    v.performHapticFeedback(HapticFeedbackConstants.CONTEXT_CLICK);
                    onTuneSelect(mode);
                });
                btns[i] = b;
                track.addView(b);
            }
        }

        private int dp(float v) {
            return Math.round(v * dp);
        }

        void update(int mode, boolean zh, boolean avail,
                    int cTrack, int cPri, int cOnPri, int cOnSurf, int cOnSurfVar) {
            this.selected = mode;
            titleView.setText(zh ? "IMS 调音（仅无对象生效，实时）" : "AC4 IMS tuning (IMS only, live)");
            titleView.setTextColor(cOnSurf);
            descView.setText(tuneDesc(mode, zh, avail));
            descView.setTextColor(cOnSurfVar);

            GradientDrawable trackBg = new GradientDrawable();
            trackBg.setColor(cTrack);
            trackBg.setCornerRadius(dp(16));
            track.setBackground(trackBg);

            String[] labels = zh
                    ? new String[]{"关闭", "1 清澈", "2 杜比", "3 浓郁"}
                    : new String[]{"Off", "1 Clear", "2 Dolby", "3 Rich"};
            for (int i = 0; i < 4; i++) {
                boolean active = (i == selected);
                TextView b = btns[i];
                b.setText(labels[i]);
                b.setTextColor(active ? cOnPri : cOnSurfVar);
                b.setTypeface(active ? Typeface.DEFAULT_BOLD : Typeface.DEFAULT);
                if (active) {
                    GradientDrawable pill = new GradientDrawable();
                    pill.setColor(cPri);
                    pill.setCornerRadius(dp(12));
                    b.setBackground(pill);
                } else {
                    b.setBackground(null);
                }
            }
        }
    }

    @SuppressWarnings("unchecked")
    private static final Function3<Object, Composer, Integer, Unit> CONTENT = (Function3<Object, Composer, Integer, Unit>) (Object)
            ComposableLambdaKt.composableLambdaInstance(0x2d51a706, true, (Function3<Object, Composer, Integer, Unit>) (column, composer, changed) -> {
        if (imsState == null) imsState = SnapshotStateKt.mutableStateOf$default(false, null, 2, null);
        if (tuneState == null) tuneState = SnapshotStateKt.mutableStateOf$default(2, null, 2, null);
        if (availState == null) availState = SnapshotStateKt.mutableStateOf$default(true, null, 2, null);
        if (!initialized) {
            initialized = true;
            refresh();
        }
        boolean zh = AudioInfo.zh();
        boolean ims = Boolean.TRUE.equals(imsState.getValue());
        int tune = tuneState.getValue() != null ? tuneState.getValue() : 2;
        boolean avail = !Boolean.FALSE.equals(availState.getValue());

        String imsSub = ims
                ? (zh ? "开启：交 7.1.4 给空间音频渲染并支持转头；切歌生效" : "On: send as 7.1.4 to spatializer & head tracking; next track")
                : (zh ? "关闭（推荐）：原样双声道直通，不二次虚拟；切歌生效" : "Off (default): raw 2ch binaural passthrough; next track");
        ModernComponentsKt.ModernSettingSwitch(
                zh ? "IMS 交给空间音频" : "Send AC4 IMS to spatializer",
                imsSub,
                ims, IMS_CHANGE, null,
                SpatialTrackingKt.getSpatialTracking(Icons.INSTANCE.getDefault()), composer, 0, 16);

        boolean dark = DarkThemeKt.isSystemInDarkTheme(composer, 0);
        ColorScheme cs = MaterialTheme.INSTANCE.getColorScheme(composer, 6);
        final int cTrack = readColor(cs, "getSurfaceContainerHighest-0d7_KjU", dark ? 0xFF33353D : 0xFFE3E5EC);
        final int cPri = readColor(cs, "getPrimary-0d7_KjU", dark ? 0xFFAAC7FF : 0xFF3B5BA9);
        final int cOnPri = readColor(cs, "getOnPrimary-0d7_KjU", dark ? 0xFF0A305F : 0xFFFFFFFF);
        final int cOnSurf = readColor(cs, "getOnSurface-0d7_KjU", dark ? 0xFFE3E2E6 : 0xFF1A1B20);
        final int cOnSurfVar = readColor(cs, "getOnSurfaceVariant-0d7_KjU", dark ? 0xFFC4C6D0 : 0xFF44474F);

        Modifier fillW = SizeKt.fillMaxWidth$default(Modifier.Companion, 0f, 1, null);
        AndroidView_androidKt.AndroidView(
                c -> {
                    TunePickerView v = new TunePickerView(c);
                    v.update(tune, zh, avail, cTrack, cPri, cOnPri, cOnSurf, cOnSurfVar);
                    return v;
                },
                fillW,
                v -> {
                    v.update(tune, zh, avail, cTrack, cPri, cOnPri, cOnSurf, cOnSurfVar);
                    return Unit.INSTANCE;
                },
                composer, 48, 0);
        return Unit.INSTANCE;
    });

    @SuppressWarnings("unchecked")
    public static final Function3<Object, Composer, Integer, Unit> ITEM = (Function3<Object, Composer, Integer, Unit>) (Object)
            ComposableLambdaKt.composableLambdaInstance(0x2d51a705, true, (Function3<Object, Composer, Integer, Unit>) (item, composer, changed) -> {
        ModernComponentsKt.ModernSettingsCard(
                AudioInfo.zh() ? "AC4 全景声（IMS）" : "AC4 Atmos (IMS)",
                GraphicEqKt.getGraphicEq(Icons.INSTANCE.getDefault()),
                null, CONTENT, composer, 3072, 4);
        return Unit.INSTANCE;
    });

    static int readColor(ColorScheme cs, String methodName, int fallback) {
        if (cs == null) return fallback;
        try {
            Method m = colorMethods.get(methodName);
            if (m == null) {
                m = cs.getClass().getMethod(methodName);
                colorMethods.put(methodName, m);
            }
            Object raw = m.invoke(cs);
            if (raw instanceof Long) {
                long ul = (Long) raw;
                if ((ul & 0x3FL) == 0L) return (int) (ul >>> 32);
                Method toArgb = Class.forName("androidx.compose.ui.graphics.ColorKt")
                        .getMethod("toArgb-8_81llA", long.class);
                return (Integer) toArgb.invoke(null, ul);
            }
        } catch (Throwable ignored) {
        }
        return fallback;
    }
}
