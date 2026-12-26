# 更新日志

本文件记录各版本面向用户的变化。Release 页面只展示对应版本的条目与安装校验信息；用法与功能概览见 [README](README.md)，技术细节见 [rust/README.md](rust/README.md)。

## [beta3003] - 2026-12-27

### 修复

- **本模块自动更新下载地址 404 导致更新失败**：更新清单 `update.json` 的 `zipUrl` 自 beta2001 起一直停留在旧地址 `releases/download/vRelease1005/`（其中只有 beta1005 的包），检测到新版本后下载必 404。现改为按当前版本生成 `vRelease<N>` 地址，Release 标签、附件名与包版本三者一致。

### 变更

- **版本号改为每次 +1 连续递增**：不再按发布轮次跳千位（此前 1005 发正式版后跳到 2001、3001）。统一从 1000 起逐版加一，正式版直接沿用被发布包的编号（如 `beta3003` 对应 `vRelease3003`），不再出现正式版名与包版本错位。

## [beta3002] - 2026-12-25

### 新增

- **「刷新索引」单按钮合并与异步后台刷新**：原「立即同步」与「刷新索引」合并为一个「刷新索引」按钮。点击后立即返回（不锁列表、不显示加载态，可继续搜索/筛选/滚动），后台分离进程并行执行：检查并同步自动索引（KernelSU 官方清单缓存 + MMA 社区库，配置 Token 时含 Magisk 旧官方库）与强制刷新全部本地动态源清单缓存；WebUI 每 1.5 秒轻量查询状态，完成后静默重载列表一次并恢复按钮。
- **进入仓库页自动立刻同步**：打开 WebUI 模块仓库即自动调度 `repo sync 0`（忽略 12 小时新鲜期检查），后台运行不影响首屏；同步期间改用 `repo sync status` 轻量轮询，结束后静默刷新列表。

### 变更

- **刷新/同步互斥与并发控制**：`mu repo refresh --run` 使用独立锁 `<lock_dir>.refresh`；内部两路并行，同步一路复用 `sync` 锁（已有同步在跑则跳过重复拉取），本地清单一路复用 `warm` 锁（与后台预热/其它刷新串行，避免并发写同一缓存）；完成写入毫秒时间戳供轮询判断，锁被占时调度返回 `REFRESH running` 不重复启动。
- **移除前端同步阻塞刷新**：仓库列表加载只读本地索引与缓存；旧的阻塞式 `repo refresh` 调用从前端移除（CLI 无参数行为保持不变，兼容旧脚本与测试）。
- **「支持开发」收款码更新并裁剪**：微信收款码换为新码（收款人显示 `Analytical 经营`）；去掉原图上下的宣传语与微信支付品牌区，裁成只含二维码与收款人名称的正方形白底图，同样弹层宽度下二维码显示面积约翻倍，扫码更清晰。

### 修复

- **同版本模块误报可更新**：`gh=` 源没有版本号时，Release 标签（如 `v2.2.3`）与已装 module.prop 的完整版本串（`v2.2.3 (7982)`）被按字符串直接比较，导致版本相同也显示「可更新 → vX」、按钮变「更新」并计入可更新数量。现在版本标签比较会忽略尾部 `(版本号)` 说明、前导 `v` 与大小写；`gh` 标签与索引静态版本（含括号说明）同版本时保留静态 versionCode 作目标版本号；versionCode 相同时一律不判可更新。列表标签、按钮、确认框（「确认重装」）与可更新计数同步修正。

## [beta3001] - 2026-12-25

### 新增

