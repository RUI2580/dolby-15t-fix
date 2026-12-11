package org.lunaris.dolby.info;

import android.app.Activity;
import android.app.Application;
import android.content.Context;
import android.os.Bundle;
import androidx.compose.foundation.lazy.LazyListScope;
import androidx.compose.material.icons.Icons;
import androidx.compose.material.icons.filled.GraphicEqKt;
import androidx.compose.material.icons.filled.NotificationsKt;
import androidx.compose.material.icons.filled.SpatialTrackingKt;
import androidx.compose.runtime.Composer;
import androidx.compose.runtime.MutableState;
import androidx.compose.runtime.SnapshotStateKt;
import androidx.compose.runtime.internal.ComposableLambdaKt;
import androidx.compose.ui.platform.AndroidCompositionLocals_androidKt;
import kotlin.Unit;
import kotlin.jvm.functions.Function1;
import kotlin.jvm.functions.Function3;
import org.lunaris.dolby.headtrack.HeadTrackController;
import org.lunaris.dolby.ui.components.ModernComponentsKt;

/** “高级”页里的扩展开关。用现有的卡片和开关样式。 */
public final class AudioInfoRow {
    private static MutableState<Integer> state;      // 0 关 1 开 2 开着但还没允许通知
    private static MutableState<Boolean> htAlwaysState;
    private static Context last;

    private static int now(Context c) {
        return !AudioInfo.isEnabled(c) ? 0 : AudioInfo.canNotify(c) ? 1 : 2;
    }

    private AudioInfoRow() {}

    /** 由“高级”页的列表调用。 */
    public static void add(LazyListScope list) {
        list.item(null, null, ITEM);
        list.item(null, null, Ac4SettingsRow.ITEM);
        list.item(null, null, HrirRow.ITEM);
        list.item(null, null, HT_ITEM);
    }

    private static final Function1<Boolean, Unit> HT_CHANGE = on -> {
        Context c = last;
        if (c != null) {
            HeadTrackController.get(c).setAlwaysShow(on);
            if (htAlwaysState != null) htAlwaysState.setValue(on);
        }
        return Unit.INSTANCE;
    };

    private static final Function1<Boolean, Unit> CHANGE = on -> {
        Context c = last;
        if (c != null) {
            AudioInfo.setEnabled(c, on);
            state.setValue(now(c));
        }
        return Unit.INSTANCE;
    };

    @SuppressWarnings("unchecked")
    private static final Function3<Object, Composer, Integer, Unit> CONTENT = (Function3<Object, Composer, Integer, Unit>) (Object)
            ComposableLambdaKt.composableLambdaInstance(0x2d51a702, true, (Function3<Object, Composer, Integer, Unit>) (column, composer, changed) -> {
        last = (Context) composer.consume(AndroidCompositionLocals_androidKt.getLocalContext());
        if (state == null) {
            state = SnapshotStateKt.mutableStateOf$default(now(last), null, 2, null);
            // 从系统的询问框或通知设置回来时，重新看一下有没有允许
            ((Application) last.getApplicationContext()).registerActivityLifecycleCallbacks(new Application.ActivityLifecycleCallbacks() {
                @Override public void onActivityResumed(Activity a) { state.setValue(now(a)); AudioInfo.resumed(); Ac4SettingsRow.refresh(); HrirRow.refresh(); }
                @Override public void onActivityCreated(Activity a, Bundle b) { }
                @Override public void onActivityStarted(Activity a) { }
                @Override public void onActivityPaused(Activity a) { }
                @Override public void onActivityStopped(Activity a) { }
                @Override public void onActivitySaveInstanceState(Activity a, Bundle b) { }
                @Override public void onActivityDestroyed(Activity a) { }
            });
        }
        int v = state.getValue();
        boolean zh = AudioInfo.zh();
        String sub = zh ? "播放时在通知栏显示设备、解码器、声道、码率、位深" : "While playing, show device, decoder, channels, bitrate and bit depth";
        if (v == 2) sub = zh ? "还没允许通知：关掉再打开一次，选“允许”" : "Notifications are not allowed yet: turn this off and on again, then allow";
        ModernComponentsKt.ModernSettingSwitch(
                zh ? "通知显示音频信息" : "Audio info notification",
                sub,
                v != 0, CHANGE, null, NotificationsKt.getNotifications(Icons.INSTANCE.getDefault()), composer, 0, 16);
        return Unit.INSTANCE;
    });

    @SuppressWarnings("unchecked")
    private static final Function3<Object, Composer, Integer, Unit> HT_CONTENT = (Function3<Object, Composer, Integer, Unit>) (Object)
            ComposableLambdaKt.composableLambdaInstance(0x2d51a704, true, (Function3<Object, Composer, Integer, Unit>) (column, composer, changed) -> {
        last = (Context) composer.consume(AndroidCompositionLocals_androidKt.getLocalContext());
        if (htAlwaysState == null) {
            htAlwaysState = SnapshotStateKt.mutableStateOf$default(HeadTrackController.get(last).isAlwaysShow(), null, 2, null);
        }
        boolean zh = AudioInfo.zh();
        ModernComponentsKt.ModernSettingSwitch(
                zh ? "始终显示头部追踪页" : "Always show head tracking tab",
                zh ? "未开启系统头部追踪时也在底栏显示，便于离线模拟预览" : "Keep the tab in the dock for offline 3D simulation preview",
                Boolean.TRUE.equals(htAlwaysState.getValue()), HT_CHANGE, null,
                SpatialTrackingKt.getSpatialTracking(Icons.INSTANCE.getDefault()), composer, 0, 16);
        return Unit.INSTANCE;
    });

    @SuppressWarnings("unchecked")
    private static final Function3<Object, Composer, Integer, Unit> ITEM = (Function3<Object, Composer, Integer, Unit>) (Object)
            ComposableLambdaKt.composableLambdaInstance(0x2d51a701, true, (Function3<Object, Composer, Integer, Unit>) (item, composer, changed) -> {
        ModernComponentsKt.ModernSettingsCard(AudioInfo.zh() ? "当前音频信息" : "Current audio info", GraphicEqKt.getGraphicEq(Icons.INSTANCE.getDefault()), null, CONTENT, composer, 3072, 4);
        return Unit.INSTANCE;
    });

    @SuppressWarnings("unchecked")
    private static final Function3<Object, Composer, Integer, Unit> HT_ITEM = (Function3<Object, Composer, Integer, Unit>) (Object)
            ComposableLambdaKt.composableLambdaInstance(0x2d51a703, true, (Function3<Object, Composer, Integer, Unit>) (item, composer, changed) -> {
        ModernComponentsKt.ModernSettingsCard(AudioInfo.zh() ? "头部追踪可视化" : "Head tracking visualizer", SpatialTrackingKt.getSpatialTracking(Icons.INSTANCE.getDefault()), null, HT_CONTENT, composer, 3072, 4);
        return Unit.INSTANCE;
    });
}
