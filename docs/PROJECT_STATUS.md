# 项目状态与工程约定（PROJECT_STATUS）

> 定位：给后续接手的工程师与 AI 单一事实入口，集中记录 crate 职责、真机验证口径、踩坑纪律与保留决策，避免重复踩坑。
> 维护方式：手动维护（随大阶段收尾同步更新；`CHANGELOG.md` 不逐阶段记录 `2H-` 编号，故阶段状态不写 CHANGELOG，统一写本文件）。
> 最近更新：2027-01-02（2H-7-12-6 后，基线含 PR #30 `main=c0f6b06` + PR #31 A 段实现 `main=5035971`；同日完成 15T 1.0.2 换签发布回归）。

---

## §1 当前架构总览

### 1.1 Workspace crate 职责与迁移状态

删除旧 `rust_bridge/rust/ac4_mix_rs`（原回滚基准，已于 2H-7-12-1 移除）后，根 `Cargo.toml` workspace 共 **12 个成员 crate**（清理前 13 个）：

| Crate | 路径 | 职责 | 状态 |
|---|---|---|---|
| `ac4_tools` | `crates/ac4_tools` | AC-4 采样混合数值核心 `ac4_mix`（static/ramp/JSON）与 CLI 辅助 | 核心已 Rust 化，CI host 测试全绿 |
| `ac4_py` | `rust_bridge/rust/ac4_py` | PyO3 绑定（包名 `ac4_mix_rs._native`），提供 `Ac4Stream` 流式批量后端 `rust3` | **生产默认**（`tests/ac4core/render_714.py`） |
| `dolby_common` | `crates/dolby_common` | 纯 std 音频数学原语（dB/增益/量化等，`src/math.rs`） | 共享基础库，CI 通过 |
| `dolby_app` | `crates/dolby_app` | App 纯逻辑 Rust 迁移主体（AudioNames/AudioText/PlaybackFormat/AudioDump/Ac4Dsi/Ac4Probe/AxisCalibration/QuatMath/playing_codec D′ wire 等） | 已大规模迁移，golden 逐位对拍 + 真机 A/B 通过 |
| `dolby_app_jni` | `crates/dolby_app_jni` | 手写零依赖 `extern "C"` JNI 胶水层（CI `llvm-nm` 校验 19 个 JNI 导出符号） | 已接入 Android 真机，APK 级验证通过 |
| `audioinfo_rs` | `crates/audioinfo_rs` | Rust 版音频状态采集 helper（对应 `app/helper/audioinfo.c`） | CI C/Rust parity 通过 |
| `atmosprobe_rs` | `crates/atmosprobe_rs` | Rust 版 Atmos 探测 helper（对应 `app/helper/atmosprobe.c`） | CI ARM64 交叉编译通过 |
| `spatializer` | `crates/spatializer` | 空间化渲染内核与 JSON/ramp parity | CI parity 测试通过 |
| `dolby_module` | `crates/dolby_module` | 模块侧 Rust 组件（刷入/配置辅助逻辑） | 部分迁移；挂载/preinit 相关 shell 保留（见 §5） |
| `hook_verify` | `crates/hook_verify` | Hook 二进制 patch 离线校验（`verify.rs`/`load.rs`/`a64sim.rs`/`slice.rs` 等） | A 段 29 项已实现 + 切片 fixture CI 门禁真跑（见 §4-#3 与 §2 验证矩阵） |
| `xtask` | `crates/xtask` | 仓库构建/打包任务入口（`cargo xtask`） | 构建辅助在用 |
| `ac4_js` | `crates/ac4_js` | AC-4 相关 JS/WASM 侧实验 crate | 当前仓库无消费者（保留） |

Android App 侧 JNI 桥接类（`app/src` 下实测共 **6 个** `*Native.java`；2H-7-12-0 报告曾按 7 估算，以本清单为准）：`AudioNamesNative`、`AudioFormatNative`、`Ac4ProbeNative`、`AudioDumpNative`（info 包）与 `QuatMathNative`、`AxisCalibrationNative`（headtrack 包）。`PlayingCodec`/`CodecClientsCodec`/`ExtractorsCodec`/`SourceCodec` 为 package-private 纯 Java wire 编解码辅助，不含 native 方法。原 Java 权威实现（`AudioDump`/`PlaybackFormat`/`AxisCalibration` 等）保留作对照与 fallback，不删。

