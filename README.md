# Module Updater

面向 KernelSU 的轻量级模块更新器：手动触发检查、并发多镜像测速、一键更新、热安装支持，空闲时零常驻、零占用。

- 作者：Analytical_CN
- 当前版本：`beta1001`（versionCode `1001`）
- 开源协议：[MIT](LICENSE)

## 特性

- **多链路并发抓取**：对已声明 `updateJson` 的模块同时探测多个镜像，一次网络往返直接取回 `update.json`；采用响应最快且内容有效的镜像，其余探测立即取消。
- **快速失败**：原始地址明确返回 `404/410` 时立即判定清单失效并结束该模块探测，不再等待代理镜像超时。
- **Rust 核心、低开销**：检测、下载、安装、锁、描述回写、状态快照、选项/镜像读写全部由单个 Rust 可执行文件 `scripts/mu` 完成（无第三方依赖）：WebUI 热路径（poll/status/options/mirrors）与 LSPosed 触发均直接调用二进制，不再起 `sh`；解析与 JSON 提取在进程内完成，无需 `awk/sed/tr/grep/sleep` 等外部命令；探测采用 15ms 沉降窗（首个有效镜像到达后短等收齐同批再择优），WebUI 轮询 100ms 起并按无进展自适应退避。
- **热安装协议**：支持 KernelSU 热安装；安装阶段使用跨进程互斥锁，避免多个安装任务同时清理暂存目录引发竞态。
- **动态模块描述**：通过 KernelSU 官方 `override.description` 接口（回退为整行改写 `module.prop`）回写检测进度与待更新数量，不修改模块基础信息以外的内容。
- **MIUIX 风格 WebUI**：跟随系统明暗主题；提供状态总览、按状态排序的检测结果、原因说明、镜像模式切换与实时进度。
- **自动更新三段式选项（默认关闭）**：WebUI 可在「关闭 / 弹窗询问 / 自动安装」之间切换，设置保存在模块目录 `options.conf`。
- **可选管理器事件触发（极简 LSPosed 小模块）**：开关设为「弹窗询问」或「自动安装」时随包安装极小 APK，监听管理器检查模块更新时发出的 `updateJson` 请求并调用本模块脚本；切回「关闭」自动卸载。未安装/未启用 LSPosed 时其它入口照常工作。
- **空闲零占用**：不包含常驻脚本或服务，所有流程在检测/更新结束后立即退出并清理临时文件。

## 触发方式与职责边界

| 入口 | 行为 |
| --- | --- |
| 管理器模块页「执行」（`action.sh`） | 默认只检测并回写待更新数量，**不安装**；设为「自动安装」时检测命中会直接下载安装（该入口无弹窗界面） |
| WebUI 打开页面 | 默认仅读取缓存/状态文件，**不自动检测**；设为「弹窗询问」或「自动安装」时打开页面会自动检测一次并按设置弹窗或自动安装，没有更新则保持静默 |
| WebUI「检查更新」 | 手动检测；命中更新时按当前「自动更新」设置弹窗或自动更新，处于「关闭」时只读 |
| WebUI「更新全部」 | 手动下载并安装可更新模块 |
| 管理器检查模块更新（LSPosed 小模块，需开关开启并首次手动启用） | 命中管理器发出的 `updateJson` 请求后触发：`1` 检查并弹窗确认，`2` 直接扫描、下载并安装 |

检测过程中，模块描述会动态显示 `检查中……——当前至少有 N 个模块需要更新`；检测或更新结束后回写最终摘要。

> 说明：KernelSU 管理器没有提供「进入模块页」回调，也没有模块侧弹窗接口；自动更新在上述入口生效。模块不常驻、不注册守护进程。可选的 LSPosed 小模块只存在于被勾选的管理器进程内，不额外常驻进程。

## 自动更新选项

WebUI 底部「自动更新」是三段式开关（保存在模块目录 `options.conf` 的 `mode`，默认 `0`）：

| 选项 | 值 | 效果 |
| --- | --- | --- |
| 关闭 | `0` | 打开 WebUI 不自动检测，一切手动触发；管理器 Action 只检测 |
| 弹窗询问 | `1` | 打开 WebUI 自动检测，发现可更新时弹窗确认，可选「稍后」或「立即更新」；无更新保持静默 |
| 自动安装 | `2` | 打开 WebUI 自动检测，发现可更新直接下载并逐个安装，不再询问；无更新保持静默 |

