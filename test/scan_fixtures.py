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


def put_mod(zpath, mid, name="Mod", ver="1.0", code=10, mode=zipfile.ZIP_DEFLATED, comp=zipfile.ZIP_DEFLATED, comment=b"", readme=None, install=None):
    os.makedirs(os.path.dirname(zpath), exist_ok=True)
    with zipfile.ZipFile(zpath, "w", comp) as z:
        info = zipfile.ZipInfo("module.prop")
        info.compress_type = mode
        z.writestr(info, "id=%s\nname=%s\nversion=%s\nversionCode=%s\n" % (mid, name, ver, code))
        if readme is not None:
            ri = zipfile.ZipInfo("readme.md")  # 小写也应按不区分大小写命中
            ri.compress_type = mode
            z.writestr(ri, readme)
        if install is not None:
            si = zipfile.ZipInfo("install.sh")
            si.compress_type = mode
            z.writestr(si, install)
        z.writestr(zipfile.ZipInfo("other.txt"), b"x" * 100, compress_type=mode)
        z.comment = comment


put_mod(f"{SCAN}/Download/good.zip", "z_good", "Good Module", "1.2", 12, readme="# Good README\n\u4f60\u597d\n", install="#!/system/bin/sh\ngetevent -qlc 1\n")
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
# 外置 SD 卡夹具（模拟 /storage/FD4C-49A5）：
SD = os.path.join(ROOT, "sd")
put_mod(f"{SD}/sd_root.zip", "z_sd_root")
put_mod(f"{SD}/Download/sd_dl.zip", "z_sd_dl")
put_mod(f"{SD}/ThunderDownload/sd_thunder.zip", "z_sd_thunder")
put_mod(f"{SD}/Magisk模块/调度模块/sd_magisk.zip", "z_sd_magisk")
put_mod(f"{SD}/Android/data/com.tencent.mobileqq/Tencent/QQfile_recv/sd_qq.zip", "z_sd_qq")
put_mod(f"{SD}/other/deep/deep_sd.zip", "z_sd_deep")
# 常见应用实际下载目录夹具（验证白名单定向与去重）
put_mod(f"{SCAN}/Download/QuarkDownloads/quark_dl.zip", "z_quark_dl")
put_mod(f"{SCAN}/Android/data/com.quark.browser/files/Download/quark_app.zip", "z_quark_app")
put_mod(f"{SCAN}/tencent/QQfile_recv/legacy.zip", "z_qq_legacy")
put_mod(f"{SCAN}/Android/data/com.tencent.mm/MicroMsg/hash/Download/wx.zip", "z_wx")
put_mod(f"{SD}/123云盘/sd_123.zip", "z_sd_123")
put_mod(f"{PRIV}/com.quark.browser/files/filedownloader/quark_priv.zip", "z_quark_priv")
# 魔数嗅探夹具：聊天软件改为无扩展名/伪扩展名哈希名的模块包
put_mod(f"{SCAN}/Download/a3f9c2e1b4d5", "z_hash_dl")
put_mod(f"{SCAN}/Android/data/com.tencent.mobileqq/Tencent/QQfile_recv/9f8e7d6c.dat", "z_hash_qq")
put_mod(f"{PRIV}/com.tencent.mobileqq/files/QQfile_recv/deadbeef", "z_hash_priv")
# 嗅探不应误报：损坏 zip、非 zip 文件、隐藏文件
open(f"{SCAN}/Download/corrupt_hash", "wb").write(b"PK\x03\x04garbage" + os.urandom(64))
open(f"{SCAN}/Download/plain_hash", "wb").write(b"not a zip file at all")
put_mod(f"{SCAN}/Download/.hidden_hash", "z_hidden_hash")
# 白名单外目录：T1 不覆盖，T2/T4 全盘不嗅探，任何档都不应命中
put_mod(f"{SCAN}/other/deep/sub/hash_outside", "z_hash_outside")


