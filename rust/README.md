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
│   ├── mirrors.rs      镜像表与 {URL} 展开
│   ├── lock.rs         跨进程 mkdir 互斥锁
│   ├── desc.rs         override.description / module.prop 描述回写
│   ├── state.rs        进度快照原子写
│   ├── fetch.rs        并发镜像探测（选最快、404/410 提前结束）与 zip 下载
│   ├── scan.rs         收集 / 检测 / 流式输出 / tally / 聚合 / 扫描主循环
│   ├── cmd_scan.rs     check / update 命令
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
mu repo refresh|list|resolve <id>|install <id>   KernelSU 官方索引缓存/搜索/详情解析/安装（下载经 mirrors 模式并发 HEAD 选最快后完整下载，失败按序回退）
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
更新流水线（beta1002+）：`cmd_update` 不再等待全扫/全下后统一安装，改为扫描线程逐模块 `pick_fetch→check_one`，发现 update 立即进入下载队列（`MU_DL_CONCURRENCY` 默认 3），每个下载校验通过后立即进入唯一串行安装线程（跨进程锁持有至安装阶段结束）；本模块自更新排最后安装；网络类暂态错误（no_mirror/fetch_fail/http_408/429/5xx）延迟 `MU_RETRY_DELAY_MS`(默认 1500ms) 后台重试 1 次，下载失败同样延迟重试 1 次；下载后校验 ZIP 中央目录/本地头/根 `module.prop` 可读且 id/versionCode 与清单一致；`result` 缓存写 9 列（含 zipUrl），WebUI 在 30 秒内显式传 `reuse` 时复用最近 check 结果免二次扫描。

