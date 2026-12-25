# Module Updater（Rust 重写版）

> 本文档面向实现与开发；安装和用法见 [README](../README.md)，版本变化见 [CHANGELOG](../CHANGELOG.md)。

原模块的 shell 脚本层（`scripts/core.sh` 及其 10 个入口脚本）用 Rust 重写为单文件可执行程序 `mu`，无任何第三方 crate 依赖（仅 std），输出协议、落盘文件、环境变量与退出码全部保持原样。

模块 id 为 `adaptive_module_hub`（显示名保持 `Module Updater`），Rust 中常量 `ctx::MODULE_ID` 同时用于默认模块目录回退与 KernelSU module config 的 `KSU_MODULE` 命名空间；运行时状态/临时文件名仍沿用 `module-updater.*`（与显示名一致，迁移无需清旧状态）。

## 目录

```
rust/
├── Cargo.toml          无外部依赖
├── src/
│   ├── main.rs         多调用入口 + 子命令分发
│   ├── ctx.rs          Paths / Ctx：环境变量、根目录推断、协议输出
│   ├── util.rs         时间戳、数值清洗、逐行拆分等
│   ├── manifest.rs     module.prop 与更新清单解析（对齐 shell 的子串搜索语义）
│   ├── options.rs      options.conf / module config 选项
│   ├── mirrors.rs      镜像表与 {URL} 展开、测速/打开页面/安装脚本选优包装
│   ├── probe.rs        唯一动态镜像探测器（并发、超时、取消、回退、策略）与探测协议
│   ├── net_shim.rs    安装子进程网络垫片（argv0=curl/wget 时包装真实命令）
│   ├── lock.rs         跨进程 mkdir 互斥锁
│   ├── desc.rs         override.description / module.prop 描述回写
│   ├── state.rs        进度快照原子写
│   ├── fetch.rs        更新清单取回（经 probe 引擎）与 zip 下载传输
│   ├── scan.rs         收集 / 检测 / 流式输出 / tally / 聚合 / 扫描主循环
│   ├── update_policy.rs 更新纯策略（状态归类/重试/防降级/下载动作/阶段标签，含单测）
│   ├── update_run.rs   更新流水线执行器（扫描/下载队列/串行安装/LSPosed 自更新置末）
│   ├── protocol.rs     输出协议单一事实源（TSV 标签/行构造 + fixture 契约单测）
│   ├── scan_zips.rs    本地 zip 扫描（白名单/全盘/私有区 + 扫描清单输出）
│   ├── zip_actions.rs  本地扫描清单动作（安装/移动/删除/README）
│   ├── cmd_scan.rs     check 检测命令（re-export update_run 的 update 入口）
│   ├── repo/           仓库模块：mod（列表/刷新/预热）、autosync（自动索引同步：MMA 清单探测 + 可选 Token MMR + 状态/Token 命令）、json、local（索引+6列解析缓存+权威覆盖）、resolve、official、install
│   ├── cmd_web.rs      status / poll / spawn / __job / options / mirrors
│   ├── cmd_hook.rs     hook / action / hotinstall / uninstall / prop
│   ├── hookctl.rs      LSPosed 小模块安装卸载（对应 hook_ctl.sh；已装且 versionCode 一致跳过重复安装）
│   ├── reboot.rs       重启判定/执行（ksud debug info late_load → 软重启 ksud soft-reboot / 普通 → 硬重启 svc power reboot）
│   └── support.rs      支持开发累计提示（其他模块成功更新/安装计数，每 10 次置 pending；ack/optout；support.conf + config 持久化）
└── compat/             兼容垫片：保留原脚本名，一行 exec 转发到 mu
```

## 构建

```sh
. /home/analytical-cn/Data/devkit/env/rust.env

# 本机（测试用）
cargo build --release

# Android arm64（与模块一起分发）
CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=$DEVKIT/toolchain/android-sdk/ndk/27.1.12297006/toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android34-clang \
  cargo build --release --target aarch64-linux-android
# 产物：target/aarch64-linux-android/release/mu（约 440 KB，动态链接 libc）
```

## 调用方式

```
mu check | update | status | poll [token] | spawn check|update [silent|manual] [reuse] <token>（update 默认 silent；manual 为 WebUI 手动更新；reuse 复用 30 秒内 check 完整结果不再重扫）
mu options get|set <0|1|2|3>
mu mirrors get|set <auto|direct|gh-proxy|fastgit|xsadwsd|imciel|gh-proxy-org>
mu hook urls|trigger|update
mu hook-ctl install|uninstall|status
mu lsp-hook get|set <0|1>       独立 LSPosed Hook 开关（安装/卸载小模块 + 持久化）
mu no-interactive get|set <0|1> 无交互安装开关（模块根 no_interactive + module config；仅静默/自动安装时隐藏 getevent 走脚本默认分支）
mu support get|ack|optout|add [n] 支持开发累计状态（SUPPORT_COUNT/PENDING/OPTOUT；ack 清除本轮 pending，optout 停止计数并清零）
mu reboot-info                  只读：输出 REBOOT=soft|hard、DETECTED=1|0、PENDING=<待重启模块数>（按 ksud debug info 的 late_load 判定，无法识别时保守为 soft）
mu reboot [auto|soft|hard]     执行重启（auto=越狱/晚加载→ksud soft-reboot；普通→/system/bin/svc power reboot 或 /system/bin/reboot）
mu action | hotinstall | uninstall | prop <file> <key>
```

也支持 busybox 式多调用：可执行文件命名为 `check.sh`、`hook_ctl.sh` 等时按同名子命令分发。

## 部署现状（已完成集成）

模块内已是 `scripts/mu`（Android arm64 产物）+ `compat/*.sh` 薄垫片，原 `scripts/core.sh` 已删除：