def env_for():
    env = dict(os.environ)
    env.update({
        "MU_SCAN_ROOT": SCAN, "MU_SCAN_SD_ROOTS": SD, "MU_SCAN_PRIVATE_ROOT": PRIV,
        "MU_ZIPS": f"{OUT}/zips", "MU_ZIPSTATE": f"{OUT}/zipstate",
        "MU_ZIPSTOP": f"{OUT}/zipstop", "MODULES_DIR": f"{OUT}/modules",
        "KSUD": f"{OUT}/noksud", "MU_BIN": BIN,
    })
    return env


def run(tiers):
    env = env_for()
    p = subprocess.run([BIN, "scan-zips", tiers], env=env, capture_output=True, text=True)
    assert p.returncode == 0, (p.returncode, p.stderr)
    ids = []
    if os.path.exists(f"{OUT}/zips"):
        for line in open(f"{OUT}/zips", encoding="utf-8"):
            f = line.rstrip("\n").split("\t")
            if len(f) >= 10:
                ids.append(f[2])
    return ids, open(f"{OUT}/zipstate").read()


def manifest_rows():
    rows = {}
    for line in open(f"{OUT}/zips", encoding="utf-8"):
        f = line.rstrip("\n").split("\t")
        if len(f) >= 10:
            rows[f[2]] = (f[0], f[1])
    return rows


priv = PRIV
ids1, st1 = run("t1")
expect1 = ["z_good", "z_stored", "z_uc", "z_qq", "z_comment",
           "z_quark_dl", "z_quark_app", "z_qq_legacy", "z_wx",
           "z_sd_root", "z_sd_dl", "z_sd_thunder", "z_sd_magisk", "z_sd_qq", "z_sd_123"]
# T1 白名单开启魔数嗅探：命中无扩展名/伪扩展名哈希包，不误报损坏/非 zip/隐藏文件
sniff1 = ["z_hash_dl", "z_hash_qq"]
assert sorted(ids1) == sorted(expect1 + sniff1), ids1
ids2, st2 = run("t2")
# T2 限深全盘（默认扫描的全盘部分，深度上限 5）：覆盖浅层但漏掉 too_deep 与更深的微信账号 Download；
# 全盘不做魔数嗅探，故哈希包不命中
expect2 = [x for x in expect1 if x != "z_wx"] + ["z_deep", "z_sd_deep"]
assert sorted(ids2) == sorted(expect2), ids2
# 默认扫描 = t1 白名单 + t2 限深全盘：白名单补齐微信深层目录与所有浅层
ids12, _ = run("t1,t2")
expect12 = expect1 + ["z_deep", "z_sd_deep"] + sniff1
assert sorted(ids12) == sorted(expect12), ids12
ids4, st4 = run("t4")
# T4 不限深度全盘：包含 Android/data/tencent 与 too_deep 等全部子目录；不做嗅探
expect4 = expect1 + ["z_deep", "z_toodeep", "z_sd_deep"]
assert sorted(ids4) == sorted(expect4), ids4
ids3, st3 = run("t3")
# T3 私有区同样开启嗅探
assert sorted(ids3) == sorted(["z_priv", "z_quark_priv", "z_hash_priv"]), ids3
ids13, _ = run("t1,t3")
assert sorted(ids13) == sorted(expect1 + ["z_priv", "z_quark_priv"] + sniff1 + ["z_hash_priv"]), ids13
# 全盘扫描模式 = 不限深全盘 + 应用私有
ids43, _ = run("t4,t3")
assert sorted(ids43) == sorted(expect4 + ["z_priv", "z_quark_priv", "z_hash_priv"]), ids43
assert "z_hidden_hash" not in ids1 and "z_hash_outside" not in ids43
assert "phase=done" in st1

