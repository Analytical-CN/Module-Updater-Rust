# Module Updater

面向 KernelSU 的轻量级模块更新器：手动触发检查、并发多镜像测速、一键更新、热安装支持，空闲时零常驻、零占用。

> **模块标识**：显示名保持 `Module Updater`，KernelSU id 为 `adaptive_module_hub`（旧 id `module_updater` / `modules_updater`）。新 id 在默认按 id 排序的模块页中稳定排在 `adrenogpudriver` 等普通模块之前（已启用元模块仍由管理器固定置顶）；偏好保存在新 id 的 KernelSU module config 命名空间，默认目录 `/data/adb/modules/adaptive_module_hub`。

- 作者：Analytical_CN
- 当前版本：`beta1002`（versionCode `1002`）
- 开源协议：[GPL-3.0](LICENSE)

## 特性

- **多链路并发抓取**：对已声明 `updateJson` 的模块同时探测多个镜像，一次网络往返直接取回 `update.json`；采用响应最快且内容有效的镜像，其余探测立即取消。
- **快速失败**：原始地址明确返回 `404/410` 时立即判定清单失效并结束该模块探测，不再等待代理镜像超时。
- **Rust 核心、低开销**：检测、下载、安装、锁、描述回写、状态快照、选项/镜像读写全部由单个 Rust 可执行文件 `scripts/mu` 完成（无第三方依赖）：WebUI 热路径（poll/status/options/mirrors）与 LSPosed 触发均直接调用二进制，不再起 `sh`；解析与 JSON 提取在进程内完成，无需 `awk/sed/tr/grep/sleep` 等外部命令；探测采用 15ms 沉降窗（首个有效镜像到达后短等收齐同批再择优），WebUI 轮询 100ms 起并按无进展自适应退避。
- **热安装协议**：支持 KernelSU 热安装；安装阶段使用跨进程互斥锁，避免多个安装任务同时清理暂存目录引发竞态。
- **安装交互脚本与统一安装脚本页**：扫描/安装前检测模块根目录 `install.sh` / `customize.sh` 是否含 `getevent` / `KEY_VOLUME*`（如音量键向导）：本地安装确认框与卡片标出「需音量键」。**本地安装、模块仓库安装、更新安装全部切到更新页的同一个「安装脚本」页面**（标题/状态、事件列表、占据页面主体的实时日志区与完成横幅；完成后可点「返回更新页」），`poll` 运行中与结束时都以有界输出回传（保留全部控制行 + 最近 16KB 安装日志），安装器输出逐行 flush、实时刷新并自动滚到底部，可按平板音量键继续。超时采用**双阈值**：默认 300 秒无新输出（脚本停在按键提示/彻底卡死）或总计 1800 秒（持续有输出的耗时安装如 ancli 容器软件包不会被中途杀掉）；`MU_INSTALL_TIMEOUT` / `MU_INSTALL_MAX_TIMEOUT` 可覆盖测试；超时终止整个进程组并提示。设置页「无交互安装」**仅作用于静默/自动安装**（自动更新、LSPosed Hook、管理器 Action；WebUI 手动「更新全部」也按界面安装处理），开启后通过 PATH 垫片隐藏 `getevent`，让写了兜底的脚本立即走自带默认分支（仅对这类脚本有效，可能采用保守默认配置）；WebUI 手动本地安装/模块仓库安装不启用该开关，由实时日志提示用户直接在平板上按音量键作答。热安装回执会自动迁移旧 `module_updater` id 配置、移除旧模块/配置目录及旧 id 的 KernelSU 热安装回收站残留。
- **更新结束重启按钮**：更新/安装结束且存在待重启模块（`modules_update/<id>/module.prop` 有效）时，更新页右下角自动弹出「软重启 / 重启」按钮。判定与 KernelSU 管理器一致：越狱/晚加载模式（`ksud debug info` 的 `late_load: true`，对应内核信息 `KSU_GET_INFO_FLAG_LATE_LOAD`；旧版 ksud 无法识别时保守按软重启处理）→ **软重启**（`ksud soft-reboot`，只重启 Android 用户空间并重新执行模块阶段，不重启内核、保留 root）；普通模式 → **硬重启**（`/system/bin/svc power reboot`，失败退回 `/system/bin/reboot`）。点击后按钮显示「正在软重启… / 正在重启…」，失败会提示原因并恢复按钮。
- **设置页关于与支持开发**：顶栏为与设置页同款的 `Module Updater` 卡片（外层透明、卡片本体直接悬浮并略加宽：左右各留 8px 距屏幕边缘，顶栏到屏幕上边缘的空隙用页面背景色遮挡滚动内容；标题 21px、说明 12px、卡片高度同步加高；小字精简为版本/Rust 实现/空闲零占用）；设置页页尾新增「关于」卡片，缩略图使用随包 LSPosed Hook 模块图标（`webroot/img/lsp_icon.png`）；「支持开发」采用高亮入口样式（主色底 + 「打开 ›」胶囊），以独立弹层展示与 CurrentFish 相同的微信捐赠二维码（`webroot/img/donate.png` 原图不变），可保存到 `Pictures/ModuleUpdater-donate.png`。镜像模式卡片压缩：改为隐藏原生 select 的自定义下拉（点击原位展开菜单，避免 Android WebView 原生弹层先闪现左上角再归位），点击菜单项即自动调用 `mirrors set` 应用、不再有保存按钮；栏位自适应，同处一行的还有「测试镜像」与「自定义镜像源」按钮；自定义镜像源点击展开/收起配置面板，按钮展开态用主色高亮变色提示。
- **支持开发累计提示**：通过本模块成功更新/安装**其他模块**（更新全部、本地安装、模块仓库安装，排除本模块自身）每个计 1 次，累计每达到 10 个在下一次进入 WebUI 时自动打开「支持开发」弹层并显示「不再提示」；未点击则下一轮 10 个继续弹出；点击「不再提示」后清零并永久停止自动弹出与计数（仍可从设置页「支持开发」手动打开），并提示可在设置页重新找到该页面。状态存模块根 `support.conf` + KernelSU module config（`support_count` / `support_pending` / `support_optout`），热安装后自动恢复。
- **动态模块描述**：通过 KernelSU 官方 `override.description` 接口（回退为整行改写 `module.prop`）回写检测进度与待更新数量，不修改模块基础信息以外的内容。
- **MIUIX 风格 WebUI**：跟随系统明暗主题；提供状态总览、按状态排序的检测结果、原因说明、镜像模式切换与实时进度。
- **自动更新四段式选项（默认关闭）**：WebUI 可在「关闭 / 仅检查 / 弹窗询问 / 自动安装」之间切换，设置保存在模块目录 `options.conf`（`version=2` 新格式，旧三段式自动映射 0→0、1→2、2→3）。
- **独立 LSPosed Hook 开关（默认关闭）**：设置页单独开关安装/卸载随包极简 APK，与管理器检查模块更新发出的 `updateJson` 请求配合额外触发上面的四段式动作；与自动更新模式解耦，关闭模式时也可单独使用 Hook。
- **空闲零占用**：不包含常驻脚本或服务，所有流程在检测/更新结束后立即退出并清理临时文件。