- WebUI（`webroot/index.html`）热路径直接调用 `scripts/mu poll|spawn|status|options|mirrors`，去掉每次轮询的 `sh` 启动开销；
- LSPosed 小模块仍调 `sh scripts/hook.sh urls|trigger|update`（垫片转发，不改 APK）；
- `action.sh` / `hotinstall.sh` / `uninstall.sh` 为一行 `exec scripts/mu <sub>` 兼容入口；
- `customize.sh` 与打包脚本未变（`pack.py` 的 `FILES` 已包含 `scripts/mu` 与垫片）。

## 相对首版 Rust 实现的优化（已落地）

- `spawn`/`__job`：任务在 `__job` 进程内直接执行（输出写入缓冲文件 sink），少一次 `fork+exec`；
- 扫描主循环：扫描线程完成后经通道立即唤醒（原先固定 50ms 轮询），完成后尾延迟最多省 50ms；
- 镜像探测：全部探测返回或已可提前定论时立即结束本轮 50ms 等待（选镜与归因规则不变）；
- 初始描述线程：首次写进度描述前先 join，消除进度描述与「至少有 0」互相覆盖的竞态；
- 输出：`poll`/`status` 整段一次写出；`Cargo.toml` 去掉 `panic = "abort"`，工作线程 panic 被 join 吸收而不拖垮进程；
- `poll`/`status`/`options`/`mirrors` 单次调用本机中位 1.9–2.0ms（旧 shell 2.1–3.3ms）。

## 未迁移部分及原因

- `webroot/index.html`：运行在 KernelSU WebView 里的界面，只能 HTML/JS；只是通过 `ksu.exec` 调脚本入口。
- `hook/` Java：Xposed 模块必须以 DEX/Java 形式在被注入进程内运行，不能是原生二进制；它只通过 `hook.sh` 三个子命令与主模块交互。
- `customize.sh` / `hotinstall.sh` / `uninstall.sh`：十几行的安装器协议薄壳，由 KernelSU 安装器直接 `sh` 执行。

## 需要调整的调用点 / 接口适配

1. **`action.sh`（模块根）必须替换**：原版 `source scripts/core.sh` 调用 shell 函数 `mu_options_load`，Rust 版没有可 source 的函数。用 `compat/action.sh`（`exec scripts/mu action`）。
2. **`build/pack.py` 的 `FILES`**：把 `scripts/core.sh` + 9 个 `scripts/*.sh` 换成 `scripts/mu` 与需要的垫片（`scripts/{check,update,status,poll,spawn,options,mirrors,hook,hook_ctl}.sh`），`action.sh` 换成 compat 版本；二进制与 `.sh` 同设 `0o755`。
3. **直接 `sh scripts/core.sh` 的开发/调试脚本**：`test/dev_perf.sh`、`test/debug.sh`、`test/dev_pick.sh`（source 后调内部函数）需改写为调用 `mu` 子命令；`test/dev_full.sh`、`test/final_check.sh`、`test/sim.sh` 走 `sh scripts/check.sh`，放垫片即可继续用。
4. **外部查询 `mu_prop`**：改为 `mu prop <module.prop> <key>`（输出同样不带尾随换行）；`mu_json_parse` 等内部函数无外部调用点，未暴露。
5. **`hook_ctl` 定位**：`options set` / `hotinstall` 仍先检查 `scripts/hook_ctl.sh` 存在并按 `sh` 调用（与原逻辑一致）；若该文件不存在但 `scripts/mu` 在，则直接走内置 `hook-ctl` 实现。
5b. **安装管线 `install_archive`**：`ksud module install` 以独立进程组启动，stdout/stderr 写 `tmp/out.<key>`，每 25ms 增量读取并逐行回调（调用方写 `LOG` 并 flush，供 `poll` 运行中回传）；检测到 `getevent`/`KEY_VOLUME*` 交互脚本时输出提示；仅在静默安装（自动更新 / Hook / Action，`spawn update silent` 或直接 `mu update`）且 `no_interactive=1` 时构造 PATH 符号链接垫片（排除 `getevent`）让脚本走默认分支；WebUI 手动安装（`install-zips`、`repo-install`、`spawn update manual`）不启用该开关。超时为双阈值：默认 300 秒无新输出（`MU_INSTALL_TIMEOUT` 可覆盖）与 1800 秒总时长（`MU_INSTALL_MAX_TIMEOUT` 可覆盖），任何新输出都会重置空闲计时；超时 `kill(-pgid, SIGKILL)` 终止整个安装进程组并输出原因。`poll` 的 `OUT` 段使用 `emit_out_bounded`：保留全部控制行，安装日志仅保留尾部 16KB，避免数万行日志（如 ancli 安装容器）超出 `ksu.exec` 传输上限；`install_archive` 最多记录 5000 行日志。
5c. **重启判定 `reboot.rs`**：与 KernelSU 管理器 `isSoftRebootPreferred()` / `reboot()` 同原则——越狱模式即 late-load（`ksud debug info` 输出 `late_load: true`，内核 `KSU_GET_INFO_FLAG_LATE_LOAD`）→ `ksud soft-reboot`（模拟系统重启：重启用户空间/重新应用模块，不重启内核、保留 root）；普通模式 → `/system/bin/svc power reboot || /system/bin/reboot`；`debug info` 不可用时保守软重启。`reboot-info` 的 `PENDING` 以 `scan::is_staged` 统计有效 `modules_update/<id>/module.prop`。
5d. **支持开发计数 `support.rs`**：三类成功安装路径（`cmd_update` 更新、`scan_zips` 本地安装、`repo` 仓库安装）在安装成功后对非本模块 id 调用 `support::add(paths,1)`；状态保存在模块根 `support.conf`（count/pending/optout）并同步 module config 三键；每满 10 次 `count-=10` 且 `pending=true`；`ack` 仅清 pending，`optout` 置 optout 并清零后 `add` 直接忽略；`restore_file` 在 `hotinstall` 从 config 回写文件，`uninstall` 清理三键。
6. **依赖关系**：运行时依赖不变——`curl`（网络）、`ksud`（安装与 module config）、`pm`（小模块开关）、`/proc`；不再需要 `sh` 解析逻辑（除垫片）、`awk`/`sed`/`tr`/`sleep` 等外部命令（时间戳、字段解析、50ms 轮询、描述改写全在进程内完成）。
7. **并发模型**：原实现每个模块一个子 shell、每个镜像一个后台 curl；现在模块/镜像各一个线程，各自仍启动 `curl` 子进程，跨进程锁、结果文件、流式文件、状态快照格式不变，WebUI 轮询协议不受影响。