# 本地移动 / 删除（扫描根校验 + manifest 重写 + 目标同名自动后缀）
ids1, _ = run("t1")
rows = manifest_rows()
idx, src = rows["z_sd_dl"]
p = subprocess.run([BIN, "move-zips", idx], env=env_for(), capture_output=True, text=True)
assert p.returncode == 0 and "OK" in p.stdout and "ZIPDONE\t1\t0" in p.stdout, (p.returncode, p.stdout, p.stderr)
dest = os.path.join(SCAN, "Download", "modules", "sd_dl.zip")
assert os.path.isfile(dest) and not os.path.exists(src), (dest, src)
rows = manifest_rows()
assert rows["z_sd_dl"][1] == dest, rows["z_sd_dl"]

idx, src = rows["z_sd_thunder"]
p = subprocess.run([BIN, "delete-zips", idx], env=env_for(), capture_output=True, text=True)
assert p.returncode == 0 and "ZIPDONE\t1\t0" in p.stdout, (p.stdout, p.stderr)
assert not os.path.exists(src) and "z_sd_thunder" not in manifest_rows()

# 越界路径拒绝：manifest 被篡改成扫描根外文件时不得删除
outside = os.path.join(OUT, "outside.zip")
put_mod(outside, "z_outside")
tmp = os.path.join(OUT, "outside.manifest")
shutil.copyfile(os.path.join(OUT, "zips"), tmp)
with open(os.path.join(OUT, "zips"), "a", encoding="utf-8") as fh:
    fh.write(f"99\t{outside}\tz_outside\tOut\t1.0\t1\t1\t1\t\t\n")
p = subprocess.run([BIN, "delete-zips", "99"], env=env_for(), capture_output=True, text=True)
assert p.returncode == 0 and "FAIL" in p.stdout and "路径不在扫描目录内" in p.stdout, (p.stdout, p.stderr)
assert os.path.isfile(outside), "越界文件被删除"

# README 检测（清单第 11 列）与读取命令（校验扫描根与缺失报错）
ids1, _ = run("t1")
rows = manifest_rows()
has_readme = {}
has_inter = {}
for line in open(f"{OUT}/zips", encoding="utf-8"):
    f = line.rstrip("\n").split("\t")
    if len(f) >= 12:
        has_readme[f[2]] = f[10]
        has_inter[f[2]] = f[11]
assert has_readme.get("z_good") == "1", has_readme.get("z_good")
assert has_readme.get("z_stored") == "0", has_readme.get("z_stored")
assert has_inter.get("z_good") == "1", has_inter.get("z_good")
assert has_inter.get("z_stored") == "0", has_inter.get("z_stored")
good_idx = rows["z_good"][0]
p = subprocess.run([BIN, "zips-readme", good_idx], env=env_for(), capture_output=True, text=True)
assert p.returncode == 0 and p.stdout == "# Good README\n\u4f60\u597d\n", (p.returncode, p.stdout, p.stderr)
stored_idx = rows["z_stored"][0]
p = subprocess.run([BIN, "zips-readme", stored_idx], env=env_for(), capture_output=True, text=True)
assert p.returncode != 0 and "README" in p.stderr, (p.returncode, p.stdout, p.stderr)
p = subprocess.run([BIN, "zips-readme", "99999"], env=env_for(), capture_output=True, text=True)
assert p.returncode != 0, (p.returncode, p.stdout, p.stderr)
# 越界路径的 README 同样拒绝（重新追加被篡改的清单行）
with open(f"{OUT}/zips", "a", encoding="utf-8") as fh:
    fh.write(f"99\t{outside}\tz_outside\tOut\t1.0\t1\t1\t1\t\t\t0\n")
p = subprocess.run([BIN, "zips-readme", "99"], env=env_for(), capture_output=True, text=True)
assert p.returncode != 0 and "路径不在扫描目录内" in p.stderr, (p.returncode, p.stdout, p.stderr)
print("PASS scan fixtures:", len(ids1), len(ids2), len(ids4), len(ids3), "readme ok")