- 「弹窗询问」：管理器 Action 没有弹窗界面，只检测并把描述写成「N 个模块可更新 · 打开 WebUI 确认是否更新」。
- 「自动安装」：WebUI 打开或管理器 Action 都会直接走「扫描 → 并发下载 → 逐个交给 KernelSU 安装」链路；没有更新则静默结束。
- 「关闭」：打开 WebUI 不会自动检测，所有动作都需手动点击。
- 兼容旧配置：旧版 `options.conf` 里的 `prompt=1` / `auto=1`（无 `mode`）会按 `auto` 优先自动映射为 `2` / `1`，下次保存时统一写为 `mode`。
- 持久化：选项同时写入 KernelSU module config（`options_mode`）与模块目录 `options.conf`（镜像模式同理存 `mirror_mode` / `mirror.mode`）。模块自身热安装会重置模块目录，热安装回执脚本会从 module config 回读并恢复本地缓存，再按开关状态同步小模块 APK。
- 小模块安装：APK 先复制到 `/data/local/tmp/ModuleUpdaterHook.apk` 再 `pm install -r`，安装后立即删除中转文件，避免 system_server 读不到 `/data/adb/modules` 下的 APK。

## 管理器事件触发（可选 LSPosed 小模块）

不依赖管理器内部类，只观察网络请求：各管理器检查模块更新时都会请求模块 `module.prop` 中的 `updateJson` 地址，小模块在管理器进程内命中该请求后，经 root 直接调用 `scripts/mu hook`，由主模块按三段式选项决定跳过、检查并弹窗、或直接更新（`scripts/hook.sh` 仅作兼容入口保留）。

- **管理器侧前提**：管理器设置里的「检查模块更新」（SukiSU Ultra 默认开启）必须处于开启状态，且实际发起 `updateJson` 请求。SukiSU Ultra 启动后默认落在模块页、切回模块页时会刷新列表并检查已启用模块的更新清单，此时才产生请求；**打开任意模块的 WebUI 本身不会触发**。该设置被关闭时不会产生 `updateJson` 请求，事件触发随之失效，只能依靠打开本页、本页按钮或管理器「执行」。
- **不修改管理器设置**：主模块安装后自动更新选项默认「关闭」，不修改管理器的任何配置或 `shared_prefs`；需要在 WebUI 的「自动更新」里手动选择模式并完成 LSPosed 授权。

- **随开关安装/卸载**：刷入主模块本身**不会**安装小模块（首次默认「关闭」）；WebUI 把选项从「关闭」切到「弹窗询问」或「自动安装」时才用 `pm install -r` 安装随包的 `hook/ModuleUpdaterHook.apk`，切回「关闭」时 `pm uninstall` 卸载。主模块卸载时也会卸载小模块并清掉本模块的持久化偏好；热安装时若功能原本就开启会同步新版 APK。
- **首次手动启用**：在 LSPosed 管理器中启用「Module Updater Hook」并勾选作用域（推荐作用域已声明 `me.weishu.kernelsu`、`com.rifsxd.ksunext`、`com.sukisu.ultra`、`com.resukisu.resukisu`、`me.yuki.fina`、`me.bmax.apatch`、`com.dergoogler.mmrl`，其它分支可手动勾选）；按 LSPosed 提示重启或结束管理器进程后生效。
- **触发链路（按可靠性分层）**：
  1. 网络库层：观察 `okhttp3.Request$Builder` 的 `url(String)` / `build()` 与 `java.net.URL.openConnection()`，直接比对完整 `updateJson` 地址（适用于未混淆 OkHttp 的管理器、使用标准库的管理器）。
  2. 系统网络层兜底：观察 `InetAddress.getAllByName/getByName`、`java.net.Socket.connect`（含 Conscrypt 覆盖实现 `AbstractConscryptSocket`）与 `SSLSocketFactory.createSocket(Socket, String, int, boolean)`，按 **`updateJson` 的域名** 匹配。官方 KernelSU 与 SukiSU Ultra 等把 OkHttp 类名整体混淆的发布版靠这一层命中。
  3. 命中后 12 秒内防抖，只触发一次。用 IP 反查域名时，若多个 `updateJson` 域名共用同一 IP（如 `github.com` 与 `api.github.com`）视为歧义不触发，避免误触发。