### 1.2 三口径进度百分比（主观工程估算，非代码行数指标）

| 口径 | 进度 | 口径定义 | 主要扣分项 |
|---|---:|---|---|
| 纯逻辑迁移 | **~91%** | Java/Python 纯函数/纯数据逻辑迁移到 Rust 并在 host 逐位对拍 | AudioDump 非闭环辅助方法、拆轨/文件离线工具链、少量辅助解析仍留 Java/Python |
| 工程化 | **~88%** | CI 自动化覆盖（cross-compile / parity / 19 项 JNI 符号全覆盖 / Java 单测 / verify_deploy）、`.so` sha256+commit manifest、R8 keep 预置与 CI 守卫、临时产物/ref 清理与校验脚本、文档同步 | R8 shrinker 本体未启用（规则已预置）、文档需手动同步（详见 §4） |
| Android 集成可上线 | **~88%** | 真实 Android 进程内 JNI 加载、`PlaybackReader` 闭环切换、真机端到端验证 | 未正式开启 R8/ProGuard（启用前需补 Native keep 规则）、5 批次以外非闭环路径留 Java、真机长期灰度/热更回归仍需按发布节奏做 |

---

## §2 已完成验证矩阵与批次命名对照

| 验证批次 / 阶段 | 范围 | 环境 | 结果 | 说明 |
|---|---|---|---|---|
| 2H-7-10a/b/c-0/1（早期批次 1 基础） | QuatMath / AxisCalibration / AudioNames.codecKind / AudioFormat.compat / resolve | host + 真机 JNI | 通过 | 首批 8 个 JNI（`AudioNamesNative` 1 + `QuatMathNative` 3 + `AxisCalibrationNative` 2 + `AudioFormatNative` 2） |
| 2H-7-10c-2（批次 1 接线） | `PlaybackReader` 前 4 处切 Native（分支 stage-2h7-10c2，PR #21） | host CI + 后续真机 | CI success | 开启「Java 原实现保留作 fallback」模式 |
| 2H-7-10c-3（批次 2） | `HeadTrackController` 切 `AxisCalibrationNative`（PR #22） | host CI + 后续真机 | CI success | 修复 host `target/release/libdolby_app_jni.so` 自动构建供 `tests/run_java.py` 加载 |
| 2H-7-10c-5a | `Ac4ProbeNative.probedCodec`（PR #23） | host CI + 真机累积 | CI / 真机通过 | 厂商 AC4 codec 探测判定 |
| 2H-7-10c-5b / 2H-7-10c-5b-2（批次 5b） | `AudioFormatNative.resolveFull` 完整链 + Source D′ wire（PR #24） | host CI + 真机 | CI success；真机 5 批 **1,525,719 项 / 0 失败** | 见下方「5c 数字口径防混写」 |
| 2H-7-10c-5c（历史命名：早期一次 smoke） | 5b 之前的临时分支真机冒烟（11:45） | 真机 app_process | **1,530,936 pass / 0 fail** | 仅记录历史事实，**不与 1,525,719 相加或互换**；正式 5c 三函数评估结论见 §4 |
| 2H-7-10c-6（PR #24 归档真机 A/B 正式名） | 批次 1/2/5a/5b 累积真机回归 | 真机 | **1,525,719 项 / 0 失败**（归档摘要 5 批次口径） | 与上一行是不同运行/统计口径 |
| 2H-7-11-4a（PR #25） | Playing P1/PL1 wire + `PlayingCodec` + 5 JNI（parse/key/main/parseMain/playerExclusive） | host CI（466 golden + Java 单测） | CI success，合并 main `b5a91f4` | golden 存 **wire 明文**，不包外层 hex |
| 2H-7-11-4b（PR #26） | CC1/EX1（CodecClients / Extractors，嵌套 Source D′ hex 一层）+ `PlaybackReader` 剩余 5 处 | host CI | CI success，合并 main `1c8c3d2` | `AudioDumpNative` 共 10 个 native 方法 |
| **2H-7-11-4c**（函数级累积真机 A/B） | 4a + 4b 全部 JNI + 既有批次回归抽样 | 真机 PLZ110 `app_process` 直跑包内 .so | **578 pass / 0 fail** | 首轮 267 失败为 harness 表示域错误（`"-"` vs null、3 槽 vs 4 槽），修正 harness 后 578/0；非产品 bug |
| **2H-7-11-5**（APK 级 smoke） | 真实 Android 应用进程内 `PlaybackReader` 端到端、包内 nativeLibraryDir `.so` 加载、真实 daemon 数据 5 轮 oracle | 真机独立测试包 `org.lunaris.dolbx`（自签、同长改包名） | **407 pass / 0 fail**（`ok=true`） | 官方 `org.lunaris.dolby` 不覆盖、卸载测试包后官方 APK SHA256 不变；测试用临时 socket 重定向与独立临时 helper，验证后全清 |
| **2H-7-12-6（A 段切片门禁）** | A 段 29 项完整性检查：切片 fixture + `ByteSource` 抽象 + `run_integrity_with` + CI 红灯步骤 | host CI（NDK 29 `llvm-objdump`；本机 WSL llvm-16 亦实测通过） | **29 checks passed**（`integrity: 29 checks passed`） | 29 = 13 条静态检查 + 2 处循环各 8 项；对应 21 个「允许改动地址」（14 固定 + 7 `CLIENT` 键）。fixture `integrity_slices.txt` 仅 15.7KB（21 个字节窗口 + 内嵌 HOOK 6712B，**不含整库**，不外泄私有库）。**覆盖边界**：`kind_of` 需 NDK `llvm-objdump` 反汇编，CI 有 NDK 29 可跑；本机无 NDK 时仍 `Skipped`。真实 .so 路径保留本机手动 |
| **15T 1.0.2 换签发布回归** | `build_app.py` 重建+release 签名 APK 并嵌入 Rust JNI → `build_plz110.py` 打 1.0.2 模块 → KernelSU 真机安装、换签迁移、两次重启 | 真机 PLZ110 / Android 17 / KernelSU + NoMount | **通过**：APK `dbe3d342…` 55150844B（versionCode 27 / versionName `20260818→20261208`），cert SHA-256 `ef316ef1…`；模块 1.0.2/134 `1.0.2.zip` sha256 `b1535bb6…`；活动包 code 27、`signatures=[c1cb2958]`、User0 `installed=true`；三处 APK 同 sha256；`DolbyActivity` 冷启动 257ms 前台且无崩溃，maps `r-xp 033fb000 ... base.apk`（内嵌 JNI RX）；`audioinfo` helper 进程在跑、四个 `mio-dolby-*` service running、`mHasSpatializerEffect:true` / `isSpatializerEnabled:true`、flinger `type 7 (SPATIALIZER)` + Dolby `Effect ID 59`；`app-install.log` 显示相同 APK 无需重复安装 | 旧包为上游调试签名 `47f1bf86…`，`pm uninstall --user 0` 后旧 `/data/app` 仍在→`INSTALL_FAILED_UPDATE_INCOMPATIBLE`；改 `pm uninstall org.lunaris.dolby` 完整清除后自动安装成功。未在 release 包重跑 407 项独立包 smoke（同一 Rust `.so` sha `380716ca…`）；本机 AudioFlinger/NUPlayer 版本不匹配导致的已知 `ATMOS_GAME 3 fail` 与 NUPlayer SKIP 仍在，非换签引入。细节见 CHANGELOG 1.0.2 与 `_realdevice_evidence/switch_sign/` |