- **本地索引自动同步**：打开模块仓库页后在后台异步同步两处上游——KernelSU 官方模块清单，以及 Magisk-Modules-Alt-Repo（MMA）社区库（按仓库读取 `module.prop` 并探测 `update.json`，仅收录可安装且带有效清单的模块）。生成结果写入运行时自动索引并在随包索引之后并入（同身份高版本原地顶替、新条目追加在末尾），随包 `repo-indexes/*.conf` 保留为离线种子；模块升级或断网不丢索引。列表加载与同步完全异步，同步完成后静默刷新列表，不阻塞首屏与操作。
- **仓库视图切换（列表 / 方格）**：模块仓库页新增视图切换；方格视图按类型展示分类方格（类型名、模块数、可更新数与前三个模块预览），点击方格进入该类型卡片网格并可返回全部分类；方格内搜索直接展示匹配卡片，「仅已装 / 可更新」筛选同样生效；切换与分类浏览纯内存重渲染、零根调用，视图选择保存在本机。
- **随包索引扩充**：`community.conf` 新增 10 条社区模块（Tricky Store、Tricky Addon、Integrity Box、zygisk-detach、NoHello、playcurlNEXT、Always Trust User Certificates、AdGuardHome for Root、Box for Magisk、box4magisk），`no-updatejson-github.conf` 新增 SUSFS-FOR-KERNELSU；`ksu-official.conf` 按上游重跑刷新版本与简介（仍 82 条）。
- **增量与并发控制**：以 MMA 清单的 `last_update` 做仓库级版本，未变化仓库复用上次结果不重复请求；稳定后每次同步仅 1 个清单请求。清单探测一次选出最快镜像模板后串行复用，仓库级并发上限 4，每个请求全程至多 1 个 curl 子进程；明确 404 才缓存跳过，瞬时失败不写跳过状态、下次重试。
- **本地索引缓存刷新并发重构**：`repo warm` / `repo refresh` 不再对每个动态源各自并发探测全部镜像；改为先测速一次选出最快镜像模板，后续请求复用该模板（失败才按镜像表顺序回退，明确 404 立即停止），并用 6 线程有界工作池消费共享任务队列，索引扩充后请求数与线程数仍受控，冷刷新耗时明显降低。

### 变更

- **官方索引刷新复用**：`repo refresh` 的官方清单拉取校验逻辑抽为共用函数，供自动同步在后台一并刷新官方索引。
- **仓库页可更新识别与筛选**：已装条目目标版本更高时显示「可更新 → 版本」标签，按钮与确认弹窗改为「更新 / 确认更新」；新增「仅已装 / 可更新」筛选 chip（同时修复分类 chip 选择后未实际过滤列表的问题）。
- **自动同步状态可见与手动触发**：仓库页显示自动索引条数与上次同步时间（失败态注明旧官方库同步失败），新增「立即同步」按钮（强制调度后轻量轮询，不阻塞操作）。
- **自动索引快照权威覆盖**：自动索引与状态文件同时存在时，对应的随包 `magisk-alt.conf` / `magisk-official.conf` 仅作离线种子不再并入，上游删除或改名不会残留旧行；无快照或断网时回退随包种子。
- **可选 GitHub Token 与 Magisk 旧官方库自动同步**：设置页可配置 Token（仅存本机模块目录、0600、不回显不写日志，可清除）；配置后自动同步额外直连 GitHub API 拉取 Magisk-Modules-Repo 组织清单与最新 Release（按仓库 `pushed_at` 增量复用、沿用随包中文简介），生成 `gh=` 行加入索引；不配置不影响原有同步。
- **统一测试入口**：新增 `test/run_all.sh`，默认并发 4 运行全部独立宿主测试（各用独立临时目录），`--device` 时在宿主测试结束后串行执行真机只读冒烟，失败汇总并回显日志。

## [beta2001] - 2026-12-24

### 新增