## 已知细微差异（均不影响协议与外部可观察语义）

- 镜像耗时完全相同时按镜像表顺序取先者（与原实现一致）；`sleep 0.05` 轮询换成线程通道 + 50ms 窗口，选镜像结果一致。
- 安装器 `ksud` 不存在时，原 shell 会把 shell 报错行写进 `LOG<TAB>...`，Rust 版 `out.<id>` 为空（两者都判 `INSTALL FAIL`）。
- 扫描保护超时（`MU_SCAN_GUARD`）触发时原实现杀子壳后立即汇总；Rust 版不再等待扫描线程（进程退出时线程随之结束），结果同样是当前已完成部分的汇总。
- `options.sh` / `mirrors.sh` 原版按脚本位置强制覆盖 `MU_ROOT`；Rust 版统一为 `MU_ROOT` 环境变量优先、否则按可执行文件位置推断（默认路径下行为一致，便于仿真与测试）。

## 第二轮优化（23:10）

- 探测沉降窗：首个有效 `updateJson` 到达后只再等 15ms 收集同批返回者即可定论（原先要等满 50ms 轮次）；错峰模拟（直连 50ms/代理 450ms）下 check 114.9→88.5ms（-23%）、update 125.2→99.9ms（-20%），等时模拟内无变化（噪声内，不宣称收益）。
- 扫描/探测/下载/描述线程改用 160KB 栈（默认 1–2MB 虚拟栈）。
- LSPosed 小模块 `HookEntry.java` 改为直接执行 `'<模块>/scripts/mu' hook trigger|update|urls`，去掉每次触发的 `sh`（重新执行 `sh hook/build.sh` 生成 APK，已校验签名与 dex 字符串）。
- WebUI 轮询下限 70→100ms、退避 140/180/240ms（仍保留 10fps 级进度刷新）；空闲零轮询不变。
- 未做项：curl 单进程 `-Z/--parallel` 经实测会等全部传输结束后才输出（丢提前取消/404 快速失败），不采用。

## 扩展命令（beta1001+）

```
mu scan-zips t1|t2|t3|t4[,...]     本机 zip 扫描（只读；写 MU_ZIPS manifest）：T1 快速白名单（经核实下载/接收目录，Download 深度3覆盖子目录）；T2 限深全盘（内置+SD，深度上限5，覆盖默认扫描的全盘部分）；T4 不限深全盘（内置+SD，含 Android/data）；T3 应用私有（QQ/微信/夸克）；默认模式=t1,t2，快速=t1，全盘=t4,t3；清单第 11 列标记根目录是否有 README.md、第 12 列标记 install.sh/customize.sh 是否含音量键交互特征（缓存同步记录）
mu zips-readme <idx>              读取扫描清单对应模块包根目录 README.md（≤32KB，校验扫描根；无 README 返回非 0）
mu zips-cancel                    取消进行中的扫描
mu install-zips <idx,idx,...>     按 manifest 索引批量串行安装（≤20，未知索引整批拒绝）
mu move-zips <idx,idx,...>        把所选模块 zip 移到内置 Download/modules（同名自动 -N；跨文件系统复制后删源并更新 manifest）
mu delete-zips <idx,idx,...>      删除所选模块 zip（校验扫描根 + 根级 module.prop；确认后不可恢复；更新 manifest）
mu repo refresh [--sched|--run|status]  刷新索引：无参数同步刷新官方缓存+本地清单（CLI 兼容）；`--sched` 立即返回（`REFRESH running|scheduled base=<ms>`）并后台分离进程执行；`--run` 持 `<lock_dir>.refresh` 锁，内部并行跑自动索引同步（`sync_once`，持 sync 锁，已被占则跳过）与本地动态源清单强制刷新（持 warm 锁）；`status` 输出 `REFRESH running=0|1 done=<ms>`
mu repo list|resolve <id>|install <id>   KernelSU 官方索引缓存/搜索/详情解析/安装（下载经 mirrors 模式并发 HEAD 选最快后完整下载，失败按序回退）
mu repo sync [ttl|status]       自动索引同步：默认 12h 新鲜期；`status` 输出 `SYNC fetched= count= mmr= mmr_err= running=`；`--run` 为后台子进程（`<lock_dir>.sync` 锁）；同步官方清单与 MMA 社区库（逐仓库 module.prop + update.json 探测，`MU_REPO_AUTO`），配置 Token 时额外直连 API 同步 Magisk 旧官方库（`MU_REPO_AUTO_MMR`，pushed_at 增量）；快照（索引+state）就绪后权威覆盖随包 magisk-alt/magisk-official；仓库并发上限 4、单请求单 curl、last_update 未变复用
mu repo token [set <token>|clear] 查看/设置/清除可选 GitHub Token（`<root>/github_token` 0600 + KernelSU module config 备份；状态只输出 TOKEN set|none|cleared 不回显；清除同时删除 MMR 自动快照）
mu mirrors test|set-conf <b64>|reset-conf       镜像并发测速（固定提交探针 + 内容校验）/校验保存/恢复默认
mu mirrors open <github-url>                   为 GitHub 页面选择最快镜像（按当前模式并发 GET 探活 2xx/3xx，最先有效响应胜出；direct 模式零请求；全失败输出原地址；仅接受 https://github.com/ 链接）
mu spawn mirrors-test <token>     WebUI 设置页使用的镜像测速后台任务（避免长命令阻塞）
mu bootcheck get|set <0|1>        开机检查开关（模块根 boot_check + module config）
mu lsp-hook get|set <0|1>        LSPosed Hook 开关（模块根 lsp_hook + module config；开=确保小模块已安装，关=卸载；hook-ctl install 在已装 versionCode 与随包一致时跳过 pm install）
mu no-interactive get|set <0|1> 无交互安装开关（模块根 no_interactive + module config；仅静默/自动安装时对交互脚本隐藏 getevent，WebUI 手动安装不启用）
mu bootcheck-run                  service.sh 调用：等开机/探网/静默 check（不自动安装）
```