### 命名对照表（防歧义）

- `2H-7-10c-2` → PlaybackReader 批次 1（4 处）接线；`2H-7-10c-3` → HeadTrackController 批次 2 接线；`2H-7-10c-5a` → Ac4ProbeNative 批次 5a；`2H-7-10c-5b` → resolveFull 批次 5b。
- `2H-7-10c-6` → PR #24 归档的批次 1/2/5a/5b 累积真机验证正式命名。
- 历史口语里的「5c」有两种用法：① 早期一次临时 smoke（1,530,936 项）的标号；② 正式阶段 `2H-7-10c-5c` 的三函数**只读评估**（结论：判不切、已关闭，见 §4）。引用时必须写清是哪一种。
- `2H-7-11-4a` / `4b` → AudioDump 对象族（Playing 族 / CodecClients+Extractors 族）；`4c` → 函数级真机累积（578/0）；`2H-7-11-5` → APK 应用进程级 smoke（407/0）。

---

## §3 工程约定与踩坑教训（接手必读）

1. **临时 workflow / 产物必须绑定源码身份**：临时分支用 `workflow_dispatch` 触发时，`inputs.ref` 或 checkout ref 必须显式固定，不能默认落到 default branch；下载 `.so` / APK artifact 时必须核对 **commit SHA 归属** 与 **sha256sum**。本仓踩过两次坑：`2H-5-2` 拿到 stub 二进制、`2H-7-10c-5c` APK 打进了旧 commit 的 `.so`。非默认分支上的新 workflow 文件无法被 `gh workflow run <file> --ref branch` 找到（GitHub 404），需走临时 `push` 分支触发并在 workflow 内断言 SHA。
2. **A/B 归一化方向约定（只能往同一规范域归一，不跨域反向乱比）**：
   - **方向：Java 对象域 → wire 域**（如 `PlayingCodec.toWire(...)`、`SourceCodec.encode(...)`），与 Native 返回的 wire 明文直接比；`null` ↔ 约定哨兵（`main`/`parseMain` 无候选为字面量 `"-"`，`<null>` 仅用于 TSV 标记 null）。
   - **不要反向**把 Native wire 解码回 Java 对象再跟另一个期望对象比引用：`AudioDump.Playing` / `CodecClients` / `Extractors` **未重写 `equals`**，对象引用比较必然误报，必须比 `toWire` 或逐字段值。
   - **不跨 API 版本混比槽位数**：`AudioFormatNative.resolve` 返回 3 槽 `{kind, decoder, inferred("1"/"0")}`，`resolveFull` 返回 4 槽 `{hex(kind), hex(decoder), Source D′ hex 或 -, "true"/"false"}`——对拍时先确认调的是哪个 API（4c 首轮 257 个 resolve 失败即源于拿 3 槽结果对 4 槽期望）。
   - **golden 存 wire 明文，不包外层 hex**：5b 曾把 golden 期望存成 `hex(D′)` 而线上 wire 传 `D′` 明文，造成 5b-1 gate FAIL。`audiodump_wire_golden.tsv` 起统一：期望列 = wire 明文，只有自由文本 dump 输入列才 hex(UTF-8)；嵌套含 FS 的对象（如 Extractors 里的 Source）在 wire 内 hex 一层防分隔符冲突。
