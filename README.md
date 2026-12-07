# Dolby_听澜-15T

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Upstream](https://img.shields.io/badge/upstream-Andrea--lyz%2Fdolby--pjz110--fix-blue)](https://github.com/Andrea-lyz/dolby-pjz110-fix)

「听澜」取声波如水、环绕成澜之意。把完整的杜比全景声音频栈带入一加 15T：AC-4 真 7.1.4 对象渲染、系统空间音频协同、头部追踪。

当前版本：`1.0.0`（`versionCode 100`，模块 ID `dolby_tinglan_15t`）。

---

## ⚠️ 装之前先看这里

### 安装环境（六项全部满足才能装）

| # | 条件 | 具体要求 | 怎么自查 | 不满足 |
|---|---|---|---|---|
| 1 | 机型 | 一加 15T，`ro.product.model` = `PLZ110` | `getprop ro.product.model` | 安装中止 |
| 2 | 系统 | Android 17，`ro.build.version.sdk` = `37` | `getprop ro.build.version.sdk` | 安装中止 |
| 3 | Root | KernelSU，且支持 `ksud initrc` 子命令 | `su -c 'ksud initrc --help'` | 安装中止 |
| 4 | 元模块 | NoMount **2.3.1+**，且为激活状态、驱动有响应 | KernelSU 里看元模块状态 | 安装中止 |
| 5 | 分区 | 存在 `/metadata` 分区 | `ls -d /metadata` | 安装中止 |
| 6 | 环境干净 | 无同名旧模块残留（见下表） | `ls /data/adb/modules/` | 安装中止 |

以上六项由安装脚本逐条校验，任一条不满足立即中止，**不会写入任何文件**。

**为什么要求这么严**：模块通过 NoMount 把整套杜比音频栈（AC-4 解码器、dms 服务、杜比 App、音效库）投影进只读系统分区。它不改分区本身，所以能随时停用还原；但也正因如此，对系统版本与机型高度敏感——换一个机型或系统版本，库名、SELinux 标签、vintf 清单都可能对不上。

`NoMount 2.3.1` 对应 `versionCode >= 785`，可用以下命令核对：

```bash
su -c 'grep versionCode /data/adb/modules/nomount/module.prop'
```

**一加 13（PJZ110）用户请用上游原版**：[Andrea-lyz/dolby-pjz110-fix](https://github.com/Andrea-lyz/dolby-pjz110-fix)。本仓库只适配 15T，把本模块装到一加 13 上会被拒绝；反过来把上游 PJZ110 版装到 15T 上，会因为 spatializer 库名与 SELinux 标签不匹配导致**空间音频无法激活**。

**其他任何机型（含一加其他型号）都不要装。** 本模块往系统分区投影整套杜比音频栈，机型不匹配可能出现音频服务反复重启、无声、开机异常。虽然 NoMount 机制可以停用卸载还原，但没必要拿主力机冒险。

安装脚本检测到这些目录会拒绝安装并提示。

### 出问题怎么退

1. KernelSU 管理器里**停用**模块 → 重启（音频栈立即还原系统原状）
2. 或直接**卸载**模块 → 重启
3. 系统 OTA 升级后模块会自动停用，重装即可

### 已知限制

- **`audioinfo` 辅助程序缺失，日志会报错**

  **现象**：日志出现 `audioinfo.sh[18]: .../audioinfo: inaccessible or not found` 并重复十次后显示「STOP 小程序反复退出」；杜比 App「高级 → 通知显示音频信息」开关无效。

  **原因**：`audioinfo` 是一个原生二进制（源码在 `app/helper/audioinfo.c`，634 行，需 Android NDK 的 clang 交叉编译）。它由上游 `build_app.py` 编译并放进 `app/out/`，同时还会重新签名杜比 App 生成 `quiet.dex`。本仓库构建时**跳过了 `build_app.py`**，直接用底包原始 APK，因此 `app/out/` 里只有记录期望哈希的 `sha256.txt`、没有实际文件，安装时 `chown` 这一步就报了 `No such file or directory`。

  **启动脚本仍会尝试拉起它**：`initrc/dolby.rc` 里注册了 `mio-dolby-info` 服务，开机执行 `audioinfo.sh`，脚本发现二进制不存在 → 退出 → init 按服务重启策略重试 10 次 → 放弃并记「STOP 小程序反复退出」。这段重试就是日志刷屏的来源。

  **影响范围**：只影响「通知显示音频信息」这一个功能。杜比解码、7.1.4 渲染、空间音频、头部追踪全部不依赖它，**出声完全正常，无需处理**。

  **要彻底消除**：装 Android NDK（`build_app.py` 默认找 NDK 29）+ JDK 21 + Android SDK + jadx + kotlin-stdlib，执行 `python3 build_app.py` 生成 `app/out/` 三个文件后重新打包。或在 `config.conf` 里把 `AUDIO_INFO` 设为 `0` 关闭该功能（可让脚本不再反复尝试）。
- 未测：有线 USB-C 耳机

---

## 这个模块做什么

把一加 13 上那套完整的杜比音频栈（AC-4 解码器、dms 服务、杜比 App、音效库）通过 NoMount 投影进一加 15T 的只读系统分区，并针对 15T 的差异做了修正。

| 能力 | 说明 |
|---|---|
| **AC-4 真 7.1.4 对象渲染** | 解码核心自带的混音只到 5.1；本模块以对象模式解出全部动态对象与三维坐标，自行渲染成 12 声道交给系统空间音频 |
| **系统空间音频协同** | 耳机空间音频开启时多声道 E-AC-3 以 12 声道输出；解码器自动停用自身虚拟环绕，避免双重渲染 |
| **头部追踪** | 配合手机自带 Space Audio，转头时声场跟随 |
| **杜比音效与解码** | AC-4 / AC-3 / E-AC-3 解码，杜比 App 完整功能 |
| **零新建系统目录** | 开机分两步校验，不留挂载痕迹；开机失败或系统更新自动停用 |

详细技术原理见 [CHANGELOG.md](CHANGELOG.md) 与上游文档。

## 署名与版权

本仓库是多层协作的产物，著作权归属如下：

| 层级 | 作者 | 贡献 |
|---|---|---|
| 原始模块 | **科比** | 「一加13官方c17103杜比全景+解码器」KSU 模块的原始制作者，整合杜比音频栈 |
| 修复与增强 | **Andrea-lyz** | 适配 PJZ110 / NoMount，开发 AC-4 7.1.4 对象渲染、崩溃修复、空间音频协同、头部追踪 3D 页 |
| 一加 15T 适配 | **RUI2580** | 适配 PLZ110：修正 spatializer 库名、修复 SELinux 标签、机型白名单收窄 |

完整归属链条与第三方著作权说明见 [ATTRIBUTION.md](ATTRIBUTION.md)。

> **免责声明**：本仓库 Git 源码树仅包含原创的补丁代码、脚本、测试工具与文档，**不包含**签名私钥、OEM 系统库与杜比专有二进制。杜比相关库、ColorOS 组件、高通 HAL 的著作权归各自所有者（详见 [ATTRIBUTION.md](ATTRIBUTION.md)）。底包需自行从上游 [upstream-base Release](https://github.com/Andrea-lyz/dolby-pjz110-fix/releases/tag/upstream-base) 获取。

## 一加 15T 适配说明

本仓库在上游 PJZ110 版基础上，针对一加 15T（PLZ110）做了三处适配：

| 问题 | 现象 | 修法 |
|---|---|---|
| spatializer 库名后缀 | 配置写 `libOplusSpatializerAidl_DKY.so`，PLZ110 只有 `libOplusSpatializerAidl.so` | 改配置库名为无后缀版本 |
| SELinux 标签错误 | 配置被标 `system_file`，audio HAL 报 `XML_ERROR_FILE_NOT_FOUND` | 开机最早期 + 服务阶段双重 `chcon vendor_configs_file:s0` |
| 机型白名单 | 脚本硬校验 `PJZ110`，15T 拒绝安装 | 改为仅 `PLZ110` |

能跨机型复用是因为两台机器的媒体框架同源：`liboplusmediaplayerservice.so` 与 `libmediaplayerservice.so` 的 SHA256 与 PJZ110 完全一致，补丁偏移直接命中。

**已知限制**：PLZ110 上没有 `libasphere.so` 与 `libOplusSpatialRecordAidl.so`，OPLUS 自家的「音景 / 空间录音」效果不可用，不影响杜比全景声。

---

## 主要修改与技术亮点

1. **AC-4 真 7.1.4（12 声道）全景声对象实时渲染**（`patch/hook_ac4.c`）
   - 杜比移动端 AC-4 解码核心自带的声道混音最高只到 5.1，但对象输出模式（`max=0x2fff, endp=0x2f00`）可完整解出全部 20 个动态对象 + LFE 与每帧 OAMD 三维坐标元数据。
   - **不修改杜比解码核心本身**：仅在包装层 `.text` 末尾空白（`0x2e25c0..0x2e4000`，占用 6,688 / 6,720 字节，零重定位、零 `.data`/`.bss`）嵌入纯整数 Q14 OAMD 解析器 + Dolby 房间盒恒功率 7.1.4 渲染器（支持床声道、三维坐标与高度、5/7 点恒功率声场扩散、样本级渐变与软限幅），输出 7.1.4（`0x2d63f`）给手机空间音频做头部追踪。
   - 播放中切换耳机/扬声器自动在 7.1.4 与双声道间热切换；支持 `debug.mio.dolby.ac4mc` 动态控制（开机由 `config.conf` 的 `AC4_MC` 控制）。
   - 没有对象的 AC-4（如 QQ音乐、Amazon Music 的 IMS 预渲染双耳立体声）：第一帧解完看 OAMD，只有前左右两个床就整首只交 2 声道（从第一帧起定下，不中途切换，避免播放器炸音），不再套进 12 声道壳子被空间音频二次处理。
2. **修复 AC-4 解码服务随机崩溃**（`build.py` / `AC4DEC_FIX`）
   - 修复 `libcodec2_soft_ac4dec_dolby.so` 误调 E-AC-3 同名符号 `initexecparams` / `displaybanner` 导致越界写坏内存的问题。
3. **配合系统空间音频与 AC-3 / E-AC-3 支持**（`patch/nuplayer.S`、`patch/hook_dms.c`、`patch/hook.c`、`module/player.sh`、`module/spat.sh`）
   - 耳机空间音频开启时，多声道 E-AC-3 以 12 声道输出给 Spatializer；空间音频正在处理时解码器自动停用自身虚拟环绕，避免双重环绕。
   - 蓝牙设备切换时同步通知杜比音效核心与解码器。
4. **NoMount 零新建目录与开机保护体系**（`module/`）
   - 早期分步校验 + 启动前切换 NoMount 规则，开机后无残留挂载；开机失败或系统更新自动停用。
   - 不新建 `/system_ext/lib64/dolbyaidl`、`/vendor/etc/dolby`、`/system_ext/priv-app/LunarisDolby` 等目录，避免上级目录链接数异常。
   - 崩溃自动存档（`crash.sh`、`codeclog.sh`）。
5. **杜比 App 修复与实时音频信息通知**（`app/src/`、`app/helper/audioinfo.c`）
   - 修复切场景与“按设备记忆音效”把未修改项覆盖为“关”、破坏场景出厂调音的问题。
   - 新增“通知显示音频信息”（蓝牙编码、解码器、声道、位深、采样率、空间音频/杜比状态及当前音效场景）。
   - 通知区分 AC4 IMS 与 AC4 A-JOC（读文件头 `dac4`，A-JOC 显示对象数；读不到文件时按解码器第一帧的判断标 IMS）；只认真在解码的 AC4 解码器、真在用系统播放器的应用，不再显示备着的解码器或别的应用暂停着的歌。
   - 按应用切换音效改看正在播放的应用：切到后台继续放不再退回默认；停止播放后回到可设置的「默认音效」。
   - 修复主页音效轮播上下滑动时把音效改回“动态”；均衡器曲线改为长按控制点后拖动，避免滚动时误触。
6. **头部追踪 3D 可视化页**（`app/src/org/lunaris/dolby/headtrack/`、`app/src/org/lunaris/dolby/info/SpatialBridge.java`）
   - 系统空间音频头部追踪开着时，底栏自动出现第 4 页「追踪」（高级页可设为始终显示）：3D 人头 + 双层斐波那契球面点阵 + 按当前声道格式摆放的声道胶囊，转头时对应方向的点阵实时高亮。
   - Root 原生桥（由 `audioinfo` 按需拉起）注册系统 `HeadToSoundStage` 姿态回调，60Hz 直读真实姿态；「归中校准」同步调用系统 `recenterHeadTracker()`。
   - 「同步驱动耳机听感」：手动拖拽、自动演示或点击声道胶囊锁定方位时，通过 `setSpatializerGlobalTransform` 实时转动耳机里的真实声场；离开页面、退后台或进程退出时自动清零复原。
   - 用法、数据链路与实现细节见下方 [头部追踪 3D 可视化页](#头部追踪-3d-可视化页)。

完整技术演进与真机测试记录见 [CHANGELOG.md](CHANGELOG.md)。

---

## 头部追踪 3D 可视化页

杜比 App 底栏的第 4 页「追踪」，把手机自带空间音频的头部追踪实时画成 3D：人头 + 入耳式耳机居中，周围是双层斐波那契球面点阵，声道按当前播放格式摆成胶囊（没有播放时显示 7.1.4 参考布局）。转头时，正对着的方向点阵外凸、变色、发光，其余点退后。

### 使用

- **入口**：系统设置里打开空间音频和头部追踪后，底栏自动出现「追踪」；关掉头追时如果正停在这一页，会自动回到首页。想在没有耳机时预览，可在“高级”→“头部追踪可视化”打开「始终显示头部追踪页」。
- **需要**：Root（模块自带的 `audioinfo` 以 root 运行）；耳机支持头部追踪（系统里有 `android.sensor.head_tracker` 传感器）。没有头追传感器时自动进入手动模拟。
- **画面操作**：

| 操作 | 效果 |
|---|---|
| 单指拖动 | 未开模拟时转动观察视角；开了「手动拖拽模拟转头」时模拟转头。两种情况都是“朝向你的那一面跟着手指走”，任何视角一致 |
| 双击画面 | 视角复位；模拟中同时把头转回正前方 |
| 点声道胶囊 | 锁定该方位：画面中的头转向这个声道并停住，从头部中心引出射线；再点一次解除。LFE 没有方向，只高亮不锁定 |
| 右上角「归中」 | 画面归零，并调用系统 `recenterHeadTracker()`，耳机里的声场一起归正 |
| 右上角「切换视角」，或控制卡片里的三段切换 | 正面中置（相机在中置声道一侧，正对听者）/ 后上听音 / 顶视雷达 |

- **开关**：

| 开关 | 说明 |
|---|---|
| 手动拖拽模拟转头 | 用手指代替真实转头 |
| 自动环视摆头演示 | 自动左右环视、轻微抬头低头；和上一个开关互相独立，都开时拖动会临时接管，停手约 1.4 秒后演示从当前角度接着走 |
| 同步驱动耳机听感（Root） | 默认开。模拟、演示或锁定声道时，耳机里的真实声场跟着画面转（例如锁定 L，左声道转到正前方）；实时追踪下锁定也生效，真实转头叠加在上面 |
| 固定声场（头动点阵不动） | 默认是头固定、点阵随头转；打开后反过来，声场不动、头模转 |

### 数据链路

```
系统 Spatializer（audioserver）
   │  ISpatializerHeadToSoundStagePoseCallback：每帧 HeadToSoundStage 姿态（含系统自动回正）
   ▼
SpatialBridge（root，app_process + quiet.dex）
   │  一行一帧 "P rx ry rz"  ←→  App 指令：R 回正 / G rx ry rz 转动声场 / C 清零 / Q 退出
   ▼
audioinfo（抽象 socket，只认杜比 App 的 uid） ── spatial_bridge 命令 fork 出 SpatialBridge，连接直接交给它
   ▼
杜比 App：HeadTrackController → HeadTrackPageView / HeadTrack3DView
```

- **实时姿态**：优先走上面的原生桥，约 60Hz，和耳机里听到的声场同一份数据。桥不可用时依次退回：App 直接注册 `TYPE_HEAD_TRACKER` 传感器 → 通过 `audioinfo headpose` 轮询 `dumpsys sensorservice`。
- **状态**：`audioinfo spatial` 摘取 `dumpsys media.audio_policy` 的 Spatializer 段（级别、头追期望/实际模式、自动回正阈值、最近一次系统回正），用来决定底栏是否显示“追踪”，并让画面跟着系统自动回正；声道格式与编码复用“音频信息”通知的 `flinger` / `codecs` 解析，每 2 秒刷新；AC4 用 `audioinfo ac4` 去掉只是备着、不在解码的解码器（结果缓存，最多 6 秒问一次）。
- **耗电**：只有这一页可见且 App 在前台时才拉起原生桥、注册传感器和轮询；切走、退后台立即全部停掉。
- **声场复原**：`spatial_bridge` 是 `audioinfo` 里唯一会改动系统声场的命令。关开关、离开页面、退后台、连接断开、桥进程收到 SIGTERM 或退出时，都会把 `GlobalTransform` 清零并注销回调；桥重连后自动补回当前锁定/模拟的角度。
- **坐标系**：系统头追按 AOSP libheadtracking 约定（+X 前、+Y 左、+Z 上），画面世界系为 +X 右耳、+Y 头顶、-Z 正前；两者互转在 `QuatMath.fromHeadTrackerVec` / `toHeadTrackerVec`，由 `tests/java/HeadTrackTest.java` 覆盖（含“锁定后被锁声道正对鼻尖”“推给系统的变换往返一致”）。

### 实现位置

| 文件 | 作用 |
|---|---|
| `app/src/org/lunaris/dolby/headtrack/HeadTrackNav.java` | 被 smali 补丁调用的入口：页数（3/4）、页码↔路由、第 4 页内容、底栏第 4 个图标、读取 Compose 动态配色 |
| `app/src/org/lunaris/dolby/headtrack/HeadTrackController.java` | 全局单例：空间音频状态、底栏显隐、原生桥会话（带会话编号防竞争）、传感器/轮询兜底、耳机声场姿态保持与重发 |
| `app/src/org/lunaris/dolby/headtrack/HeadTrackPageView.java` | 页面布局、开关、状态胶囊与提示文字，决定何时驱动耳机声场 |
| `app/src/org/lunaris/dolby/headtrack/HeadTrack3DView.java` | Canvas 3D 渲染（`drawVertices` 头模 + 点阵 + 声道胶囊）、拖动/点击/锁定、自动演示 |
| `HeadMesh.java` / `ChannelLayout.java` / `QuatMath.java` / `SpatialStatus.java` | 头模网格、声道摆位与锁定角度、四元数数学、`dumpsys` 解析（都不依赖安卓类，可在电脑上单测） |
| `app/src/org/lunaris/dolby/info/SpatialBridge.java` | root 侧原生桥（打包进 `quiet.dex`） |
| `app/helper/audioinfo.c` | `spatial` / `headpose` / `spatial_bridge` 三条命令 |
| `build_app.py` 的 `SMALI` 表 | 改 `NavigationKt`（页数、路由、第 4 页、切页协程）与 `FloatingNavToolbarKt`（第 4 个图标、公开 `NavToolbarItemBridge`） |

---

## 致谢

- 科比：原「一加13官方c17103杜比全景+解码器」KSU 模块
- [hardware_dolby_OP13](https://github.com/Andrea-lyz/hardware_dolby_OP13) / LunarisDolby 上游参考