- **模块仓库分类浏览**：搜索框下新增类别切换栏（全部 + 9 类，带实时计数），无搜索词且未选类别时按类别稳定分节展示；输入搜索词自动进入全库搜索。分类覆盖 Zygisk / Xposed 生态、检测对抗与隐藏、网络 / DNS / 广告、性能 / 电源 / 温控、音频 / 媒体、系统定制 / 界面、Root / 系统工具、救砖 / 引导与「工具与其他」，中英文关键词均可命中。
- **模块库按上游源头重构并扩充至 6 份索引**：新增 `ksu-official.conf`（KernelSU 官方模块库 82 条）、`magisk-official.conf`（Magisk-Modules-Repo 组织 24 条）、`magisk-alt.conf`（MMA 社区替代库 44 条，仅收带 update.json 的仓库），与 `author.conf` / `community.conf` / `no-updatejson-github.conf` 合计 169 条；新增 `tools/gen_official_index.py` 可重跑再生成官方索引。
- **本机扫描魔数嗅探**：T1/T3 白名单目录对非 `.zip` 文件读文件头 `PK\x03\x04` 判定，兜住聊天软件改成无扩展名或哈希名的模块包；T2/T4 全盘不做嗅探，隐藏文件始终跳过，命中后仍走完整包内 `module.prop` 校验。

### 变更

- **本地索引去重改为版本号胜出**：重复身份 `(id, 归一化名称)` 双方 versionCode 均可解析且后条更高时，后条原地顶替（列表位置不变）；相等或任一方缺失/非法时保持先条，手工精选文件仍排前。
- **仓库列表分片渲染**：列表超过 40 条时首批渲染、其余逐帧追加，避免搜索键入时全量重建 DOM 阻塞主线程。

### 文档

- `ROADMAP.md` 1–8 项状态全部同步，其中第 3 项（下载体积上限 / 可选 sha256）经评估决定不做；至此无剩余待办。

## [beta1005] - 2026-12-22

### 修复

- **更新滚动事件去重**：更新全部事件列表按模块只保留最新状态，安装成功/失败直接替换该模块此前的下载完成/失败行，不再同一模块堆叠两条；完整过程仍保留在执行日志。
- **待重启判定收紧**：暂存清单的版本与 versionCode 与当前已装 module.prop 完全一致（同版本热安装/重装残留）时不算待重启；仓库列表不再显示假「待重启」，`PENDING=0` 时更新成功后不显示重启按钮。
- **模块仓库本地索引重装文案**：本地索引（`repo-indexes/*.conf`）条目只要对应 id 已安装，无论已装版本与索引版本是否一致，按钮都显示「重装」（有待重启版本时仍为「重新安装」）；官方索引保持同版本「重装」、不同版本「安装」。
- **界面同类动效与忙碌态统一**：结果列表（更新检测、脚本事件、仓库列表、本地扫描结果、镜像测速）新条目与完成横幅统一使用 fade-up 入场，并做去重避免轮询/筛选重播；更新/安装/设置三个页签统一显示脉冲忙碌圆点，首页状态点与顶栏状态徽标忙碌时同样脉冲；脚本页运行中徽标、仓库加载/刷新与安装、镜像测速、README 读取统一使用 spinner，本地扫描有结果后在列表底部显示与更新页一致的加载行；下拉菜单与自定义镜像源面板展开统一入场动效。
- **自动更新防降级**：自动链路（静默更新 / 自动安装 / Hook / Action）只接受 `versionCode` 严格高于当前已装版本的包，同版本或更低版本直接跳过；手动本地安装与仓库安装降级时，确认弹窗会标注「降级」并把按钮改为「仍要降级安装」，确认后才执行。
- **热安装开发构建保护**：热安装包内写入 `dev_build` 标记；扫描结果缓存若早于该标记或与本地已装版本不一致就丢弃复用重新扫描，避免热安装后打开 WebUI 被旧缓存或同号 Release 覆盖。
- **失败原因分开报**：模块仓库安装/更新时，解析地址或下载失败报「下载失败」并附原因（`ZIPINSTALL` 新增 `DLFAIL` 状态与原因列），KernelSU 安装器/S 脚本失败才报「安装失败」；更新完成摘要也分别统计下载失败与安装失败数量，不再把下载失败显示成安装失败。
- **失败后右下角变「重试」**：安装/更新结束时若失败，右下角悬浮按钮由重启切换为警示色「重试」按钮（循环箭头图标 + 红色底），点击重新执行失败的操作（仓库模块 / 本地失败的 zip / 更新全部）；只有成功且确有 `PENDING>0` 待重启模块时才显示软重启 / 重启按钮。

