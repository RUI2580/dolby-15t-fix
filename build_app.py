"""在原模块自带的杜比 App 上加“通知显示音频信息”，重新打包签名。
输出在 app/out：LunarisDolby.apk（App）、audioinfo（读系统音频状态的后台小程序）、atmosprobe（游戏杜比全景声自检探针）、quiet.dex（关掉“杜比后台服务”通知）。

原 App 的源码不全，所以不重新编译整个 App，只改几处调用，再放进一个新的 dex：
  高级设置页  加一张卡片
  后台服务    启动时顺带启动音频信息；开着音频信息时也留在前台
  场景设置    applyProfileSettings 改由 SceneFix 做：只写用户设过的项，不再把场景出厂调音里的效果写成“关”
  按设备记忆  DeviceStateManager 的存 / 读改由 DeviceMemoryFix 做：只存用户设过的项，换回设备时先恢复出厂调音
  按应用切换  AppProfileMonitorService 拿到前台应用后交给 AppProfileSource：看正在播放的应用，切到后台不再退回默认
  默认音效    主页“按应用设置音效场景”卡片加一行（DefaultProfileRow），停止播放后回到它
  主页轮播    ProfileCarousel 跟上当前音效（CarouselSync），滚动重建时不再把旧页写回去
  均衡器曲线  长按控制点后才能拖，上下滑页面时不误拖
  头部追踪    NavigationKt / FloatingNavToolbarKt 接入第 4 页“追踪”（HeadTrackNav）
  版本号      5 -> 13（签名换了，系统靠更高的版本号才会换掉旧的）
"""
import glob, hashlib, os, re, shutil, struct, subprocess, sys, zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent
APP = ROOT / 'app'
SDK = Path(os.environ.get('ANDROID_HOME', r'F:\sdk\android'))
_bt_candidates = sorted((SDK / 'build-tools').glob('*')) if (SDK / 'build-tools').is_dir() else []
BT = Path(os.environ['BUILD_TOOLS']) if os.environ.get('BUILD_TOOLS') else (
    SDK / 'build-tools/36.1.0' if (SDK / 'build-tools/36.1.0').is_dir() else (_bt_candidates[-1] if _bt_candidates else SDK / 'build-tools/36.1.0')
)
_plat_candidates = sorted((SDK / 'platforms').glob('android-*/android.jar')) if (SDK / 'platforms').is_dir() else []
ANDROID = Path(os.environ['ANDROID_JAR']) if os.environ.get('ANDROID_JAR') else (
    SDK / 'platforms/android-37.0/android.jar' if (SDK / 'platforms/android-37.0/android.jar').is_file() else (_plat_candidates[-1] if _plat_candidates else SDK / 'platforms/android-37.0/android.jar')
)


def _find_clang():
    if os.environ.get('NDK_BIN'):
        d = Path(os.environ['NDK_BIN'])
        return d / ('clang.exe' if (d / 'clang.exe').exists() else 'clang')
    for env in ('ANDROID_NDK_HOME', 'ANDROID_NDK_ROOT'):
        if os.environ.get(env):
            for p in sorted(Path(os.environ[env]).glob('toolchains/llvm/prebuilt/*/bin/clang*')):
                if p.name in ('clang', 'clang.exe'):
                    return p
    return SDK / 'ndk/29.0.14206865/toolchains/llvm/prebuilt/windows-x86_64/bin/clang.exe'


CLANG = _find_clang()
ZIPALIGN = BT / ('zipalign.exe' if (BT / 'zipalign.exe').exists() else 'zipalign')
JADX = Path(os.environ.get('JADX_JAR', Path.home() / '.local/share/jadx/lib/jadx-1.5.6-all.jar'))
KOTLIN = os.environ.get('KOTLIN_STDLIB') or next(iter(sorted(glob.glob(
    r'F:\caches\gradle\caches\modules-2\files-2.1\org.jetbrains.kotlin\kotlin-stdlib\2.3.*\*\kotlin-stdlib-2.3.*.jar'))), '')