## 触发方式与职责边界

| 入口 | 行为 |
| --- | --- |
| 管理器模块页「执行」（`action.sh`） | 按四段式模式执行：关闭＝跳过；仅检查＝检测并回写描述；弹窗询问＝只检测并提示到 WebUI 确认（该入口无弹窗界面）；自动安装＝直接下载并安装 |
| WebUI 打开页面 | 按四段式模式执行：关闭＝仅读取状态；仅检查＝自动检测并更新 `module.prop` 描述；弹窗询问＝自动检测并弹窗确认；自动安装＝直接更新；无更新保持静默 |
| WebUI「检查更新」 | 手动检测；命中更新时按当前「自动更新」设置弹窗或自动更新，处于「关闭/仅检查」时不弹窗也不自动更新 |
| WebUI「更新全部」 | 手动下载并安装可更新模块 |
| LSPosed Hook 触发（设置页独立开关开启并安装小模块） | 命中管理器发出的 `updateJson` 请求后按四段式模式执行：`0` 跳过，`1` 仅检查并回写描述，`2` 检查并管理器弹窗确认，`3` 直接扫描、下载并安装 |

检测过程中，模块描述会动态显示 `检查中……——当前至少有 N 个模块需要更新`；检测或更新结束后回写最终摘要。

> 说明：KernelSU 管理器没有提供「进入模块页」回调，也没有模块侧弹窗接口；自动更新在上述入口生效。模块不常驻、不注册守护进程。可选的 LSPosed 小模块只存在于被勾选的管理器进程内，不额外常驻进程。

