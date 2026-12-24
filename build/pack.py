"""把工程目录打成 KernelSU 可刷入 zip。安装器取自 KernelSU 官方源码。"""
import os
import re
import stat
import zipfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
with open(os.path.join(ROOT, "module.prop"), encoding="utf-8") as _mf:
    _prop = _mf.read()
    _m = re.search(r"^version=(.+)$", _prop, re.M)
    VERSION = _m.group(1).strip() if _m else "unknown"
    _c = re.search(r"^versionCode=(.+)$", _prop, re.M)
    VERSION_CODE = _c.group(1).strip() if _c else "0"
OUT = os.path.join(ROOT, f"Module-Updater-{VERSION}.zip")
# 热安装（开发构建）打 dev_build 标记：运行期据此防止同号 Release/旧缓存覆盖本地开发构建；
# 正式发版不带该变量，包内不会出现 dev_build。
DEV_BUILD = os.environ.get("MU_DEV_BUILD") == "1"

FILES = [
    "module.prop", "LICENSE", "action.sh", "customize.sh", "hotinstall.sh",
    "uninstall.sh", "service.sh", "mirrors.conf",
    # Rust 主程序 + 兼容垫片（垫片保留原脚本名，一行 exec 转发到 scripts/mu）
    "scripts/mu", "scripts/check.sh", "scripts/update.sh", "scripts/mirrors.sh",
    "scripts/status.sh", "scripts/options.sh", "scripts/hook.sh", "scripts/hook_ctl.sh",
    "scripts/spawn.sh", "scripts/poll.sh", "webroot/index.html",
    "webroot/img/donate.png", "webroot/img/lsp_icon.png",
    "repo-indexes/author.conf",
    "repo-indexes/community.conf",
    "repo-indexes/ksu-official.conf",
    "repo-indexes/magisk-official.conf",
    "repo-indexes/magisk-alt.conf",
    "repo-indexes/no-updatejson-github.conf",
    "hook/out/ModuleUpdaterHook.apk",
    "build/META-INF/com/google/android/update-binary",
    "build/META-INF/com/google/android/updater-script",
]

with zipfile.ZipFile(OUT, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
    for rel in FILES:
        src = os.path.join(ROOT, rel)
        arc = rel[len("build/"):] if rel.startswith("build/") else rel
        if rel == "hook/out/ModuleUpdaterHook.apk":
            arc = "hook/ModuleUpdaterHook.apk"
        info = zipfile.ZipInfo(arc, date_time=(2026, 12, 18, 2, 0, 0))
        mode = 0o755 if arc.endswith(".sh") or arc.endswith("update-binary") or arc == "scripts/mu" else 0o644
        info.external_attr = (stat.S_IFREG | mode) << 16
        # ZipInfo 默认 ZIP_STORED：不显式设 compress_type 会绕过 ZIP_DEFLATED（包体积大 2 倍多）
        info.compress_type = zipfile.ZIP_DEFLATED
        with open(src, "rb") as fh:
            z.writestr(info, fh.read())
    if DEV_BUILD:
        info = zipfile.ZipInfo("dev_build", date_time=(2026, 12, 18, 2, 0, 0))
        info.external_attr = (stat.S_IFREG | 0o644) << 16
        info.compress_type = zipfile.ZIP_DEFLATED
        z.writestr(info, VERSION_CODE + "\n")

print(OUT)
print(os.path.getsize(OUT), "bytes")