新增运行时文件（`/data/local/tmp/`，均可用环境变量覆盖）：
`MU_ZIPS`(module-updater.zips)、`MU_ZIPSTATE`、`MU_ZIPSTOP`、`MU_INSTSTATE`、`MU_REPO_INDEX`、`MU_REPO_ZIP`、`MU_CHANGELOG`；
测试缝隙：`MU_SCAN_ROOT`、`MU_SCAN_SD_ROOTS`（冒号分隔）、`MU_SCAN_PRIVATE_ROOT`、`MODULES_UPDATE_DIR`、`MU_BOOTCOMPLETED_FILE`、`MU_SKIP_BOOT_WAIT`、`MU_BOOT_WAIT_SECS`、`MU_NET_WAIT_SECS`、`MU_NETCHECK_URL`。
更新流水线（beta1002+）：`cmd_update` 不再等待全扫/全下后统一安装，改为扫描线程逐模块 `pick_fetch→check_one`，发现 update 立即进入下载队列（`MU_DL_CONCURRENCY` 默认 3），每个下载校验通过后立即进入唯一串行安装线程（跨进程锁持有至安装阶段结束）；本模块自更新排最后安装；网络类暂态错误（no_mirror/fetch_fail/http_408/429/5xx）延迟 `MU_RETRY_DELAY_MS`(默认 1500ms) 后台重试 1 次，下载失败同样延迟重试 1 次；下载后校验 ZIP 中央目录/本地头/根 `module.prop` 可读且 id/versionCode 与清单一致；`result` 缓存写 9 列（含 zipUrl），WebUI 在 30 秒内显式传 `reuse` 时复用最近 check 结果免二次扫描；复用前校验每行本地版本与磁盘 `module.prop` 一致，且热安装写入的 `dev_build` 标记晚于缓存结果时丢弃复用。自动链路（`silent=true`）在入队前校验目标 `versionCode` 严格大于当前已装版本，否则降为 latest 并输出跳过日志；手动本地/仓库安装不做该拦截，由 WebUI 确认弹窗负责降级提示。热安装打包（`MU_DEV_BUILD=1`）会在 zip 根目录写入 `dev_build`，正式发版包不含该文件。

