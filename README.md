# Module Updater

面向 KernelSU / SukiSU Ultra 的轻量模块中心：多镜像并发选最快、官方与本地多索引模块仓库、本地安装、统一实时安装日志、四段式自动更新与可选 LSPosed Hook。单个 Rust 二进制完成全部逻辑，空闲零常驻、零轮询。

> **模块 ID**：`adaptive_module_hub`（显示名 `Module Updater`）。旧 ID `module_updater` / `modules_updater` 的包已废弃；新版安装在 `/data/adb/modules/adaptive_module_hub`，偏好保存在对应的 KernelSU module config 命名空间。
>
> - 作者：Analytical_CN
> - 当前版本：`beta1004`（versionCode `1004`）
> - 开源协议：[GPL-3.0-only](LICENSE)
> - 文档：[更新日志](CHANGELOG.md) · [开发与技术细节](rust/README.md)

## 主要功能

- **更新检测与自更新**：对声明了 `updateJson` 的模块并发探测多个镜像，选最快且内容有效的清单；明确 `404/410` 时快速失败。本模块同样通过 `updateJson` 参与检测与自动更新，但不在更新列表中显示，状态显示在顶栏卡片。
- **异步更新流水线**：扫到一个待更新模块立即下载，首个下载并校验通过的模块立刻进入唯一串行安装队列；下载并发上限 3，网络暂态失败与下载失败自动延迟重试 1 次；下载包校验 ZIP 结构与 `module.prop` 的 id/versionCode 后才安装。
- **自动更新四段式**：关闭 / 仅检查 / 弹窗询问 / 自动安装，由打开 WebUI、管理器「执行」与可选 LSPosed Hook 触发；30 秒内复用最近一次检测快照，避免重复扫描。
- **模块仓库（安装页默认）**：同时展示 KernelSU 官方索引与模块目录 `repo-indexes/*.conf` 下的多个本地索引。本地索引优先、可覆盖官方同 id，先出现者生效；条目自带下载地址，打开即时渲染、零网络请求。随包附带作者推荐索引（DualWifi 双频并联、ChargeBoost 两机型、Tailscaled Next、本模块置末）。
- **本地安装**：默认 / 快速 / 全盘三档扫描，同名多包叠卡收起，支持多选、移入 Download、删除与 README 预览。
- **统一安装脚本页**：本地安装、模块仓库安装与更新安装共用一个实时日志页面；交互脚本可按平板音量键作答，双阈值超时与可选「无交互安装」。
- **镜像与重启**：镜像模式点选即应用，支持自定义镜像源与并发测速；更新后有待重启模块时自动弹出软重启 / 重启按钮。
- **轻量**：`scripts/mu` 为无第三方依赖的 Rust 可执行文件，空闲无守护进程；WebUI 跟随系统明暗主题。

## 安装

1. 前往 [Releases](../../releases) 下载最新 `Module-Updater-betaXXXX.zip`。
2. 在 KernelSU / SukiSU Ultra 管理器中选择「从本地安装」刷入（支持热安装），按提示重启。
3. **从旧版迁移**：先卸载旧 ID（`module_updater` / `modules_updater`）模块再刷入本包；热安装会清理旧 ID 残留并迁移可对应配置。
4. 可选 LSPosed Hook：在 WebUI「设置」开启「LSPosed Hook」，到 LSPosed 启用随包小模块并勾选管理器作用域，然后重启管理器进程。

被更新的模块需在 `module.prop` 中声明 `updateJson`，远端 `versionCode` 大于本地即判定可更新：

```json
{
  "version": "1.2.0",
  "versionCode": 120,
  "zipUrl": "https://example.com/module-1.2.0.zip",
  "changelog": "https://example.com/changelog.md"
}
```

## WebUI 使用

底栏三个页签：**更新 / 安装 / 设置**。

### 更新

- 「检查更新」只读检测；有可更新项后「更新全部」可用，逐个下载并安装。
- 存在待重启模块时，右下角自动出现重启按钮：晚加载/越狱模式走软重启，普通模式走硬重启。

### 安装

