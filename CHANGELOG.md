# 更新日志

本文件记录各版本面向用户的变化。Release 页面只展示对应版本的条目与安装校验信息；用法与功能概览见 [README](README.md)，技术细节见 [rust/README.md](rust/README.md)。

## [beta1002] - 2026-12-19

### 变更

- **模块 ID 迁移**：id 改为 `adaptive_module_hub`（显示名保持 `Module Updater`），新安装目录 `/data/adb/modules/adaptive_module_hub`；热安装回执会清理旧 `module_updater` / `modules_updater` 残留并迁移可对应配置。旧 ID 的包已废弃，不再兼容。
- **安装页**：安装来源改为「模块仓库 / 本地安装」，模块仓库排在前；原「仓库搜索」文案统一改为「模块仓库」。
- **界面优化**：顶栏卡片略加宽并遮挡顶部滚动内容；镜像模式改为自定义下拉、点选即自动应用并移除保存按钮；「测试镜像 / 自定义镜像源」与下拉同行，自定义镜像源展开时按钮变色提示。
- **安装与更新体验**：统一安装脚本页（实时日志、事件列表、结果横幅与双阈值超时）、音量键交互脚本提示、README 预览、无交互安装开关（仅静默/自动安装）；四段式自动更新与独立 LSPosed Hook 开关；更新后待重启自动弹出软重启/硬重启按钮；支持开发累计提示。
- **模块自更新**：`module.prop` 新增 `updateJson`（仓库根 `update.json`），本模块自身参与检测与自动更新，但不在检测结果列表中显示；状态（未检测 / 已是最新 / 可更新 / 暂存待重启 / 无法确认）显示在顶栏卡片右侧徽标。
- **顶栏卡片**：版本与作者改为独立信息行（清晰标签 + 加粗字重），并加入自更新状态徽标，整体排版更紧凑自然。
- **文档整理**：拆分 README（介绍与用法）、CHANGELOG（版本变化）与 Release 页面（单版发布说明）。

### 已知迁移事项

- 从 `module_updater` / `modules_updater` 升级请先卸载旧模块，再刷入本包并重启一次。

## [beta1001] - 2026-12-19

### 新增

- Rust 重写脚本层为单文件可执行程序 `scripts/mu`（无第三方依赖），支持检测、更新、状态快照、镜像读写、选项与热安装。
- WebUI 三页签：更新、安装、设置；支持镜像并发测速、自定义镜像源、本机 zip 扫描与多选安装、KernelSU 官方仓库搜索与安装。
- 四段式自动更新选项、LSPosed Hook 触发、开机后检查一次、等待重启检测与重启按钮。
- 统一安装脚本页面、安装日志实时输出与双阈值超时、README 预览、支持开发弹层与二维码。

[beta1002]: https://github.com/Analytical-CN/Module-Updater-Rust/releases/tag/beta1002
[beta1001]: https://github.com/Analytical-CN/Module-Updater-Rust/releases/tag/beta1001
