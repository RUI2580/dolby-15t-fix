# 版权与署名归属

本仓库是多层协作的产物。各层的著作权归属如下，请在使用、分发、二次修改时一并保留。

## 一、杜比全景声模块本体

| 层级 | 作者 | 性质 | 说明 |
|---|---|---|---|
| 原始模块 | **科比** | 原创作者 | 「一加13官方c17103杜比全景+解码器」KSU 模块的原始制作者。杜比音频栈（AC-4 解码器、dms 服务、杜比 App、音效库）的整合与调试出自其手。 |
| 修复与增强 | **Andrea-lyz** | 衍生作者 | 将其适配到 PJZ110 / NoMount，并开发 AC-4 7.1.4 对象渲染、AC-4 崩溃修复、空间音频协同、头部追踪 3D 可视化页、杜比 App 修复等。GitHub: [@Andrea-lyz](https://github.com/Andrea-lyz) |
| 一加 15T 适配 | **RUI2580** | 衍生作者 | 将模块适配到一加 15T（PLZ110）：修正 spatializer 库名后缀、修复 SELinux 标签导致的空间音频加载失败、机型白名单改为仅 PLZ110。GitHub: [@RUI2580](https://github.com/RUI2580) |

## 二、第三方著作权

以下内容**不在本仓库中**，著作权归各自所有者：

- **杜比实验室（Dolby Laboratories）** — 所有杜比相关库与素材，包括但不限于 `libcodec2_soft_ac4dec_dolby.so`、`libdmshal_dolby.so`、`libswdap.so`、`libOplusSpatializerAidl.so`、`LunarisDolby.apk`。杜比、Dolby、Dolby Atmos、AC-4 是杜比实验室的商标。
- **OPPO / 一加（OnePlus）** — ColorOS 系统组件、`liboplusmediaplayerservice.so`、`libmediaplayerservice.so`、系统配置文件。
- **高通（Qualcomm）** — Codec2 / Audio HAL 框架组件。

这些二进制通过用户自行准备的原模块底包提供，本仓库仅包含操作它们的脚本与补丁。

## 三、许可

本仓库中原创的代码、脚本、补丁与文档以 **MIT License** 授权，见 [LICENSE](LICENSE)。

MIT 授权**仅覆盖本仓库的原创部分**，不延伸至上述第三方二进制。任何人重新分发本仓库或其衍生作品时，必须：

1. 保留 [LICENSE](LICENSE) 中的版权声明；
2. 保留本文件中所有作者的署名；
3. 不声称对第三方库拥有著作权。

## 四、免责

本模块通过修改系统音频栈工作，可能导致音频异常、开机失败、系统不稳定。使用风险自负。刷入前请确保可以恢复原状（KernelSU 模块可停用卸载）。
