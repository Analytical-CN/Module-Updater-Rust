#!/usr/bin/env python3
"""上传发布到 GitHub：用 Git Data API 推送当前 HEAD 到 main、更新 tag，并创建/更新 Release 与附件。

安全约束：必须显式传 --repo owner/name 和 --confirm；token 只从 devkit 文件读取，不打印。
仅在用户明确允许上传 GitHub 时调用。
"""
import argparse
import base64
import hashlib
import json
import os
import re
import subprocess
import sys
import urllib.error
import urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
DEFAULT_TOKEN_FILE = "/home/analytical-cn/Data/devkit/github-update/token.txt"


def api(method, url, token, payload=None, raw=None, content_type="application/json", timeout=60):
    headers = {
        "Authorization": "Bearer " + token,
        "Accept": "application/vnd.github+json",
        "User-Agent": "module-updater-release",
    }
    data = None
    if payload is not None:
        data = json.dumps(payload).encode()
        headers["Content-Type"] = "application/json"
    elif raw is not None:
        data = raw
        headers["Content-Type"] = content_type
    req = urllib.request.Request(url, data=data, method=method, headers=headers)
    try:
        with urllib.request.urlopen(req, timeout=timeout) as r:
            body = r.read()
            return r.status, (json.loads(body) if body else {})
    except urllib.error.HTTPError as e:
        return e.code, e.read().decode("utf-8", "replace")


def local_tree():
    """返回 {path: (mode, blob_sha)}，基于本地 HEAD 的 git ls-tree。"""
    out = subprocess.check_output(
        ["git", "-C", ROOT, "ls-tree", "-r", "-z", "HEAD"]
    )
    entries = {}
    for item in out.split(b"\0"):
        if not item:
            continue
        meta, path = item.split(b"\t", 1)
        mode, typ, sha = meta.decode().split()
        if typ != "blob":
            continue
        entries[path.decode("utf-8")] = (mode, sha)
    return entries


def blob_bytes(sha):
    return subprocess.check_output(["git", "-C", ROOT, "cat-file", "blob", sha])


def changelog_section(version):
    """从 CHANGELOG.md 提取指定版本的条目，作为 Release 页「本版变化」来源。"""
    path = os.path.join(ROOT, "CHANGELOG.md")
    if not os.path.isfile(path):
        return ""
    text = open(path, encoding="utf-8").read()
    m = re.search(rf"^## \[{re.escape(version)}\][^\n]*\n(.*?)(?=^## \[|\Z)", text, re.M | re.S)
    return m.group(1).strip() if m else ""


def build_release_body(version, code, zip_name, zip_size, zip_sha):
    changes = changelog_section(version) or "本版变更见 [CHANGELOG.md](CHANGELOG.md)。"
    return f"""# Module Updater {version}

> KernelSU 轻量模块更新器 · 单文件 Rust 核心 · 空闲零常驻 · GPL-3.0-only

{changes}

## 下载与安装

1. 下载本页附件 `{zip_name}`。
2. 在 KernelSU / SukiSU Ultra 管理器中「从本地安装」刷入（支持热安装）。
3. 旧 ID（`module_updater` / `modules_updater`）的包已废弃；升级请先卸载旧模块再刷入本包，重启一次完成切换。
4. 可选：设置页开启「LSPosed Hook」，在 LSPosed 中启用随包小模块并勾选管理器作用域。

## 文件校验

| 文件 | 大小 | SHA-256 |
| --- | --- | --- |
| `{zip_name}` | {zip_size:,} 字节 | `{zip_sha}` |

完整历史见 [CHANGELOG.md](CHANGELOG.md)，用法见 [README.md](README.md)。源码位于仓库 `rust/` 目录。
"""