`status` 追加 `BOOTCHECK=`、`LSPHOOK=`、`NOINTERACTIVE=`、`SUPPORT_COUNT=`、`SUPPORT_PENDING=`、`SUPPORT_OPTOUT=`、`SELF`（本模块自身缓存行，`MODS` 段排除自身）、`MIRRORS`、`CHANGELOG`；`check`/`update` 输出 `SELF<TAB><8列>` 行且 `MOD` 行不再包含本模块；`stream` 也跳过自身；模块自身 `module.prop` 声明 `updateJson` 指向仓库根 `update.json`，发版脚本 `release_bump.sh` 同步 `update.json` 的版本/下载地址。`poll [token] [zips_offset]` 追加 `ZIPSTATE`、`INSTSTATE` 段，**任务运行中（JOB running）也会附带 `OUT` 段输出已产生的任务日志**（安装器输出逐行 flush，实现边安装边查看/交互提示）；**只有显式传第二个参数 `zips_offset`（扫描任务）才输出 `ZIPS` 增量段**，避免仓库安装等普通任务轮询回传整份扫描清单导致 `ksu.exec` 输出截断（曾使已成功的 LSPosed 安装被 UI 误报「返回 0」）。
`status` 会按真实 `modules_update/<id>/module.prop` 校正 done 状态里的 `stg=` 与结果缓存中失效的 `staged` 行（改为 `latest` 并刷新本地版本）；安装链路（update / install-zips / repo-install）在调 `ksud` 前会清理失效暂存目录与孤立 `update` 标记。`hotinstall` 会自动迁移旧 id（`module_updater` / `modules_updater`）的 module config 偏好，清理旧模块目录、旧配置目录与旧 id 的 `hot_install_trash` 残留。
WebUI：悬浮底栏页签 `更新 | 安装 | 设置`；顶栏透明、卡片本体悬浮且左右各留 8px（标题 21px/说明 12px，高度同步加大；顶部空隙用背景色遮挡滚动内容）；设置页镜像模式卡为自定义下拉（隐藏原生 select，随行自适应，原位展开菜单；点击选项自动应用、无保存按钮；「镜像模式下拉 / 测试镜像 / 自定义镜像源」同一行，自定义镜像源按钮变色表示展开态）；页尾「关于」卡使用 LSPosed Hook 图标，支持开发入口为高亮「打开 ›」入口，弹层展示原捐赠二维码并可保存相册；累计成功更新/安装其他模块每满 10 个后下一次进入页面自动打开支持开发弹层（带「不再提示」，点击调用 `mu support optout` 并提示可在设置页重新找到；未点则下轮继续；手动打开不显示不再提示）；安装页二段开关为实心蓝色胶囊（与底栏区分），顺序为「模块仓库 / 本地安装」（模块仓库在左，**默认进入安装页即模块仓库**；切到本地安装才首次自动扫描）；「本地安装」按钮改名「开始扫描」，下方为三段单选模式：默认扫描（t1,t2，首次进入本地安装触发）、快速扫描（t1）、全盘扫描（t4,t3）；同名多包默认收起并显示最新版本，收起态为真实叠卡（后两张同尺寸卡片向右下依次错位，右侧与底部露出边缘），单卡不再有左侧透明边框伪影，叠卡组上下外间距对称（margin-top 16 / margin-bottom 28 = 下露 12 + 16），单卡间距 10；展开后可逐项勾选，收起分组勾选全选需确认、部分选中半选态；含 `README.md` 的模块卡片/分组头显示「查看 README」入口，点击 `mu zips-readme <idx>` 弹窗只读展示正文；音量键交互脚本卡片/确认框警告「需音量键」；**本地安装 / 模块仓库安装 / 更新安装统一调用更新页的 `scriptPanel` 安装脚本页面**（`openScriptView` / `updateScriptFromOut` / `finishScriptView` / `closeScriptView`：标题状态徽标 + 事件列表 + 大尺寸日志区 `scriptLog`（约 60vh，自动滚动）= 同一个页面不同来源分支，完成后显示统一完成横幅与「返回更新页」）；多选安装/移到 Download/删除；本地/仓库/更新安装结束（`finishScriptView`）成功时调用 `mu reboot-info`，若 `PENDING>0` 则在更新页右下角自动弹出 `rebootFab`（标签按 `REBOOT` 显示「软重启」或「重启」，点击调用 `mu reboot`，失败提示并恢复）；失败（下载失败/安装失败）时同一位置显示警示色「重试」按钮（`data-act=retry`，循环箭头图标），点击重试失败操作（仓库安装同模块、本地安装失败项、更新全部 force 重跑），不再以旧 `PENDING` 覆盖失败提示；`ZIPINSTALL` 第 4 列状态为 `OK|DLFAIL|FAIL`（第 5 列附失败原因；`DLFAIL`=解析/下载失败，`FAIL`=安装失败，`install-zips` 仍只输出 `OK|FAIL`），`DONE` 前端按 `fail_count`（下载失败）与 `failed_install`（安装失败）分别汇总；「模块仓库」显示已装与真实待重启，安装前确认弹窗（本地索引条目带「本地索引」/本模块「本模块」标签，官方条目带「官方收录」，确认框标注来源「本地索引（repo-indexes）」或「modules.kernelsu.org 官方索引」）；同 id 多包分组头部修正闭合标签避免 flex 串列；模块仓库本地索引 `json=` 条目用清单缓存；关于卡新增「模块推荐」（DualWifi / ChargeBoost / Tailscaled Next / Module Updater 四条 `GH_OPEN_LINKS`）与「GitHub 主页」入口：点击调用 `mu mirrors open '<github-url>'` 启动镜像选择（`mirrors::pick_open_url` 并发 `curl -4 -sS -L -m <timeout> -o /dev/null -w %{http_code}`，2xx/3xx 最先响应者胜出，返回展开后的镜像地址），再 `am start` 打开该地址；算法失败回退官方直连、`am start` 失败回退 `window.open`；关于卡可点条目统一样式：`fill` 同底 + 细描边，右侧 `entry-go` 为 28px 描边胶囊（`card` 底 + `primary` 字），支持开发加 `accent` 类保留 `primary-soft` 底与实心主色胶囊；`role=button/link` 均有按压缩放反馈；「设置」含紧凑镜像模式（测速/自定义源）、四段式自动更新（关闭/仅检查/弹窗询问/自动安装）、独立 LSPosed Hook 开关、无交互安装开关（位于 LSPosed Hook 与开机检查之间，样式同开关）、开机后检查一次；设置页页尾「关于」卡片使用 LSPosed Hook 模块图标（`webroot/img/lsp_icon.png`），「支持开发」独立弹层沿用原微信捐赠二维码（`webroot/img/donate.png`，来自 CurrentFish）并可保存到相册。顶栏为与设置页同款的 `Module Updater` 卡片。
统一动态探测引擎（beta1005 重构）：`probe.rs` 是仓库内唯一的镜像并发探测实现，其他模块只提供校验器与策略。协议：`Spec { url(原始 GitHub 地址), method(Get|Head), entries, timeout_min/max, stop(FirstValid{settle_ms} | WaitAll{extra_ms}), capture_body, direct_fallback, scratch, validate }` → `Vec<Hit { order, mirror_id, template, target, http_code, http_ok, latency_ms, body, valid }>`；镜像稳定 ID 即 `mirrors.conf` 名称列（`direct` / `gh-proxy` 等），`{URL}` 模板由引擎按 `mirrors::parse_entry/expand` 展开，非 GitHub 或空条目固定直连；curl 统一参数为 `-4 -sS -L [-I] -m <timeout> --connect-timeout 3 -o <bodyfile|/dev/null> -w "\n__MU_PROBE__%{http_code} %{time_total}" <target>`（测试桩无标记/裸 `code time`/无输出均兼容），响应体落临时文件后读入内存并删除，取消统一 kill 子进程。调用映射：`fetch::pick_fetch`=GET + FirstValid(15ms) + 选 latency 最小有效 JSON；`repo::fetch_manifest_url`=GET + WaitAll + 校验 update.json + 选 versionCode 最大 + 直连兜底；`repo::fetch_gh_release_info`=GET + WaitAll + 校验 Release JSON + 选 published_at 最新 + 直连兜底；`mirrors::pick_open_url`=GET 状态 + FirstValid(0)；`mirrors::rank_download_urls` / `fetch::download_via_mirrors`=HEAD + WaitAll 按耗时排名（后者再顺序完整下载）；`mirrors::test_entries`=GET 内容校验 + WaitAll。**解析缓存协议**：`MU_REPO_ZIP.manifests` 统一 TSV 6 列 `key<TAB>version<TAB>versionCode<TAB>zipUrl<TAB>fetched<TAB>mirrorId`，key 统一带类型前缀 `json:<update.json url>` / `gh:<owner>/<repo>`（旧版裸 URL key 读入时自动迁移为 `json:`）；最后列记录最近一次获胜镜像 ID 仅作溯源，不参与索引配置。索引/缓存内不写镜像域名与编号。

