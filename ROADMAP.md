# 待办与实现方案（1–8）

> 基于 2026-12-18/19 讨论整理，2026-12-22 按代码与 CHANGELOG 核对后同步状态。状态：`已实现`=代码已落地并有 CHANGELOG 记录；`已实现（无需改动）`=讨论后决定保持原样；`决定不做`=评估后确认不立项、文档闭环。
> 当前基线：`adaptive_module_hub` / Module Updater、Rust `scripts/mu`（Android arm64）、WebUI 静态页、LSPosed 小模块直调 `scripts/mu hook`；无常驻。

| # | 项目 | 状态 | 优先级 |
|---|---|---|---|
| 1 | 下载完整性（替代备份回滚/预检） | 已实现（无需改动） | — |
| 2 | 更新说明（changelog）展示 | 已实现（beta1001） | — |
| 3 | 下载体积上限 / 可选 sha256 | 决定不做 | — |
| 4 | 镜像测速面板 / 自定义模板 | 已实现（beta1001） | — |
| 5 | KernelSU 官方仓库索引搜索 | 已实现（beta1001） | — |
| 6 | 本机 zip 扫描 + 搜索多选安装 | 已实现（beta1001） | — |
| 7 | 开机一次性检查（可选开关） | 已实现（beta1001） | — |
| 8 | 安装脚本外部下载可达性（安装子进程网络垫片） | 已实现（beta1005） | — |

---

## 1. 下载完整性（不做备份回滚、不做语义预检）

**结论**：不做旧模块备份/回滚，不比对 `module.prop` 的 id/versionCode；只保证“下载完整”。

**实现**：
- 维持现有 `fetch::download`：`curl -fLsS -m 180 -o` 成功（`-f` 覆盖 HTTP 错与传输截断）+ 落盘非空 + 前 2 字节 `PK`；失败删除 z 文件并写 `DL_FAIL`。
- 可选收尾（不改语义）：`-w '%{size_download}'` 记录字节数到 `dl.<id>` 日志行，仅用于 LOG 排障，不做阈值判断。
- 不做：全量备份、上一版 zip 留存、安装前解析包内 `module.prop`（远程更新路径）。

## 2. 更新说明（changelog）展示（已实现，beta1001）

**结论**：有则展示、多模块分开组织、纯文本安全截断。

**实现**：
- `manifest.rs`：`Manifest` 增加 `changelog: String`。解析 `"changelog"`：字符串 → 取字符串值；数组 → 各字符串元素用 `\n` 连接；对象/数字 → 序列化或忽略。统一清洗控制字符、压缩连续空白。
- 存储：不扩展 `res.<id>` 9 列协议；检查阶段在 tmp 写 `chg.<id>`，最终汇总写侧车文件 `/data/local/tmp/module-updater.changelog`（每行 `id<TAB>单行文本`，单条截断 300 字符、总 ≤ 2KB，超限丢尾部）。`result_cache` 保留；`update` 成功后旧缓存照旧删除并删侧车。
- `status.sh` 输出扩展（向后兼容，纯追加）：`MODS` 段后新增 `CHANGELOG` 段；原有客户端忽略未知段。
- WebUI：
  - 检查结果卡片：有说明的项显示“更新说明”可展开区（默认折叠）；
  - 「更新全部」确认弹窗：顶部列 N 项，每项一行 `id · 本地→远端` + 可展开说明，不一次性铺开长文本；
  - 全部经 `esc()`，不渲染 Markdown/HTML；无说明显示“未提供说明”。
- 测试：`ui_options_test.js` 增多模块 changelog 展开场景；Rust 解析单测覆盖 string/array/缺失。

## 3. 体积上限 / 校验和（决定不做）

**现状**：`updateJson` 无标准 `size`/`sha256` 字段，无法向源端核对。

**结论（2026-12-22）：不做**。理由：
- 现有 `curl -m 180` + `--speed-limit 1024 --speed-time 20` 已管住线路卡住/低速传输，异常超大包的主要来源（镜像污染、源被劫持）已由 TLS + 官方源挡掉大部分；
- 正常模块 zip 几 MB 到几十 MB，256MB 上限几乎不会触发，收益极低；真有损坏包，`ksud module install` 解析时会失败，不会造成安全灾难；
- sha256 需源端提供哈希才有意义，而 KernelSU `updateJson` 标准无此字段、生态内几乎无人提供，实际覆盖率极低，投入产出比不高。

以上仅为评估结论，**不改动任何下载代码**；第 1 项的完整性检查维持原样。

## 4. 镜像测速面板 / 自定义镜像模板（已实现，beta1001）

**建议实现**（待确认）：
- 新子命令 `mu mirrors test`：对 `mirrors.conf` 各条目用固定小文件（GitHub raw 小文本）并发测速，输出 `名称<TAB>可用<TAB>毫秒`；WebUI 设置页“测试镜像”按钮展示。
- 自定义镜像：WebUI 编辑 `mirrors.conf`，保存前校验每行 `名称|http(s)://...{URL}|超时`，白名单字符；`mirrors.set` 仅保留现有模式白名单不变。
- 隐私边界：`is_github()` 规则不变，非 GitHub 不发第三方。

