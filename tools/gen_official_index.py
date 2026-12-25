#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""官方索引源生成器：为 repo-indexes/ 生成按「上游源头」分类的索引 conf。

子命令：
  ksu  —— KernelSU 官方模块库（modules.kernelsu.org，v3.0+ 管理器内置源）。
          清单 = /search/<locale>.json，详情页解析 immutable release zip 直链
          与仓库主页，输出 `gh=<owner>/<repo>` 行（镜像加速与最新 Release
          解析交给引擎运行期逻辑，与 `repo refresh` 行为一致）。
  mmr  —— Magisk-Modules-Repo 组织：遍历全部仓库，取 `releases/latest`
          （与引擎同一 API），按引擎同一套资产选择规则（排除 debug、
          release/arm64/module 权重）验证存在可用 zip 后输出 `gh=` 行；
          无可用 zip / 无 Release 的仓库记入 skipped 不写入。
  mma  —— Magisk-Modules-Alt-Repo（MMA，社区维护的 Magisk 模块替代库）。
          清单 = json 仓库 modules.json（135 条）。仓库带 update.json 的
          输出 `json=` 行（自动跟随上游，zipUrl 多指回原仓库 Release）；
          无 update.json 的输出 `zip=` 行（分支 archive 静态快照，不自动
          跟随上游，简介注明）。版本信息取自各仓库 module.prop。

去重：读 repo-indexes/ 现有全部 *.conf，与生成结果按 (id, 归一化 name)
比对——同 id 同名跳过（现有条目优先，文件名序先者赢的引擎规则），
同 id 不同名保留并在报告里标注「并存」。

维护方式：上游变化后重跑本脚本重新生成对应 conf 即可。
用法：
  python3 tools/gen_official_index.py ksu [--out repo-indexes/ksu-official.conf]
  python3 tools/gen_official_index.py mmr [--out repo-indexes/magisk-official.conf]
      [--token-file /home/analytical-cn/Data/devkit/github-update/token.txt]