结构拆分（beta1005 第二轮）：`cmd_scan.rs` 只保留 `check`；更新流水线移到 `update_run.rs`，纯策略（`is_err_status`/`retryable_status`/`counts`/`target_strictly_newer`/`should_auto_skip`/`download_action`/`phase_label`）移到 `update_policy.rs` 并有 `cargo test` 单测；`repo.rs` 拆为 `repo/{mod,json,local,resolve,official,install}.rs` 并删除历史死函数（`fetch_text`/`sleep_ms`/`env_curl`/`curl_capture*`）；`repo::cleanup_stale_cache` 在热安装时清理 `*.manifests`、旧 `*.builtin` 与 `*.ghdl.*`/`*.gh.*`/`*.manifest.*` 残留。`probe.rs` 增加纯择优 helper（`fastest_valid` / `max_valid_by`）并被 `pick_fetch`、`fetch_manifest_url`、`fetch_gh_release_info` 复用，附 `parse_meta`/`effective_entries`/策略单测。WebUI 与仓库/更新输出解析统一为 `parseOutStream` 单入口（`parseOutLogs`/`parsePipelineProgress`/`parseUpdateEvents`/`updateScriptFromOut` 共用），同版本字符串不再被低 versionCode 误判为降级。

输出协议与结构拆分（beta1005 第三轮）：`protocol.rs` 是所有 Rust 写入端（更新/安装/仓库/扫描）的标签与行构造唯一来源（`scan/self_row/mod_row/dl/install_start/install/stg/badge/done/zip_install*/zip_file/zip_done` 与 `is_log_line`）；`test/fixtures/protocol_stream.txt` 是 Rust 构造输出与页面解析共用的契约样例，Rust `protocol::tests` 校验写入结果等于 fixture，`test/protocol_contract_test.js` 从 `webroot/index.html` 提取 `splitTsvLine`/`parseOutStream`（及包装函数）解析同一 fixture 校验日志/进度/事件语义，任一协议变更会导致两侧测试失败。`scan_zips.rs` 只保留扫描与清单输出（`root_dir`/`canonical_roots` 暴露给动作模块）；`cmd_install_zips`/`cmd_move_zips`/`cmd_delete_zips`/`cmd_zips_readme` 及其 manifest 辅助移入 `zip_actions.rs`，输出经 `protocol` 构造（`main.rs`/`cmd_web.rs` 调用点同步）。本地索引预热：`mu repo warm [ttl]`（默认 1800 秒）读取本地索引 `json=`/`gh=` 动态源，缓存缺失或 `now-fetched>=ttl` 时才调度：主进程以 `process_group(0)` 启动分离子进程 `repo warm --run <ttl>`（stdio 丢弃）并立即输出 `WARM scheduled`，全部新鲜输出 `WARM fresh`；`--run` 持独立锁 `<lock_dir>.warm`（非阻塞 `acquire(0)`，重复调度只有一个真正刷新），完成后释放并合并写缓存（先收集结果、join 线程后再读最新缓存写入，缩小与 `repo refresh` 并发覆盖窗口）。本地动态源批量刷新（warm/refresh 共用 `refresh_local_manifests`）改为 6 线程有界工作池消费共享任务队列；先用首个 GitHub 动态源经 `probe` 测速一次选出最快镜像模板，后续请求复用该模板单 curl（失败才按镜像表顺序回退、明确 404 立即停止），避免每个源各自 `WaitAll` 探测全部镜像。WebUI 首次成功加载仓库列表后调用 `repo warm 1800`，收到 `WARM scheduled` 时 5.6 秒后在仍停留仓库页且空闲的条件下静默重拉 `repo list`（不显示加载态、不弹窗）。真机只读冒烟：`test/smoke_device.sh`（版本、`mu`/`index.html` md5、`dev_build`、`reboot-info`、`repo list` 行数、临时文件残留）。

安装脚本网络垫片（beta1005）：`install_archive` 在 `tmp/net.<key>/` 目录把当前 `mu` 软链为 `curl`/`wget` 并前置到 `ksud module install` 子进程 `PATH`（与 noinput 隐藏 getevent 垫片叠加时排最前），同时传 `MU_NET_REAL_PATH`（原始 PATH，用于回溯真实命令）与 `MU_ROOT`；`mu` 以 `curl`/`wget` 名称启动时进入 `net_shim::run`：解析参数保留原参数与输出语义，curl 缺省时前置 `-4 --connect-timeout 15 --speed-limit 1024 --speed-time 20`，wget 缺省时前置 `-T 30`；GitHub / GitHubusercontent 地址经 `mirrors::rank_download_urls` 并发 `curl -I` 探测（2xx/3xx 有效，超时 ≤6s）按耗时选优，全部探测失败仅回退直连，执行失败逐级回退下一条并在 stderr 输出 `[net]` 日志；安装前 `zip::script_urls` 扫描 zip 内全部 `*.sh`（最多 24 个、每个 ≤64KB）提取 http(s) 地址（去重最多 12 条）写入安装日志；`MU_NET_SHIM=0` 关闭垫片与预扫描。测试见 `test/install_net_shim_test.sh`。

