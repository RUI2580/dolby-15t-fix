package org.lunaris.dolby.headtrack;

import android.content.Context;
import android.content.res.ColorStateList;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.RippleDrawable;
import android.os.SystemClock;
import android.view.Gravity;
import android.view.HapticFeedbackConstants;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import java.util.Locale;

/**
 * 头部追踪可视化完整页面视图（100% 对齐 LunarisDolby Material 3 Expressive 视觉体系）。
 * 挂载在 Compose HorizontalPager 第 4 页的 AndroidView 中，实时接收 MaterialTheme.colorScheme 动态配色。
 */
public final class HeadTrackPageView extends ScrollView implements HeadTrackController.UiObserver {
    private final boolean zh = "zh".equals(Locale.getDefault().getLanguage());
    private final HeadTrackController ctrl;
    private final float dp;

    // 主容器与顶部状态栏安全区
    private final LinearLayout root;
    private int topInsetPx = 0;

    // 标题栏控件
    private TextView titleView, subtitleView;
    private CircleIconButton btnRecenter, btnCamera;

    // Hero 3D 卡片控件
    private LinearLayout heroCard, telemetryBox;
    private TextView statusPill, formatBadge, btnCalibrate, stageHint;
    private LinearLayout calPanel, calProgRow;
    private TextView calTitle, calClose, calDesc, calMetric, calBtnSecondary, calBtnPrimary;
    private CalProgressBar calProgBar;
    private HeadTrack3DView stage3d;
    private TextView yawVal, pitchVal, rollVal;
    private TextView yawLbl, pitchLbl, rollLbl;
    private YawGaugeView yawGauge;