### 变更

- **同 id 不同名模块并存（Zygisk Next / NeoZygisk）**：模块身份改为 `(id, 归一化名称)`（忽略空白/标点/大小写）——同 id 同名才合并（本地索引仍优先覆盖官方），同 id 不同名视为两个模块同时展示（官方 `zygisksu`=Zygisk Next 与本地 `zygisksu`=NeoZygisk 均在模块仓库列出）。已装/待重启按变体名称归因（同 id 多变体时名称匹配当前行才显示已装/待重启，单候选仍按 id 归因），另一变体已装/待重启时条目显示互斥提示，确认框提示将替换该变体。仓库安装按条目来源与名称精确选择（`<id>~l~<base64(name)>` / `<id>~o~<base64(name)>`，旧 `<id>` 兼容），不会把官方 Zygisk Next 与本地 NeoZygisk 装错；`repo list` 新增第 15/16 列（同 id 已装/待重启的其它变体名称）。
- **输出协议单一事实源与契约测试**：新增 `rust/src/protocol.rs`，更新/安装/仓库/扫描输出的全部 TSV 标签与行构造集中一处；`test/fixtures/protocol_stream.txt` 为 Rust 写入端与页面解析共用的契约样例，Rust 单测与 `test/protocol_contract_test.js` 两侧同时校验，改协议会直接触发测试失败。
- **本地扫描动作拆分**：`scan_zips.rs` 只保留扫描与清单输出，批量安装/移动/删除/README 等动作移入 `zip_actions.rs`，输出改走协议构造函数（命令与行为不变）。
- **模块仓库后台预热本地索引缓存**：进入模块仓库页并加载列表后，后台异步调用 `mu repo warm 1800` 刷新过期（默认 30 分钟 TTL）的本地索引 `json=`/`gh=` 动态源缓存，不阻塞首屏、不显示加载态；有刷新时约 5.6 秒后静默更新列表。CLI 可手动执行；未过期时命令立即返回 `WARM fresh`，不会触发网络。
- **社区索引扩充**：`community.conf` 新增 Zygisk Assistant（v2.1.4）、bindhosts（v2.1.5）、Play Integrity Fork（v19）、AlwaysStrong（v1.0.6.1，GitLab 源直连）、HMA-OSS（oss-179，外部清单直连）；简介注明 Play Integrity 方案互斥与 AlwaysStrong 安装时移除冲突模块。`no-updatejson-github.conf` 不变。
- **更新与仓库结构拆分**：`repo.rs` 拆为 `repo/{mod,json,local,resolve,official,install}.rs`；`cmd_scan.rs` 只留 `check`，更新流水线迁 `update_run.rs`；新增 `update_policy.rs` 纯策略模块并补 `cargo test` 单测（状态归类/重试/防降级/下载动作/阶段）；删除旧死代码；热安装会清理旧 `*.builtin` 与中断残留临时文件；`probe` 新增 `fastest_valid`/`max_valid_by` 复用并补单测。
- **WebUI 协议解析收敛**：输出流日志/进度/事件合并到 `parseOutStream` 单入口；已装与目标版本字符串相同时不再因上游 manifest/versionCode 口径差异误报降级。
- **统一动态探测引擎 `probe.rs`**：全仓镜像并发探测/超时/取消/直连回退/排序收敛到唯一实现；镜像稳定 ID 使用 `mirrors.conf` 名称列，模板运行期展开，索引与缓存不写镜像域名。`pick_fetch`、`fetch_manifest_url`、`fetch_gh_release_info`、`pick_open_url`、`rank_download_urls`、`download_via_mirrors` 的 HEAD 排序与镜像测速全部改为调用同一引擎（各自只传校验器与 `FirstValid`/`WaitAll` 策略），删除旧的五套并发探测循环与死代码。
- **统一解析缓存协议**：`MU_REPO_ZIP.manifests` 统一为 6 列 `key / version / versionCode / zipUrl / fetched / mirrorId`，key 统一 `json:<update.json 地址>` / `gh:<owner>/<repo>`；旧版裸 URL key 读取时自动迁移；`mirrorId` 仅记录最近获胜镜像供溯源，不参与索引配置。
- **无 updateJson 的 GitHub 仓库索引源 `gh=`**：本地索引新增 `gh=<owner>/<repo>` 来源。`repo refresh` 经当前镜像模式轻量请求最新 Release（不下载资产 zip），取最新标签并自动选出 zip 资产地址（排除 debug，优先 release/arm64/module）写入清单缓存；`repo list` 仍零网络，静态 version/versionCode 仅在标签一致时兜底、标签变化后版本号列清空避免误判降级；安装解析实时取最新地址、离线回退缓存。索引中只写原始 GitHub 地址（api.github.com / github.com），镜像前缀由运行期镜像表动态展开。
- **新增随包索引**：`repo-indexes/no-updatejson-github.conf`（无 updateJson 的 GitHub 仓库：SUSFS Guard LKM、ZN-AuditPatch）与 `repo-indexes/community.conf`（自带 updateJson 的社区推荐：NeoZygisk）；`build/pack.py` 一并打包。
- **安装脚本外部下载可达性**：安装模块时通过 PATH 垫片包装安装脚本调用的 `curl`/`wget`（不改脚本、不改内容）：自动注入 IPv4 与连接/低速断流超时；GitHub / GitHubusercontent 地址按当前镜像模式并发 HEAD 选最快，失败逐级回退直连，非 GitHub 地址直连；stderr 输出 `[net]` 日志，安装页实时可见下载路由；安装前静态扫描安装脚本中的联网地址并在日志提示。仅覆盖通过 PATH 调用的 `curl`/`wget`，绝对路径、`busybox wget`、python/git 不受影响，不触碰 TLS。
- **本地索引清单缓存**：`repo-indexes/*.conf` 的 `json=` 条目改为经镜像解析并写入 `MU_REPO_ZIP.manifests` 缓存：「刷新索引」并发刷新全部清单源（失败保留旧缓存），安装解析时同步更新缓存；`repo list` 仍只读缓存、零网络请求，版本列优先显示缓存版本、无缓存时用索引静态列兜底。
- **推荐索引去硬编码**：随包 `author.conf` 的 Module Updater 改用自身仓库 `update.json` 清单源，ChargeBoost 按机型改用 Release 最新 `update_charge_boost_<机型>.json`，DualWifi 与 Tailscaled Next 使用 `zip=` 直链（固定 beta1003 包，不再动态探测清单）；`release_bump.sh` 只同步自身行兜底 version/versionCode，不再写死自身 zip 地址，避免 Release 改名/旧包删除后索引 404；热安装会清旧清单缓存，避免升级后仓库页显示旧版本。
- **清单抓取策略**：并发请求镜像时汇总结果取 versionCode 最大者（避免个别代理缓存旧清单抢先），短超时（≤4s）失败再直连兜底。
- **发版与上传链合规重构**：发版由框架统一编排（基线/通道游标、无变更指纹跳过、产物哈希与 dev 验证记录、一次本地提交、推送设备热安装与校验）；上传只提升已验证产物，按授权、溯源、git-sync、草稿 Release、资产上传、校验、发布分步执行，tag 由框架创建，避免重复构建、空版本与误发布。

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

[beta1005]: https://github.com/Analytical-CN/Module-Updater-Rust/releases/tag/vRelease1005
[beta1004]: https://github.com/Analytical-CN/Module-Updater-Rust/releases/tag/beta1004
[beta1003]: https://github.com/Analytical-CN/Module-Updater-Rust/releases/tag/beta1003
[beta1002]: https://github.com/Analytical-CN/Module-Updater-Rust/releases/tag/beta1002
[beta1001]: https://github.com/Analytical-CN/Module-Updater-Rust/releases/tag/beta1001
