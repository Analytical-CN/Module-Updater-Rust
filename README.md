# Module Updater

面向 KernelSU / SukiSU Ultra 的轻量模块中心：多镜像并发选最快、官方与本地多索引模块仓库、本地安装、统一实时安装日志、四段式自动更新与可选 LSPosed Hook。单个 Rust 二进制完成全部逻辑，空闲零常驻、零轮询。

> **模块 ID**：`adaptive_module_hub`（显示名 `Module Updater`）。旧 ID `module_updater` / `modules_updater` 的包已废弃；新版安装在 `/data/adb/modules/adaptive_module_hub`，偏好保存在对应的 KernelSU module config 命名空间。
>
> - 作者：Analytical_CN
> - 当前版本：`beta3004`（versionCode `3004`）
> - 开源协议：[GPL-3.0-only](LICENSE)
> - 文档：[更新日志](CHANGELOG.md) · [开发与技术细节](rust/README.md)

## 主要功能

- **更新检测与自更新**：对声明了 `updateJson` 的模块经统一探测引擎并发探测多个镜像，选最快且内容有效的清单；明确 `404/410` 时快速失败；镜像探测/排序/回退集中在一处，镜像 ID 使用镜像表名称列。本模块同样通过 `updateJson` 参与检测与自动更新，但不在更新列表中显示，状态显示在顶栏卡片。
- **异步更新流水线**：扫到一个待更新模块立即下载，首个下载并校验通过的模块立刻进入唯一串行安装队列；下载并发上限 3，网络暂态失败与下载失败自动延迟重试 1 次；下载包校验 ZIP 结构与 `module.prop` 的 id/versionCode 后才安装。
- **自动更新四段式**：关闭 / 仅检查 / 弹窗询问 / 自动安装，由打开 WebUI、管理器「执行」与可选 LSPosed Hook 触发；30 秒内复用最近一次检测快照，避免重复扫描。自动链路只接受严格高于当前已装版本的包，不降级、不覆盖同版本；手动选择本地包或仓库条目回退旧版时会在确认弹窗标注「降级」并要求显式确认（已装与目标版本字符串相同时不误判降级）。热安装（开发构建）包内带 `dev_build` 标记，会作废旧扫描缓存并拒绝同号 Release 覆盖。
- **模块仓库（安装页默认）**：同时展示 KernelSU 官方索引与模块目录 `repo-indexes/*.conf` 下的多个本地索引。模块身份按 `(id, 名称)` 判定（名称归一化忽略空白/大小写/标点）：同 id 且同名才合并（本地优先覆盖官方），同 id 不同名视为两个模块并存（例如官方 `zygisksu`=Zygisk Next 与本地 `zygisksu`=NeoZygisk 同时展示）；已装/待重启状态按变体名称归因，同 id 互斥并在确认框提示替换，安装按条目来源与名称精确选择；支持 `zip=` 直链、`json=` 清单源与 `gh=<owner>/<repo>` 最新 Release 源（无 updateJson 的 GitHub 仓库自动按最新 Release 解析），清单/Release 信息经镜像刷新并缓存，列表只读缓存、打开即时渲染、零网络请求；进入模块仓库页后会在后台预热过期的本地索引缓存（30 分钟 TTL），不阻塞首屏；同时异步同步本地索引（KernelSU 官方清单 + MMA 社区库逐仓库补 `module.prop` 与更新清单探测，增量复用、并发上限受控），完成后静默刷新列表，无需重装模块。随包附带作者推荐索引（DualWifi 双频并联、ChargeBoost 两机型、Tailscaled Next、本模块置末）、社区推荐索引（19 条，含 NeoZygisk、Zygisk Assistant、bindhosts、Play Integrity Fork、AlwaysStrong、Tricky Store、Tricky Addon、Integrity Box、HMA-OSS、NoHello、zygisk-detach、playcurlNEXT、AlwaysTrustUserCerts、AdGuardHome for Root、Box for Magisk、box4magisk 等）与无 updateJson 的 GitHub 仓库索引（SUSFS Guard LKM、SUSFS-FOR-KERNELSU、ZN-AuditPatch 等）。进入仓库页即自动立刻同步两处上游（KernelSU 官方清单 + MMA 社区库；配置可选 GitHub Token 时含 Magisk 旧官方库；强制同步、后台分离进程执行），快照就绪后替代对应随包索引；仓库页显示自动索引条数与上次同步时间，只保留单一「刷新索引」按钮（异步后台刷新，不卡界面）。
- **本地安装**：默认 / 快速 / 全盘三档扫描，同名多包叠卡收起，支持多选、移入 Download、删除与 README 预览。
- **统一安装脚本页**：本地安装、模块仓库安装与更新安装共用一个实时日志页面；下载失败与安装失败分别提示，失败后右下角按钮变为「重试」可再执行一次失败操作；交互脚本可按平板音量键作答，双阈值超时与可选「无交互安装」。
- **安装脚本网络垫片**：安装时自动包装脚本经 PATH 调用的 `curl`/`wget`，注入 IPv4 与连接/低速超时，GitHub 地址按当前镜像模式选最快并失败回退直连；安装前静态扫描脚本中的联网地址并提示，安装日志显示 `[net]` 路由；只改路由不改内容。
- **镜像与重启**：镜像模式点选即应用，支持自定义镜像源与并发测速；更新成功且确有暂存待重启模块（暂存版本/versionCode 与已装版本不同，同版本热安装残留不算）时自动弹出软重启 / 重启按钮，全部热安装无需重启时不显示；失败时同一位置显示「重试」。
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
- **模块仓库**：搜索官方索引与本地索引；本地条目带「本地索引」标签（本模块带「本模块」），官方条目带「官方收录」；已装且目标版本更高的条目显示「可更新 → 版本」标签并把按钮改为「更新」，支持「仅已装 / 可更新」筛选；支持「列表 / 方格」两种视图（方格视图按类型展示分类方格与模块数，点方格进入对应类型卡片，返回可回全部分类；视图选择保存在本机）。确认弹窗展示版本、已装版本、待重启状态与来源，确认后走镜像下载安装。仓库页显示自动索引条数与上次同步时间；「刷新索引」合并刷新与同步入口：点击后后台异步检查索引更新并刷新官方/本地缓存，完成后静默重载列表，期间列表保持可见可操作。
- **本地索引**：`/data/adb/modules/adaptive_module_hub/repo-indexes/*.conf`（UTF-8，`|` 分隔，`#` 注释，一行一个模块）：`id|名称|version|versionCode|source|作者|简介|更新日期[|device]`。`source` 支持 `zip=<安装包地址>`、`json=<update.json 地址>` 与 `gh=<owner>/<repo>`（原仓库在 GitHub 且无 updateJson）；可选 `device` 为 `ro.product.model`（同 id 多行按机型自动选择）。动态解析结果统一缓存在 `MU_REPO_ZIP.manifests`（key `json:<url>` / `gh:<owner>/<repo>`，含最近获胜镜像 ID；旧裸 URL key 自动迁移）；列表只读缓存、零网络，`json=` 选 versionCode 最大的清单，`gh=` 取最新 Release 的 zip 资产地址（不下载资产），静态版本列仅在缓存标签一致时兜底。打开模块仓库页会在后台预热过期缓存（30 分钟 TTL，不阻塞首屏；`mu repo warm [ttl]`），并立即强制调度自动索引同步（`mu repo sync 0`；后台分离进程执行，WebUI 仅轮询状态，不阻塞操作）；自动同步生成的结果写入 `MU_REPO_AUTO`（默认 `/data/local/tmp/module-updater.repo-auto`，配置 GitHub Token 时另有 `MU_REPO_AUTO_MMR`），快照（索引 + 状态文件）就绪后对应随包索引 `magisk-alt.conf` / `magisk-official.conf` 仅作离线种子不再并入，上游删除或改名不会残留旧行；无快照/断网时回退随包种子。「刷新索引」通过 `mu repo refresh --sched` 后台异步执行：脚本内并行检查更新并同步自动索引（官方缓存 + MMA/MMR）与强制刷新全部本地动态源清单缓存，WebUI 立即返回不锁列表，轮询完成后静默重载列表一次；索引只写原始 URL，GitHub 镜像前缀由运行期镜像表动态展开。本模块自身行 source 固定为清单源，发版只同步兜底版本号。社区推荐里的 Play Integrity 三条线（Play Integrity Fork / AlwaysStrong / 其它 PIF 方案）互斥，索引简介已标注；AlwaysStrong（GitLab）与 HMA-OSS（外部域名）清单直连。直接增删文件或编辑行即生效，无需 WebUI；实现细节见 [rust/README](rust/README.md)。
- **本地安装**：默认 / 快速 / 全盘三档扫描；结果可搜索、多选安装、移到 `Download/modules` 或删除；含 `README.md` 的安装包可只读预览。
- 各安装来源结束后都进入「安装脚本」页，显示事件列表、实时日志与结果；下载失败与安装失败分开提示并附原因，失败时右下角显示「重试」按钮，成功且有待重启模块时显示软重启 / 重启按钮；需要音量键的脚本会提示，日志实时滚动。