- **弹窗模式**：`hook.sh trigger` 运行 `check.sh` 输出结果，小模块在管理器前台 Activity 上弹原生确认框，选「立即更新」后再执行 `hook.sh update`；无更新保持静默。
- **零常驻说明**：小模块没有自己的进程、线程池、轮询或定时器，代码只随管理器进程存活；重活仍在 `hook.sh` 的一次性 root 进程里完成并退出。管理器进程启动时有一次只读 `su` 调用用于加载 `updateJson` 列表；触发与更新时经 `su` 调用主模块脚本。管理器自身通常已有 root 执行权限（否则 KernelSU 会弹一次授权，允许即可）。
- **限制**：
  - 网络层兜底只能拿到域名，区分不了同一个域名下的 `updateJson` 与其它请求：若管理器的其它请求访问了某个 `updateJson` 域名，可能多触发一次检测（不会在无更新时弹窗/安装，且 12 秒防抖）。
  - OkHttp 连接池复用同一域名连接时不再触发 DNS/连接/TLS 回调，5 分钟 keep-alive 内重复进入模块页可能漏触发；冷启动后的首次检查或连接过期后会恢复。该限制只影响自动触发，WebUI 与「执行」入口不受影响。
  - 只覆盖使用 OkHttp 或 `URLConnection` 的 Java/Kotlin 管理器；Ktor CIO、纯 native socket、WebView、Flutter/Dart 等不会命中（不会误伤）。排查时可在 `logcat` 搜索 `ModulesUpdaterHook`。
  - 未启用时 WebUI 打开、WebUI 按钮和管理器「执行」不受影响。
- **手动管理**：`sh scripts/hook_ctl.sh status|install|uninstall` 可查询或手动安装/卸载小模块。

状态文案说明：

- `可更新`：远端 `versionCode` 高于本地。
- `已是最新`：远端 `versionCode` 不高于本地。
- `已暂存 · 重启生效`：模块的新版本已安装并标记 `update`，等待重启。
- `无法确认`：所有镜像均不可达或返回非有效更新清单（列表会给出具体原因）。
- `清单失效`：原始清单地址返回明确的 HTTP 404/410。
- `清单异常`：返回了 HTTP 成功但不是有效更新清单（缺少必要字段或缺少 `zipUrl`）。

## 安装

1. 前往 [Releases](../../releases) 下载最新的 `Module-Updater-betaXXXX.zip`。
2. 打开 KernelSU 管理器 → 模块 → 从本地安装，选择下载的 zip。
3. 按管理器提示重启生效。

要求：

- 设备已通过 KernelSU 获取 root，且管理器支持 WebUI 与热安装协议。
- 被更新的模块需在其 `module.prop` 中声明符合 KernelSU 规范的 `updateJson` 地址。

标准 `update.json` 格式示例：

```json
{
  "version": "1.2.0",
  "versionCode": 120,
  "zipUrl": "https://example.com/module-1.2.0.zip",
  "changelog": "https://example.com/changelog.md"
}
```

当远端 `versionCode` 大于本地 `versionCode` 时判定为可更新。

## WebUI 使用

- 顶部总览卡展示检测/更新进度与状态统计；任务由 `spawn.sh` 放后台执行，WebUI 用 `poll.sh` 非阻塞快照轮询：有进展时 70ms 逐条刷新，连续无进展或失败时退避到 110/160/220ms，避免长任务空等阶段反复 fork root 进程。
- 「检查更新」为只读操作；有可更新模块后「更新全部」可用。
- 镜像模式支持 `auto`（并发探测自动选最快）、`direct`（直连）以及 `mirrors.conf` 中内置的单个镜像；选择结果保存在模块目录的 `mirror.mode`。
- 镜像表位于 `mirrors.conf`，格式为 `名称|URL模板|超时秒`，`{URL}` 会替换成原始地址；仅 GitHub / GitHubusercontent 地址会走代理模板，其它地址固定直连。

## 项目结构