"""
import argparse
import concurrent.futures
import json
import pathlib
import re
import sys
import urllib.error
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parent.parent
INDEX_DIR = ROOT / "repo-indexes"
KSU_SITE = "https://modules.kernelsu.org"
KSU_LOCALE = "zh-CN"
DEFAULT_TOKEN = pathlib.Path(
    "/home/analytical-cn/Data/devkit/github-update/token.txt")
UA = {"User-Agent": "module-updater-index-gen/1.0"}
GITHUB_API = "https://api.github.com"
MMR_ORG = "Magisk-Modules-Repo"
MMA_ORG = "Magisk-Modules-Alt-Repo"
MMA_MANIFEST = f"https://raw.githubusercontent.com/{MMA_ORG}/json/main/modules.json"

# MMR 旧官方库模块的中文精炼简介（手写，重跑脚本优先使用；缺失则回退上游仓库描述）
MMR_SUMMARY = {
    "BluetoothLibraryPatcher": "三星专用蓝牙修复：修补蓝牙库，解决重启或开关飞行模式后配对丢失（仅三星系 ROM）",
    "Detach": "把指定应用从 Google Play 待更新列表与自动更新中隐藏（按说明用 /sdcard/Detach.txt 配置）",
    "GoogleDialerFramework": "安装 Google 电话框架依赖，让任意 ROM 可从 Play 安装并使用 Google 电话（不含应用本体）",
    "HideNavBar": "Android 10–13 手势与沉浸微调：隐藏导航栏/手势条，安装时按音量键选择配置",
    "IPControl": "充电自动化：电量到上限断电、回落到下限复充，并可按条件切换充电方式（纯 C++ 实现）",
    "MagiskHidePropsConf": "交互式修改系统属性：伪装机型指纹、替换敏感 prop 等，已停止维护",
    "NfcScreenOff": "息屏时照常读取 NFC 标签并关闭刷卡提示音，只修补 NFC 服务",
    "active_edge_system_mod": "Pixel 侧边挤压（Active Edge）功能模块，用于启用并定制挤压手势",
    "adb-ndk": "把静态 arm/arm64 的 adb、fastboot 装回 /system/xbin，供终端直接使用",
    "adreno-630-gpu-driver": "Adreno 630 专用 GPU 驱动升级：旧驱动机型可刷入 Android 10+ v415 / Android 9 v331",
    "adreno-dev": "Adreno 预览 GPU 驱动安装器：把高通开发者驱动包系统化安装，面向 Nexus 等旧设备",
    "ainur_silmaril": "AINUR 高保真音频增强：跨高通/联发科/谷歌平台的调音与音效方案（SILMARIL）",
    "benchkit": "AArch64 开发者性能基准与剖析工具集，覆盖内核与用户态测试，便于数据驱动调优",
    "callrecorder-skvalex": "为 SKVALEX 通话录音提供系统支持；仅配套应用 3.7.4（模块 v61）及以前，已停更",
    "magisk-drm-disabler": "禁用系统 DRM 服务（全关/轻度模式可选）；部分 ROM 上可能引发兼容问题",
    "motoclockwidget": "以系统less 方式安装摩托罗拉时钟小部件（Moto Clock Widget），仅适配旧版 Android",
    "mtd-ndk": "安装静态 arm/arm64 的 mtd-utils（flash_erase/nanddump/nandwrite 等）到 /system/xbin",
    "nano-ndk": "安装静态 arm/arm64 的 nano 编辑器与 terminfo，终端内可直接编辑文件",
    "nexusmedia": "把当前 ROM 的铃声、通知音与开机动画替换为 Nexus 系列媒体（Nexus 5/5X/6/6P/7/9）",
    "riru_lsposed": "基于 Riru 的旧版 LSPosed 框架，以 ART hook 加载 Xposed 模块；已被 Zygisk 版取代",
    "twrp-keep": "A/B 机型 OTA 后保留 TWRP 的脚本（不是文件模块）：每次 OTA 后、Magisk 安装到非活动槽前刷入",
    "wifi-bonding": "为高通机型开启 2.4G/5G 40MHz 信道绑定，改 WCNSS 配置以提升 WiFi 带宽",
    "xmlpak": "让 Play 商店可下载安装多厂商系统应用与附加组件（HTC/索尼/三星/谷歌等），兼容性不保证",
    "zipsigner": "安装 zipsigner.jar 与静态 arm/arm64 的 zip/zipalign，供终端为刷机包签名与对齐",
}

# 生成前先看一眼这些 id 是否命中现有索引（示例/演示模块没有收录价值）
KSU_EXCLUDE_IDS = {"example_module_demo", "example_closed_module_demo"}


def http_get(url: str, token: str = "", timeout: int = 30) -> bytes:
    req = urllib.request.Request(url, headers={**UA, "Accept": "application/vnd.github+json"})
    if token:
        req.add_header("Authorization", f"Bearer {token}")
    with urllib.request.urlopen(req, timeout=timeout) as r:
        return r.read()


def norm_name(s: str) -> str:
    return "".join(ch.lower() for ch in s if ch.isalnum())


def load_existing(exclude: pathlib.Path) -> dict:
    """现有全部 conf 的 (id, 归一化 name) 集合，用于查重（排除本次输出文件）。"""
    seen = set()
    for fp in sorted(INDEX_DIR.glob("*.conf")):
        if fp.resolve() == exclude.resolve():
            continue
        for line in fp.read_text(encoding="utf-8").splitlines():
            line = line.strip()
            if not line or line.startswith("#"):
                continue
            f = [x.strip() for x in line.split("|")]
            if len(f) >= 2 and f[0]:
                seen.add((f[0], norm_name(f[1]) or f[0]))
    return seen


def gh_asset_pick(assets: list) -> str:
    """复刻 rust/src/repo/resolve.rs parse_gh_release 的资产选择：排除 debug，
    release(+4)/arm64(+2)/module(+1) 权重，无权重词取首个 zip（与引擎一致）。"""
    best, best_score = "", -1
    for a in assets:
        name = (a.get("name") or "").lower()
        url = a.get("browser_download_url") or ""
        if not url or not name.endswith(".zip") or "debug" in name:
            continue
        score = (4 if "release" in name else 0) + \
                (2 if "arm64" in name else 0) + \
                (1 if "module" in name else 0)
        if score > best_score:
            best, best_score = url, score
    return best


def clean(s: str, limit: int = 200) -> str:
    s = (s or "").replace("|", "/").replace("\t", " ").replace("\n", " ").replace("\r", " ")
    return s.strip()[:limit]


def gen_ksu(out: pathlib.Path) -> int:
    data = json.loads(http_get(f"{KSU_SITE}/search/{KSU_LOCALE}.json"))
    modules = data.get("modules", [])
    print(f"[ksu] 清单模块数：{len(modules)}")

    def fetch_detail(m):
        mid = m["id"]
        try:
            html = http_get(f"{KSU_SITE}/{KSU_LOCALE}/modules/{mid}/", timeout=20).decode("utf-8", "replace")
        except Exception as e:  # noqa: BLE001
            return mid, None, f"详情页请求失败 {e}"
        # 下载按钮（btn-primary）= 当前 immutable release zip 直链
        mzip = re.search(r'href="(https://github\.com/[^"]+/releases/download/[^"]+\.zip)"'
                         r'[^>]*class="btn btn-primary"', html)
        # 仓库主页链接（href 以 owner/repo 结尾、无尾随路径）
        mrepo = re.search(r'href="(https://github\.com/[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+)"'
                          r'[^>]*class="btn"', html)
        mcode = re.search(r'(?:Download|下载)[^(<]{0,40}\((\d+)\)', html)
        if not mzip or not mrepo:
            return mid, None, "详情页未解析到 release zip/仓库链接"
        zip_url, repo_url = mzip.group(1), mrepo.group(1)
        owner_repo = "/".join(repo_url.rstrip("/").split("/")[-2:])
        # zip 直链必须属于该仓库（防止误取依赖仓库链接）
        if not zip_url.startswith(f"https://github.com/{owner_repo}/"):
            return mid, None, f"zip 直链仓库({zip_url})与仓库链接({owner_repo})不一致"
        return mid, (owner_repo, zip_url, mcode.group(1) if mcode else ""), ""

    existing = load_existing(out)
    rows, skipped, dup = [], [], []
    with concurrent.futures.ThreadPoolExecutor(max_workers=8) as ex:
        for mid, info, err in ex.map(fetch_detail, modules):
            if err:
                skipped.append((mid, err))
                continue
            owner_repo, zip_url, code = info
            if mid in KSU_EXCLUDE_IDS or mid.startswith("example"):
                skipped.append((mid, "示例/演示模块，跳过"))
                continue
            mod = next(x for x in modules if x["id"] == mid)
            name = clean(mod["name"])
            key = (mid, norm_name(name) or mid)
            if key in existing:
                dup.append((mid, name, "与现有索引同 id 同名，跳过"))
                continue
            ver = clean(mod["version"])
            authors = clean(", ".join(mod.get("authors") or []))
            summary = clean(mod.get("summary") or "")
            updated = (mod.get("updatedAt") or "")[:10]
            meta = "（KSU 元模块）" if mod.get("metamodule") else ""
            rows.append({
                "id": mid, "name": name, "ver": ver, "code": code,
                "src": f"gh={owner_repo}", "authors": authors,
                "summary": summary, "updated": updated, "meta": meta,
                "zip_url": zip_url,
            })

    rows.sort(key=lambda r: (r["meta"] != "", r["id"]))  # 元模块置顶，其余按 id
    write_conf(out, rows, header=(
        "# KernelSU 官方模块库索引（源头：modules.kernelsu.org，KSU v3.0+ 管理器内置源）\n"
        "# 由 tools/gen_official_index.py ksu 生成；上游变化后重跑即可维护。\n"
        "# 模块以「immutable GitHub release」发布，source=gh=<owner>/<repo>：\n"
        "# 刷新经镜像请求 releases/latest 实时解析 zip，与官方库语义一致。\n"
        f"# 生成条数见下；与本仓库其他索引查重规则：(id, 归一化 name) 同 id 同名不重复收录。\n"))
    report("ksu", rows, skipped, dup)
    return len(rows)


def gen_mmr(out: pathlib.Path, token: str) -> int:
    headers = token
    repos, page = [], 1
    while True:
        url = f"{GITHUB_API}/orgs/{MMR_ORG}/repos?per_page=100&page={page}&sort=pushed"
        batch = json.loads(http_get(url, token=headers))
        if not batch:
            break
        repos.extend(batch)
        page += 1
    print(f"[mmr] 组织仓库总数：{len(repos)}")

    def fetch_release(r):
        name = r["name"]
        try:
            rel = json.loads(http_get(f"{GITHUB_API}/repos/{MMR_ORG}/{name}/releases/latest", token=headers))
        except Exception as e:  # noqa: BLE001
            code = getattr(e, "code", None)
            return name, None, ("无 latest Release（可能从未发布或全为 pre-release）" if code == 404 else f"API 失败 {e}")
        if isinstance(rel, dict) and rel.get("message"):
            return name, None, f"API 返回 {rel['message']}"
        zip_url = gh_asset_pick(rel.get("assets") or [])
        if not zip_url:
            return name, None, "latest Release 无可用 zip 资产（非 zip 或仅 debug）"
        return name, (rel.get("tag_name") or "", zip_url,
                      rel.get("published_at") or "", r.get("description") or ""), ""

    existing = load_existing(out)
    rows, skipped, dup = [], [], []
    with concurrent.futures.ThreadPoolExecutor(max_workers=8) as ex:
        for name, info, err in ex.map(fetch_release, repos):
            if err:
                skipped.append((name, err))
                continue
            tag, zip_url, published, desc = info
            rid, rname = name, name  # MMR 惯例：仓库名即模块 id
            # MMR 行的 name 只是仓库占位名（非真实模块显示名），故除 (id, name)
            # 精确查重外，同 id 也视为重复（如 busybox-ndk 已有 json= 官方清单行）。
            dup_hit = (rid, norm_name(rname) or rid) in existing or \
                any(eid == rid for eid, _ in existing)
            if dup_hit:
                dup.append((rid, rname, "与现有索引同 id，跳过"))
                continue
            rows.append({
                "id": rid, "name": rname, "ver": clean(tag), "code": "",
                "src": f"gh={MMR_ORG}/{name}", "authors": "Magisk-Modules-Repo",
                "summary": clean(MMR_SUMMARY.get(rid)
                                 or f"Magisk 官方旧仓库模块（上游多已停更，安装前注意兼容性）：{desc or '见仓库主页'}"),
                "updated": (published or "")[:10], "meta": "", "zip_url": zip_url,
            })

    rows.sort(key=lambda r: r["id"])
    write_conf(out, rows, header=(
        "# Magisk 官方旧仓库索引（源头：Magisk-Modules-Repo 组织，Magisk v24+ 已弃用在线分发）\n"
        "# 由 tools/gen_official_index.py mmr 生成；上游变化后重跑即可维护。\n"
        "# 仅收录 latest Release 仍带可用模块 zip 的仓库；source=gh=<owner>/<repo>，\n"
        "# 刷新/安装由引擎经镜像实时解析。上游大量模块停更（Riru 时代等），\n"
        "# 安装前自行确认与当前系统兼容。\n"))
    report("mmr", rows, skipped, dup)
    return len(rows)


def probe_update_json(mid: str) -> str:
    """探测 MMA 仓库的 update.json（main → master）。
    404 = 该分支确实没有（试下一分支）；超时/断连等瞬时错误重试一次——
    不能把网络抖动当成"没有 update.json"，否则活跃模块会被误剔除。"""
    for br in ("main", "master"):
        u = f"https://raw.githubusercontent.com/{MMA_ORG}/{mid}/{br}/update.json"
        for attempt in (0, 1):
            try:
                j = json.loads(http_get(u, timeout=15))
                if isinstance(j, dict) and j.get("zipUrl"):
                    return u
                break  # 200 但内容无效：该分支不重试
            except urllib.error.HTTPError as e:
                if e.code == 404:
                    break
                if attempt == 0:
                    continue
            except Exception:  # noqa: BLE001
                if attempt == 0:
                    continue
    return ""


def gen_mma(out: pathlib.Path) -> int:
    import datetime
    data = None
    for attempt in (0, 1):  # 清单是整次生成的输入，瞬时网络错误直接重试
        try:
            data = json.loads(http_get(MMA_MANIFEST))
            break
        except Exception as e:  # noqa: BLE001
            if attempt == 0:
                continue
            print(f"[mma] 清单请求失败：{e}", file=sys.stderr)
            return 0
    modules = data.get("modules", [])
    print(f"[mma] 清单模块数：{len(modules)}（last_update "
          f"{datetime.datetime.fromtimestamp(data.get('last_update', 0) / 1000):%Y-%m-%d}）")

    def fetch_prop(m):
        mid = m["id"]
        try:
            prop = http_get(m["prop_url"], timeout=20).decode("utf-8", "replace")
        except Exception as e:  # noqa: BLE001
            return mid, None, "", f"module.prop 请求失败 {e}"
        kv = {}
        for line in prop.splitlines():
            if "=" in line:
                k, _, v = line.partition("=")
                kv[k.strip()] = v.strip()
        if not kv.get("id"):
            return mid, None, "", "module.prop 无 id 字段"
        upd = probe_update_json(mid)
        return mid, kv, upd, ""

    existing = load_existing(out)
    rows, skipped, dup = [], [], []
    with concurrent.futures.ThreadPoolExecutor(max_workers=12) as ex:
        for mid, kv, upd, err in ex.map(fetch_prop, modules):
            if err:
                skipped.append((mid, err))
                continue
            # MMA 的 id 即仓库名，与其他索引的 id 冲突概率高（如 busybox-ndk），
            # 同 id 即重复（与 MMR 同规则，name 只是占位）。
            if any(eid == mid for eid, _ in existing):
                dup.append((mid, (kv.get("name") or mid), "与现有索引同 id，跳过"))
                continue
            updated = ""
            m = next((x for x in modules if x["id"] == mid), None)
            if m and m.get("last_update"):
                updated = datetime.datetime.fromtimestamp(
                    m["last_update"] / 1000).strftime("%Y-%m-%d")
            desc = clean(kv.get("description") or "见仓库主页")
            if not upd:
                # 无 update.json 的 MMA 仓库只能给分支 archive 直链，而 GitHub
                # archive zip 全部内容在 <repo>-<分支>/ 前缀目录下，module.prop 与
                # META-INF/update-binary 不在 zip 根，ksud/Magisk 安装器无法直接
                # 安装——宁缺毋滥，不收录（重跑脚本时上游若补了 update.json 会自动进）。
                skipped.append((mid, "无 update.json（archive 直链带目录前缀不可直接安装）"))
                continue
            rows.append({
                "id": mid,
                "name": clean(kv.get("name") or mid),
                "ver": clean(kv.get("version") or ""),
                "code": clean(kv.get("versionCode") or ""),
                "src": f"json={upd}",
                "authors": clean(kv.get("author") or "MMA"),
                "summary": f"MMA 社区替代库收录：{desc}",
                "updated": updated, "meta": "", "zip_url": m["zip_url"],
            })

    rows.sort(key=lambda r: r["id"])
    write_conf(out, rows, header=(
        "# Magisk 模块社区替代库索引（源头：Magisk-Modules-Alt-Repo，Magisk 官方旧库停更后社区接棒）\n"
        "# 由 tools/gen_official_index.py mma 生成；上游变化后重跑即可维护。\n"
        "# 仅收录带 update.json 的仓库（走 json= 自动跟随上游，zipUrl 多指回原仓库\n"
        "# Release）；无 update.json 的仓库 archive 直链带目录前缀不可直接安装，不收录。\n"))
    report("mma", rows, skipped, dup)
    return len(rows)


def write_conf(out: pathlib.Path, rows: list, header: str) -> None:
    lines = [header]
    for r in rows:
        code = r["code"] or ""
        lines.append(
            f"{r['id']}|{r['name']}|{r['ver']}|{code}|{r['src']}|{r['authors']}"
            f"|{r['meta']}{r['summary']}|{r['updated']}\n")
    out.write_text("".join(lines), encoding="utf-8")
    print(f"[ok] 写入 {out}（{len(rows)} 条）")


def report(src: str, rows: list, skipped: list, dup: list) -> None:
    print(f"\n[{src}] 收录 {len(rows)} 条")
    if dup:
        print(f"[{src}] 与现有索引重复（未收录）{len(dup)} 条：")
        for d in dup:
            print(f"  - {d[0]} ({d[1]}): {d[2]}")
    if skipped:
        print(f"[{src}] 跳过 {len(skipped)} 条：")
        for s in skipped:
            print(f"  - {s[0]}: {s[1]}")


def main():
    ap = argparse.ArgumentParser(description=__doc__,
                                 formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("source", choices=["ksu", "mmr", "mma"])
    ap.add_argument("--out", default="")
    ap.add_argument("--token-file", default=str(DEFAULT_TOKEN))
    args = ap.parse_args()
    out = pathlib.Path(args.out) if args.out else (
        INDEX_DIR / {"ksu": "ksu-official.conf",
                     "mmr": "magisk-official.conf",
                     "mma": "magisk-alt.conf"}[args.source])
    token = ""
    if args.source == "mmr":
        tf = pathlib.Path(args.token_file)
        if tf.is_file():
            token = tf.read_text(encoding="utf-8").strip()
        if not token:
            print("[warn] 未提供 GitHub token，匿名限速可能中途失败", file=sys.stderr)
    n = {"ksu": gen_ksu, "mmr": lambda p: gen_mmr(p, token), "mma": gen_mma}[args.source](out)
    return 0 if n > 0 else 1


if __name__ == "__main__":
    sys.exit(main())