**本地索引自动同步（beta3001）**：`repo sync [ttl|status]` 的 `--run` 持 `<lock_dir>.sync` 锁后台执行（非 run 输出 `SYNC fresh|running|scheduled`）；`autosync.rs` 并行刷新官方索引（复用 `refresh_official_cache`）与 MMA 清单，MMA 按 `last_update` 增量复用 `repo-auto.state`、逐仓库 `module.prop` + `update.json` 探测（404/200 无效内容缓存 skip，瞬时失败保留旧状态），清单经 probe 选最快镜像模板、后续请求单 curl 复用模板，仓库并发上限 4；`MU_REPO_AUTO` 与 `MU_REPO_AUTO.state` 同时存在才算快照就绪，`load_local_index` 据此忽略随包 `magisk-alt.conf`（权威覆盖，上游删除/改名不留旧行）。配置 `github_token` 时 `sync_mmr` 直连 GitHub API（`Authorization: Bearer`，不走第三方镜像避免 Token 外泄）拉 `Magisk-Modules-Repo` 组织清单（`pushed_at` 增量复用）+ `releases/latest`（复用 `parse_gh_release`，仅收含可用 zip 资产），写 `MU_REPO_AUTO_MMR` 并权威覆盖 `magisk-official.conf`；`repo token [set|clear]` 管理 0600 Token 文件（状态不回显，清除删 MMR 快照）。`<auto>.meta` 存 `fetched/count/mmr/mmr_err`；WebUI 仓库页显示 `自动索引 N(+M) 条 · MM-DD HH:MM 同步`，进入页面自动立刻同步（`repo sync 0`，之后用 `repo sync status` 轻量轮询，不再重复调度）；刷新与同步按钮合并为单一「刷新索引」（`repo refresh --sched` 后台异步，并行自动索引同步 + 本地清单强制刷新，每 1.5s 查 `repo refresh status`，`done` 时间戳推进后静默重载列表一次），期间不设列表加载态、不阻塞搜索/筛选/滚动；`repoHasUpdate` 以 `tcode>instC`（缺 code 退回版本字符串非降级差异）标「可更新」、按钮「更新」、确认「确认更新」，新增「仅已装 / 可更新」筛选；统一测试入口 `test/run_all.sh`（默认并发 4 跑独立宿主测试，`--device` 末尾串行跑真机冒烟）。