- 顶部二段开关：**模块仓库**（左，默认）/ **本地安装**（右）；进入安装页即在模块仓库加载列表，切到本地安装时才首次自动扫描本机。
- **模块仓库**：搜索官方索引与本地索引；本地条目带「本地索引」标签（本模块带「本模块」），官方条目带「官方收录」；确认弹窗展示版本、已装版本、待重启状态与来源，确认后走镜像下载安装。
- **本地索引**：`/data/adb/modules/adaptive_module_hub/repo-indexes/*.conf`（UTF-8，`|` 分隔，`#` 注释，一行一个模块）：`id|名称|version|versionCode|source|作者|简介|更新日期[|device]`。`source` 为 `zip=<安装包地址>` 或 `json=<update.json 地址>`；可选 `device` 为 `ro.product.model`（同 id 多行按机型自动选择）。直接增删文件或编辑行即生效，无需 WebUI。
- **本地安装**：默认 / 快速 / 全盘三档扫描；结果可搜索、多选安装、移到 `Download/modules` 或删除；含 `README.md` 的安装包可只读预览。
- 各安装来源结束后都进入「安装脚本」页，显示事件列表、实时日志与结果；需要音量键的脚本会提示，日志实时滚动。

### 设置

- **自动更新**：关闭（0）/ 仅检查（1）/ 弹窗询问（2）/ 自动安装（3），默认关闭。
- **镜像模式**：`auto`（并发测速取最快）、`direct` 或指定镜像，点选即应用；支持测试镜像与自定义镜像源。
- **LSPosed Hook**：独立开关，开启安装随包小模块、关闭卸载；配合管理器「检查模块更新」触发自动更新动作。
- **无交互安装**：仅作用于静默/自动安装，隐藏 `getevent` 让带兜底的脚本走默认分支；WebUI 手动安装不启用。
- **开机后检查一次**：开机联网后只做一次检测并回写描述，不安装。
- **关于卡**：「模块推荐」列出 DualWifi、ChargeBoost、Tailscaled Next 与本模块，连同「GitHub 主页」入口，点击先按当前镜像模式并发探活选择最快的 GitHub 镜像站，再打开浏览器；全部失败回退官方直连。

## 触发方式

| 入口 | 行为 |
| --- | --- |
| 管理器模块页「执行」 | 按四段式选项检测/自动安装；弹窗询问模式只检测并提示到 WebUI 确认 |
| 打开 WebUI | 按四段式选项读取状态、检测、弹窗或自动更新 |
| WebUI「检查更新」/「更新全部」 | 手动检测 / 手动下载安装 |
| LSPosed Hook（开启并安装小模块后） | 命中管理器发出的 `updateJson` 请求，按四段式选项执行 |

打开 WebUI 不会自动弹出管理器检查请求；Hook 依赖管理器设置中的「检查模块更新」处于开启状态。模块不注册常驻进程，Hook 代码只随管理器进程存活。

## 开发

技术实现、命令协议、镜像表与测试说明见 [`rust/README.md`](rust/README.md)，版本变化见 [`CHANGELOG.md`](CHANGELOG.md)，后续计划见 [`ROADMAP.md`](ROADMAP.md)。

```sh
# 本地回归
sh test/sim.sh && sh test/hook_sim.sh && sh test/persist_test.sh && sh test/perm_test.sh
node test/ui_features_test.js && node test/ui_group_test.js && node test/ui_options_test.js

# 日常改动：构建 → 打包 → 推送到设备热安装（不碰版本与 GitHub）
sh tools/hot_install.sh

# 发版：升版 → 构建 → 打包 → 平板安装 → 发布 GitHub
sh tools/release_chain.sh <version> <versionCode> --publish-github Analytical-CN/Module-Updater-Rust --yes-publish
```

## 关于

Module Updater 由 Analytical_CN 独立开发和维护，以 GPL-3.0-only 协议开源；问题、建议与使用体验欢迎在 [Issues](../../issues) 反馈。

如果这个模块帮到了你，欢迎在设置页底部支持开发，纯属心意、完全自愿，不影响任何功能与后续更新。

## 许可

本项目采用 [GNU General Public License v3.0](LICENSE)（GPL-3.0-only）。随包分发的 `scripts/mu` 等二进制对应源码位于本仓库 `rust/` 目录。

© 2026 Analytical_CN