3. **JNI 入口硬性写法**：所有手写 `extern "C"` JNI 导出必须用 `catch_unwind(AssertUnwindSafe(...))` 包裹，Rust panic 不得穿过 JNI 边界；入口先判 `env.is_null()` / `env` 空返回对应 `null`/`0`；Java 字符串沿用现有 modified UTF-8 `string_from_jstring`/`make_string` 辅助，不为新功能引 `jni` crate 等外部依赖。返回 `boolean` 无法表达「调用失败」，需用 Java 原函数兜底复核（如 `playerExclusive` 的 false 分支复核纯字符串）。
4. **临时验证改动必须可还原、不进生产；正式换签发布按授权执行**：
   - 临时验证优先用 `app_process` 直跑类或**同长改包名的独立自签包**（如 `org.lunaris.dolby` → `org.lunaris.dolbx`）安装测试，验完 `adb uninstall` 并核对生产包 APK SHA256 不变；临时验证仍不得覆盖生产包或动 `/system` 分区。
   - **正式换签发布（2027-01-02 用户明确授权 15T 1.0.2 首次执行）**：只允许用固定 release keystore 签名的构建产物；先备份现网模块 tar 与旧 APK、记录旧包路径/版本/签名，本机 `apksigner verify` 验签，再经 KernelSU 安装新模块。对 `UPDATED_SYSTEM_APP` 换签迁移必须**完整卸载旧 `/data/app` 覆盖包** `pm uninstall org.lunaris.dolby` 并确认旧目录消失后重启/重装（实测 `--user 0` 只改用户标记，重启后旧包仍被加载并报 `INSTALL_FAILED_UPDATE_INCOMPATIBLE`）。回滚 = 模块 APK 换回旧版 tar + `pm uninstall org.lunaris.dolby` + 重启。换签后的每次发版必须沿用同一 keystore（本机仓库外备份 + GitHub Actions secrets `APK_KEYSTORE_B64/APK_KEYSTORE_PASS/APK_KEY_ALIAS`），私钥/口令绝不入库。
   - 若 daemon 按 `/data/data/<官方包>` 属主 uid 鉴权（`audioinfo.c` `SO_PEERCRED` + `stat(APP_DATA)`），独立测试包会被拒（4d 首轮 2 个 APK 内 `realPlaybackReader` fail 的根因）。解法：仅对测试 APK 把 `InfoClient` socket 名替换为测试专用名（如同长 `dolby_pjz110_audiodlx`），配同改 socket 名的**临时** helper 二进制与官方相同启动参数启动，官方 `audioinfo`（官方 socket）全程不动；测完杀临时 helper、删临时文件、卸测试包。