## 5. KernelSU 官方仓库索引搜索（已实现，beta1001）

**已实测**：
- 索引：`https://modules.kernelsu.org/search/zh-CN.json`（45,643 B，`schemaVersion:1`，当前 86 个模块，字段：`id/name/summary/authors/tags/metamodule/kind/version/updatedAt/stars/url`）。
- 无 `zipUrl`/`versionCode`/`sha256`；zip 下载链接在详情页 `/zh-CN/modules/<id>/` 的 HTML 里（`https://github.com/<owner>/<repo>/releases/download/...zip`）。
- 设备实测直连 200、45,643 B、约 5.0 s（非 GitHub，不能走现有代理镜像）。

**实现**：
- 缓存：模块目录或状态目录存 `module-updater.repo-index.json`（中位 TTL 12–24 h）；过期先返回旧缓存、后台/按钮刷新；抓取失败保留旧缓存并提示。
- 新增子命令：
  - `mu repo refresh`：拉取索引（直接 curl，`-m 15`，失败非零），原子替换缓存；
  - `mu repo search <关键词>`：本地模糊匹配（id/name/summary/authors/tags，NFKC/小写、按名称/id 去重），输出 TSV：`id name version authors summary stars updatedAt metamodule`；
  - `mu repo resolve <id>`：取详情页并缓存 zip URL：解析首个 `https://github.com/.../releases/download/...zip`（忽略 log/源码包）；缓存 `repo-zip.<id>` 带时间戳；失败返回可读错误。
  - 安装：resolve 得到 GitHub zip URL 后复用现有镜像竞速下载（`fetch::download` 逻辑抽成可指定输出名的通用函数）→ `ksud install`；确认弹窗展示将安装的 id、详情页版本、zip URL、已装版本。
- WebUI：搜索框（加载/刷新索引、loading 提示首拉 ~5 s）、结果列表显示 名称 + id + 作者 + version + 摘要 + star/更新时间 + metamodule 标记；每项“下载并安装”按钮二次确认。
- 不做：运行时爬 GitHub Search API；不静默自动安装搜索结果；不镜像第三方索引。

## 6. 本机 zip 扫描 + 搜索多选安装（已实现，beta1001）

**ZIP 读取（自研最小实现，`zip.rs`）**：
- 尾部 `pread` ≤64KB+22 找 EOCD（`0x06054b50`）；校验注释长度；识别 ZIP64 locator（能处理则处理，否则标记跳过）。
- 读中央目录：条目名、压缩方式、压缩/原始大小、本地头偏移、标志位；上限 CD ≤4MB、条目数 ≤4096。
- 仅对根目录精确名 `module.prop` 条目：按偏移读本地头 → 跳过变长区 → 取压缩数据；支持 stored(0)/deflate(8)，raw DEFLATE 自实现 inflate；加密/其它方法/超 16KB → 不识别。
- 用中央目录的 sizes/offset（正确支持 data descriptor）；所有偏移/长度做文件范围校验；损坏/截断直接跳过不 panic。
- 解析 `module.prop` 得 `id/name/version/versionCode/author`；无 `module.prop` 的非模块包直接丢弃。
- 结果缓存：`(路径,size,mtime)` → 解析结果，存 `module-updater.zipcache`，重复扫描零开销。
- 单包约 0.1–0.5 ms；不调用外部 `unzip` 子进程。

**三档扫描（`mu scan-zips <tier>`）**，统一走 `/data/media/0` 避开 scoped storage 限制，不跟 symlink：

| 档 | 范围 |
|---|---|
| T1 白名单 | `Download`、`Download/QQ`、`Download/WeiXin`、`UCDownloads`、`ThunderDownload`/`Xunlei`、`BaiduNetdisk*`、`Quark*`、`123pan`/`123Pan`、`QQBrowser`；`Android/data` 特例：`com.tencent.mobileqq/Tencent/QQfile_recv`、`com.tencent.mm/{files,MicroMsg}`、`com.quark.browser/files/Download`、`com.xunlei.downloadprovider/files/*`、`com.baidu.netdisk/*`、`123*`、`org.telegram.messenger/files/Telegram` |
| T2 常规全盘 | `/data/media/0` 递归深度 ≤4；黑名单 `Android/data`（除 T1）、`Android/obb`、`.thumbnails`、`.trash`、`Lost.Dir`、隐藏目录；`*.zip` 不区分大小写 |
| T3 深度私有（显式开关） | `/data/user/0/<pkg>` 指定子目录：QQ `files/QQfile_recv`、微信 `files`/`MicroMsg`（排除 `cache`/`webview_tmpl`/`appbrand`）、夸克/迅雷下载缓存 |