## 自动更新选项

WebUI「设置」中的「自动更新」是四段式开关（保存在模块目录 `options.conf` 的 `mode`，默认 `0`）：

| 选项 | 值 | 效果 |
| --- | --- | --- |
| 关闭 | `0` | 打开 WebUI、点击「执行」与 LSPosed Hook 都不触发自动动作；本页按钮仍可手动操作 |
| 仅检查 | `1` | 自动检测并回写 `module.prop` 描述（可更新数量/失败数），不弹窗、不安装；管理器 Action 同样只检测 |
| 弹窗询问 | `2` | 自动检测，发现可更新时弹窗确认（WebUI / LSPosed Hook 弹管理器原生框），可选稍后或立即更新；管理器 Action 只检测并提示到 WebUI 确认 |
| 自动安装 | `3` | 自动检测，发现可更新直接下载并逐个交给 KernelSU 安装，不再询问；无更新静默 |

- 触发时机：打开 WebUI、点击管理器模块页「执行」、以及开启独立「LSPosed Hook」开关后管理器请求 `updateJson` 时，均按当前四段式模式处理。
- 兼容与迁移：旧三段式配置（`options.conf` 无 `version=2`，module config 无 `options_schema=2`）自动映射为 `0→0、1→2、2→3`；旧版非关闭模式曾自动安装的小模块在热安装迁移时对应开启独立「LSPosed Hook」开关。
- 持久化：选项同时写入 KernelSU module config（`options_mode` + `options_schema=2`）与模块目录 `options.conf`（`version=2` + `mode`）；镜像模式同理存 `mirror_mode` / `mirror.mode`；LSPosed Hook 开关存 `lsp_hook`（模块根文件 + module config）。
- **独立 LSPosed Hook 开关**：位于设置页「自动更新」与「开机后检查一次」之间（样式与开机后检查相同），默认关闭；开启时安装随包 `hook/ModuleUpdaterHook.apk`，关闭时卸载；切换自动更新模式不再隐式安装/卸载小模块。
- 小模块安装：APK 先复制到 `/data/local/tmp/ModuleUpdaterHook.apk` 再 `pm install -r`，安装后立即删除中转文件，避免 system_server 读不到 `/data/adb/modules` 下的 APK。安装前用 `dumpsys package` 比对已装 `versionCode` 与随包版本（`module.prop` 的 `versionCode`，发版脚本同步改 Hook Manifest）：已安装且版本一致时直接跳过，不再每次热安装/更新重复安装；版本变化或未安装才覆盖安装。开关开启＝确保模块已安装（版本一致则跳过），关闭＝卸载模块。

## 管理器事件触发（可选 LSPosed 小模块）

不依赖管理器内部类，只观察网络请求：各管理器检查模块更新时都会请求模块 `module.prop` 中的 `updateJson` 地址，小模块在管理器进程内命中该请求后，经 root 直接调用 `scripts/mu hook`，由主模块按四段式选项决定跳过、仅检查并回写描述、弹窗确认或直接更新（`scripts/hook.sh` 仅作兼容入口保留）。