5. **已关闭的决策不再反复重开**：
    - **5c 三函数判不切（关闭）**：`AudioDump.ac4DecoderKind(String)` 仅在厂商 AC4 探测守卫内的冷诊断分支调用；`AudioDump.ac4SoleNoObjects(String)` 仅 5 行旧库回退分支；`AudioNames.compressed(int)` 返回 `String` 且实现只是 `tableswitch` 返回常量池字面量，走 JNI 新建 String 再判 `!= null` 净收益为负。三者在 `PlaybackReader` 中**保留 Java 原调用**。
    - **`QuatMathNative` 的 3 个数学 JNI（angleBetween/conjugateTransform/slerp）无 Java 侧调用方仍保留导出**：属于 2H-7-10 首批设计的坐标变换 JNI ABI 契约（`AxisCalibration` 已使用同 crate 能力，3 个纯函数已在 Rust 侧有完整对拍、体积开销极小且 CI `llvm-nm` 固定校验）。清理时不要当成「无 Java 调用 = 死代码」误删，除非先同步改 CI 符号清单与 ABI 文档。
    - **JNI null 入参语义**：Java 原 `AudioDump.parse(null)`/`main(null)` 抛 NPE；Native 入口收到 null 返回 `null` 哨兵触发 Java fallback，属刻意安全适配而非行为不一致（已在 `wire_format.md` 记录）。
6. **绿色空跑（green but didn't run）**：测试体第一行 `return` 会让 `test result: ok` 但实际**从未执行**，这是假通过。PR #31 的 `run_integrity_passes_on_real_fixtures_when_present` 即此模式（fixture 缺失时直接 `return`，CI 绿但 A 段没跑）。修法：fixture 缺失时**显式 fail 或 skip**，不能静默 `return`；或加 CI 门禁用 `grep` 确认真跑输出（如 `grep "integrity: 29 checks passed"`）——见 2H-7-12-6 的 `Verify A-segment integrity slice gate (red light)` 步骤。
7. **报告跑在验证前面**：PR #31 报告称「CI 有 NDK，A 段全量实跑」失实——NDK 只提供 `llvm-objdump/objcopy`，而 A 段 `word(LIB,…)`/`branch_to(LIB/ORIG,…)` 需要 Dolby 私有库 `libcodec2_soft_ac4dec_dolby.so` 的真实字节，CI 无该 fixture。该失实由 2H-7-12-5 核实暴露。**教训**：严格区分「代码实现」与「验证通过」，先拿到运行证据再报告，不要把「有工具链」当成「有数据源」。
8. **项数口径精确化**：`21 项` ≠ `29 checks`。**21** 是「允许改动地址数」（14 个固定地址 + 7 个 `CLIENT` 键），**29** 是 check 总数（13 条静态检查 + 2 处循环各 8 项）。写报告/文档时不要串味，否则会像 PR #31 那样把「21 地址数」误写成「21 项实现」。

---

## §4 待办清单（1–10 编号保持稳定；#1 部分完成，#2/#3/#5/#6 已完成，#4/#9 持续项）