- 魔数嗅探（已实现）：T1/T3 白名单目录对非 `.zip` 文件读文件头 `PK\x03\x04` 判定，兜住聊天软件改成无扩展名/伪扩展名哈希名的模块包；T2/T4 全盘不做嗅探（避免海量文件读头开销），命中后仍走完整 EOCD → 中央目录 → `module.prop` 校验，隐藏文件始终跳过。
- 去重：`(dev,ino)`；同一 id 多个 zip 标冲突，保留用户勾选项。

**流式任务与协议**：
- 扩展 `spawn`：`spawn zips <tier> <token>`；后台写结果文件 `module-updater.zips`（每行 `idx<TAB>path<TAB>id<TAB>name<TAB>version<TAB>versionCode<TAB>size`）与扫描状态；`poll.sh` 新增 `ZIPS` 段 + `SCANZIP` 进度行（向后兼容追加）。
- T1 同步/快速；T2/T3 走后台任务，支持取消（原子 stop 标志）。

**WebUI 本地安装页**：
- 扫描按钮（白名单/全盘/深度开关）；搜索框按文件名/id/名称/作者即时过滤；滚动卡片 + 复选框 + 全选/反选；`*.zip` 大小/时间/路径展示。
- 「安装所选(N)」→ 确认弹窗逐项列出 `包内 id/name/version · 已装版本 → 将覆盖/新增 · 同 id 冲突` → 确认后调用 `mu install-zips <idx,idx...>`（索引映射由 mu 从扫描缓存解析路径，不把任意路径拼进 shell 命令）。
- 安装：持现有跨进程锁，逐项 `ksud module install <path>`，每项输出 `ZIPINSTALL<TAB>idx<TAB>OK|FAIL` 与 LOG；全部结束汇总。包在安装前再次确认存在。
- 只读扫描：不移动/删除用户文件；不变 APK，保留模块形态。

## 7. 开机一次性检查（已实现，beta1001）

- 开关：新增持久化设置 `boot_check`（0/1，默认 0），保存到 `options.conf` 及 `ksud module config` 键 `boot_check`；WebUI 设置页开关。
- 入口：模块根 `service.sh`（打包加入；由 KernelSU late_start 以 root 执行一次）：
  1. 读 `boot_check`，为 0 直接退出；
  2. 等 `sys.boot_completed=1`（上限 120s）；
  3. 网络探测（直接 curl 一个轻量 HEAD，带退避，总上限 90s）；超时/离线静默退出，不写 state/description、不写 result；
  4. 调用 `mu bootcheck` → 内部复用 `cmd_check` 流程（只检测，不自动安装，`mode=2` 也不装），结束后进程退出。
- 无常驻、无轮询循环；失败不打扰。
- 注意：管理器模块页刷新时机仍由管理器决定；开机检查的价值是打开 WebUI/模块页时已有现成结果。

---

## 8. 安装脚本外部下载可达性（已实现，beta1005）

**状态**：已随 beta1005 发布。实现细节与测试入口见 [`rust/README.md`](rust/README.md) 的「安装脚本网络垫片」与 `test/install_net_shim_test.sh`。

**边界**：只覆盖通过 PATH 调用的 `curl`/`wget`；绝对路径、`busybox wget`、python/git 不受影响；镜像只改路由不改内容，不触碰 TLS。

---

## 实施顺序与验收

1. ~~**M1（6）**~~ ✅ 已完成：`zip.rs` + 三档扫描 + `scan-zips`/`install-zips` + poll 扩展 + WebUI 本地安装页 + 测试（Python `zipfile` 对拍、设备 Download/QQfile_recv 真实样本、Node UI 场景、真机试装一个 zip）。
2. ~~**M2（5）**~~ ✅ 已完成：索引缓存 + `repo search/resolve` + 通用下载复用 + WebUI 搜索页 + 测试（索引字段解析、详情页 zip 链接提取、断网用缓存、真机真实搜索并安装一个可回退模块）。
3. ~~**M2 附带（1）**~~ ✅ 已完成（保持现状）：仅回归 `DL_FAIL` 覆盖截断/404。
4. ~~**M3（2）**~~ ✅ 已完成：changelog 解析/侧车/status/WebUI 展开 + Node/Rust 测试。
5. ~~**M4（7）**~~ ✅ 已完成：`service.sh` + `bootcheck` + 设置开关 + 离线静默测试（模拟无网）。
6. ~~**待拍板（3）**~~ ✅ 已闭环：下载体积上限 / 可选 sha256 经评估决定不做（理由见第 3 项）；至此 1–8 项全部收敛，无剩余待办。

**统一回归护栏**：`sh test/sim.sh`、`hook_sim.sh`、`persist_test.sh`、`perm_test.sh`、`node test/ui_options_test.js`、新增 Rust `cargo test`（zip 解析/inflate/changelog/repo HTML 提取），每次发版前在 Y700 真机走一遍：扫描 → 多选安装、搜索 → 解析 → 安装、changelog 展示、重启后开机检查（关/开）。