- **管理器侧前提**：管理器设置里的「检查模块更新」（SukiSU Ultra 默认开启）必须处于开启状态，且实际发起 `updateJson` 请求。SukiSU Ultra 启动后默认落在模块页、切回模块页时会刷新列表并检查已启用模块的更新清单，此时才产生请求；**打开任意模块的 WebUI 本身不会触发**。该设置被关闭时不会产生 `updateJson` 请求，事件触发随之失效，只能依靠打开本页、本页按钮或管理器「执行」。
- **不修改管理器设置**：主模块安装后自动更新选项与 LSPosed Hook 开关都默认「关闭」，不修改管理器的任何配置或 `shared_prefs`；需要在 WebUI「设置」里手动开启「LSPosed Hook」并完成 LSPosed 授权，再按需选择自动更新模式。

- **随独立开关安装/卸载**：刷入主模块本身**不会**安装小模块（首次默认关闭）；仅在 WebUI 打开「LSPosed Hook」开关时用 `pm install -r` 安装随包的 `hook/ModuleUpdaterHook.apk`，关闭时 `pm uninstall` 卸载，与四段式模式无关。主模块卸载时也会卸载小模块并清掉本模块的持久化偏好；热安装时按该开关状态同步新版 APK（旧版开启自动更新迁移时沿用开启）。
- **首次手动启用**：在 LSPosed 管理器中启用「Module Updater Hook」并勾选作用域（推荐作用域已声明 `me.weishu.kernelsu`、`com.rifsxd.ksunext`、`com.sukisu.ultra`、`com.resukisu.resukisu`、`me.yuki.fina`、`me.bmax.apatch`、`com.dergoogler.mmrl`，其它分支可手动勾选）；按 LSPosed 提示重启或结束管理器进程后生效。
- **触发链路（按可靠性分层）**：
  1. 网络库层：观察 `okhttp3.Request$Builder` 的 `url(String)` / `build()` 与 `java.net.URL.openConnection()`，直接比对完整 `updateJson` 地址（适用于未混淆 OkHttp 的管理器、使用标准库的管理器）。
  2. 系统网络层兜底：观察 `InetAddress.getAllByName/getByName`、`java.net.Socket.connect`（含 Conscrypt 覆盖实现 `AbstractConscryptSocket`）与 `SSLSocketFactory.createSocket(Socket, String, int, boolean)`，按 **`updateJson` 的域名** 匹配。官方 KernelSU 与 SukiSU Ultra 等把 OkHttp 类名整体混淆的发布版靠这一层命中。
  3. 命中后 12 秒内防抖，只触发一次。用 IP 反查域名时，若多个 `updateJson` 域名共用同一 IP（如 `github.com` 与 `api.github.com`）视为歧义不触发，避免误触发。
- **触发语义**：`hook.sh trigger` 按四段式执行——仅检查输出 `MU_HOOK CHECK` 并检测回写描述；弹窗询问输出 `MU_HOOK PROMPT` 并检测，小模块在管理器前台 Activity 上弹原生确认框，选「立即更新」后再执行 `hook.sh update`；自动安装输出 `MU_HOOK AUTO` 并直接更新；关闭输出 `MU_HOOK SKIP`。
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

