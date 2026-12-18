#!/usr/bin/env python3
"""生成 ZIP 语料并在宿主 mu 上对拍三档扫描（覆盖 deflate/stored/注释/损坏/嵌套/深度）。"""
import os
import shutil
import subprocess
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
WS = os.path.dirname(HERE)
ROOT = os.path.join(HERE, "out", "zips")
BIN = os.environ.get("MU_BIN", os.path.join(WS, "rust", "target", "release", "mu"))
shutil.rmtree(ROOT, ignore_errors=True)
SCAN = os.path.join(ROOT, "median")
OUT = os.path.join(ROOT, "tmp")
os.makedirs(SCAN)
os.makedirs(OUT)


def put_mod(zpath, mid, name="Mod", ver="1.0", code=10, mode=zipfile.ZIP_DEFLATED, comp=zipfile.ZIP_DEFLATED, comment=b""):
    os.makedirs(os.path.dirname(zpath), exist_ok=True)
    with zipfile.ZipFile(zpath, "w", comp) as z:
        info = zipfile.ZipInfo("module.prop")
        info.compress_type = mode
        z.writestr(info, "id=%s\nname=%s\nversion=%s\nversionCode=%s\n" % (mid, name, ver, code))
        z.writestr(zipfile.ZipInfo("other.txt"), b"x" * 100, compress_type=mode)
        z.comment = comment


put_mod(f"{SCAN}/Download/good.zip", "z_good", "Good Module", "1.2", 12)
put_mod(f"{SCAN}/Download/stored.zip", "z_stored", mode=zipfile.ZIP_STORED, comp=zipfile.ZIP_STORED)
put_mod(f"{SCAN}/UCDownloads/uc.zip", "z_uc")
put_mod(f"{SCAN}/Android/data/com.tencent.mobileqq/Tencent/QQfile_recv/qq.zip", "z_qq", "QQ Mod")
put_mod(f"{SCAN}/other/deep/sub/deep2.zip", "z_deep")
put_mod(f"{SCAN}/other/a/b/c/d/e/too_deep.zip", "z_toodeep")
PRIV = os.path.join(ROOT, "priv")
put_mod(f"{PRIV}/com.tencent.mobileqq/files/QQfile_recv/priv.zip", "z_priv")
os.makedirs(f"{PRIV}/com.tencent.mm/MicroMsg/hash/webview_tmpl", exist_ok=True)
put_mod(f"{PRIV}/com.tencent.mm/MicroMsg/hash/webview_tmpl/skip_me.zip", "z_skip")
with zipfile.ZipFile(f"{SCAN}/Download/nested.zip", "w") as z:
    z.writestr("foo/module.prop", "id=z_nested\nname=N\n")
with zipfile.ZipFile(f"{SCAN}/Download/notmod.zip", "w") as z:
    z.writestr("readme.txt", "hi")
open(f"{SCAN}/Download/corrupt.zip", "wb").write(b"PK\x03\x04garbage" + os.urandom(64))
put_mod(f"{SCAN}/Download/comment.zip", "z_comment", comment=b"hello comment")


def run(tiers, private_root=None):
    env = dict(os.environ)
    env.update({
        "MU_SCAN_ROOT": SCAN, "MU_ZIPS": f"{OUT}/zips", "MU_ZIPSTATE": f"{OUT}/zipstate",
        "MU_ZIPSTOP": f"{OUT}/zipstop", "MODULES_DIR": f"{OUT}/modules", "MU_BIN": BIN,
    })
    if private_root:
        env["MU_SCAN_PRIVATE_ROOT"] = private_root
    p = subprocess.run([BIN, "scan-zips", tiers], env=env, capture_output=True, text=True)
    assert p.returncode == 0, (p.returncode, p.stderr)
    ids = []
    if os.path.exists(f"{OUT}/zips"):
        for line in open(f"{OUT}/zips", encoding="utf-8"):
            f = line.rstrip("\n").split("\t")
            if len(f) >= 10:
                ids.append(f[2])
    return ids, open(f"{OUT}/zipstate").read()


priv = PRIV
ids1, st1 = run("t1", priv)
assert sorted(ids1) == sorted(["z_good", "z_stored", "z_uc", "z_qq", "z_comment"]), ids1
ids2, st2 = run("t2", priv)
assert sorted(ids2) == sorted(["z_good", "z_stored", "z_uc", "z_comment", "z_deep"]), ids2
ids3, st3 = run("t3", priv)
assert sorted(ids3) == ["z_priv"], ids3
ids13, _ = run("t1,t3", priv)
assert sorted(ids13) == sorted(["z_good", "z_stored", "z_uc", "z_qq", "z_comment", "z_priv"]), ids13
assert "phase=done" in st1
print("PASS scan fixtures:", len(ids1), len(ids2), len(ids3))