    // 主动姿势校准状态
    private final AxisCalibration.Session calSession = new AxisCalibration.Session();
    private final float[] calRawQ = new float[4];
    private boolean calPanelOpen = false;
    private int calCountdownSec = 0;
    private final Runnable calCountdownTask = new Runnable() {
        @Override public void run() {
            if (!calPanelOpen || calCountdownSec <= 0) return;
            calCountdownSec--;
            if (calCountdownSec > 0) {
                performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK);
                updateCalibrationPanelUi();
                postDelayed(this, 1000L);
            } else {
                beginCalibrationCaptureNow();
            }
        }
    };
    private final HeadTrackController.RawPoseListener calPoseListener = (w, x, y, z, uptimeMs) -> {
        if (!calPanelOpen || !calSession.isRunning()) return;
        calRawQ[0] = w; calRawQ[1] = x; calRawQ[2] = y; calRawQ[3] = z;
        boolean changed = calSession.onSample(calRawQ, uptimeMs);
        if (changed) {
            onCalibrationStageChanged();
        } else {
            updateCalibrationProgressUi();
        }
    };

    // 声场卡片控件
    private LinearLayout channelCard;
    private TextView chCardTitle, chSummary;
    private TextView chipBed, chipLfe, chipTop;

    // 控制卡片控件
    private LinearLayout ctrlCard;
    private TextView ctrlCardTitle;
    private final TextView[] camBtns = new TextView[3];
    private LinearLayout camSegmentBg;
    private M3Switch swSim, swDemo, swDriveAudio, swLock;
    private TextView swSimTitle, swSimSub, swDemoTitle, swDemoSub, swDriveTitle, swDriveSub, swLockTitle, swLockSub;
    private boolean userToggledSim = false;

    // 交互状态（默认：头部固定锁定、球面点阵随头部转动；下方开关切换为反例“固定声场、头模转动”）
    private boolean simMode = false;
    private boolean autoDemo = false;
    private boolean driveHeadsetAudio = true; // Root 桥在线时，模拟拖拽/自动演示默认同步驱动耳机真实声场
    private boolean fixedStageMode = false; // false = 默认头固定/点阵随头动；true = 反例声场固定/头动
    private int camPreset = HeadTrack3DView.CAM_FRONT_CENTER;
    private boolean updatingSwitches = false;
    private boolean pageSelected = false;
    private ChannelLayout.Speaker selectedSpeaker = null;
    private final float[] tmpSimQ = new float[4];
    private final float[] tmpEuler = new float[3];

    // 动态 Material 3 色板
    private int cSurfaceContainer = 0xFF1A1B20;
    private int cSurfaceHigh = 0xFF25262C;
    private int cSurfaceHighest = 0xFF33353D;
    private int cPrimary = 0xFFAAC7FF;
    private int cOnPrimary = 0xFF0A305F;
    private int cPrimaryContainer = 0xFF284777;
    private int cOnPrimaryContainer = 0xFFD6E3FF;
    private int cSecondaryContainer = 0xFF3E4759;
    private int cOnSecondaryContainer = 0xFFDAE2F9;
    private int cTertiary = 0xFFDDbce0;
    private int cTertiaryContainer = 0xFF573E5C;
    private int cOnTertiaryContainer = 0xFFFAD8FD;
    private int cOnSurface = 0xFFE3E2E6;
    private int cOnSurfaceVariant = 0xFFC4C6D0;
    private int cOutlineVariant = 0xFF44474F;
    private boolean darkTheme = true;

    public HeadTrackPageView(Context context) {
        super(context);
        this.ctrl = HeadTrackController.get(context);
        this.dp = getResources().getDisplayMetrics().density;

        setFillViewport(true);
        setVerticalScrollBarEnabled(false);
        setClipToPadding(false);

        root = new LinearLayout(context);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setLayoutParams(new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));
        addView(root);

        buildHeader(context);
        buildHeroCard(context);
        buildChannelCard(context);
        buildControlCard(context);

        topInsetPx = resolveStatusBarHeight();
        applyPadding();
        applyPalette();
        syncUiState();
    }

    private int resolveStatusBarHeight() {
        WindowInsets wi = getRootWindowInsets();
        if (wi != null) {
            int top = wi.getInsets(WindowInsets.Type.statusBars()).top;
            if (top > 0) return top;
        }
        int id = getResources().getIdentifier("status_bar_height", "dimen", "android");
        return id > 0 ? getResources().getDimensionPixelSize(id) : dp(36);
    }

    @Override
    protected void onAttachedToWindow() {
        super.onAttachedToWindow();
        int top = resolveStatusBarHeight();
        if (top != topInsetPx) {
            topInsetPx = top;
            applyPadding();
        }
    }

    @Override
    public WindowInsets onApplyWindowInsets(WindowInsets insets) {
        int top = insets.getInsets(WindowInsets.Type.statusBars()).top;
        if (top > 0 && top != topInsetPx) {
            topInsetPx = top;
            applyPadding();
        }
        return super.onApplyWindowInsets(insets);
    }

    private void applyPadding() {
        int h = dp(16);
        int top = topInsetPx + dp(14);
        int bottom = dp(138); // 对齐底栏 130dp 渐变与 FloatingNavToolbar
        root.setPadding(h, top, h, bottom);
    }

    private void buildHeader(Context c) {
        LinearLayout bar = new LinearLayout(c);
        bar.setOrientation(LinearLayout.HORIZONTAL);
        bar.setGravity(Gravity.CENTER_VERTICAL);
        bar.setPadding(dp(4), dp(4), dp(4), dp(14));

        LinearLayout texts = new LinearLayout(c);
        texts.setOrientation(LinearLayout.VERTICAL);
        LinearLayout.LayoutParams tlp = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
        texts.setLayoutParams(tlp);

        titleView = new TextView(c);
        titleView.setText(zh ? "头部追踪" : "Head Tracking");
        titleView.setTextSize(26f);
        titleView.setTypeface(Typeface.create("sans-serif-medium", Typeface.BOLD));
        texts.addView(titleView);

        subtitleView = new TextView(c);
        subtitleView.setTextSize(13f);
        subtitleView.setPadding(0, dp(2), 0, 0);
        texts.addView(subtitleView);

        bar.addView(texts);

        btnRecenter = new CircleIconButton(c, CircleIconButton.ICON_RECENTER);
        btnRecenter.setContentDescription(zh ? "归中校准" : "Recenter");
        btnRecenter.setOnClickListener(v -> {
            v.performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK);
            ctrl.clearSimulatedPose();
            ctrl.recenter();
            stage3d.clearLock();
            selectedSpeaker = null;
            updateStageHint();
            if (simMode || autoDemo) {
                stage3d.setSimEuler(0f, 0f, 0f);
                updateAngles(0f, 0f, 0f);
            }
        });
        LinearLayout.LayoutParams blp = new LinearLayout.LayoutParams(dp(42), dp(42));
        blp.setMarginEnd(dp(8));
        bar.addView(btnRecenter, blp);

        btnCamera = new CircleIconButton(c, CircleIconButton.ICON_CAMERA);
        btnCamera.setContentDescription(zh ? "切换观察视角" : "Switch camera view");
        btnCamera.setOnClickListener(v -> {
            v.performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK);
            setCameraPreset((camPreset + 1) % 3);
        });
        bar.addView(btnCamera, new LinearLayout.LayoutParams(dp(42), dp(42)));

        root.addView(bar);
    }

    private void buildHeroCard(Context c) {
        heroCard = makeCard(c);
        heroCard.setPadding(dp(16), dp(14), dp(16), dp(16));

        // 顶部状态胶囊 + 声道格式标签
        LinearLayout topRow = new LinearLayout(c);
        topRow.setOrientation(LinearLayout.HORIZONTAL);
        topRow.setGravity(Gravity.CENTER_VERTICAL);

        statusPill = new TextView(c);
        statusPill.setTextSize(12f);
        statusPill.setTypeface(Typeface.DEFAULT_BOLD);
        statusPill.setPadding(dp(12), dp(5), dp(12), dp(5));
        topRow.addView(statusPill);

        View spacer = new View(c);
        topRow.addView(spacer, new LinearLayout.LayoutParams(0, 1, 1f));

        formatBadge = new TextView(c);
        formatBadge.setTextSize(12f);
        formatBadge.setTypeface(Typeface.DEFAULT_BOLD);
        formatBadge.setPadding(dp(10), dp(5), dp(10), dp(5));
        topRow.addView(formatBadge);

        heroCard.addView(topRow);

        // 3D 交互画布 + 左上角（状态胶囊正下方）主动轴向校准入口按钮
        FrameLayout stageWrap = new FrameLayout(c);
        stage3d = new HeadTrack3DView(c);
        stage3d.setListener(new HeadTrack3DView.Listener() {
            @Override
            public void onSimEulerChanged(float y, float p, float r) {
                updateAngles(y, p, r);
                if (isSimulating() && driveHeadsetAudio) {   // 桥没连上时只记下姿态，连上后自动补发
                    QuatMath.fromEulerDeg(y, p, r, tmpSimQ);
                    ctrl.pushSimulatedPose(tmpSimQ[0], tmpSimQ[1], tmpSimQ[2], tmpSimQ[3]);
                }
            }

            @Override
            public void onSpeakerSelected(ChannelLayout.Speaker sp) {
                selectedSpeaker = sp;
                applyHeadsetDrive();
                updateStageHint();
            }
        });
        stageWrap.addView(stage3d, new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));

        btnCalibrate = new TextView(c);
        btnCalibrate.setTextSize(11.5f);
        btnCalibrate.setTypeface(Typeface.DEFAULT_BOLD);
        btnCalibrate.setPadding(dp(11), dp(5), dp(11), dp(5));
        btnCalibrate.setClickable(true);
        btnCalibrate.setFocusable(true);
        btnCalibrate.setOnClickListener(v -> {
            v.performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK);
            toggleCalibrationPanel();
        });
        FrameLayout.LayoutParams calBtnLp = new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT,
                Gravity.TOP | Gravity.START);
        calBtnLp.topMargin = dp(4);
        stageWrap.addView(btnCalibrate, calBtnLp);

        LinearLayout.LayoutParams slp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, dp(308));
        slp.topMargin = dp(6);
        heroCard.addView(stageWrap, slp);

        // 底部轻提示 / 选中声道方位信息
        stageHint = new TextView(c);
        stageHint.setTextSize(12f);
        stageHint.setGravity(Gravity.CENTER);
        stageHint.setPadding(dp(8), dp(2), dp(8), dp(10));
        heroCard.addView(stageHint);

        // 主动姿势校准引导面板（默认折叠，点击“轴向校准”展开，实时对照上方 3D 头模完成两步动作）
        buildCalibrationPanel(c);

        // 三轴姿态数值 + 偏航刻度条（三列在背景卡片内严格等分居中）
        telemetryBox = new LinearLayout(c);
        telemetryBox.setOrientation(LinearLayout.VERTICAL);
        telemetryBox.setPadding(dp(12), dp(12), dp(12), dp(10));

        LinearLayout cols = new LinearLayout(c);
        cols.setOrientation(LinearLayout.HORIZONTAL);
        cols.setWeightSum(3f);
        yawVal = new TextView(c); yawLbl = new TextView(c);
        pitchVal = new TextView(c); pitchLbl = new TextView(c);
        rollVal = new TextView(c); rollLbl = new TextView(c);
        cols.addView(makeAxisColumn(c, yawLbl, yawVal, zh ? "偏航 Yaw" : "Yaw"));
        cols.addView(makeAxisColumn(c, pitchLbl, pitchVal, zh ? "俯仰 Pitch" : "Pitch"));
        cols.addView(makeAxisColumn(c, rollLbl, rollVal, zh ? "滚转 Roll" : "Roll"));
        telemetryBox.addView(cols, new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));

        yawGauge = new YawGaugeView(c);
        LinearLayout.LayoutParams glp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, dp(16));
        glp.topMargin = dp(8);
        telemetryBox.addView(yawGauge, glp);

        heroCard.addView(telemetryBox, new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));
        root.addView(heroCard, cardMargin(dp(12)));
    }

    private void buildCalibrationPanel(Context c) {
        calPanel = new LinearLayout(c);
        calPanel.setOrientation(LinearLayout.VERTICAL);
        calPanel.setPadding(dp(14), dp(12), dp(14), dp(12));
        calPanel.setVisibility(View.GONE);

        LinearLayout hdr = new LinearLayout(c);
        hdr.setOrientation(LinearLayout.HORIZONTAL);
        hdr.setGravity(Gravity.CENTER_VERTICAL);

        calTitle = new TextView(c);
        calTitle.setTextSize(13.5f);
        calTitle.setTypeface(Typeface.create("sans-serif-medium", Typeface.BOLD));
        hdr.addView(calTitle, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));

        calClose = new TextView(c);
        calClose.setText(zh ? "收起" : "Close");
        calClose.setTextSize(12f);
        calClose.setPadding(dp(8), dp(3), dp(2), dp(3));
        calClose.setOnClickListener(v -> {
            v.performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK);
            closeCalibrationPanel();
        });
        hdr.addView(calClose);
        calPanel.addView(hdr, new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));

        calDesc = new TextView(c);
        calDesc.setTextSize(12.2f);
        calDesc.setLineSpacing(dp(2), 1f);
        calDesc.setPadding(0, dp(6), 0, dp(8));
        calPanel.addView(calDesc, new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));

        calProgRow = new LinearLayout(c);
        calProgRow.setOrientation(LinearLayout.HORIZONTAL);
        calProgRow.setGravity(Gravity.CENTER_VERTICAL);
        calProgRow.setPadding(0, 0, 0, dp(10));
        calProgRow.setVisibility(View.GONE);

        calProgBar = new CalProgressBar(c);
        LinearLayout.LayoutParams pbLp = new LinearLayout.LayoutParams(0, dp(8), 1f);
        pbLp.setMarginEnd(dp(10));
        calProgRow.addView(calProgBar, pbLp);

        calMetric = new TextView(c);
        calMetric.setTextSize(12f);
        calMetric.setTypeface(Typeface.MONOSPACE, Typeface.BOLD);
        calProgRow.addView(calMetric);
        calPanel.addView(calProgRow, new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));

        LinearLayout btnRow = new LinearLayout(c);
        btnRow.setOrientation(LinearLayout.HORIZONTAL);
        btnRow.setGravity(Gravity.END | Gravity.CENTER_VERTICAL);

        calBtnSecondary = new TextView(c);
        calBtnSecondary.setTextSize(12.5f);
        calBtnSecondary.setTypeface(Typeface.DEFAULT_BOLD);
        calBtnSecondary.setPadding(dp(14), dp(7), dp(14), dp(7));
        calBtnSecondary.setOnClickListener(v -> {
            v.performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK);
            onCalSecondaryClick();
        });
        LinearLayout.LayoutParams sblp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        sblp.setMarginEnd(dp(8));
        btnRow.addView(calBtnSecondary, sblp);

        calBtnPrimary = new TextView(c);
        calBtnPrimary.setTextSize(12.5f);
        calBtnPrimary.setTypeface(Typeface.DEFAULT_BOLD);
        calBtnPrimary.setPadding(dp(16), dp(7), dp(16), dp(7));
        calBtnPrimary.setOnClickListener(v -> {
            v.performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK);
            onCalPrimaryClick();
        });
        btnRow.addView(calBtnPrimary);
        calPanel.addView(btnRow, new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));

        LinearLayout.LayoutParams cpLp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        cpLp.bottomMargin = dp(10);
        heroCard.addView(calPanel, cpLp);
    }

    private LinearLayout makeAxisColumn(Context c, TextView lbl, TextView val, String label) {
        LinearLayout col = new LinearLayout(c);
        col.setOrientation(LinearLayout.VERTICAL);
        col.setGravity(Gravity.CENTER_HORIZONTAL);
        col.setLayoutParams(new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));

        lbl.setText(label);
        lbl.setTextSize(11.5f);
        lbl.setGravity(Gravity.CENTER_HORIZONTAL);
        col.addView(lbl, new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));

        val.setText("0.0°");
        val.setTextSize(17.5f);
        val.setTypeface(Typeface.MONOSPACE, Typeface.BOLD);
        val.setGravity(Gravity.CENTER_HORIZONTAL);
        val.setPadding(0, dp(3), 0, 0);
        col.addView(val, new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));
        return col;
    }

    private void buildChannelCard(Context c) {
        channelCard = makeCard(c);
        channelCard.setPadding(dp(18), dp(16), dp(18), dp(16));

        chCardTitle = new TextView(c);
        chCardTitle.setText(zh ? "声场与声道布局" : "Soundstage & channels");
        chCardTitle.setTextSize(16f);
        chCardTitle.setTypeface(Typeface.create("sans-serif-medium", Typeface.BOLD));
        channelCard.addView(chCardTitle);

        chSummary = new TextView(c);
        chSummary.setTextSize(13f);
        chSummary.setPadding(0, dp(4), 0, dp(12));
        channelCard.addView(chSummary);

        LinearLayout chips = new LinearLayout(c);
        chips.setOrientation(LinearLayout.HORIZONTAL);
        chipBed = makeChip(c);
        chipLfe = makeChip(c);
        chipTop = makeChip(c);
        LinearLayout.LayoutParams clp1 = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
        clp1.setMarginEnd(dp(8));
        LinearLayout.LayoutParams clp2 = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
        clp2.setMarginEnd(dp(8));
        LinearLayout.LayoutParams clp3 = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f);
        chips.addView(chipBed, clp1);
        chips.addView(chipLfe, clp2);
        chips.addView(chipTop, clp3);
        channelCard.addView(chips);

        root.addView(channelCard, cardMargin(dp(12)));
    }

    private void buildControlCard(Context c) {
        ctrlCard = makeCard(c);
        ctrlCard.setPadding(dp(18), dp(16), dp(18), dp(12));

        ctrlCardTitle = new TextView(c);
        ctrlCardTitle.setText(zh ? "模拟与视角控制" : "Simulation & view");
        ctrlCardTitle.setTextSize(16f);
        ctrlCardTitle.setTypeface(Typeface.create("sans-serif-medium", Typeface.BOLD));
        ctrlCard.addView(ctrlCardTitle);

        // 三段式视角胶囊切换
        camSegmentBg = new LinearLayout(c);
        camSegmentBg.setOrientation(LinearLayout.HORIZONTAL);
        camSegmentBg.setPadding(dp(4), dp(4), dp(4), dp(4));
        String[] labels = zh
                ? new String[] { "正面中置", "后上听音", "顶视雷达" }
                : new String[] { "Front", "Stage", "Top Radar" };
        for (int i = 0; i < 3; i++) {
            final int idx = i;
            TextView tv = new TextView(c);
            tv.setText(labels[i]);
            tv.setTextSize(12.5f);
            tv.setGravity(Gravity.CENTER);
            tv.setPadding(dp(6), dp(9), dp(6), dp(9));
            tv.setOnClickListener(v -> {
                v.performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK);
                setCameraPreset(idx);
            });
            camBtns[i] = tv;
            camSegmentBg.addView(tv, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
        }
        LinearLayout.LayoutParams segLp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        segLp.topMargin = dp(12);
        segLp.bottomMargin = dp(6);
        ctrlCard.addView(camSegmentBg, segLp);

        // 设置项开关（使用与原 App 完全一致的 Material 3 胶囊开关）
        swSimTitle = new TextView(c); swSimSub = new TextView(c); swSim = new M3Switch(c);
        ctrlCard.addView(makeSwitchRow(c, swSimTitle, swSimSub, swSim,
                zh ? "手动拖拽模拟转头" : "Manual drag simulation",
                zh ? "在 3D 区域单指拖动直接模拟偏航与俯仰" : "Drag inside the 3D stage to simulate head rotation",
                on -> {
                    userToggledSim = true;
                    simMode = on;   // 与自动演示互相独立
                    syncModesToStage();
                }));

        swDemoTitle = new TextView(c); swDemoSub = new TextView(c); swDemo = new M3Switch(c);
        ctrlCard.addView(makeSwitchRow(c, swDemoTitle, swDemoSub, swDemo,
                zh ? "自动环视摆头演示" : "Auto head-turn demo",
                zh ? "平滑大角度环视摆头，直观体验 3D 声场旋转" : "Smoothly sweep head rotation across the 3D soundstage",
                on -> {
                    userToggledSim = true;
                    autoDemo = on;   // 与手动拖拽互相独立：两个都开时，拖动会暂时接管，松手后演示接着走
                    syncModesToStage();
                }));

        swDriveTitle = new TextView(c); swDriveSub = new TextView(c); swDriveAudio = new M3Switch(c);
        ctrlCard.addView(makeSwitchRow(c, swDriveTitle, swDriveSub, swDriveAudio,
                zh ? "同步驱动耳机听感（Root）" : "Drive headset audio (Root)",
                zh ? "模拟、自动演示或锁定声道时实时旋转耳机真实声场，关闭/切离页面自动复原" : "Rotate the live Spatializer soundstage in your earbuds during sim/demo or channel lock",
                on -> {
                    driveHeadsetAudio = on;
                    syncModesToStage();
                }));

        swLockTitle = new TextView(c); swLockSub = new TextView(c); swLock = new M3Switch(c);
        ctrlCard.addView(makeSwitchRow(c, swLockTitle, swLockSub, swLock,
                zh ? "固定声场（头动点阵不动）" : "Fixed soundstage (head rotates)",
                zh ? "默认头部固定、点阵随头转动；开启后改为声场固定、头部模型转动" : "By default head stays fixed while sphere rotates; enable to rotate head",
                on -> {
                    fixedStageMode = on;
                    syncModesToStage();
                }));

        root.addView(ctrlCard, cardMargin(0));
    }

    private interface BoolCb { void onChanged(boolean on); }

    private LinearLayout makeSwitchRow(Context c, TextView title, TextView sub, M3Switch sw,
            String t, String s, BoolCb cb) {
        LinearLayout row = new LinearLayout(c);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setPadding(0, dp(10), 0, dp(10));

        LinearLayout col = new LinearLayout(c);
        col.setOrientation(LinearLayout.VERTICAL);
        title.setText(t);
        title.setTextSize(14.5f);
        title.setTypeface(Typeface.create("sans-serif-medium", Typeface.NORMAL));
        col.addView(title);

        sub.setText(s);
        sub.setTextSize(12f);
        sub.setPadding(0, dp(2), dp(12), 0);
        col.addView(sub);

        row.addView(col, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
        sw.setOnCheckedChangeListener(checked -> {
            if (updatingSwitches) return;
            sw.performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK);
            cb.onChanged(checked);
        });
        row.setOnClickListener(v -> sw.toggle());
        row.addView(sw, new LinearLayout.LayoutParams(dp(52), dp(32)));
        return row;
    }

    private LinearLayout makeCard(Context c) {
        LinearLayout ll = new LinearLayout(c);
        ll.setOrientation(LinearLayout.VERTICAL);
        return ll;
    }

    private TextView makeChip(Context c) {
        TextView tv = new TextView(c);
        tv.setTextSize(12f);
        tv.setTypeface(Typeface.DEFAULT_BOLD);
        tv.setGravity(Gravity.CENTER);
        tv.setPadding(dp(8), dp(8), dp(8), dp(8));
        return tv;
    }

    private LinearLayout.LayoutParams cardMargin(int bottom) {
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        lp.bottomMargin = bottom;
        return lp;
    }

    private void setCameraPreset(int preset) {
        camPreset = preset;
        updateCamButtons();
        syncModesToStage();
    }

    private void syncModesToStage() {
        updatingSwitches = true;
        swSim.setChecked(simMode);
        swDemo.setChecked(autoDemo);
        swDriveAudio.setChecked(driveHeadsetAudio);
        swLock.setChecked(fixedStageMode);
        updatingSwitches = false;

        boolean effectiveSim = simMode || !ctrl.hasHeadTrackerSensor();
        if ((simMode || autoDemo) && calPanelOpen) {
            closeCalibrationPanel();
        }
        ctrl.setLivePaused(simMode || autoDemo);
        stage3d.setModes(effectiveSim, autoDemo, camPreset, !fixedStageMode);
        applyHeadsetDrive();
        stage3d.setAudioPlaying(ctrl.isAudioPlaying());
        updateStatusBadge();
        updateCalibrateButton();
        if (calPanelOpen) {
            updateCalibrationPanelUi();
        }
        updateStageHint();
    }

    private boolean isPlaybackReadyForCalibration() {
        SpatialStatus st = ctrl.getSpatialStatus();
        return ctrl.isAudioPlaying() || (st != null && st.headTrackingActive);
    }

    private void toggleCalibrationPanel() {
        if (calPanelOpen && !isCalibrationRunning()) {
            closeCalibrationPanel();
            return;
        }
        if (simMode || autoDemo) {
            simMode = false;
            autoDemo = false;
            syncModesToStage();
        }
        calPanelOpen = true;
        calPanel.setVisibility(View.VISIBLE);
        cancelCalibrationCountdown();
        calSession.cancel();
        ctrl.setRawPoseListener(calPoseListener);
        ctrl.refreshSpatialStatusAsync();
        updateCalibrationPanelUi();
        updateCalibrateButton();
    }

    private void closeCalibrationPanel() {
        calPanelOpen = false;
        cancelCalibrationCountdown();
        calSession.cancel();
        ctrl.setRawPoseListener(null);
        if (calPanel != null) calPanel.setVisibility(View.GONE);
        updateCalibrateButton();
    }

    private void cancelCalibrationCountdown() {
        calCountdownSec = 0;
        removeCallbacks(calCountdownTask);
    }

    private boolean isCalibrationRunning() {
        return calCountdownSec > 0 || calSession.isRunning();
    }

    private void startCalibrationCapture() {
        if (!isPlaybackReadyForCalibration()) {
            ctrl.refreshSpatialStatusAsync();
            updateCalibrationPanelUi();
            return;
        }
        if (simMode || autoDemo) {
            simMode = false;
            autoDemo = false;
            syncModesToStage();
        }
        cancelCalibrationCountdown();
        calSession.cancel();
        ctrl.clearSimulatedPose();
        ctrl.setRawPoseListener(calPoseListener);
        // 开始前倒数 3 秒，让用户端坐并抬起头平视正前方再归零采样
        calCountdownSec = 3;
        performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK);
        updateCalibrationPanelUi();
        updateCalibrateButton();
        postDelayed(calCountdownTask, 1000L);
    }

    private void beginCalibrationCaptureNow() {
        if (!calPanelOpen) return;
        if (!isPlaybackReadyForCalibration()) {
            calCountdownSec = 0;
            updateCalibrationPanelUi();
            updateCalibrateButton();
            return;
        }
        performHapticFeedback(HapticFeedbackConstants.LONG_PRESS);
        ctrl.recenter();
        ctrl.setRawPoseListener(calPoseListener);
        calSession.start(SystemClock.uptimeMillis());
        updateCalibrationPanelUi();
        updateCalibrateButton();
    }

    private void onCalPrimaryClick() {
        if (calCountdownSec > 0) return;
        int st = calSession.getStage();
        if (st == AxisCalibration.Session.STAGE_IDLE || st == AxisCalibration.Session.STAGE_ERROR) {
            startCalibrationCapture();
        } else if (st == AxisCalibration.Session.STAGE_DONE) {
            closeCalibrationPanel();
        } else if (calSession.canAdvanceManually()) {
            if (calSession.advanceManually(SystemClock.uptimeMillis())) {
                onCalibrationStageChanged();
            }
        }
    }

    private void onCalSecondaryClick() {
        if (isCalibrationRunning()) {
            cancelCalibrationCountdown();
            calSession.cancel();
            updateCalibrationPanelUi();
            updateCalibrateButton();
        } else if (calSession.getStage() == AxisCalibration.Session.STAGE_DONE) {
            startCalibrationCapture();
        } else if (ctrl.hasCalibration()) {
            ctrl.clearCalibration();
            ctrl.recenter();
            updateCalibrationPanelUi();
            updateCalibrateButton();
        } else {
            closeCalibrationPanel();
        }
    }

    private void onCalibrationStageChanged() {
        int st = calSession.getStage();
        boolean major = (st == AxisCalibration.Session.STAGE_RETURN_1
                || st == AxisCalibration.Session.STAGE_RETURN_2
                || st == AxisCalibration.Session.STAGE_DONE
                || st == AxisCalibration.Session.STAGE_ERROR);
        performHapticFeedback(major ? HapticFeedbackConstants.LONG_PRESS : HapticFeedbackConstants.CLOCK_TICK);
        if (st == AxisCalibration.Session.STAGE_DONE) {
            AxisCalibration.Result r = calSession.getResult();
            if (r != null && r.isOk()) {
                // 不在歪头结束瞬间 recenter，保留开始校准时的正视零点，用户回正头部即自然归 0°
                ctrl.setCalibration(r);
            }
        }
        updateCalibrationPanelUi();
        updateCalibrateButton();
    }

    private void updateCalibrationProgressUi() {
        float tgt = calSession.getStepTargetDeg();
        if (tgt <= 0f) return;
        calProgBar.setProgress(calSession.getStepProgress());
        calMetric.setText(String.format(Locale.ROOT, "%.0f° / %.0f°",
                calSession.getStepPeakDeg(), tgt));
        boolean canDone = calSession.canAdvanceManually();
        calBtnPrimary.setAlpha(canDone ? 1f : 0.45f);
        calBtnPrimary.setEnabled(canDone);
    }

    private void updateCalibrationPanelUi() {
        if (calPanel == null) return;
        int st = calSession.getStage();
        boolean running = isCalibrationRunning();
        boolean playing = isPlaybackReadyForCalibration();
        calPanel.setBackground(roundBox(cSurfaceContainer, 16,
                running ? withAlpha(cPrimary, 140) : cOutlineVariant, running ? 1 : 0));

        calBtnPrimary.setEnabled(true);
        calBtnPrimary.setAlpha(1f);

        if (calCountdownSec > 0) {
            calProgRow.setVisibility(View.VISIBLE);
            calProgBar.setProgress((4 - calCountdownSec) / 3f);
            calMetric.setText(String.format(Locale.ROOT, zh ? "%d 秒" : "%ds", calCountdownSec));
            calTitle.setText(String.format(Locale.ROOT,
                    zh ? "请做好准备 · %d 秒后开始" : "Get ready · starting in %ds", calCountdownSec));
            calDesc.setText(pausePrefix(playing) + (zh
                    ? "请端坐并平视正前方，保持头部自然静止，震动后开始第 1 步（先向左转头）。"
                    : "Sit upright, look straight ahead, and hold still until the haptic cue."));
            calBtnPrimary.setText(String.format(Locale.ROOT, zh ? "倒计时 %d…" : "In %d…", calCountdownSec));
            calBtnPrimary.setEnabled(false);
            calBtnPrimary.setAlpha(0.45f);
            calBtnSecondary.setText(zh ? "取消" : "Cancel");
            calBtnSecondary.setVisibility(View.VISIBLE);
            return;
        }

        if (st == AxisCalibration.Session.STAGE_IDLE) {
            calProgRow.setVisibility(View.GONE);
            AxisCalibration.Result cur = ctrl.getCalibration();
            if (!playing) {
                calTitle.setText(zh ? "佩戴轴向校准 · 请先播放音频" : "Axis Calibration · Play audio first");
                String prefix = (cur != null && cur.isOk())
                        ? String.format(Locale.ROOT,
                                zh ? "当前已生效校准（修正 %.1f°）。" : "Active calibration (%.1f°). ", cur.correctionDeg)
                        : "";
                calDesc.setText(prefix + (zh
                        ? "需在音频播放中才能校准（未播放时系统会休眠耳机头部追踪传感器），请先播放任意音频后再开始。"
                        : "Audio playback is required to calibrate (head-tracking sensor sleeps when paused). Start playback first."));
                calBtnPrimary.setText(zh ? "等待播放…" : "Waiting…");
                calBtnPrimary.setEnabled(false);
                calBtnPrimary.setAlpha(0.45f);
                if (cur != null && cur.isOk()) {
                    calBtnSecondary.setText(zh ? "恢复默认" : "Reset");
                    calBtnSecondary.setVisibility(View.VISIBLE);
                } else {
                    calBtnSecondary.setVisibility(View.GONE);
                }
            } else {
                calTitle.setText(zh ? "三轴双向校准" : "3-Axis Calibration");
                if (cur != null && cur.isOk()) {
                    calDesc.setText(String.format(Locale.ROOT,
                            zh ? "当前已修正佩戴偏角 %.1f°（拟合误差 %.1f°）。建议平视正前方并听震动提示完成三步双向校准。"
                               : "Active correction: %.1f° (RMS %.1f°). Face forward and follow haptic cues for 3-axis calibration.",
                            cur.correctionDeg, cur.residualDeg));
                    calBtnPrimary.setText(zh ? "重新校准" : "Recalibrate");
                    calBtnSecondary.setText(zh ? "恢复默认" : "Reset");
                    calBtnSecondary.setVisibility(View.VISIBLE);
                } else {
                    calDesc.setText(zh
                            ? "建议举高手机平视前方（或平视前方听震动反馈），依次完成「左右摇头 → 上下点头 → 左右歪头」三步双向校准。"
                            : "Look straight ahead (follow haptic ticks) and complete 3 bidirectional motions: shake, nod, and tilt.");
                    calBtnPrimary.setText(zh ? "开始校准" : "Start");
                    calBtnSecondary.setVisibility(View.GONE);
                }
            }
        } else if (st == AxisCalibration.Session.STAGE_YAW_POS) {
            calProgRow.setVisibility(View.VISIBLE);
            calTitle.setText(zh ? "第 1/3 步 · 水平摇头（先向左）" : "Step 1/3 · Turn LEFT");
            calDesc.setText(pausePrefix(playing) + (zh
                    ? "端坐平视前方，缓慢水平向左转头约 26°（震动后切向右转）。"
                    : "Look straight ahead, smoothly turn horizontally LEFT (~26°)."));
            calBtnPrimary.setText(zh ? "完成左侧" : "Next");
            calBtnSecondary.setText(zh ? "取消" : "Cancel");
            calBtnSecondary.setVisibility(View.VISIBLE);
            updateCalibrationProgressUi();
        } else if (st == AxisCalibration.Session.STAGE_YAW_NEG) {
            calProgRow.setVisibility(View.VISIBLE);
            calTitle.setText(zh ? "第 1/3 步 · 水平摇头（再向右）" : "Step 1/3 · Turn RIGHT");
            calDesc.setText(pausePrefix(playing) + (zh
                    ? "左侧已记录 ✓ 现在缓慢水平向右转头约 26°。"
                    : "Left captured ✓ Now smoothly turn horizontally RIGHT (~26°)."));
            calBtnPrimary.setText(zh ? "完成此步" : "Next");
            calBtnSecondary.setText(zh ? "取消" : "Cancel");
            calBtnSecondary.setVisibility(View.VISIBLE);
            updateCalibrationProgressUi();
        } else if (st == AxisCalibration.Session.STAGE_RETURN_1) {
            calProgRow.setVisibility(View.VISIBLE);
            calProgBar.setProgress(1f);
            calMetric.setText(zh ? "回正中…" : "Center…");
            calTitle.setText(zh ? "请回正头部 · 准备第 2 步" : "Center head · Step 2 next");
            calDesc.setText(pausePrefix(playing) + (zh
                    ? "第 1 步完成 ✓ 请回到正视平视并稳住片刻，震动后自动开始上下点头。"
                    : "Step 1 done ✓ Return to neutral and hold briefly for Step 2."));
            calBtnPrimary.setText(zh ? "我已回正" : "Continue");
            calBtnSecondary.setText(zh ? "取消" : "Cancel");
            calBtnSecondary.setVisibility(View.VISIBLE);
        } else if (st == AxisCalibration.Session.STAGE_PITCH_POS) {
            calProgRow.setVisibility(View.VISIBLE);
            calTitle.setText(zh ? "第 2/3 步 · 垂直点头（先低头）" : "Step 2/3 · Nod DOWN");
            calDesc.setText(pausePrefix(playing) + (zh
                    ? "保持端正，缓慢垂直向下低头约 20°（震动后切向抬头）。"
                    : "Keep straight and smoothly nod vertically DOWN (~20°)."));
            calBtnPrimary.setText(zh ? "完成低头" : "Next");
            calBtnSecondary.setText(zh ? "取消" : "Cancel");
            calBtnSecondary.setVisibility(View.VISIBLE);
            updateCalibrationProgressUi();
        } else if (st == AxisCalibration.Session.STAGE_PITCH_NEG) {
            calProgRow.setVisibility(View.VISIBLE);
            calTitle.setText(zh ? "第 2/3 步 · 垂直点头（再抬头）" : "Step 2/3 · Tilt UP");
            calDesc.setText(pausePrefix(playing) + (zh
                    ? "低头已记录 ✓ 现在缓慢垂直向上抬头约 20°。"
                    : "Down captured ✓ Now smoothly tilt head vertically UP (~20°)."));
            calBtnPrimary.setText(zh ? "完成此步" : "Next");
            calBtnSecondary.setText(zh ? "取消" : "Cancel");
            calBtnSecondary.setVisibility(View.VISIBLE);
            updateCalibrationProgressUi();
        } else if (st == AxisCalibration.Session.STAGE_RETURN_2) {
            calProgRow.setVisibility(View.VISIBLE);
            calProgBar.setProgress(1f);
            calMetric.setText(zh ? "回正中…" : "Center…");
            calTitle.setText(zh ? "请回正头部 · 准备第 3 步" : "Center head · Step 3 next");
            calDesc.setText(pausePrefix(playing) + (zh
                    ? "第 2 步完成 ✓ 请回到正视平视并稳住片刻，震动后自动开始左右歪头。"
                    : "Step 2 done ✓ Return to neutral and hold briefly for Step 3."));
            calBtnPrimary.setText(zh ? "我已回正" : "Continue");
            calBtnSecondary.setText(zh ? "取消" : "Cancel");
            calBtnSecondary.setVisibility(View.VISIBLE);
        } else if (st == AxisCalibration.Session.STAGE_ROLL_POS) {
            calProgRow.setVisibility(View.VISIBLE);
            calTitle.setText(zh ? "第 3/3 步 · 左右歪头（先左歪）" : "Step 3/3 · Tilt LEFT");
            calDesc.setText(pausePrefix(playing) + (zh
                    ? "面朝前方，将左耳缓慢向左侧倾斜约 16°（震动后切向右歪）。"
                    : "Face forward and tilt your left ear toward your left shoulder (~16°)."));
            calBtnPrimary.setText(zh ? "完成左歪" : "Next");
            calBtnSecondary.setText(zh ? "取消" : "Cancel");
            calBtnSecondary.setVisibility(View.VISIBLE);
            updateCalibrationProgressUi();
        } else if (st == AxisCalibration.Session.STAGE_ROLL_NEG) {
            calProgRow.setVisibility(View.VISIBLE);
            calTitle.setText(zh ? "第 3/3 步 · 左右歪头（再右歪）" : "Step 3/3 · Tilt RIGHT");
            calDesc.setText(pausePrefix(playing) + (zh
                    ? "左歪已记录 ✓ 现在将右耳缓慢向右侧倾斜约 16° 完成校准。"
                    : "Left tilt captured ✓ Now tilt right ear toward right shoulder (~16°)."));
            calBtnPrimary.setText(zh ? "完成校准" : "Finish");
            calBtnSecondary.setText(zh ? "取消" : "Cancel");
            calBtnSecondary.setVisibility(View.VISIBLE);
            updateCalibrationProgressUi();
        } else if (st == AxisCalibration.Session.STAGE_DONE) {
            calProgRow.setVisibility(View.GONE);
            AxisCalibration.Result r = calSession.getResult();
            calTitle.setText(zh ? "三轴校准完成 ✓" : "3-Axis Calibrated ✓");
            if (r != null) {
                calDesc.setText(String.format(Locale.ROOT,
                        zh ? "已修正耳机佩戴轴偏 %.1f°（三轴拟合误差 %.1f°），并按当前耳机保存。回正头部后即可垂直抬头低头验证！"
                           : "Corrected %.1f° wearing tilt (3-axis RMS %.1f°) and saved for this headset.",
                        r.correctionDeg, r.residualDeg));
            }
            calBtnPrimary.setText(zh ? "完成" : "Done");
            calBtnSecondary.setText(zh ? "重测" : "Redo");
            calBtnSecondary.setVisibility(View.VISIBLE);
        } else {
            calProgRow.setVisibility(View.GONE);
            AxisCalibration.Result r = calSession.getResult();
            calTitle.setText(zh ? "动作未通过校验" : "Calibration failed");
            calDesc.setText(calibrationErrorText(r));
            calBtnPrimary.setText(playing ? (zh ? "重新校准" : "Retry") : (zh ? "等待播放…" : "Waiting…"));
            calBtnPrimary.setEnabled(playing);
            calBtnPrimary.setAlpha(playing ? 1f : 0.45f);
            calBtnSecondary.setText(zh ? "关闭" : "Close");
            calBtnSecondary.setVisibility(View.VISIBLE);
        }
    }

    private String pausePrefix(boolean playing) {
        if (playing) return "";
        return zh ? "【音频已暂停，请恢复播放以继续采样】" : "[Playback paused — resume audio to continue] ";
    }

    private String calibrationErrorText(AxisCalibration.Result r) {
        if (r == null) return zh ? "未收到足够传感器数据，请确认音频正在播放后重试。" : "Not enough sensor data. Ensure audio is playing and retry.";
        switch (r.error) {
            case AxisCalibration.ERR_YAW_TOO_SMALL:
                return zh ? "第 1 步左右摇头幅度不足，请向左、向右各转动至少 15°。"
                          : "Step 1 yaw range too small; turn at least 15° each side.";
            case AxisCalibration.ERR_PITCH_TOO_SMALL:
                return zh ? "第 2 步上下点头幅度不足，请低头、抬头各至少 12°。"
                          : "Step 2 pitch range too small; nod at least 12° each side.";
            case AxisCalibration.ERR_ROLL_TOO_SMALL:
                return zh ? "第 3 步左右歪头幅度不足，请向左右各倾斜至少 10°。"
                          : "Step 3 roll range too small; tilt at least 10° each side.";
            case AxisCalibration.ERR_YAW_NOISY:
                return zh ? "第 1 步摇头过程不够平稳（夹杂了点头/歪头），请保持纯水平左右转头后重试。"
                          : "Step 1 motion was not steady enough. Turn purely horizontally and retry.";
            case AxisCalibration.ERR_PITCH_NOISY:
                return zh ? "第 2 步点头过程不够平稳（夹杂了左右转头），请保持纯垂直低头抬头后重试。"
                          : "Step 2 motion was not steady enough. Nod purely vertically and retry.";
            case AxisCalibration.ERR_ROLL_NOISY:
                return zh ? "第 3 步歪头过程不够平稳，请保持面朝前方纯粹左右歪头后重试。"
                          : "Step 3 motion was not steady enough. Tilt purely side-to-side and retry.";
            case AxisCalibration.ERR_HANDEDNESS:
                return zh ? "检测到某一步方向做反了（请按 先左后右、先低后抬、先左歪后右歪 的顺序），请重试。"
                          : "One step was reversed (follow Left→Right, Down→Up, Left-tilt→Right-tilt). Please retry.";
            case AxisCalibration.ERR_NOT_ORTHOGONAL:
                return String.format(Locale.ROOT,
                        zh ? "三步动作旋转轴夹角偏差较大（最偏 %.0f°，应接近 90°），请平视前方分别做三个独立动作。"
                           : "Axes deviate too far from 90° (worst %.0f°). Keep facing forward and retry.",
                        r.orthoDeg);
            default:
                return zh ? "校准解算失败，请保持平稳重试。" : "Calibration failed. Please retry smoothly.";
        }
    }

    private void updateCalibrateButton() {
        if (btnCalibrate == null) return;
        boolean show = ctrl.hasHeadTrackerSensor();
        btnCalibrate.setVisibility(show ? View.VISIBLE : View.GONE);
        if (!show) return;

        AxisCalibration.Result cal = ctrl.getCalibration();
        boolean calibrated = cal != null && cal.isOk();
        int fill, fg, stroke;
        if (calPanelOpen) {
            btnCalibrate.setText(isCalibrationRunning()
                    ? (zh ? "校准中…" : "Calibrating…")
                    : (zh ? "收起校准" : "Hide Cal"));
            fill = cPrimaryContainer;
            fg = cOnPrimaryContainer;
            stroke = withAlpha(cPrimary, 140);
        } else if (calibrated) {
            btnCalibrate.setText(String.format(Locale.ROOT,
                    zh ? "✓ 已校准 %.0f°" : "✓ Cal %.0f°", cal.correctionDeg));
            fill = cSecondaryContainer;
            fg = cOnSecondaryContainer;
            stroke = withAlpha(cOutlineVariant, 120);
        } else {
            btnCalibrate.setText(zh ? "轴向校准" : "Axis Cal");
            fill = cSurfaceContainer;
            fg = cOnSurfaceVariant;
            stroke = cOutlineVariant;
        }
        GradientDrawable bg = roundBox(fill, 50, stroke, 1);
        btnCalibrate.setBackground(new RippleDrawable(
                ColorStateList.valueOf(withAlpha(cPrimary, 72)), bg, bg));
        btnCalibrate.setTextColor(fg);
    }

    /**
     * 统一决定耳机声场该怎么转：
     * - 没开“同步驱动”：清零
     * - 模拟/演示：先推一次当前模拟姿态，之后由 onSimEulerChanged 持续推（锁定时模拟头会自己转向该声道）
     * - 实时追踪 + 锁定了声道：把声场转到“正对该声道”，真实转头仍叠加在上面
     * - 其余：清零
     */
    /** 画面上的头由模拟驱动（手动拖拽、自动演示，或者根本没有头追传感器）。 */
    private boolean isSimulating() {
        return simMode || autoDemo || !ctrl.hasHeadTrackerSensor();
    }

    private void applyHeadsetDrive() {
        if (!driveHeadsetAudio) {
            ctrl.clearSimulatedPose();
        } else if (isSimulating()) {
            stage3d.getSimEuler(tmpEuler);
            QuatMath.fromEulerDeg(tmpEuler[0], tmpEuler[1], tmpEuler[2], tmpSimQ);
            ctrl.pushSimulatedPose(tmpSimQ[0], tmpSimQ[1], tmpSimQ[2], tmpSimQ[3]);
        } else if (stage3d.isLocked()) {
            stage3d.getLockEuler(tmpEuler);
            QuatMath.fromEulerDeg(tmpEuler[0], tmpEuler[1], 0f, tmpSimQ);
            ctrl.pushSimulatedPose(tmpSimQ[0], tmpSimQ[1], tmpSimQ[2], tmpSimQ[3]);
        } else {
            ctrl.clearSimulatedPose();
        }
    }

    /** 由 Compose 宿主在页面选中/切走时调用，确保非当前页零传感器与零渲染耗电。 */
    public void setPageSelected(boolean selected) {
        if (this.pageSelected == selected) return;
        this.pageSelected = selected;
        if (selected) {
            ctrl.setObserver(this);
            ctrl.setScreenVisible(true);
        } else {
            if (calPanelOpen) closeCalibrationPanel();
            ctrl.releaseObserver(this);
        }
        stage3d.setActive(selected);
        if (selected) {
            // 若当前没有真实头部追踪传感器，自动启用手动拖拽模拟，避免画面僵死
            if (!ctrl.hasHeadTrackerSensor() && !simMode) {
                simMode = true;
            }
            syncUiState();
        }
    }

    @Override
    protected void onDetachedFromWindow() {
        super.onDetachedFromWindow();
        setPageSelected(false);
    }

    /** 由 Compose MaterialTheme.colorScheme 动态注入全部配色（自动响应浅/深色与 Monet 壁纸）。 */
    public void setThemeColors(int surfaceContainer, int surfaceHigh, int surfaceHighest,
            int primary, int onPrimary, int primaryContainer, int onPrimaryContainer,
            int secondaryContainer, int onSecondaryContainer,
            int tertiary, int tertiaryContainer, int onTertiaryContainer,
            int onSurface, int onSurfaceVariant, int outlineVariant, boolean dark) {
        if (cSurfaceContainer == surfaceContainer && cPrimary == primary && darkTheme == dark) return;
        cSurfaceContainer = surfaceContainer;
        cSurfaceHigh = surfaceHigh;
        cSurfaceHighest = surfaceHighest;
        cPrimary = primary;
        cOnPrimary = onPrimary;
        cPrimaryContainer = primaryContainer;
        cOnPrimaryContainer = onPrimaryContainer;
        cSecondaryContainer = secondaryContainer;
        cOnSecondaryContainer = onSecondaryContainer;
        cTertiary = tertiary;
        cTertiaryContainer = tertiaryContainer;
        cOnTertiaryContainer = onTertiaryContainer;
        cOnSurface = onSurface;
        cOnSurfaceVariant = onSurfaceVariant;
        cOutlineVariant = outlineVariant;
        darkTheme = dark;
        applyPalette();
    }

    private void applyPalette() {
        setBackgroundColor(cSurfaceContainer);
        titleView.setTextColor(cOnSurface);
        subtitleView.setTextColor(cOnSurfaceVariant);
        btnRecenter.setColors(cSurfaceHigh, cOnSurface, cOutlineVariant);
        btnCamera.setColors(cSurfaceHigh, cOnSurface, cOutlineVariant);

        heroCard.setBackground(roundBox(cSurfaceHigh, 24, 0, 0));
        telemetryBox.setBackground(roundBox(cSurfaceContainer, 16, 0, 0));
        channelCard.setBackground(roundBox(cSurfaceHigh, 24, 0, 0));
        ctrlCard.setBackground(roundBox(cSurfaceHigh, 24, 0, 0));
        camSegmentBg.setBackground(roundBox(cSurfaceContainer, 18, 0, 0));

        formatBadge.setBackground(roundBox(cSurfaceHighest, 50, 0, 0));
        formatBadge.setTextColor(cOnSurface);
        stageHint.setTextColor(cOnSurfaceVariant);

        calTitle.setTextColor(cOnSurface);
        calClose.setTextColor(cOnSurfaceVariant);
        calDesc.setTextColor(cOnSurfaceVariant);
        calMetric.setTextColor(cPrimary);
        calProgBar.setColors(cSurfaceHighest, cPrimary);
        GradientDrawable pBg = roundBox(cPrimary, 50, 0, 0);
        calBtnPrimary.setBackground(new RippleDrawable(
                ColorStateList.valueOf(withAlpha(cOnPrimary, 72)), pBg, pBg));
        calBtnPrimary.setTextColor(cOnPrimary);
        GradientDrawable sBg = roundBox(cSurfaceHighest, 50, cOutlineVariant, 1);
        calBtnSecondary.setBackground(new RippleDrawable(
                ColorStateList.valueOf(withAlpha(cOnSurface, 56)), sBg, sBg));
        calBtnSecondary.setTextColor(cOnSurface);
        updateCalibrationPanelUi();
        updateCalibrateButton();

        yawLbl.setTextColor(cOnSurfaceVariant);
        pitchLbl.setTextColor(cOnSurfaceVariant);
        rollLbl.setTextColor(cOnSurfaceVariant);
        yawVal.setTextColor(cOnSurface);
        pitchVal.setTextColor(cOnSurface);
        rollVal.setTextColor(cOnSurface);
        yawGauge.setColors(cSurfaceHighest, cPrimary, cOutlineVariant);

        chCardTitle.setTextColor(cOnSurface);
        chSummary.setTextColor(cOnSurfaceVariant);
        chipBed.setBackground(roundBox(cPrimaryContainer, 14, 0, 0));
        chipBed.setTextColor(cOnPrimaryContainer);
        chipLfe.setBackground(roundBox(cSecondaryContainer, 14, 0, 0));
        chipLfe.setTextColor(cOnSecondaryContainer);
        chipTop.setBackground(roundBox(cTertiaryContainer, 14, 0, 0));
        chipTop.setTextColor(cOnTertiaryContainer);

        ctrlCardTitle.setTextColor(cOnSurface);
        swSimTitle.setTextColor(cOnSurface); swSimSub.setTextColor(cOnSurfaceVariant);
        swDemoTitle.setTextColor(cOnSurface); swDemoSub.setTextColor(cOnSurfaceVariant);
        swDriveTitle.setTextColor(cOnSurface); swDriveSub.setTextColor(cOnSurfaceVariant);
        swLockTitle.setTextColor(cOnSurface); swLockSub.setTextColor(cOnSurfaceVariant);
        styleSwitch(swSim);
        styleSwitch(swDemo);
        styleSwitch(swDriveAudio);
        styleSwitch(swLock);

        stage3d.setPalette(cSurfaceHigh, cPrimary, cOnPrimary, cPrimaryContainer,
                cTertiary, cSurfaceHighest, cOnSurface, cOnSurfaceVariant, cOutlineVariant, darkTheme);

        updateCamButtons();
        updateStatusBadge();
    }

    private void styleSwitch(M3Switch sw) {
        sw.setColors(cPrimary, cOnPrimary, cSurfaceHighest, cOnSurfaceVariant, cOutlineVariant);
    }

    private void updateCamButtons() {
        for (int i = 0; i < 3; i++) {
            boolean sel = (i == camPreset);
            camBtns[i].setBackground(sel ? roundBox(cPrimaryContainer, 14, 0, 0) : null);
            camBtns[i].setTextColor(sel ? cOnPrimaryContainer : cOnSurfaceVariant);
            camBtns[i].setTypeface(sel ? Typeface.DEFAULT_BOLD : Typeface.DEFAULT);
        }
    }

    private void syncUiState() {
        if (!userToggledSim && ctrl.hasHeadTrackerSensor() && simMode) {
            simMode = false;
        }
        long mask = ctrl.getActiveChannelMask();
        stage3d.setChannelMask(mask);
        stage3d.setAudioPlaying(ctrl.isAudioPlaying());

        String layout = ChannelLayout.layoutLabel(mask);
        String codec = ctrl.getActiveCodec();
        if (mask != 0L && codec != null) {
            formatBadge.setText(layout + " · " + codec);
        } else if (mask != 0L) {
            formatBadge.setText(layout);
        } else {
            formatBadge.setText(zh ? "7.1.4 参考" : "7.1.4 Ref");
        }

        int[] counts = ChannelLayout.tierCounts(mask);
        chipBed.setText((zh ? "水平声道 " : "Bed ") + counts[0]);
        chipLfe.setText((zh ? "低频 LFE " : "LFE ") + counts[1]);
        chipTop.setText((zh ? "天空声道 " : "Height ") + counts[2]);

        int total = counts[0] + counts[1] + counts[2];
        if (mask != 0L) {
            String path = ctrl.isActiveSpatialThread()
                    ? (zh ? " · 空间音频实时渲染" : " · Spatializer active")
                    : (zh ? " · 当前音频流" : " · Active stream");
            chSummary.setText(layout + "（" + total + (zh ? " 声道" : " ch") + "）"
                    + (codec != null ? " · " + codec : "") + path);
        } else {
            chSummary.setText(zh
                    ? "当前无音频播放，已加载 7.1.4（12 声道）全景声参考穹顶"
                    : "No active playback — displaying 7.1.4 reference Atmos dome");
        }

        String sensor = ctrl.getSensorName();
        SpatialStatus st = ctrl.getSpatialStatus();
        if (ctrl.isBridgeConnected()) {
            String dev = sensor.isEmpty() ? (zh ? "空间音频耳机" : "Spatial headset") : sensor;
            subtitleView.setText(dev + (zh ? " · 60Hz 原生声场直连" : " · 60Hz native Spatializer link"));
        } else if (ctrl.isSensorStreaming() && !sensor.isEmpty()) {
            subtitleView.setText(sensor + (zh ? " · 头部追踪实时联动" : " · Live head tracking"));
        } else if (st.shouldShowDock()) {
            subtitleView.setText((sensor.isEmpty() ? (zh ? "空间音频耳机" : "Spatial headset") : sensor)
                    + (zh ? " · 头部追踪已就绪" : " · Head tracking ready"));
        } else {
            subtitleView.setText(zh ? "离线 3D 声场模拟预览" : "Offline 3D spatial preview");
        }

        syncModesToStage();
    }

    private void updateStatusBadge() {
        boolean driving = driveHeadsetAudio && ctrl.isBridgeConnected();
        if (autoDemo) {
            statusPill.setText(driving
                    ? (zh ? "● 自动演示 · 声场联动" : "● Auto Demo · Audio Live")
                    : (zh ? "● 画面演示中" : "● Visual Demo"));
            statusPill.setBackground(roundBox(cTertiaryContainer, 50, 0, 0));
            statusPill.setTextColor(cOnTertiaryContainer);
        } else if (simMode || !ctrl.hasHeadTrackerSensor()) {
            statusPill.setText(driving
                    ? (zh ? "● 手动模拟 · 声场联动" : "● Sim · Audio Live")
                    : (zh ? "● 画面模拟中" : "● Visual Sim"));
            statusPill.setBackground(roundBox(cSecondaryContainer, 50, 0, 0));
            statusPill.setTextColor(cOnSecondaryContainer);
        } else if (ctrl.isSensorStreaming() || ctrl.isBridgeConnected()) {
            statusPill.setText(zh ? "● 实时追踪中" : "● Live Tracking");
            statusPill.setBackground(roundBox(cPrimaryContainer, 50, 0, 0));
            statusPill.setTextColor(cOnPrimaryContainer);
        } else {
            statusPill.setText(zh ? "● 等待传感器" : "● Waiting Sensor");
            statusPill.setBackground(roundBox(cSurfaceHighest, 50, 0, 0));
            statusPill.setTextColor(cOnSurfaceVariant);
        }
    }

    private void updateStageHint() {
        if (selectedSpeaker != null) {
            String name = zh ? selectedSpeaker.zhName : selectedSpeaker.enName;
            stageHint.setTextColor(cPrimary);
            stageHint.setTypeface(Typeface.DEFAULT_BOLD);
            stageHint.setText(String.format(Locale.ROOT,
                    zh ? "已锁定：%s · %s (方位 %+.0f° / 仰角 %+.0f°) · 再次点击解除"
                       : "Locked: %s · %s (Az %+.0f° / El %+.0f°) · Tap again to unlock",
                    selectedSpeaker.code, name,
                    selectedSpeaker.azimuthDeg, selectedSpeaker.elevationDeg));
            return;
        }
        stageHint.setTextColor(cOnSurfaceVariant);
        stageHint.setTypeface(Typeface.DEFAULT);
        if (autoDemo && simMode) {
            stageHint.setText(zh ? "自动演示中 · 拖动可临时接管转头 · 点击声道胶囊锁定方位" : "Auto demo · Drag to take over · Tap a channel");
        } else if (autoDemo) {
            stageHint.setText(zh ? "自动演示中 · 拖动调视角 · 点击声道胶囊锁定方位" : "Auto demo · Drag to orbit · Tap a channel");
        } else if (simMode || !ctrl.hasHeadTrackerSensor()) {
            stageHint.setText(zh ? "单指拖动模拟头部转动 · 双击归中 · 点击声道胶囊锁定方位" : "Drag to rotate head · Double-tap to recenter");
        } else {
            stageHint.setText(zh ? "转动头部即可实时联动 · 拖动调视角 · 点击声道胶囊锁定方位" : "Turn head to track live · Drag to orbit · Tap a channel");
        }
    }

    private void updateAngles(float yawDeg, float pitchDeg, float rollDeg) {
        yawVal.setText(String.format(Locale.ROOT, "%+.1f°", yawDeg));
        pitchVal.setText(String.format(Locale.ROOT, "%+.1f°", pitchDeg));
        rollVal.setText(String.format(Locale.ROOT, "%+.1f°", rollDeg));
        yawGauge.setYaw(yawDeg);
    }

    @Override
    public void onDockVisibilityChanged(boolean visible) {
        HeadTrackNav.onVisibilityChanged(visible);
    }

    @Override
    public void onStatusChanged() {
        syncUiState();
    }

    @Override
    public void onPoseChanged(float w, float x, float y, float z, float yawDeg, float pitchDeg, float rollDeg) {
        if (isSimulating()) return;
        stage3d.setHeadQuaternion(w, x, y, z);
        updateAngles(yawDeg, pitchDeg, rollDeg);
    }

    private GradientDrawable roundBox(int fill, int radiusDp, int strokeColor, int strokeDp) {
        GradientDrawable d = new GradientDrawable();
        d.setColor(fill);
        d.setCornerRadius(dp(radiusDp));
        if (strokeDp > 0 && strokeColor != 0) d.setStroke(dp(strokeDp), strokeColor);
        return d;
    }

    private int dp(int v) {
        return Math.round(v * dp);
    }

    private static int withAlpha(int color, int alpha) {
        return ((alpha & 0xFF) << 24) | (color & 0x00FFFFFF);
    }

    /** 校准步骤实时进度条（圆角轨道 + 主题主色填充）。 */
    private static final class CalProgressBar extends View {
        private final Paint p = new Paint(Paint.ANTI_ALIAS_FLAG);
        private float progress = 0f;
        private int trackCol = 0xFF33353D, fillCol = 0xFFAAC7FF;

        CalProgressBar(Context c) { super(c); }

        void setColors(int track, int fill) {
            trackCol = track;
            fillCol = fill;
            invalidate();
        }

        void setProgress(float v) {
            float clamped = QuatMath.clamp(v, 0f, 1f);
            if (Math.abs(clamped - progress) < 0.002f) return;
            progress = clamped;
            invalidate();
        }

        @Override
        protected void onDraw(Canvas canvas) {
            float w = getWidth(), h = getHeight();
            if (w <= 0 || h <= 0) return;
            float r = h * 0.5f;
            p.setStyle(Paint.Style.FILL);
            p.setColor(trackCol);
            canvas.drawRoundRect(0f, 0f, w, h, r, r, p);
            if (progress > 0.005f) {
                float fw = Math.max(h, w * progress);
                p.setColor(fillCol);
                canvas.drawRoundRect(0f, 0f, Math.min(w, fw), h, r, r, p);
            }
        }
    }

    /** 偏航角微型水平刻度条（-90°..0°..+90°）。 */
    private static final class YawGaugeView extends View {
        private final Paint p = new Paint(Paint.ANTI_ALIAS_FLAG);
        private float yawDeg = 0f;
        private int trackCol = 0xFF33353D, accentCol = 0xFFAAC7FF, tickCol = 0xFF555860;

        YawGaugeView(Context c) { super(c); }

        void setColors(int track, int accent, int tick) {
            trackCol = track; accentCol = accent; tickCol = tick;
            invalidate();
        }

        void setYaw(float deg) {
            this.yawDeg = deg;
            invalidate();
        }

        @Override
        protected void onDraw(Canvas canvas) {
            float w = getWidth(), h = getHeight();
            if (w <= 0 || h <= 0) return;
            float cy = h * 0.5f;
            float pad = h * 0.5f;
            float trackH = Math.max(4f, h * 0.30f);

            p.setStyle(Paint.Style.FILL);
            p.setColor(trackCol);
            canvas.drawRoundRect(pad, cy - trackH * 0.5f, w - pad, cy + trackH * 0.5f, trackH, trackH, p);

            // 中心 0° 刻度
            float mid = w * 0.5f;
            p.setColor(tickCol);
            canvas.drawRect(mid - 1f, cy - trackH * 1.15f, mid + 1f, cy + trackH * 1.15f, p);

            // 偏航活动区间与圆点（左转正值往左偏，右转负值往右偏，视觉直觉！）
            float norm = QuatMath.clamp(-yawDeg / 90f, -1f, 1f);
            float x = mid + norm * (mid - pad);
            p.setColor(withAlpha(accentCol, 150));
            canvas.drawRoundRect(Math.min(mid, x), cy - trackH * 0.5f, Math.max(mid, x), cy + trackH * 0.5f, trackH, trackH, p);

            p.setColor(accentCol);
            canvas.drawCircle(x, cy, h * 0.36f, p);
        }
    }

    /** 与首页 TopAppBar 一致的圆形 FilledTonal 图标按钮（内置矢量绘制，零额外 drawable 依赖）。 */
    private static final class CircleIconButton extends View {
        static final int ICON_RECENTER = 0;
        static final int ICON_CAMERA = 1;
        private final int kind;
        private final Paint p = new Paint(Paint.ANTI_ALIAS_FLAG);
        private int iconColor = Color.WHITE;

        CircleIconButton(Context c, int kind) {
            super(c);
            this.kind = kind;
            setClickable(true);
            setFocusable(true);
            p.setStyle(Paint.Style.STROKE);
            p.setStrokeCap(Paint.Cap.ROUND);
            p.setStrokeJoin(Paint.Join.ROUND);
        }

        void setColors(int bg, int fg, int rippleBase) {
            this.iconColor = fg;
            GradientDrawable shape = new GradientDrawable();
            shape.setShape(GradientDrawable.OVAL);
            shape.setColor(bg);
            setBackground(new RippleDrawable(
                    ColorStateList.valueOf(withAlpha(rippleBase, 96)), shape, shape));
            invalidate();
        }

        @Override
        protected void onDraw(Canvas canvas) {
            float w = getWidth(), h = getHeight();
            float cx = w * 0.5f, cy = h * 0.5f;
            float r = Math.min(w, h) * 0.24f;
            p.setColor(iconColor);
            p.setStrokeWidth(Math.max(2f, r * 0.19f));

            if (kind == ICON_RECENTER) {
                p.setStyle(Paint.Style.STROKE);
                canvas.drawCircle(cx, cy, r * 0.72f, p);
                canvas.drawLine(cx, cy - r * 1.15f, cx, cy - r * 0.52f, p);
                canvas.drawLine(cx, cy + r * 0.52f, cx, cy + r * 1.15f, p);
                canvas.drawLine(cx - r * 1.15f, cy, cx - r * 0.52f, cy, p);
                canvas.drawLine(cx + r * 0.52f, cy, cx + r * 1.15f, cy, p);
                p.setStyle(Paint.Style.FILL);
                canvas.drawCircle(cx, cy, r * 0.22f, p);
            } else {
                // 3D 轨道切换图标
                p.setStyle(Paint.Style.STROKE);
                canvas.drawOval(cx - r * 1.05f, cy - r * 0.48f, cx + r * 1.05f, cy + r * 0.48f, p);
                canvas.drawOval(cx - r * 0.48f, cy - r * 1.05f, cx + r * 0.48f, cy + r * 1.05f, p);
                p.setStyle(Paint.Style.FILL);
                canvas.drawCircle(cx, cy, r * 0.22f, p);
            }
        }
    }

    /** 与 LunarisDolby 主页一致的 Material 3 Expressive 胶囊开关（带 ✓/× 图标与平滑动画）。 */
    private static final class M3Switch extends View {
        private final Paint p = new Paint(Paint.ANTI_ALIAS_FLAG);
        private boolean checked = false;
        private float frac = 0f;
        private int colOnTrack = 0xFF475D92, colOnThumb = 0xFFFFFFFF;
        private int colOffTrack = 0xFFE2E4EC, colOffThumb = 0xFF74777F, colOutline = 0xFF74777F;
        private BoolCb listener;

        M3Switch(Context c) {
            super(c);
            setClickable(true);
            setFocusable(true);
            setOnClickListener(v -> toggle());
        }

        void setOnCheckedChangeListener(BoolCb l) { this.listener = l; }

        void setChecked(boolean on) {
            if (this.checked == on) return;
            this.checked = on;
            this.frac = on ? 1f : 0f;
            invalidate();
        }

        void toggle() {
            this.checked = !this.checked;
            if (listener != null) listener.onChanged(this.checked);
            postInvalidateOnAnimation();
        }

        void setColors(int onTrack, int onThumb, int offTrack, int offThumb, int outline) {
            colOnTrack = onTrack; colOnThumb = onThumb;
            colOffTrack = offTrack; colOffThumb = offThumb; colOutline = outline;
            invalidate();
        }

        @Override
        protected void onDraw(Canvas canvas) {
            float w = getWidth(), h = getHeight();
            if (w <= 0 || h <= 0) return;
            float target = checked ? 1f : 0f;
            if (Math.abs(frac - target) > 0.01f) {
                frac += (target - frac) * 0.30f;
                postInvalidateOnAnimation();
            } else {
                frac = target;
            }
            float r = h * 0.5f;
            float stroke = Math.max(2f, h * 0.055f);

            // 轨道
            p.setStyle(Paint.Style.FILL);
            p.setColor(blend(colOffTrack, colOnTrack, frac));
            canvas.drawRoundRect(stroke * 0.5f, stroke * 0.5f, w - stroke * 0.5f, h - stroke * 0.5f, r, r, p);
            if (frac < 0.99f) {
                p.setStyle(Paint.Style.STROKE);
                p.setStrokeWidth(stroke);
                p.setColor(withAlpha(colOutline, (int) ((1f - frac) * 190f)));
                canvas.drawRoundRect(stroke * 0.5f, stroke * 0.5f, w - stroke * 0.5f, h - stroke * 0.5f, r, r, p);
            }

            // 滑块圆
            float pad = h * 0.14f;
            float thumbR = (h * 0.31f) + (h * 0.07f) * frac;
            float cx = (pad + h * 0.36f) + frac * (w - 2f * (pad + h * 0.36f));
            float cy = h * 0.5f;
            p.setStyle(Paint.Style.FILL);
            p.setColor(blend(colOffThumb, colOnThumb, frac));
            canvas.drawCircle(cx, cy, thumbR, p);

            // 中心 ✓ 或 × 图标
            p.setStyle(Paint.Style.STROKE);
            p.setStrokeCap(Paint.Cap.ROUND);
            p.setStrokeJoin(Paint.Join.ROUND);
            p.setStrokeWidth(Math.max(2f, thumbR * 0.19f));
            float ir = thumbR * 0.42f;
            if (frac >= 0.5f) {
                p.setColor(withAlpha(colOnTrack, (int) ((frac - 0.5f) * 2f * 255f)));
                canvas.drawLine(cx - ir * 0.9f, cy + ir * 0.05f, cx - ir * 0.15f, cy + ir * 0.78f, p);
                canvas.drawLine(cx - ir * 0.15f, cy + ir * 0.78f, cx + ir * 1.0f, cy - ir * 0.65f, p);
            } else {
                p.setColor(withAlpha(colOffTrack, (int) ((0.5f - frac) * 2f * 235f)));
                float xr = ir * 0.72f;
                canvas.drawLine(cx - xr, cy - xr, cx + xr, cy + xr, p);
                canvas.drawLine(cx + xr, cy - xr, cx - xr, cy + xr, p);
            }
        }

        private static int blend(int c1, int c2, float t) {
            float inv = 1f - t;
            return Color.rgb(
                    (int) (Color.red(c1) * inv + Color.red(c2) * t + 0.5f),
                    (int) (Color.green(c1) * inv + Color.green(c2) * t + 0.5f),
                    (int) (Color.blue(c1) * inv + Color.blue(c2) * t + 0.5f));
        }
    }
}