`repo list` 输出 16 列：前 12 列同前（id/名称/version/作者/stars/updated/meta/summary/已装版本/已装 versionCode/待重启版本/待重启 versionCode），第 13 列 `local` 标记本地索引来源（官方为空），第 14 列为目标 `versionCode`（本地索引取索引/清单缓存，官方为空；用于 WebUI 判断并提示手动降级），第 15 列 `otherInst` 为同 id 已装的其他变体名称（本行变体未装时），第 16 列 `otherStaged` 为同 id 待重启的其他变体名称。索引来源：① 官方索引缓存 `MU_REPO_INDEX`（`repo refresh` 拉 `modules.kernelsu.org/search/zh-CN.json`）；② 模块目录 `paths.root/repo-indexes/*.conf`（按文件名排序、文件内行序）。本地索引行格式：`id|名称|version|versionCode|source|作者|简介|更新日期[|device]`（`#` 注释/空行忽略；`id` 需通过 `safe_id`；`source` 为 `zip=<http(s) url>` 直接安装包、`json=<update.json url>` 安装时解析、或 `gh=<owner>/<repo>` 无 updateJson 的 GitHub 仓库；`versionCode` 非数字/缺列/非法 source 的行忽略；第 9 列 `device` 非空时仅当 `MU_MODEL` 或 `getprop ro.product.model` 完全匹配才生效）。身份与归并规则：模块身份 = `(id, 归一化名称)`（`norm_module_name` 仅保留字母数字并转小写，忽略空白/标点/大小写）；本地索引跨文件/多行仅 `(id, 归一化名称)` 相同才去重（先出现者生效）；官方行仅在与某本地条目 `(id, 归一化名称)` 相同时被合并跳过（本地优先），同 id 不同名视为两个模块并存（如官方 `zygisksu`=Zygisk Next 与本地 `zygisksu`=NeoZygisk 两行都输出）。已装/待重启按变体名称归因：同 id 候选（本地+官方）归一名称数 >1 时，只有名称匹配当前行才把已装/暂存状态归到该行（不匹配时写入第 15/16 列提示互斥）；单候选保持旧行为按 id 归因（兼容索引展示名与 module.prop name 差异）；同名称且暂存 version/versionCode 与已装一致的残留仍不算待重启。输出排序为「本地索引条目（文件/行序，本模块自身除外）→ 官方索引 → `adaptive_module_hub` 自身置末」。`resolve_zip_pick(paths,id,pick)` 支持 `Auto`（兼容旧行为：按 id 本地优先）/`Local{name}`（仅取本地 `(id,name)` 精确条目，未找到报错）/`Official`（跳过本地别名只走官方详情页）；`resolve_zip` 等价 `Auto`。`repo install` 参数兼容旧 `<id>`（Auto），WebUI 传 `<id>~l~<base64(name)>`（本地变体）或 `<id>~o~<base64(name)>`（官方来源），后端解码后走对应 pick；`cmd_spawn`/`__job` 透传该参数。`resolve_zip` 本地优先：`zip=` 直接返回地址（零网络）；`json=` 经 `probe` 引擎（`probe::Method::Get` + `WaitAll` + `fetch_manifest_url` 校验）下载解析 `zipUrl`（失败直连兜底），成功后写入统一解析缓存（`MU_REPO_ZIP.manifests`，6 列 key/version/versionCode/zipUrl/fetched/mirror；key 为 `json:<url>`），失败回退缓存地址；未命中本地再走原官方详情页解析与 12h 缓存。`repo refresh` 刷新官方索引后并发刷新全部本地 `json=` 清单 URL 与 `gh=` 仓库（均经 `probe` 引擎请求原始地址，多镜像按策略取优、全失败直连兜底；`gh=` 解析 `tag_name` 并在 assets 中排除含 `debug` 的 zip、按 `release/arm64/module` 权重选 zip 资产；只写 tag 与 zip 地址、不下载资产，单个失败保留旧缓存），写入统一解析缓存（key `json:<url>` / `gh:<repo>`，versionCode 列留空）；`resolve_zip` 对 `gh=` 实时取最新 Release（同样不下载资产，更新缓存 tag/zip，失败回退缓存 zip）；`repo list` 不访问网络（仅当官方缓存缺失时尝试 `repo refresh`；官方缓存损坏时若有本地索引则 stderr 告警并仅输出本地索引，无本地才返回 1），本地 `json=`/`gh=` 行版本优先取清单缓存、无缓存时回退索引静态列；`gh=` 缓存的 tag 与索引静态 version 一致时用静态 versionCode 兜底（`same_version_label` 比较忽略尾部 `(版本号)` 说明/前导 v/大小写，兼容 tag `v2.2.3` ↔ 静态 `v2.2.3 (7982)`），tag 不匹配且缓存无 versionCode 时清空该列（避免旧号误判降级）；WebUI 在 versionCode 缺失时用同规则的标签比较兜底，同版本不判「可更新」。随包文件 `repo-indexes/author.conf`、`repo-indexes/community.conf`（有 updateJson 的社区推荐，含 NeoZygisk、Tricky Store、Integrity Box、NoHello、zygisk-detach 等 19 条）、`repo-indexes/no-updatejson-github.conf`（无 updateJson 的 GitHub 仓库 `gh=`：SUSFS Guard LKM、SUSFS-FOR-KERNELSU、ZN-AuditPatch、Zygisk Next、Shamiko）由 `build/pack.py` 打包；`release_bump.sh` 仅同步 `adaptive_module_hub` 行兜底 version/versionCode（source 固定 `json=`，不写死 zip 地址），索引 404 风险由 `json=` 动态解析消除；`hotinstall` 会删除 `MU_REPO_ZIP.manifests` 旧缓存；清单抓取并发 `curl -fLsS -m <=4 --connect-timeout 3` 汇总结果取 versionCode 最大者（避免代理旧缓存），全失败直连兜底；原 `BUILTIN_REPOS` 硬编码与 `MU_REPO_ZIP.builtin` 缓存已移除。
`status` 的 `MIRRORS` 段始终输出 `mirrors.conf` 全部条目（不再随当前模式裁剪），供设置页切换/编辑。
默认镜像表更新为 2026-12 实测可用的 `gh-proxy` / `gh-proxy-org` / `fastgit` / `xsadwsd` / `imciel`（移除失效的 ednovas / ghfast / moeyy / gitmirror）。
限制：只扫描 `.zip` 文件名（微信/QQ 哈希无扩展名文件不覆盖）；ZIP 仅支持 method 0/8、非加密、非 ZIP64、根级 `module.prop`；T2 限深 5、T4 不限深，二者均包含 `Android/data`，仅跳过隐藏目录与 `System Volume Information` / `$RECYCLE.BIN` / `Lost.Dir`。T1 白名单来自 2026-12 联网检索与应用官方帮助页/平板实测目录，重点包含：QQ `Android/data/com.tencent.mobileqq/Tencent/QQfile_recv`（深度4）、`files/QQfile_recv`、公共 `tencent/QQfile_recv`；微信 `Android/data/com.tencent.mm/MicroMsg`（含 `<账号>/Download`）、公共 `tencent/MicroMsg/Download`；夸克 `Android/data/com.quark.browser/files/Download`、公共 `Quark`、Download/QuarkDownloads；UC `UCDownloads`、`Android/data/com.UCMobile/files/{UCDownloads,Download}`；迅雷 `ThunderDownload`、`Android/data/com.xunlei.downloadprovider/files/{ThunderDownload,Download}`；百度网盘 `BaiduNetdisk*`、`Android/data/com.baidu.netdisk/files/{bddownload,Download}`；阿里云盘 `AliYunPan`、`MyDocuments/AliYunPan_Download`；123云盘 `123云盘`（及 Download/123云盘）；天翼云盘 `ecloud`、`com/cn21/ecloud/file/download/finished`；微云 `微云保存的文件`、`Android/data/com.qq.qcloud/files/{Tencent/weiyun,file}`；115 `115wangpan/download`、`115`；PikPak `Android/data/com.pikcloud.pikpak/files/PikPak`；Telegram 公共与 `Android/data/org.telegram.messenger/files/Telegram`；QQ 浏览器 `QQBrowser`；酷安/Edge/Alook `Android/data/<pkg>/files/Download`；Magisk模块 顶层。T3 私有：QQ `files/QQfile_recv`、微信 `MicroMsg`、夸克 `files/filedownloader`。

## 许可

本项目使用 [GNU General Public License v3.0](../LICENSE)（GPL-3.0-only）；随包分发的 `scripts/mu` 等二进制对应本目录源码。