SRC_SHA = '3db88da3fb7c031f1897ca5bd636d9113e9f9194cb59a2e02663d596053994cd'
SRC_IN_ZIP = 'system/system_ext/priv-app/LunarisDolby/LunarisDolby.apk'
OLD_NAME, NEW_NAME = 'AlphaDroid-port-3.1.3-20260818', 'AlphaDroid-port-3.1.3-20261208'
OLD_CODE, NEW_CODE = 5, 27
SVC = 'Lorg/lunaris/dolby/service/DolbyEffectService'
INFO = 'Lorg/lunaris/dolby/info/AudioInfo'
HTNAV = 'Lorg/lunaris/dolby/headtrack/HeadTrackNav'
REPO = 'Lorg/lunaris/dolby/data/DolbyRepository'
DSM = 'Lorg/lunaris/dolby/data/DeviceStateManager'

# 文件, 方法, 找到的那一段, 换成
SMALI = [
    ('org/lunaris/dolby/ui/screens/ModernAdvancedSettingsScreenKt.smali',
     'ModernAdvancedSettingsContent$lambda$0$0(',
     r'(\n    :goto_[0-9a-f]+\n)(    sget-object v0, (Lorg/lunaris/dolby/ui/screens/ComposableSingletons\$ModernAdvancedSettingsScreenKt;)->INSTANCE:\3\n+    invoke-virtual \{v0\}, \3->getLambda\$-749616936\$app\(\))',
     r'\1    invoke-static {p2}, Lorg/lunaris/dolby/info/AudioInfoRow;->add(Landroidx/compose/foundation/lazy/LazyListScope;)V\n\n\2'),
    ('org/lunaris/dolby/service/DolbyEffectService.smali', ' onCreate()',
     r'(    const-string p0, "DolbyEffectService"\n\s+const-string v0, "Dolby effect service created")',
     r'    invoke-static {v1}, ' + INFO + r';->start(Landroid/content/Context;)V\n\n\1'),
    ('org/lunaris/dolby/service/DolbyEffectService.smali', ' updateForeground(Z)V',
     r'(    const/4 v0, 0x1\n)(\s+if-eqz p1)',
     r'\1\n    invoke-static {p0, p1}, ' + INFO + r';->keep(Landroid/content/Context;Z)Z\n\n    move-result p1\n\2'),
    ('org/lunaris/dolby/service/DolbyEffectService$Companion.smali', ' startCommand(',
     r'(\.registers \d+\n)',
     r'\1\n    invoke-static {p1, p3}, ' + INFO + r';->keep(Landroid/content/Context;Z)Z\n\n    move-result p3\n'),
    # 整个方法换成调用 SceneFix.apply（原来的问题见 app/src/org/lunaris/dolby/fix/SceneFix.java 的说明）
    ('org/lunaris/dolby/data/DolbyRepository.smali', ' applyProfileSettings(I)V',
     r'\.registers 10\n[\s\S]*',
     r'.registers 6\n\n'
     r'    iget-object v0, p0, ' + REPO + r';->dolbyEffect:Lorg/lunaris/dolby/audio/DolbyAudioEffect;\n\n'
     r'    iget-object v1, p0, ' + REPO + r';->context:Landroid/content/Context;\n\n'
     r'    iget-boolean v2, p0, ' + REPO + r';->stereoWideningSupported:Z\n\n'
     r'    iget-boolean v3, p0, ' + REPO + r';->volumeLevelerSupported:Z\n\n'
     r'    invoke-static {v0, v1, p1, v2, v3}, Lorg/lunaris/dolby/fix/SceneFix;->apply(Lorg/lunaris/dolby/audio/DolbyAudioEffect;Landroid/content/Context;IZZ)V\n\n'
     r'    return-void\n'),
    # “按设备记忆音效”的存 / 读整个换成 DeviceMemoryFix（说明见 app/src/org/lunaris/dolby/fix/DeviceMemoryFix.java）
    ('org/lunaris/dolby/data/DeviceStateManager.smali', ' saveSnapshot(Ljava/lang/String;',
     r'\.registers 15\n[\s\S]*',
     r'.registers 4\n\n'
     r'    invoke-direct {p0, p1}, ' + DSM + r';->getDevicePrefs(Ljava/lang/String;)Landroid/content/SharedPreferences;\n\n'
     r'    move-result-object v0\n\n'
     r'    invoke-static {v0, p1, p2}, Lorg/lunaris/dolby/fix/DeviceMemoryFix;->save(Landroid/content/SharedPreferences;Ljava/lang/String;' + REPO + r';)V\n\n'
     r'    return-void\n'),
    ('org/lunaris/dolby/data/DeviceStateManager.smali', ' restoreSnapshot(Ljava/lang/String;',
     r'\.registers 20\n[\s\S]*',
     r'.registers 4\n\n'
     r'    invoke-direct {p0, p1}, ' + DSM + r';->getDevicePrefs(Ljava/lang/String;)Landroid/content/SharedPreferences;\n\n'
     r'    move-result-object v0\n\n'
     r'    invoke-static {v0, p1, p2}, Lorg/lunaris/dolby/fix/DeviceMemoryFix;->restore(Landroid/content/SharedPreferences;Ljava/lang/String;' + REPO + r';)Z\n\n'
     r'    move-result v0\n\n'
     r'    return v0\n'),
    # 按应用切换音效：拿到前台应用后交给 AppProfileSource 决定按哪个应用切（说明见 app/src/org/lunaris/dolby/fix/AppProfileSource.java）
    ('org/lunaris/dolby/service/AppProfileMonitorService.smali', ' checkForegroundApp()V',
     r'(    invoke-direct \{p0\}, Lorg/lunaris/dolby/service/AppProfileMonitorService;->getForegroundPackage\(\)Ljava/lang/String;\n\n    move-result-object v3\n)',
     r'\1\n    invoke-static {p0, v3}, Lorg/lunaris/dolby/fix/AppProfileSource;->pick(Landroid/content/Context;Ljava/lang/String;)Ljava/lang/String;\n\n    move-result-object v3\n'),
    ('org/lunaris/dolby/service/AppProfileMonitorService.smali', ' startMonitoring()V',
     r'(    iput-boolean v0, p0, Lorg/lunaris/dolby/service/AppProfileMonitorService;->isMonitoring:Z\n)',
     r'\1\n    invoke-static {p0}, Lorg/lunaris/dolby/fix/AppProfileSource;->onMonitoringStart(Ljava/lang/Object;)V\n'),
    # 主页“按应用设置音效场景”：“显示提示”下面加一行“默认音效”（同一列，开着自动切换时才显示）
    ('org/lunaris/dolby/ui/components/AppProfileSettingsComponentKt.smali', 'AppProfileSettingsCard$lambda$15$0$2(',
     r'(\n    \.line 622\n)(    invoke-interface/range \{p5 \.\. p5\}, Landroidx/compose/runtime/Composer;->endNode\(\)V\n)',
     r'\1    invoke-static/range {p5 .. p5}, Lorg/lunaris/dolby/fix/DefaultProfileRow;->content(Landroidx/compose/runtime/Composer;)V\n\n\2'),
    # 均衡器曲线：长按控制点后才能拖，上下滑页面时不再误拖（参数完全相同，只换检测方式）
    ('org/lunaris/dolby/ui/components/InteractiveFrequencyResponseCurveKt$InteractiveFrequencyResponseCurve$2$1$1.smali', ' invoke(Landroidx/compose/ui/input/pointer/PointerInputScope;',
     r'DragGestureDetectorKt;->detectDragGestures\(Landroidx/compose/ui/input/pointer/PointerInputScope;Lkotlin/jvm/functions/Function1;',
     r'DragGestureDetectorKt;->detectDragGesturesAfterLongPress(Landroidx/compose/ui/input/pointer/PointerInputScope;Lkotlin/jvm/functions/Function1;'),
    # 主页音效轮播跟上当前音效（被按应用切换等改了以后），否则一碰轮播就把旧的那页写回去
    ('org/lunaris/dolby/ui/components/ProfileCarouselKt.smali', ' ProfileCarousel(ILkotlin/jvm/functions/Function1;',
     r'(    check-cast v8, Landroidx/compose/runtime/MutableIntState;\n\n(?:    \.line \d+\n)?    invoke-static \{v4\}, Landroidx/compose/runtime/ComposerKt;->sourceInformationMarkerEnd\(Landroidx/compose/runtime/Composer;\)V\n)',
     r'\1\n    invoke-static {v5, v6, v8}, Lorg/lunaris/dolby/fix/CarouselSync;->sync(Ljava/lang/Object;ILjava/lang/Object;)V\n'),
    # 头部追踪可视化：动态第 4 页（HorizontalPager 页数、路由映射、第 4 页内容与切页协程）
    ('org/lunaris/dolby/ui/screens/NavigationKt.smali', ' MainPagerScreen$lambda$0$0()I',
     r'    const/4 v0, 0x3\n\n    return v0',
     r'    invoke-static {}, ' + HTNAV + r';->pageCount()I\n\n    move-result v0\n\n    return v0'),
    ('org/lunaris/dolby/ui/screens/NavigationKt.smali', ' MainPagerScreen(',
     r'    invoke-virtual \{v5\}, Landroidx/compose/foundation/pager/PagerState;->getCurrentPage\(\)I\n\n    move-result v6\n\n    const-string v7, "settings"[\s\S]*?move-object/from16 v24, v7',
     r'    invoke-virtual {v5}, Landroidx/compose/foundation/pager/PagerState;->getCurrentPage()I\n\n'
     r'    move-result v6\n\n'
     r'    invoke-static {v6, v8}, ' + HTNAV + r';->routeForPage(ILandroidx/compose/runtime/Composer;)Ljava/lang/String;\n\n'
     r'    move-result-object v7\n\n'
     r'    move-object/from16 v24, v7'),
    ('org/lunaris/dolby/ui/screens/NavigationKt.smali', ' MainPagerScreen$lambda$2$0(',
     r'(    const p0, -0x2437ee55\n\n    \.line 90\n    invoke-interface \{p5, p0\}, Landroidx/compose/runtime/Composer;->startReplaceGroup\(I\)V\n\n)(    invoke-interface \{p5\}, Landroidx/compose/runtime/Composer;->endReplaceGroup\(\)V)',
     r'\1    const/4 p2, 0x3\n\n    if-ne p4, p2, :cond_ht_end\n\n    invoke-static {p5}, ' + HTNAV + r';->pageContent(Landroidx/compose/runtime/Composer;)V\n\n    :cond_ht_end\n\2'),
    ('org/lunaris/dolby/ui/screens/NavigationKt$MainPagerScreen$2$2$1$1$1.smali', ' invokeSuspend(Ljava/lang/Object;)Ljava/lang/Object;',
     r'(    iget-object p1, p0, Lorg/lunaris/dolby/ui/screens/NavigationKt\$MainPagerScreen\$2\$2\$1\$1\$1;->\$route:Ljava/lang/String;\n\n)(    invoke-virtual \{p1\}, Ljava/lang/String;->hashCode\(\)I)',
     r'\1    const-string v1, "head_tracking"\n\n'
     r'    invoke-virtual {p1, v1}, Ljava/lang/String;->equals(Ljava/lang/Object;)Z\n\n'
     r'    move-result v1\n\n'
     r'    if-eqz v1, :cond_ht_orig\n\n'
     r'    iget-object v3, p0, Lorg/lunaris/dolby/ui/screens/NavigationKt$MainPagerScreen$2$2$1$1$1;->$pagerState:Landroidx/compose/foundation/pager/PagerState;\n\n'
     r'    move-object v7, p0\n\n'
     r'    check-cast v7, Lkotlin/coroutines/Continuation;\n\n'
     r'    iput v2, p0, Lorg/lunaris/dolby/ui/screens/NavigationKt$MainPagerScreen$2$2$1$1$1;->label:I\n\n'
     r'    const/4 v4, 0x3\n\n'
     r'    const/4 v5, 0x0\n\n'
     r'    const/4 v6, 0x0\n\n'
     r'    const/4 v8, 0x6\n\n'
     r'    const/4 v9, 0x0\n\n'
     r'    invoke-static/range {v3 .. v9}, Landroidx/compose/foundation/pager/PagerState;->animateScrollToPage$default(Landroidx/compose/foundation/pager/PagerState;IFLandroidx/compose/animation/core/AnimationSpec;Lkotlin/coroutines/Continuation;ILjava/lang/Object;)Ljava/lang/Object;\n\n'
     r'    move-result-object p0\n\n'
     r'    if-ne p0, v0, :cond_8c\n\n'
     r'    goto :goto_8b\n\n'
     r'    :cond_ht_orig\n\2'),
    # 悬浮 Dock 栏：条件挂载第 4 项“追踪”，并暴露 NavToolbarItemBridge 复用原版动效与配色
    ('org/lunaris/dolby/ui/components/FloatingNavToolbarKt.smali', ' FloatingNavToolbar$lambda$0$0(',
     r'(    invoke-static/range \{v0 \.\. v16\}, Lorg/lunaris/dolby/ui/components/FloatingNavToolbarKt;->NavToolbarItem-LlKo8No\([^\n]+\n\n)(    invoke-static \{\}, Landroidx/compose/runtime/ComposerKt;->isTraceInProgress\(\)Z)',
     r'\1    move/from16 v0, p0\n\n'
     r'    move/from16 v1, p12\n\n'
     r'    move/from16 v2, p13\n\n'
     r'    move-wide/from16 v3, p1\n\n'
     r'    move-wide/from16 v5, p3\n\n'
     r'    move-wide/from16 v7, p5\n\n'
     r'    move-wide/from16 v9, p7\n\n'
     r'    move-object/from16 v11, p11\n\n'
     r'    move-object/from16 v12, p15\n\n'
     r'    invoke-static/range {v0 .. v12}, ' + HTNAV + r';->toolbarItem(ZZZJJJJLkotlin/jvm/functions/Function1;Landroidx/compose/runtime/Composer;)V\n\n\2'),
    ('org/lunaris/dolby/ui/components/FloatingNavToolbarKt.smali', ' NavToolbarItem-LlKo8No(',
     r'^(\.method private static final NavToolbarItem-LlKo8No\()',
     r'.method public static final NavToolbarItemBridge(Landroidx/compose/ui/graphics/vector/ImageVector;Ljava/lang/String;ZJJJJLkotlin/jvm/functions/Function0;Landroidx/compose/ui/Modifier;ZLandroidx/compose/runtime/Composer;II)V\n'
     r'    .registers 17\n\n'
     r'    invoke-static/range {p0 .. p16}, Lorg/lunaris/dolby/ui/components/FloatingNavToolbarKt;->NavToolbarItem-LlKo8No(Landroidx/compose/ui/graphics/vector/ImageVector;Ljava/lang/String;ZJJJJLkotlin/jvm/functions/Function0;Landroidx/compose/ui/Modifier;ZLandroidx/compose/runtime/Composer;II)V\n\n'
     r'    return-void\n'
     r'.end method\n\n\1'),
]