`status` 追加 `BOOTCHECK=`、`LSPHOOK=`、`NOINTERACTIVE=`、`SUPPORT_COUNT=`、`SUPPORT_PENDING=`、`SUPPORT_OPTOUT=`、`SELF`（本模块自身缓存行，`MODS` 段排除自身）、`MIRRORS`、`CHANGELOG`；`check`/`update` 输出 `SELF<TAB><8列>` 行且 `MOD` 行不再包含本模块；`stream` 也跳过自身；模块自身 `module.prop` 声明 `updateJson` 指向仓库根 `update.json`，发版脚本 `release_bump.sh` 同步 `update.json` 的版本/下载地址。`poll [token] [zips_offset]` 追加 `ZIPSTATE`、`INSTSTATE` 段，**任务运行中（JOB running）也会附带 `OUT` 段输出已产生的任务日志**（安装器输出逐行 flush，实现边安装边查看/交互提示）；**只有显式传第二个参数 `zips_offset`（扫描任务）才输出 `ZIPS` 增量段**，避免仓库安装等普通任务轮询回传整份扫描清单导致 `ksu.exec` 输出截断（曾使已成功的 LSPosed 安装被 UI 误报「返回 0」）。
`status` 会按真实 `modules_update/<id>/module.prop` 校正 done 状态里的 `stg=` 与结果缓存中失效的 `staged` 行（改为 `latest` 并刷新本地版本）；安装链路（update / install-zips / repo-install）在调 `ksud` 前会清理失效暂存目录与孤立 `update` 标记。`hotinstall` 会自动迁移旧 id（`module_updater` / `modules_updater`）的 module config 偏好，清理旧模块目录、旧配置目录与旧 id 的 `hot_install_trash` 残留。
WebUI：悬浮底栏页签 `更新 | 安装 | 设置`；顶栏透明、卡片本体悬浮且左右各留 8px（标题 21px/说明 12px，高度同步加大；顶部空隙用背景色遮挡滚动内容）；设置页镜像模式卡为自定义下拉（隐藏原生 select，随行自适应，原位展开菜单；点击选项自动应用、无保存按钮；「镜像模式下拉 / 测试镜像 / 自定义镜像源」同一行，自定义镜像源按钮变色表示展开态）；页尾「关于」卡使用 LSPosed Hook 图标，支持开发入口为高亮「打开 ›」入口，弹层展示原捐赠二维码并可保存相册；累计成功更新/安装其他模块每满 10 个后下一次进入页面自动打开支持开发弹层（带「不再提示」，点击调用 `mu support optout` 并提示可在设置页重新找到；未点则下轮继续；手动打开不显示不再提示）；安装页二段开关为实心蓝色胶囊（与底栏区分），顺序为「模块仓库 / 本地安装」（模块仓库在左，**默认进入安装页即模块仓库**；切到本地安装才首次自动扫描）；「本地安装」按钮改名「开始扫描」，下方为三段单选模式：默认扫描（t1,t2，首次进入本地安装触发）、快速扫描（t1）、全盘扫描（t4,t3）；同名多包默认收起并显示最新版本，收起态为真实叠卡（后两张同尺寸卡片向右下依次错位，右侧与底部露出边缘），单卡不再有左侧透明边框伪影，叠卡组上下外间距对称（margin-top 16 / margin-bottom 28 = 下露 12 + 16），单卡间距 10；展开后可逐项勾选，收起分组勾选全选需确认、部分选中半选态；含 `README.md` 的模块卡片/分组头显示「查看 README」入口，点击 `mu zips-readme <idx>` 弹窗只读展示正文；音量键交互脚本卡片/确认框警告「需音量键」；**本地安装 / 模块仓库安装 / 更新安装统一调用更新页的 `scriptPanel` 安装脚本页面**（`openScriptView` / `updateScriptFromOut` / `finishScriptView` / `closeScriptView`：标题状态徽标 + 事件列表 + 大尺寸日志区 `scriptLog`（约 60vh，自动滚动）= 同一个页面不同来源分支，完成后显示统一完成横幅与「返回更新页」）；多选安装/移到 Download/删除；本地/仓库/更新安装结束（`finishScriptView`）会调用 `mu reboot-info`，若 `PENDING>0` 则在更新页右下角自动弹出 `rebootFab`（标签按 `REBOOT` 显示「软重启」或「重启」，点击调用 `mu reboot`，失败提示并恢复）；「模块仓库」显示已装与真实待重启，安装前确认弹窗（本地索引条目带「本地索引」/本模块「本模块」标签，官方条目带「官方收录」，确认框标注来源「本地索引（repo-indexes）」或「modules.kernelsu.org 官方索引」）；同 id 多包分组头部修正闭合标签避免 flex 串列；关于卡新增「模块推荐」（DualWifi / ChargeBoost / Tailscaled Next / Module Updater 四条 `GH_OPEN_LINKS`）与「GitHub 主页」入口：点击调用 `mu mirrors open '<github-url>'` 启动镜像选择（`mirrors::pick_open_url` 并发 `curl -4 -sS -L -m <timeout> -o /dev/null -w %{http_code}`，2xx/3xx 最先响应者胜出，返回展开后的镜像地址），再 `am start` 打开该地址；算法失败回退官方直连、`am start` 失败回退 `window.open`；关于卡可点条目统一样式：`fill` 同底 + 细描边，右侧 `entry-go` 为 28px 描边胶囊（`card` 底 + `primary` 字），支持开发加 `accent` 类保留 `primary-soft` 底与实心主色胶囊；`role=button/link` 均有按压缩放反馈；「设置」含紧凑镜像模式（测速/自定义源）、四段式自动更新（关闭/仅检查/弹窗询问/自动安装）、独立 LSPosed Hook 开关、无交互安装开关（位于 LSPosed Hook 与开机检查之间，样式同开关）、开机后检查一次；设置页页尾「关于」卡片使用 LSPosed Hook 模块图标（`webroot/img/lsp_icon.png`），「支持开发」独立弹层沿用原微信捐赠二维码（`webroot/img/donate.png`，来自 CurrentFish）并可保存到相册。顶栏为与设置页同款的 `Module Updater` 卡片。
`repo list` 输出 13 列：前 12 列同前（id/名称/version/作者/stars/updated/meta/summary/已装版本/已装 versionCode/待重启版本/待重启 versionCode），第 13 列 `local` 标记本地索引来源（官方为空）。索引来源：① 官方索引缓存 `MU_REPO_INDEX`（`repo refresh` 拉 `modules.kernelsu.org/search/zh-CN.json`）；② 模块目录 `paths.root/repo-indexes/*.conf`（按文件名排序、文件内行序）。本地索引行格式：`id|名称|version|versionCode|source|作者|简介|更新日期[|device]`（`#` 注释/空行忽略；`id` 需通过 `safe_id`；`source` 为 `zip=<http(s) url>` 直接安装包或 `json=<update.json url>` 安装时解析；`versionCode` 非数字/缺列/非法 source 的行忽略；第 9 列 `device` 非空时仅当 `MU_MODEL` 或 `getprop ro.product.model` 完全匹配才生效）。加载规则：跨文件/多行同 id 先出现者生效；本地 id 覆盖官方（官方同 id 行被跳过）；输出排序为「本地索引条目（文件/行序，本模块自身除外）→ 官方索引 → `adaptive_module_hub` 自身置末」。`resolve_zip` 本地优先：`zip=` 直接返回地址（零网络）；`json=` 经 `fetch_manifest_url` 按当前镜像模式下载并解析 `zipUrl`（复用 `mirrors::load` + `download_via_mirrors`，解析失败直连兜底）；未命中本地再走原官方详情页解析与 12h 缓存。`repo list` 不访问网络（仅当官方缓存缺失时尝试 `repo refresh`；官方缓存损坏时若有本地索引则 stderr 告警并仅输出本地索引，无本地才返回 1）。随包文件 `repo-indexes/author.conf` 由 `build/pack.py` 打包，`tools/release_bump.sh` 升版时同步其中 `adaptive_module_hub` 行的 version/versionCode/zip 地址；原 `BUILTIN_REPOS` 硬编码与 `MU_REPO_ZIP.builtin` 缓存已移除。
`status` 的 `MIRRORS` 段始终输出 `mirrors.conf` 全部条目（不再随当前模式裁剪），供设置页切换/编辑。
默认镜像表更新为 2026-12 实测可用的 `gh-proxy` / `gh-proxy-org` / `fastgit` / `xsadwsd` / `imciel`（移除失效的 ednovas / ghfast / moeyy / gitmirror）。
限制：只扫描 `.zip` 文件名（微信/QQ 哈希无扩展名文件不覆盖）；ZIP 仅支持 method 0/8、非加密、非 ZIP64、根级 `module.prop`；T2 限深 5、T4 不限深，二者均包含 `Android/data`，仅跳过隐藏目录与 `System Volume Information` / `$RECYCLE.BIN` / `Lost.Dir`。T1 白名单来自 2026-12 联网检索与应用官方帮助页/平板实测目录，重点包含：QQ `Android/data/com.tencent.mobileqq/Tencent/QQfile_recv`（深度4）、`files/QQfile_recv`、公共 `tencent/QQfile_recv`；微信 `Android/data/com.tencent.mm/MicroMsg`（含 `<账号>/Download`）、公共 `tencent/MicroMsg/Download`；夸克 `Android/data/com.quark.browser/files/Download`、公共 `Quark`、Download/QuarkDownloads；UC `UCDownloads`、`Android/data/com.UCMobile/files/{UCDownloads,Download}`；迅雷 `ThunderDownload`、`Android/data/com.xunlei.downloadprovider/files/{ThunderDownload,Download}`；百度网盘 `BaiduNetdisk*`、`Android/data/com.baidu.netdisk/files/{bddownload,Download}`；阿里云盘 `AliYunPan`、`MyDocuments/AliYunPan_Download`；123云盘 `123云盘`（及 Download/123云盘）；天翼云盘 `ecloud`、`com/cn21/ecloud/file/download/finished`；微云 `微云保存的文件`、`Android/data/com.qq.qcloud/files/{Tencent/weiyun,file}`；115 `115wangpan/download`、`115`；PikPak `Android/data/com.pikcloud.pikpak/files/PikPak`；Telegram 公共与 `Android/data/org.telegram.messenger/files/Telegram`；QQ 浏览器 `QQBrowser`；酷安/Edge/Alook `Android/data/<pkg>/files/Download`；Magisk模块 顶层。T3 私有：QQ `files/QQfile_recv`、微信 `MicroMsg`、夸克 `files/filedownloader`。

## 许可

本项目使用 [GNU General Public License v3.0](../LICENSE)（GPL-3.0-only）；随包分发的 `scripts/mu` 等二进制对应本目录源码。
