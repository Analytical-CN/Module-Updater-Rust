"""生成一对隔离的测试模块（v1 过时包 / v2 更新包）与本地 update.json。"""
import json
import os
import stat
import zipfile

ROOT = os.path.dirname(os.path.abspath(__file__))
INSTALLER = os.path.join(os.path.dirname(ROOT), "build/META-INF/com/google/android/update-binary")
OUT = os.path.join(ROOT, "out")
SERVE = os.path.join(ROOT, "serve/mu")
os.makedirs(OUT, exist_ok=True)
os.makedirs(SERVE, exist_ok=True)


def make_zip(name, version, code, update_json=None):
    prop = [
        "id=mu_update_test",
        "name=MU Update Test",
        "version=" + version,
        "versionCode=" + str(code),
        "author=Analytical_CN",
        "description=更新器验证用临时模块，测完卸载。",
    ]
    if update_json:
        prop.append("updateJson=" + update_json)
    path = os.path.join(OUT, name)
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as z:
        info = zipfile.ZipInfo("module.prop")
        info.external_attr = (stat.S_IFREG | 0o644) << 16
        z.writestr(info, "\n".join(prop) + "\n")
        for arc, src in [
            ("META-INF/com/google/android/update-binary", INSTALLER),
        ]:
            i = zipfile.ZipInfo(arc)
            i.external_attr = (stat.S_IFREG | 0o755) << 16
            with open(src, "rb") as fh:
                z.writestr(i, fh.read())
    print(path)


make_zip("v1.zip", "1", 1, "http://127.0.0.1:8080/mu/update.json")
make_zip("v2.zip", "2", 2)
with open(os.path.join(SERVE, "update.json"), "w") as f:
    json.dump({
        "version": "v2",
        "versionCode": 2,
        "zipUrl": "http://127.0.0.1:8080/mu/v2.zip",
        "changelog": "local test",
    }, f)
print(os.path.join(SERVE, "update.json"))