1. **R8/ProGuard keep 规则（规则与 CI 守卫已补齐；启用 shrinker 本体仍待办）**：已新增 `app/proguard-rules.pro`，对全部 6 个 `*Native` 类写 `keep class <fqcn> { *; }`；`tools/artifact_guard.py r8-keep-check` 已进 CI，自动核对 `app/src` 下所有 `*Native` 类及 native 方法声明均被规则覆盖。当前 `build_app.py:246` 直接调 D8（`--release --min-api 35`，**未启用 shrinker**，故现阶段类名与方法名不被混淆/裁剪）。后续若开启 R8/ProGuard，只需让 `build_app.py` 引用 `app/proguard-rules.pro`，并出包实测 JNI 加载与 Release APK 冒烟（关联教训：不得改 `build_app.py` 签名/清单）。
2. ✅ **CI 上传 `.so` artifact 附 sha256 manifest —— 已完成**：`.github/workflows/ci.yml` 交叉编译后由 `artifact_guard.py manifest-write` 产出 `SHA256SUMS` 与 `MANIFEST.json`（含 sha256、size、commit、ref、19 符号声明），经 `manifest-verify` + `sha256sum -c` 后由 `actions/upload-artifact@v4` 以 artifact 名 **`libdolby_app_jni-so`** 上传（目录内含 `.so`、`SHA256SUMS`、`MANIFEST.json`）。其中 `MANIFEST.json.commit` 与 `ref` 显式记录**源码 head commit / 源分支名**（PR 事件取 `github.event.pull_request.head.sha` 与 `GITHUB_HEAD_REF`，不用临时 merge commit / `30/merge`，否则下游拿 PR head SHA 核对会误报 stale）。同时补齐了原 llvm-nm 循环漏掉的 `Ac4ProbeNative_probedCodec` 与 `AudioFormatNative_resolveFull` 两符号，并加 `jni-coverage` 守卫防未来漏列。**使用方纪律**：下载该 artifact 后必须先 `python3 tools/artifact_guard.py manifest-verify --dir <目录> --expected-sha <预期源码head commit> --expect-symbols 19` 再使用（防旧二进制 / stub 二进制）。
3. ✅ **`hook_verify` A 段 —— 已完成（PR #31 实现 + PR #NN 切片 fixture CI 门禁）**：A 段 29 项实现已合入（PR #31，`crates/hook_verify/src/runner.rs` 的 `run_integrity`）；切片 fixture 门禁已在 CI 真跑（PR #NN）——`crates/hook_verify/src/slice.rs` 的 `ByteSource` 抽象 + `tests/data/integrity_slices.txt`（21 窗口、15.7KB、内嵌 HOOK，不含整库），CI 步骤 `Verify A-segment integrity slice gate (red light)` 用 `grep "integrity: 29 checks passed"` 硬门禁。**真实 .so 路径仍本机手动**（需 NDK + 真库），CI 走切片 fixture；`kind_of` 需 `llvm-objdump` 反汇编，CI 有 NDK 29 可跑，本机无 NDK 时 `Skipped`。`patch/build_hook.sh` 产物大小与重定位约束已由 CI 覆盖。此前 PR #31 报告失实（称 CI 全量实跑）——见 §3.7。
4. **`dolby_module` / `module` shell 保留决策书面化（已决策，待办为持续审查）**：`module/early/early.sh`、`module/early/gate.sh`、`module/common.sh` 等 shell 长期保留（NoMount/挂载时序/preinit 环境探测强依赖 Magisk/KSU 启动早期环境），不纳入纯 Rust 化 KPI；新增 shell 逻辑须保持 `bash -n`/`sh` 语法 CI 检查与 LF 行尾约束（`.github/workflows/ci.yml` 已拦截 CRLF）。
5. ✅ **临时 workflow 纪律固化进脚本 —— 已完成**：新增 `tools/artifact_guard.py` 四子命令 `ref-check`（核对 git HEAD==期望 commit 且 ref 一致）、`manifest-write` / `manifest-verify`（见 #2）、`cleanup`（默认 dry-run，`--execute` 才执行；强制 branch/tag 必须 `tmp-` 前缀，拒绝 `main`/`master` 及任意非临时名称；删除远端临时分支前会先核对远端当前 commit 与 `--expected-sha` 一致）。单测在 `tests/test_artifact_guard.py`，已由 CI `Run artifact guard unit tests` 执行。
6. ✅ **A/B 归一化方向约定固化到公共工具 —— 已完成**：新增公共类 `tests/java/org/lunaris/dolby/info/ParityWireAssert.java`（纯 Java 逻辑，不触发 `System.loadLibrary`），封装 `mainOrDash`/`fromMainOrDash`（`"-"`↔`null`）、`playingToWire`/`listToPl1`/`listFromPl1`、`javaKey`/`assertKey`、`assertMainOrParseMain`、显式区分槽位版本的 `assertResolveV1`（3 槽、`"1"/"0"`）与 `assertResolveFullShape`（4 槽、`"true"/"false"`）、严格布尔 `normalizeBool`（`BoolFormat.TRUE_FALSE` vs `ONE_ZERO`，拒混用）。自测 `ParityWireAssertTest` 已加入 `tests/run_java.py` 清单。
7. **5c 三函数评估已关闭（状态记录项）**：`AudioNames.compressed` / `AudioDump.ac4DecoderKind` / `ac4SoleNoObjects` 维持 Java 调用（理由见 §3.5）。仅当未来调用频率/代码结构实质变化时重评，不重复立项。
8. **`QuatMathNative` 3 函数无 Java 调用方保留（状态记录项）**：保留导出与 CI `llvm-nm` 符号检查（理由见 §3.5）；若未来 HeadTrack Java 热路径接入则自然获得消费者。
9. **命名与文档同步机制（持续项）**：后续阶段报告引用验证批次时使用 §2 命名对照表（不混用 5c 两个含义、不把 1,530,936 与 1,525,719 相加）；每完成一个大阶段手动更新本文件。
10. ✅ **CI 纳入 `verify_deploy.py` —— 已完成（PR #28，2027-01-01 记）**：CI 两步 `Build ac4_py host library for verify_deploy` 与 `Run verify_deploy (python vs rust3)` 已在 `.github/workflows/ci.yml` 的 `patches-and-tests` job 内启用，CI run `53100615740` 实测 `python` vs `rust3` 输出 **10820 bytes**、`sha256=822cbb02805d...`、`clip=128` 逐字节一致（`RESULT: PASS`），合入 main `2096e12`。原待办：建议给 `.github/workflows/ci.yml` 增加 `verify_deploy.py` 步骤（原 CI 只跑 `cargo test`/`run_java.py` 与本机手动验证）——已于 PR #28 完成。

