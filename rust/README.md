# Module Updater（Rust 重写版）

原模块的 shell 脚本层（`scripts/core.sh` 及其 10 个入口脚本）用 Rust 重写为单文件可执行程序 `mu`，无任何第三方 crate 依赖（仅 std），输出协议、落盘文件、环境变量与退出码全部保持原样。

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
│   └── hookctl.rs      LSPosed 小模块安装卸载（对应 hook_ctl.sh）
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
mu check | update | status | poll [token] | spawn check|update <token>
mu options get|set <0|1|2>
mu mirrors get|set <auto|direct|gh-proxy|ghfast|moeyy|gitmirror>
mu hook urls|trigger|update
mu hook-ctl install|uninstall|status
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
mu scan-zips t1|t2|t3[,t2,t3]     本机 zip 三档扫描（只读；写 MU_ZIPS manifest）
mu zips-cancel                    取消进行中的扫描
mu install-zips <idx,idx,...>     按 manifest 索引批量串行安装（≤20，未知索引整批拒绝）
mu repo refresh|list|resolve <id>|install <id>   KernelSU 官方索引缓存/搜索/详情解析/安装
mu mirrors test|set-conf <b64>|reset-conf       镜像并发测速/校验保存/恢复默认
mu bootcheck get|set <0|1>        开机检查开关（模块根 boot_check + module config）
mu bootcheck-run                  service.sh 调用：等开机/探网/静默 check（不自动安装）
```

新增运行时文件（`/data/local/tmp/`，均可用环境变量覆盖）：
`MU_ZIPS`(module-updater.zips)、`MU_ZIPSTATE`、`MU_ZIPSTOP`、`MU_INSTSTATE`、`MU_REPO_INDEX`、`MU_REPO_ZIP`、`MU_CHANGELOG`；
测试缝隙：`MU_SCAN_ROOT`、`MU_SCAN_PRIVATE_ROOT`、`MU_BOOTCOMPLETED_FILE`、`MU_SKIP_BOOT_WAIT`、`MU_BOOT_WAIT_SECS`、`MU_NET_WAIT_SECS`、`MU_NETCHECK_URL`。
`status` 追加 `BOOTCHECK=`、`MIRRORS`、`CHANGELOG`；`poll` 追加 `ZIPS`（可带 offset 增量）、`ZIPSTATE`、`INSTSTATE` 段，旧输出兼容。
WebUI：顶部三页签 `更新 | 安装 | 设置`；「安装」含 `本地安装 | 仓库搜索`；「设置」含镜像模式/测速/自定义源、自动更新、开机检查。
限制：只扫描 `.zip` 文件名（微信/QQ 哈希无扩展名文件不覆盖）；ZIP 仅支持 method 0/8、非加密、非 ZIP64、根级 `module.prop`。