def deprecate_older_releases(base, token, keep_tag=""):
    """把除 keep_tag 外的旧 Release 标记为已废弃，并移除旧附件，避免误装旧 id 包。"""
    st, rels = api("GET", f"{base}/releases?per_page=100", token)
    if st != 200:
        print(f"[github] 读取旧 Release 失败 ({st}): {rels}")
        return False
    ok = True
    for rel in rels:
        tag = rel.get("tag_name", "")
        if keep_tag and tag == keep_tag:
            continue
        old_body = rel.get("body") or ""
        marker = "此版本已废弃"
        if marker not in old_body:
            notice = ("> **此版本已废弃，请勿安装或使用。** 模块 ID 已变更为 `adaptive_module_hub`，"
                      "旧包与新版本不兼容。请前往 [Releases 页面](../../releases) 下载最新版本。\n\n")
            body = notice + old_body.strip()
        else:
            body = old_body
        name = rel.get("name") or tag
        if not name.startswith("【已废弃】"):
            name = "【已废弃】" + name
        st2, res = api("PATCH", f"{base}/releases/{rel['id']}", token,
                       payload={"name": name, "body": body})
        if st2 != 200:
            print(f"[github] 标记废弃失败 {tag} ({st2}): {res}")
            ok = False
            continue
        print(f"[github] 已标记废弃 Release {tag}")
        for asset in rel.get("assets", []):
            st3, _ = api("DELETE", f"{base}/releases/assets/{asset['id']}", token)
            print(f"[github] 删除旧附件 {asset['name']} ({st3})")
    return ok

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("zip", help="待上传的 Module-Updater-<version>.zip")
    ap.add_argument("version")
    ap.add_argument("code")
    ap.add_argument("--repo", required=True, help="owner/repo")
    ap.add_argument("--confirm", action="store_true", help="确认执行 GitHub 上传")
    ap.add_argument("--token-file", default=os.environ.get("GITHUB_TOKEN_FILE", DEFAULT_TOKEN_FILE))
    ap.add_argument("--notes-file", default="", help="可选 Release 正文文件")
    ap.add_argument("--deprecate-old", action="store_true", help="发布后把同仓库其它旧 Release 标记为已废弃并移除旧附件")
    args = ap.parse_args()

    if not args.confirm:
        sys.exit("拒绝上传：必须显式传入 --confirm（且已获得用户允许上传 GitHub）")
    if not re.match(r"^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$", args.repo):
        sys.exit("--repo 格式应为 owner/repo")
    if not os.path.isfile(args.zip):
        sys.exit(f"zip 不存在: {args.zip}")
    if not os.path.isfile(args.token_file):
        sys.exit(f"缺少 token 文件: {args.token_file}")
    token = open(args.token_file, encoding="utf-8").read().strip()
    if not token:
        sys.exit("token 为空")
    if subprocess.run(["git", "-C", ROOT, "rev-parse", "-q", "--verify", f"refs/tags/{args.version}"],
                      stdout=subprocess.DEVNULL).returncode != 0:
        sys.exit(f"本地 tag 不存在: {args.version}")

    owner, repo = args.repo.split("/", 1)
    base = f"https://api.github.com/repos/{owner}/{repo}"
    zip_bytes = open(args.zip, "rb").read()
    zip_sha = hashlib.sha256(zip_bytes).hexdigest()
    zip_name = os.path.basename(args.zip)

    # 1) 读取远端 main 与树
    st, ref = api("GET", f"{base}/git/ref/heads/main", token)
    if st != 200:
        sys.exit(f"读取远端 main 失败 ({st}): {ref}")
    remote_sha = ref["object"]["sha"]
    st, commit = api("GET", f"{base}/git/commits/{remote_sha}", token)
    if st != 200:
        sys.exit(f"读取远端提交失败 ({st}): {commit}")
    base_tree = commit["tree"]["sha"]
    st, tree = api("GET", f"{base}/git/trees/{base_tree}?recursive=1", token)
    if st != 200:
        sys.exit(f"读取远端树失败 ({st}): {tree}")
    remote_blobs = {}
    for e in tree.get("tree", []):
        if e.get("type") == "blob":
            remote_blobs[e["path"]] = (e.get("mode"), e["sha"])

    # 2) 仅上传与远端不同的文件，并标记被删除的文件
    local = local_tree()
    changes = []
    for path, (mode, sha) in sorted(local.items()):
        if remote_blobs.get(path) == (mode, sha):
            continue
        st, blob = api("POST", f"{base}/git/blobs", token,
                       payload={"content": base64.b64encode(blob_bytes(sha)).decode(), "encoding": "base64"})
        if st != 201:
            sys.exit(f"上传 blob 失败 ({path}, {st}): {blob}")
        changes.append({"path": path, "mode": mode, "type": "blob", "sha": blob["sha"]})
    for path in sorted(set(remote_blobs) - set(local)):
        changes.append({"path": path, "mode": "100644", "type": "blob", "sha": None})
    print(f"[github] 文件变更 {len(changes)} 个（远端 {len(remote_blobs)} / 本地 {len(local)}）")

    st, new_tree = api("POST", f"{base}/git/trees", token,
                       payload={"base_tree": base_tree, "tree": changes})
    if st != 201:
        sys.exit(f"创建树失败 ({st}): {new_tree}")
    msg = subprocess.check_output(["git", "-C", ROOT, "log", "-1", "--pretty=%B", "HEAD"]).decode().strip()
    st, new_commit = api("POST", f"{base}/git/commits", token,
                         payload={"message": msg, "tree": new_tree["sha"], "parents": [remote_sha]})
    if st != 201:
        sys.exit(f"创建提交失败 ({st}): {new_commit}")
    st, upd = api("PATCH", f"{base}/git/refs/heads/main", token,
                  payload={"sha": new_commit["sha"], "force": False})
    if st != 200:
        sys.exit(f"更新 main 失败 ({st}): {upd}")
    print(f"[github] main -> {new_commit['sha'][:8]}")

    # 3) 更新/创建 tag 指向新提交
    st, _ = api("GET", f"{base}/git/ref/tags/{args.version}", token)
    if st == 200:
        st, tag_res = api("PATCH", f"{base}/git/refs/tags/{args.version}", token,
                          payload={"sha": new_commit["sha"], "force": True})
        if st != 200:
            sys.exit(f"移动 tag 失败 ({st}): {tag_res}")
    elif st == 404:
        st, tag_res = api("POST", f"{base}/git/refs", token,
                          payload={"ref": f"refs/tags/{args.version}", "sha": new_commit["sha"]})
        if st != 201:
            sys.exit(f"创建 tag 失败 ({st}): {tag_res}")
    else:
        sys.exit(f"查询 tag 失败 ({st})")
    print(f"[github] tag {args.version} -> {new_commit['sha'][:8]}")

    # 4) 创建或更新 Release 并替换附件
    if args.notes_file:
        body = open(args.notes_file, encoding="utf-8").read()
        body = body.replace("{{VERSION}}", args.version).replace("{{CODE}}", args.code)
        body = body.replace("{{ZIP}}", zip_name).replace("{{SIZE}}", str(len(zip_bytes)))
        body = body.replace("{{SHA256}}", zip_sha)
    else:
        body = build_release_body(args.version, args.code, zip_name, len(zip_bytes), zip_sha)
    rel_name = f"Module Updater {args.version}"
    prerelease = args.version.lower().startswith(("beta", "alpha", "rc"))

    st, rel = api("GET", f"{base}/releases/tags/{args.version}", token)
    if st == 404:
        st, rel = api("POST", f"{base}/releases", token, payload={
            "tag_name": args.version,
            "target_commitish": "main",
            "name": rel_name,
            "body": body,
            "draft": False,
            "prerelease": prerelease,
        })
        if st != 201:
            sys.exit(f"创建 Release 失败 ({st}): {rel}")
    elif st == 200:
        st, rel = api("PATCH", f"{base}/releases/{rel['id']}", token,
                      payload={"name": rel_name, "body": body, "prerelease": prerelease})
        if st != 200:
            sys.exit(f"更新 Release 失败 ({st}): {rel}")
    else:
        sys.exit(f"查询 Release 失败 ({st}): {rel}")

    for asset in rel.get("assets", []):
        if asset["name"] == zip_name:
            st, _ = api("DELETE", f"{base}/releases/assets/{asset['id']}", token)
            print(f"[github] 删除旧附件 {zip_name} ({st})")
    upload_url = rel["upload_url"].split("{")[0] + "?name=" + zip_name
    st, asset = api("POST", upload_url, token, raw=zip_bytes, content_type="application/zip", timeout=180)
    if st != 201:
        sys.exit(f"上传附件失败 ({st}): {asset}")
    print(f"[github] 已上传 {zip_name}（{len(zip_bytes)} bytes, sha256 {zip_sha}）")
    print(rel.get("html_url", ""))
    if args.deprecate_old and not deprecate_older_releases(base, token, args.version):
        sys.exit("旧 Release 废弃处理未全部成功")


if __name__ == "__main__":
    main()