- 顶部展示检测/更新进度与状态统计；任务由 `spawn` 放后台执行，WebUI 用 `poll` 非阻塞快照轮询：有进展时 100ms 逐条刷新，连续无进展或失败时退避到 140/180/240ms，避免长任务空等阶段反复 fork root 进程。
- 「检查更新」为只读操作；有可更新模块后「更新全部」可用。
- 悬浮底栏导航（更新 / 安装 / 设置）：圆角卡片居中、左右与底部留出间距，和内容区同宽；安装页内「模块仓库 / 本地安装」（模块仓库在左、本地安装在右）使用实心蓝色胶囊二段开关，与底栏样式明显区分。
- **本地安装**：安装运行中在列表下方实时显示最近安装日志（含音量键脚本提示），安装结束跳到更新页完整日志；「开始扫描」上方只有三种扫描模式（分段单选）：**默认扫描** = 快速白名单（`t1`）+ 限深全盘（`t2`，深度上限 5，覆盖内置共享存储与所有 SD 卡）；**快速扫描** = 只扫下载/接收白名单（`t1`，2026-12 联网核实：Download 深度 3 统一覆盖 Download/QQ、WeiXin、QuarkDownloads、UCDownloads、123云盘 等子目录；QQ/微信 `Android/data` 接收目录与私有目录、迅雷、夸克、UC、QQ 浏览器、百度/阿里/123/天翼/微云/115/PikPak/Telegram、酷安/Edge/Alook、Magisk模块 等，浏览器与通用下载工具默认落到公共 Download 不重复配置）；**全盘扫描** = 不限深度递归内置存储与所有 SD 卡（包含 `Android/data`，只跳过隐藏与卷系统目录）+ 只读扫描 QQ/微信/夸克应用私有目录（`t4,t3`）。多选后可安装、移到内置 `Download/modules`（同名自动加后缀、跨存储复制后删源）或删除（二次确认不可恢复）。同一模块 id 的多个包默认收起为一组并展示最新版本（版本号最大）信息，收起态为前后叠卡：前卡靠左上，后面两张同尺寸卡片依次向右下错位，右侧与底部都露出层叠边缘；叠卡组上下外间距对称（各 16px）且大于单卡间距（10px）。可点击展开/收起，收起时勾选分组方框会先弹确认框提示将全选组内全部包，展开后可直接勾选，部分选中显示半选态。本地安装与模块仓库安装统一进入更新页的「安装脚本」页面（事件列表 + 实时日志 + 结果横幅）；仓库安装下载会按当前镜像模式并发 HEAD 选最快镜像再下载、失败时依次回退直连/其余镜像。本地安装页卡片：zip 根目录含 `README.md`（不区分大小写、≤32KB）时显示「查看 README」入口（同名分组收起时在最新版本分组头，展开后逐包显示），点击只读读取并弹窗展示正文；根目录安装脚本含音量键交互特征时卡片/分组标「需音量键」，确认框额外警告。数据列第 12 列记录交互脚本标记。
- **模块仓库**：官方索引搜索与一键安装；显示已安装版本与真实待重启版本（以 `modules_update/<id>/module.prop` 存在为准，仅残留 `update` 标记/空目录不算）；点击安装立即弹出确认框列出官方版本、当前状态、待重启提示与来源，确认后后台解析/镜像下载/安装。手动删除 `modules_update` 内容后，`status` 会实时校正旧 `stg`/结果行缓存，安装前也会清理失效的暂存壳目录与孤立 `update` 标记，避免继续误报待重启或阻碍重装。
- 镜像模式支持 `auto`（并发探测自动选最快）、`direct`（直连）以及 `mirrors.conf` 中内置的单个镜像；默认代理为 2026-12 实测可用的 `gh-proxy`、`fastgit`、`xsadwsd`、`imciel`、`ednovas`（`ghfast` / `moeyy` / `gitmirror` 已失效并移除）。选择结果保存在模块目录的 `mirror.mode`。
- 镜像表位于 `mirrors.conf`，格式为 `名称|URL模板|超时秒`，`{URL}` 会替换成原始地址；仅 GitHub / GitHubusercontent 地址会走代理模板，其它地址固定直连。设置页“测试镜像”经后台任务异步测速，探针为固定提交的 raw 小文件并校验响应内容（排除返回 200 的错误页），完成后显示具体测试时间（如 `12.19 02:19`）。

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
│   ├── options.sh        # 兼容垫片：exec scripts/mu options（四段式选项读写，不联动小模块）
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
│   ├── pack.py           # 打包脚本（生成 Module-Updater-<version>.zip）
│   └── META-INF/         # KernelSU 官方安装器
├── tools/                # 开发/发布工具链（不进入模块 zip）
│   ├── build.sh          # 构建 Android arm64 的 scripts/mu，必要时重建 Hook APK
│   ├── package.sh        # 调用 build/pack.py 生成 zip
│   ├── device_push.sh    # 校验平板型号并推送 zip 到 /data/local/tmp
│   ├── device_install.sh # ksud module install 热安装并校验 version/md5
│   ├── hot_install.sh    # 日常改动主流程：构建→打包→推送→热安装（不碰 GitHub）
│   ├── release_bump.sh   # 发版：同步更新 module.prop/WebUI/README/manifest 版本
│   ├── release_chain.sh  # 发版主流程：发版→打包→推送→安装→（经确认）上传 GitHub
│   ├── github_publish.py # 上传 GitHub：推送 main/tag、创建/更新 Release（可废弃旧版）
│   └── github_deprecate.py # 把指定仓库旧 Release 标记废弃并移除旧附件
└── test/
    ├── sim.sh            # 本地仿真端到端测试（假 curl/ksud）
    ├── hook_sim.sh       # hook/options/hook_ctl 分发与联动回归
    ├── persist_test.sh   # 设置持久化与热安装回执回归
    ├── perm_test.sh      # 安装解压 0644 后执行位自愈回归
    ├── ui_options_test.js# WebUI 行为回归（Node，无浏览器）
    ├── ui_features_test.js # 安装/扫描/模块仓库/设置行为回归（Node）
    ├── ui_group_test.js  # 同名模块分组收起/展开/全选确认回归（Node）
    ├── stale_stage_test.sh # 待重启脏状态与安装前清理回归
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
sh test/stale_stage_test.sh
sh test/mirrors_conf_test.sh
sh test/bootcheck_test.sh
node test/ui_features_test.js
node test/ui_group_test.js
node test/ui_options_test.js

