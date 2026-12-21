#!/usr/bin/env bash
# @behavior: verify-provenance
# @requires: verify-authorization
# @reads: verified-record
# @writes: package
# @side-effect: no
# @idempotent: yes
# release 溯源（§2）：读框架注入的 dev 验证记录（FRAMEWORK_VERIFIED），校验：
# 记录存在、本地 HEAD 等于验证 commit、全部产物存在且 sha256 与哈希一致；
# 通过后把 zip 相对路径/哈希写入 manifest 供后续上传行为使用；失败 stdout 输出 {"error":...} 退出 10。
source "${FRAMEWORK_BOOTSTRAP:?}"
source "${FRAMEWORK_PROJECT:?}/adapters/config.sh"
export VERIFIED_MANIFEST="$MANIFEST" PROJ_DIR="$FRAMEWORK_PROJECT" ROOT_DIR="$PROJECT_ROOT"
python3 - <<'PY'
import hashlib, json, os, subprocess, sys

def bad(msg):
    print(json.dumps({"error": msg}, ensure_ascii=False))
    sys.exit(10)

proj = os.environ["PROJ_DIR"]
try:
    rec = json.loads(os.environ.get("FRAMEWORK_VERIFIED") or "{}")
except Exception:
    rec = {}
if not isinstance(rec, dict) or not rec:
    bad("无 dev 验证记录，拒绝发布（先跑 dev 链）")
arts = rec.get("artifacts") or {}
if not isinstance(arts, dict) or not arts:
    bad("验证记录缺少 artifacts 产物清单，拒绝发布")
commit = str(rec.get("commit") or "")
try:
    head = subprocess.check_output(["git", "-C", os.environ["ROOT_DIR"], "rev-parse", "HEAD"], text=True).strip()
except Exception as e:
    bad(f"无法读取本地 HEAD: {e}")
if not commit or commit != head:
    bad(f"本地 HEAD {head[:12]} 与验证提交 {commit[:12]} 不一致，拒绝发布")
zip_rels = [k for k in arts if str(k).lower().endswith(".zip")]
if len(zip_rels) != 1:
    bad(f"验证产物清单应恰有一个 zip，实际 {len(zip_rels)} 个")
zip_rel = ""
zip_sha = ""
for rel, want in arts.items():
    rel_s = str(rel).replace("\\", "/")
    if os.path.isabs(rel_s):
        rel_s = os.path.relpath(rel_s, proj).replace(os.sep, "/")
    if rel_s == ".." or rel_s.startswith("../"):
        bad(f"验证记录包含工程外产物路径: {rel}")
    full = os.path.join(proj, rel_s)
    if not os.path.isfile(full):
        bad(f"验证产物缺失: {rel_s}")
    h = hashlib.sha256()
    with open(full, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    if h.hexdigest() != str(want):
        bad(f"验证产物哈希不符: {rel_s}")
    if str(rel).lower().endswith(".zip"):
        zip_rel = rel_s
        zip_sha = str(want)
mf = os.environ["VERIFIED_MANIFEST"]
state = json.load(open(mf, encoding="utf-8")) if os.path.isfile(mf) else {}
state.update({
    "zip_rel": zip_rel,
    "zip_sha256": zip_sha,
    "verified_version": str(rec.get("version", "")),
    "verified_commit": commit,
})
os.makedirs(os.path.dirname(mf), exist_ok=True)
tmp = mf + ".tmp"
with open(tmp, "w", encoding="utf-8") as f:
    json.dump(state, f, ensure_ascii=False)
os.replace(tmp, mf)
print(json.dumps({"provenance": "ok", "zip": zip_rel, "commit": commit,
                  "verified_version": rec.get("version")}, ensure_ascii=False))
PY
