#!/bin/sh
# 发版第一步：同步更新版本号到 module.prop、WebUI、README、Rust 提示文本与 Hook Manifest。
# 不提交、不打 tag、不打包（由 release_chain.sh 串行执行）。
# 用法: sh tools/release_bump.sh <version> <versionCode>
set -e
TOOLS_DIR=$(cd "$(dirname "$0")" && pwd)
. "$TOOLS_DIR/_common.sh"

VER=${1:-}
CODE=${2:-}
[ -n "$VER" ] && [ -n "$CODE" ] || { echo "用法: sh tools/release_bump.sh <version> <versionCode>" >&2; exit 2; }
case "$VER" in *[!A-Za-z0-9._-]*) echo "版本号只允许字母数字 . _ -" >&2; exit 2 ;; esac
case "$CODE" in ''|*[!0-9]*) echo "versionCode 必须是数字" >&2; exit 2 ;; esac

ROOT="$ROOT_DIR" VER="$VER" CODE="$CODE" python3 - <<'PY'
import os, re

root = os.environ["ROOT"]
ver = os.environ["VER"]
code = os.environ["CODE"]
prop = os.path.join(root, "module.prop")
s = open(prop, encoding="utf-8").read()
m1 = re.search(r"^version=(.+)$", s, re.M)
m2 = re.search(r"^versionCode=(.+)$", s, re.M)
if not m1 or not m2:
    raise SystemExit("module.prop 缺少 version/versionCode")
oldver, oldcode = m1.group(1).strip(), m2.group(1).strip()
if oldver == ver and oldcode == code:
    raise SystemExit(f"版本未变化: {ver} ({code})")

def edit(rel, fn):
    p = os.path.join(root, rel)
    t = open(p, encoding="utf-8").read()
    n = fn(t)
    if n == t:
        print(f"[bump] 警告: {rel} 未匹配到旧版本引用", flush=True)
    else:
        open(p, "w", encoding="utf-8").write(n)

edit("module.prop", lambda t: re.sub(r"^version=.+$", f"version={ver}", t, count=1, flags=re.M))
s = open(prop, encoding="utf-8").read()
s = re.sub(r"^versionCode=.+$", f"versionCode={code}", s, count=1, flags=re.M)
open(prop, "w", encoding="utf-8").write(s)

edit("webroot/index.html", lambda t: t.replace(oldver, ver))
edit("README.md", lambda t: t.replace(
    f"- 当前版本：`{oldver}`（versionCode `{oldcode}`）",
    f"- 当前版本：`{ver}`（versionCode `{code}`）"))

def bump_update_json(t):
    t = re.sub(r'("version"\s*:\s*")[^"]*(")', lambda m: m.group(1) + ver + m.group(2), t)
    t = re.sub(r'("versionCode"\s*:\s*)\d+', lambda m: m.group(1) + code, t)
    t = t.replace(f'Module-Updater-{oldver}.zip', f'Module-Updater-{ver}.zip')
    t = t.replace(f'/releases/download/{oldver}/', f'/releases/download/{ver}/')
    return t

edit("update.json", bump_update_json)

def bump_author_index(t):
    out = []
    for ln in t.splitlines(keepends=True):
        if ln.startswith("adaptive_module_hub|"):
            f = ln.rstrip("\n").split("|")
            if len(f) >= 8:
                f[2] = ver
                f[3] = code
                f[4] = (f[4].replace(f"Module-Updater-{oldver}.zip", f"Module-Updater-{ver}.zip")
                        .replace(f"/releases/download/{oldver}/", f"/releases/download/{ver}/"))
                ln = "|".join(f) + ("\n" if ln.endswith("\n") else "")
        out.append(ln)
    return "".join(out)

edit("repo-indexes/author.conf", bump_author_index)
edit("rust/src/cmd_hook.rs", lambda t: t.replace(
    f"[Module Updater] {oldver} 已热安装",
    f"[Module Updater] {ver} 已热安装"))

def hook_manifest(t):
    return (t.replace(f'android:versionName="{oldver}"', f'android:versionName="{ver}"', 1)
             .replace(f'android:versionCode="{oldcode}"', f'android:versionCode="{code}"', 1))
edit("hook/AndroidManifest.xml", hook_manifest)
print(f"[bump] {oldver} ({oldcode}) -> {ver} ({code})", flush=True)
PY