### 设置

- **自动更新**：关闭（0）/ 仅检查（1）/ 弹窗询问（2）/ 自动安装（3），默认关闭。
- **镜像模式**：`auto`（并发测速取最快）、`direct` 或指定镜像，点选即应用；支持测试镜像与自定义镜像源。
- **GitHub Token（可选）**：配置（`mu repo token set <token>`）后自动同步会额外拉取 Magisk 旧官方库（Magisk-Modules-Repo）并复用中文简介，受 API 限流保护按仓库 `pushed_at` 增量；不配置只同步 KernelSU 官方库与 MMA 社区库。Token 仅存本机模块目录 `github_token`（权限 0600，并在 KernelSU module config 留备份），界面只显示已配置/未配置、不回显不写日志；清除（`mu repo token clear`）同时删除旧官方库自动快照并回退随包 `magisk-official.conf`。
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

# 发版（dev 通道）：由框架 runner 驱动；稳定基线在 release/version-state/baseline.json，
# 通道序号在 version-state/dev、version-state/release（只存 dev_seq/rel_seq）。
# 适配器版本 Beta<N>/Release<N>（N=基线*1000+序号），项目版本写入 beta<N>/versionCode=N；
# 产物落 release/build/ 并由平台记录 artifacts（基线/commit/产物哈希）供 release 链溯源。
# 行为链见 release/chains/dev.chain；stdout 只输出一行 JSON，日志落 release/.framework/
./release.sh                      # 版本由基线与游标决定，入口不传版本号
python3 "/home/analytical-cn/Data/FrameWork/发版链规范及其框架runner/runner.py" check --project release   # 合规自检

# 上传 GitHub（release 通道）：先跑 ./release.sh 生成 dev 验证记录，再执行本命令；
# 只提升已验证产物，不重新构建。git-sync 把本地提交推到远端 main，
# tag（release 为 vRelease<N>）由框架成功后创建/推送，Release 展示版本为 beta<N>。
# 执行前写好 CHANGELOG、更新 README 与仓库 About（已做过的忽略）
./publish.sh

# 上述两条链由《发版与上传链条规范》框架统一编排；本仓库只提供行为脚本/适配器/配置，
# 不复制框架公共库。旧入口 tools/release_chain.sh 与 tools/upload_github.sh 仅转发。
```

## 关于

Module Updater 由 Analytical_CN 独立开发和维护，以 GPL-3.0-only 协议开源；问题、建议与使用体验欢迎在 [Issues](../../issues) 反馈。

如果这个模块帮到了你，欢迎在设置页底部支持开发，纯属心意、完全自愿，不影响任何功能与后续更新。

## 许可

本项目采用 [GNU General Public License v3.0](LICENSE)（GPL-3.0-only）。随包分发的 `scripts/mu` 等二进制对应源码位于本仓库 `rust/` 目录。

© 2026 Analytical_CN