---

## §5 已知限制与保留决策

- **模块早期 shell 长期保留**：`module/early/early.sh`、`module/early/gate.sh`（以及 `module/common.sh`）运行在内核/挂载/preinit 极早期环境，NoMount/挂载命名空间/设备节点探测与 shell 工具链耦合，保留 shell 是设计决策而非欠账。
- **15T 真机换签后的已知边界**：`/system/lib64/libmediaplayerservice.so` 实测 sha256 `2a011098…`（1640048B）与仓库 build.py `NUPLAYER_SHA` 记录的 PJZ110 原厂 `d451f370…`（1635944B）不同，`player.sh` 自动 SKIP NUPlayer 12 声道补丁（符合预期、与签名无关）；`ATMOS_GAME 3` 开机自检仍因系统 AudioFlinger 版本与适配库不一致报 fail，是换签前已存在的 15T 限制。1.0.2 换签不尝试修复这两项。
- **`hook_verify` 分项**：`verify.rs` 骨架仍待办；`hook_verify` A 段已实现，CI 切片门禁覆盖（见 §4.3）。
- **`ac4_js` 无消费者**：workspace 内保留 crate 与编译通过，但仓库内没有下游模块/脚本消费它；新任务不要误把它当作主链路一环。
- **`AudioDump` 非闭环函数留 Java**：`channels`（纯位计数已在 Rust `Playing::channels` 有等价实现，但 `AudioDump.channels` Java 调用方未切）以及 `codecs` / `ac4Idle` / `parseAc4Cfg` / `parseHrirCfg` / `dropIdleAc4` / `bluetooth` / `dumpBluetooth` 等不在 `PlaybackReader` 热闭环必需清单内，本轮刻意保留 Java 原实现，未切 JNI（5c 三函数同理，见 §3.5）。
- **离线 AC-4 编排工具仍用 Python**：`tests/ac4core/` 下的 OAMD 解析、`render_714.py` 流程编排（segment 规划、prev_gains/ramp/mode 状态机）与 `verify_deploy.py` / `bench_speed.py` 保留 Python；只有采样混合数值内核走 Rust（`rust3` = `ac4_py` 的 `Ac4Stream` 批量渲染，`python` = `rust_bridge/ac4_mix.py` 纯 Python 参考基线）。旧 `rust`/`rust2` 后端及其 crate `rust_bridge/rust/ac4_mix_rs` 已在 2H-7-12-1 删除，不可再作为选项传入（传入会显式报 `ValueError` / `argparse` 错误）。
- **CHANGELOG 定位**：`CHANGELOG.md` 面向用户/模块版本功能变化，不含逐阶段 `2H-` 工程阶段号；因此阶段进度、JNI 批次、工程约定统一维护在本文件，本轮与后续 cleanup 不改 `CHANGELOG.md`。