```text
.
├── module.prop           # 模块清单
├── action.sh             # 管理器模块页「执行」（转发 scripts/mu action）
├── customize.sh          # 安装器入口
├── hotinstall.sh         # 热安装回执（转发 scripts/mu hotinstall）
├── uninstall.sh          # 卸载清理（转发 scripts/mu uninstall）
├── service.sh            # 可选开机一次性检查（boot_check=1 时等开机/探网/只检测后退出）
├── mirrors.conf          # 内置镜像表
├── scripts/
│   ├── mu                # Rust 主程序（Android arm64，全部逻辑所在）
│   ├── check.sh          # 兼容垫片：exec scripts/mu check（只检测）
│   ├── update.sh         # 兼容垫片：exec scripts/mu update（下载并逐个安装）
│   ├── status.sh         # 兼容垫片：exec scripts/mu status（WebUI 初始状态）
│   ├── spawn.sh          # 兼容垫片：exec scripts/mu spawn（脱离父进程后台执行任务）
│   ├── poll.sh           # 兼容垫片：exec scripts/mu poll（非阻塞进度快照）
│   ├── mirrors.sh        # 兼容垫片：exec scripts/mu mirrors（镜像模式读写）
│   ├── options.sh        # 兼容垫片：exec scripts/mu options（选项读写并联动小模块）
│   ├── hook.sh           # 兼容垫片：exec scripts/mu hook（LSPosed 触发入口）
│   └── hook_ctl.sh       # 兼容垫片：exec scripts/mu hook-ctl（小模块 APK 安装/卸载/状态）
├── rust/         # Rust 工程源码（无外部依赖；见其 README）
├── hook/
│   ├── AndroidManifest.xml      # LSPosed 模块声明与推荐作用域
│   ├── res/                     # 名称、说明、推荐作用域、MIUI 蓝渐变自适应缩略图
│   ├── assets/xposed_init       # 入口类声明
│   ├── api-src/                 # Xposed API 编译桩（不打包进 APK）
│   ├── src/.../HookEntry.java   # 极小网络请求触发 + 确认弹窗
│   ├── build.sh                 # 纯 Java 手工构建 APK
│   └── out/ModuleUpdaterHook.apk
├── webroot/
│   └── index.html        # MIUIX 风格 WebUI
├── build/
│   ├── pack.py           # 打包脚本（生成可刷入 zip）
│   └── META-INF/         # KernelSU 官方安装器
└── test/
    ├── sim.sh            # 本地仿真端到端测试（假 curl/ksud）
    ├── hook_sim.sh       # hook/options/hook_ctl 分发与联动回归
    ├── persist_test.sh   # 设置持久化与热安装回执回归
    ├── perm_test.sh      # 安装解压 0644 后执行位自愈回归
    ├── ui_options_test.js# WebUI 行为回归（Node，无浏览器）
    ├── bench_mu.py       # shell/Rust 单次调用与端到端基准
    ├── pack_test.py      # 生成 v1/v2 测试包
    └── ui-check.js       # WebUI 静态检查脚本
```

## 构建与测试

```sh
# 构建宿主版（测试用）与 Android arm64 版（模块内 scripts/mu）
cargo build --release --manifest-path rust/Cargo.toml
CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=$NDK/.../aarch64-linux-android34-clang \
  cargo build --release --manifest-path rust/Cargo.toml --target aarch64-linux-android
cp rust/target/aarch64-linux-android/release/mu scripts/mu

# 本地回归（不依赖设备；sim/hook_sim/persist_test 用宿主版二进制）
sh test/sim.sh
sh test/hook_sim.sh
sh test/persist_test.sh
sh test/perm_test.sh
python3 test/scan_fixtures.py
sh test/zip_install_test.sh
sh test/repo_test.sh
sh test/mirrors_conf_test.sh
sh test/bootcheck_test.sh
node test/ui_features_test.js
node test/ui_options_test.js

# 基准（shell 旧实现 vs Rust 实现）
python3 test/bench_mu.py --shell-src .workbuddy/backup-pre-rust --rust-bin rust/target/release/mu

# 重新构建随包 LSPosed 小模块（改 HookEntry 后）
sh hook/build.sh

# 打包可刷入 zip
python3 build/pack.py
```

## 开源协议

[MIT License](LICENSE) © 2026 Analytical_CN