def run(*a):
    r = subprocess.run([str(x) for x in a], stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    if r.returncode:
        for enc in ('utf-8', 'gbk'):
            try:
                print(r.stdout.decode(enc)); break
            except UnicodeDecodeError:
                pass
        sys.exit('失败：' + ' '.join(str(x) for x in a[:6]))
    return r.stdout


def java(*a):
    return run('java', '-Dfile.encoding=UTF-8', '-cp', JADX, *a)


def patch_manifest(b):
    """二进制清单：versionCode 改数字，versionName 同长度替换。"""
    b = bytearray(b)
    for enc in ('utf-8', 'utf-16le'):
        old, new = OLD_NAME.encode(enc), NEW_NAME.encode(enc)
        assert len(old) == len(new)
        if bytes(b).count(old) == 1:
            i = bytes(b).index(old); b[i:i + len(old)] = new
            break
    else:
        sys.exit('清单里找不到版本名')
    # <manifest> 里的 android:versionCode（资源号 0x0101021b）
    hs = struct.unpack_from('<H', b, 2)[0]
    p, ids, done = hs, [], 0
    while p < len(b):
        t, h, size = struct.unpack_from('<HHI', b, p)
        if t == 0x0180:
            ids = list(struct.unpack_from('<%dI' % ((size - h) // 4), b, p + h))
        elif t == 0x0102 and not done:
            astart, asize, acount = struct.unpack_from('<HHH', b, p + h + 8)
            for k in range(acount):
                q = p + h + astart + k * asize
                name = struct.unpack_from('<I', b, q + 4)[0]
                if name < len(ids) and ids[name] == 0x0101021b:
                    typ, val = b[q + 15], struct.unpack_from('<I', b, q + 16)[0]
                    assert typ == 0x10 and val == OLD_CODE, (typ, val)
                    struct.pack_into('<I', b, q + 16, NEW_CODE)
                    done = 1
        p += size
    assert done
    return bytes(b)


def patch_smali(d):
    for f, method, find, repl in SMALI:
        p = d / f
        s = p.read_text(encoding='utf-8')
        i = next(m.start() for m in re.finditer(r'^\.method[^\n]*$', s, re.M) if method in s[m.start():m.end()])
        j = s.index('.end method', i)
        new, n = re.subn(find, repl, s[i:j])
        if n != 1:
            sys.exit('%s %s：要改的地方找到 %d 处' % (f, method, n))
        p.write_text(s[:i] + new + s[j:], encoding='utf-8', newline='\n')


def compile_info(w):
    stubs, out, dex = w / 'stubs', w / 'info', w / 'dex'
    for x in (stubs, out, dex):
        x.mkdir(exist_ok=True)
    base = ['javac', '-J-Dfile.encoding=UTF-8', '-J-Duser.language=en', '-encoding', 'UTF-8', '-source', '11', '-target', '11', '-proc:none', '-nowarn', '-Xlint:-options']
    cp = os.pathsep.join([str(ANDROID), KOTLIN])
    run(*base, '-cp', cp, '-d', stubs, *sorted((APP / 'stubs').rglob('*.java')))
    run(*base, '-cp', cp + os.pathsep + str(stubs), '-d', out, *sorted((APP / 'src').rglob('*.java')))
    def d8(files):
        run('java', '-cp', BT / 'lib/d8.jar', 'com.android.tools.r8.D8', '--release', '--min-api', '35',
            '--lib', ANDROID, '--classpath', stubs, '--classpath', KOTLIN, '--output', dex, *files)
        return (dex / 'classes.dex').read_bytes()
    quiet = [f for f in out.rglob('*.class') if f.name.startswith('QuietChannel') or f.name.startswith('SpatialBridge')]
    return d8(sorted(f for f in out.rglob('*.class') if f not in quiet)), d8(quiet)


def helper(out):
    run(CLANG, '--target=aarch64-linux-android35', '-O2', '-Wall', '-Wextra', '-Werror', '-fPIE', '-pie', '-fstack-protector-strong',
        '-Wl,--build-id=none', '-s', '-o', out / 'audioinfo', APP / 'helper/audioinfo.c')
    # 游戏杜比全景声自检用的探针（module/atmoscheck.sh 调用）
    run(CLANG, '--target=aarch64-linux-android35', '-O2', '-Wall', '-Wextra', '-Werror', '-fPIE', '-pie', '-fstack-protector-strong',
        '-Wl,--build-id=none', '-s', '-o', out / 'atmosprobe', APP / 'helper/atmosprobe.c', '-lOpenSLES')


def record(out):
    rows = ''
    for f in ('LunarisDolby.apk', 'audioinfo', 'atmosprobe', 'quiet.dex'):
        b = (out / f).read_bytes()
        rows += '%s  %s\n' % (hashlib.sha256(b).hexdigest(), f)
        print(f, len(b), hashlib.sha256(b).hexdigest())
    (out / 'sha256.txt').write_text(rows, newline='\n')


def main():
    if sys.argv[1:] == ['helper']:      # 只重编后台小程序，App 保持原样
        helper(APP / 'out')
        return record(APP / 'out')
    w = ROOT / 'app/build'
    shutil.rmtree(w, ignore_errors=True)
    w.mkdir(parents=True, exist_ok=True)
    out = APP / 'out'
    out.mkdir(exist_ok=True)
    src = zipfile.ZipFile(glob.glob(str(ROOT / '一加13官方*.zip'))[0]).read(SRC_IN_ZIP)
    assert hashlib.sha256(src).hexdigest() == SRC_SHA
    (w / 'src.apk').write_bytes(src)
    z = zipfile.ZipFile(w / 'src.apk')
    (w / 'classes3.dex').write_bytes(z.read('classes3.dex'))
    java('com.android.tools.smali.baksmali.Main', 'd', w / 'classes3.dex', '-o', w / 'smali', '-a', '28')
    patch_smali(w / 'smali')
    java('com.android.tools.smali.smali.Main', 'a', w / 'smali', '-o', w / 'new3.dex', '-a', '28')   # 28 写出的格式（039）和原来一样；更高的会写成新格式，手机上打不开
    assert (w / 'new3.dex').read_bytes()[:8] == (w / 'classes3.dex').read_bytes()[:8] == b'dex\n039\0'
    java('com.android.tools.smali.baksmali.Main', 'd', w / 'new3.dex', '-o', w / 'again', '-a', '28')
    # 读回来应和改完的一样；末尾的“= false”这类默认值写不写都一样
    plain = lambda f: re.sub(r'^([.]field [^=]*static[^=]*) = (false|null|0x0)$', r'\1', f.read_bytes().decode().replace(chr(13), ''), flags=re.M)
    for f in (w / 'smali').rglob('*.smali'):
        if f.relative_to(w / 'smali').as_posix() in {x[0] for x in SMALI}:
            continue   # 改过的方法里标签编号会变
        if plain(f) != plain(w / 'again' / f.relative_to(w / 'smali')):
            sys.exit('读回来不一样：%s' % f)
    info, quiet = compile_info(w)
    assert info[:8] == quiet[:8] == b'dex\n039\0'
    (out / 'quiet.dex').write_bytes(quiet)
    helper(out)
    assert 'classes4.dex' not in z.namelist()
    with zipfile.ZipFile(w / 'raw.apk', 'w') as o:
        for i in z.infolist():
            if re.fullmatch(r'META-INF/(MANIFEST\.MF|[^/]+\.(SF|RSA|DSA|EC))', i.filename):
                continue
            data = z.read(i)
            if i.filename == 'classes3.dex':
                data = (w / 'new3.dex').read_bytes()
            elif i.filename == 'AndroidManifest.xml':
                data = patch_manifest(data)
            n = zipfile.ZipInfo(i.filename, (1981, 1, 1, 1, 1, 2))
            n.compress_type, n.external_attr = i.compress_type, i.external_attr
            o.writestr(n, data)
            if i.filename == 'classes3.dex':
                n = zipfile.ZipInfo('classes4.dex', (1981, 1, 1, 1, 1, 2))
                o.writestr(n, info)
        # 2H-7-10a：可选打包 dolby_app_jni 的 cdylib（Rust 纯逻辑 JNI 层）。
        # 未设 DOLBY_APP_JNI_SO 时行为与之前完全一致（向后兼容）。
        jni_so = os.environ.get('DOLBY_APP_JNI_SO', '')
        if jni_so:
            so = Path(jni_so)
            if not so.is_file():
                sys.exit('DOLBY_APP_JNI_SO 指向的文件不存在：%s' % jni_so)
            so_bytes = so.read_bytes()
            if len(so_bytes) < 1024:
                sys.exit('DOLBY_APP_JNI_SO 过小，疑似无效 ELF：%d bytes' % len(so_bytes))
            if so_bytes[:4] != b'\x7fELF':
                sys.exit('DOLBY_APP_JNI_SO 不是 ELF 文件：%s' % jni_so)
            # API 35 要求 .so 未压缩且页对齐：ZIP_STORED + zipalign -P 16（后面已跑）
            n = zipfile.ZipInfo('lib/arm64-v8a/libdolby_app_jni.so', (1981, 1, 1, 1, 1, 2))
            n.compress_type = zipfile.ZIP_STORED
            n.external_attr = 0o644 << 16
            o.writestr(n, so_bytes)
        else:
            print('未设置 DOLBY_APP_JNI_SO，跳过 JNI .so 打包')
    run(ZIPALIGN, '-f', '-P', '16', '4', w / 'raw.apk', w / 'aligned.apk')
    key = Path(os.environ.get('KEYSTORE_PATH', str(APP / 'sign/dolby_pjz110.p12')))
    kpass = os.environ.get('KEYSTORE_PASS', 'dolby_pjz110')
    kalias = os.environ.get('KEY_ALIAS', 'dolby')
    if not key.exists():
        key.parent.mkdir(parents=True, exist_ok=True)
        run('keytool', '-genkeypair', '-keystore', key, '-storetype', 'PKCS12', '-storepass', kpass, '-alias', kalias,
            '-keyalg', 'RSA', '-keysize', '3072', '-validity', '18250', '-dname', 'CN=dolby_pjz110_fix')
    run('java', '-jar', BT / 'lib/apksigner.jar', 'sign', '--ks', key, '--ks-pass', 'pass:' + kpass, '--ks-key-alias', kalias,
        '--v1-signing-enabled', 'false', '--v2-signing-enabled', 'true', '--v3-signing-enabled', 'true', '--v4-signing-enabled', 'false',
        '--out', out / 'LunarisDolby.apk', w / 'aligned.apk')
    run('java', '-jar', BT / 'lib/apksigner.jar', 'verify', '--min-sdk-version', '35', out / 'LunarisDolby.apk')
    record(out)


if __name__ == '__main__':
    main()
