# 更新日志

本文件记录各版本面向用户的变化。Release 页面只展示对应版本的条目与安装校验信息；用法与功能概览见 [README](README.md)，技术细节见 [rust/README.md](rust/README.md)。

## [beta1004] - 2026-12-20

### 修复

- **本地安装分组卡片**：修复同名多包分组头部缺少闭合标签，导致模块名被挤成竖排、信息列错位的显示问题。
- **ChargeBoost 索引超时**：从随包推荐索引直连 Release 安装包，不再依赖已失效的 raw 清单地址，避免仓库列表读取卡住。

### 新增

- **模块仓库多索引**：除 KernelSU 官方索引外，支持读取模块目录 `repo-indexes/*.conf` 下的多个本地索引，可直接通过 ADB 增删改（WebUI 不展示管理）。格式为 `id|名称|version|versionCode|source|作者|简介|更新日期[|device]`，`source` 支持 `zip=<地址>` 或 `json=<清单地址>`，同 id 多行可用第 9 列按机型筛选；本地优先、可覆盖官方同 id，先出现者生效。
- **随包推荐索引**：移除硬编码内置模块与逐条联网拉取逻辑，改为随包附带 `repo-indexes/author.conf`（DualWifi 双频并联、ChargeBoost 两机型、Tailscaled Next，本模块置末）；仓库列表只读本地索引与官方缓存，打开即时渲染。
- **安装页默认模块仓库**：进入安装页直接显示「模块仓库」并加载列表；切到「本地安装」时才首次自动扫描本机。
- **关于页模块推荐与 GitHub 入口**：「模块推荐」列出 DualWifi、ChargeBoost、Tailscaled Next 与本模块，连同「GitHub 主页」入口，点击后先按当前镜像模式并发探活选出最快的 GitHub 镜像站，再在浏览器打开，全部失败回退官方直连。关于卡可点条目统一为浅底细描边 + 右侧「前往 ›」轻胶囊，视觉更协调。

> 如果 Module Updater 对你有帮助，欢迎在设置页底部支持开发；纯自愿，不影响任何功能。

## [beta1003] - 2026-12-19

### 变更

- **异步更新流水线**：扫描线程逐模块检测，发现更新立即进入下载队列（并发上限 3），下载并校验通过后立刻进入唯一串行安装线程，不再等全部扫描/下载结束统一安装；自更新模块排在最后安装。
- **失败自动重试**：网络类暂态探测失败、下载失败各延迟重试一次（404/410、no_zip 不重试），不影响其他模块继续下载安装。
- **安装包校验**：下载后校验 ZIP 结构与 `module.prop` 的 id/versionCode 是否与清单一致，校验失败拒绝安装。
- **扫描复用**：`result` 缓存保存 zipUrl，完成检测后 30 秒内点更新直接复用最近一次结果，不再重复扫描。
- **下载体验**：下载阶段实时显示「正在下载 / 下载完成 / 下载失败」进度与日志；curl 增加连接超时与低速断流（15s / 20s）；GitHub 更新包下载同样走多镜像选优与回退；修复任务状态丢失时页面永久停在检测中的问题。
- **本模块自更新**：`module.prop` 新增 `updateJson`（仓库根 `update.json`），本模块自身参与检测与自动更新，但不在检测结果列表中显示。
- **顶栏卡片**：版本与作者改为独立信息行（清晰标签、加粗字重），并加入自更新状态徽标（未检测 / 已是最新 / 可更新 / 暂存待重启 / 无法确认）。
- **镜像源维护**：默认镜像表移除已失效的 `ednovas`，替换为实测可用的 `gh-proxy-org`（`https://gh-proxy.org/{URL}`）。

## [beta1002] - 2026-12-19

### 变更

- **模块 ID 迁移**：id 改为 `adaptive_module_hub`（显示名保持 `Module Updater`），新安装目录 `/data/adb/modules/adaptive_module_hub`；热安装回执会清理旧 `module_updater` / `modules_updater` 残留并迁移可对应配置。旧 ID 的包已废弃，不再兼容。
- **安装页**：安装来源改为「模块仓库 / 本地安装」，模块仓库排在前；原「仓库搜索」文案统一改为「模块仓库」。
- **界面优化**：顶栏卡片略加宽并遮挡顶部滚动内容；镜像模式改为自定义下拉、点选即自动应用并移除保存按钮；「测试镜像 / 自定义镜像源」与下拉同行，自定义镜像源展开时按钮变色提示。
- **安装与更新体验**：统一安装脚本页（实时日志、事件列表、结果横幅与双阈值超时）、音量键交互脚本提示、README 预览、无交互安装开关（仅静默/自动安装）；四段式自动更新与独立 LSPosed Hook 开关；更新后待重启自动弹出软重启/硬重启按钮。
- **文档整理**：拆分 README（介绍与用法）、CHANGELOG（版本变化）与 Release 页面（单版发布说明）。

### 已知迁移事项

- 从 `module_updater` / `modules_updater` 升级请先卸载旧模块，再刷入本包并重启一次。

## [beta1001] - 2026-12-19

### 新增

- Rust 重写脚本层为单文件可执行程序 `scripts/mu`（无第三方依赖），支持检测、更新、状态快照、镜像读写、选项与热安装。
- WebUI 三页签：更新、安装、设置；支持镜像并发测速、自定义镜像源、本机 zip 扫描与多选安装、KernelSU 官方仓库搜索与安装。
- 四段式自动更新选项、LSPosed Hook 触发、开机后检查一次、等待重启检测与重启按钮。
- 统一安装脚本页面、安装日志实时输出与双阈值超时、README 预览。

[beta1004]: https://github.com/Analytical-CN/Module-Updater-Rust/releases/tag/beta1004
[beta1003]: https://github.com/Analytical-CN/Module-Updater-Rust/releases/tag/beta1003
[beta1002]: https://github.com/Analytical-CN/Module-Updater-Rust/releases/tag/beta1002
[beta1001]: https://github.com/Analytical-CN/Module-Updater-Rust/releases/tag/beta1001