# 基准（shell 旧实现 vs Rust 实现）
python3 test/bench_mu.py --shell-src .workbuddy/backup-pre-rust --rust-bin rust/target/release/mu

# 重新构建随包 LSPosed 小模块（改 HookEntry 后）
sh hook/build.sh

# 打包可刷入 zip（输出 Module-Updater-<version>.zip）
python3 build/pack.py

# 日常改代码后的固定流程：构建 → 打包 → 推送平板 → 热安装并校验
# （不改版本号、不打 tag、不触碰 GitHub）
sh tools/hot_install.sh

# 发版链条：发版 → 打包 → 推送 → 安装到平板 → 上传 GitHub
# 默认不上传 GitHub；只有显式提供仓库并确认（或已获用户明确同意后加 --yes-publish）才执行第 5 步
sh tools/release_chain.sh beta1002 1002
sh tools/release_chain.sh beta1002 1002 --publish-github Analytical-CN/Module-Updater-Rust --yes-publish --deprecate-old
# 仅废弃指定仓库里的旧 Release（标记已废弃并删除旧附件）
python3 tools/github_deprecate.py --repo Analytical-CN/Modules-Updater --confirm
```

> 设备默认 `MU_DEVICE=100.115.103.14:5354`、型号校验 `TB322FC`；可用环境变量覆盖。未获用户明确允许前，不得调用 GitHub 上传步骤或手动推送远端。

## 开源协议

本项目使用 [GNU General Public License v3.0](LICENSE)（GPL-3.0）。

本程序为自由软件：你可以依据自由软件基金会发布的 GNU 通用公共许可证第 3 版（或你选择的任何更新版本）条款重新分发和/或修改它。本程序按“现状”提供，不附带任何担保。随包分发的 `scripts/mu` 等二进制对应源码位于本仓库 `rust/` 目录。

© 2026 Analytical_CN
