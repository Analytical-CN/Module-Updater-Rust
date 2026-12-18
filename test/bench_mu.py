#!/usr/bin/env python3
"""本地基准：对比 shell 实现与 Rust 实现的单次调用开销与假环境端到端检测/更新耗时。

用法：
  python3 test/bench_mu.py --shell-src <含 scripts/*.sh 的目录> --rust-bin <mu 二进制> \
      [--runs 40] [--e2e-runs 12] [--out test/out/bench.json]

被测两种实现都放在各自隔离的假模块目录（mod/scripts/...），环境变量完全一致：
  - shell: 复制 <shell-src>/scripts/*.sh 到 mod/scripts，调用 `sh mod/scripts/<name>.sh`
  - rust : 复制 <rust-bin> 到 mod/scripts/mu，调用 `mod/scripts/mu <name>`
只读写 test/out/bench_tmp 与 test/out/bench.json。
"""
import argparse
import json
import os
import shutil
import statistics
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
WS = os.path.dirname(HERE)
TMP = os.path.join(HERE, "out", "bench_tmp")

FAKE_CURL = r"""#!/bin/sh
out=''; url=''; hasw=0
while [ $# -gt 0 ]; do
    case "$1" in
        -o) out=$2; shift 2 ;;
        -w) hasw=1; shift 2 ;;
        -m|-r) shift 2 ;;
        -fLsS|-sS|-L|-f|-s|-S) shift ;;
        *) url=$1; shift ;;
    esac
done
case "$url" in
    *.zip)
        sleep 0.02
        printf 'PK\003\004fakezip' > "$out"
        exit 0
        ;;
esac
sleep 0.05
code=200
case "$url" in
    *mod_new*) printf '{"version":"2.0","versionCode":20,"zipUrl":"https:\\/\\/raw.githubusercontent.com\\/test\\/mod_new.zip"}' > "$out" ;;
    *mod_latest*) printf '{"version":"2.0","versionCode":20}' > "$out" ;;
    *mod_missing*) printf '<html>404</html>' > "$out"; code=404 ;;
    *mod_nozip*) printf '{"version":"9.0","versionCode":99}' > "$out" ;;
    *mod_staged*) printf '{"version":"2.0","versionCode":9,"zipUrl":"https://x/staged.zip"}' > "$out" ;;
    *) printf '<html>404</html>' > "$out"; code=404 ;;
esac
[ "$hasw" = 1 ] && printf '%s 0.050000\n' "$code"
exit 0
"""

FAKE_KSUD = r"""#!/bin/sh
[ -n "${KSU_LOG:-}" ] && printf '%s|%s\n' "${KSU_MODULE:-}" "$*" >> "$KSU_LOG"
exit 0
"""

MODS = [
    ("mod_new", "NewMod", "1.0", "10", "https://raw.githubusercontent.com/test/mod_new/update.json"),
    ("mod_latest", "LatestMod", "2.0", "20", "https://example.com/mod_latest/update.json"),
    ("mod_missing", "MissingMod", "1.0", "10", "https://raw.githubusercontent.com/test/mod_missing/update.json"),
    ("mod_nozip", "NoZipMod", "1.0", "10", "https://raw.githubusercontent.com/test/mod_nozip/update.json"),
    ("mod_staged", "StagedMod", "1.0", "5", "https://raw.githubusercontent.com/test/mod_staged/update.json"),
    ("mod_plain", "PlainMod", "1.0", "10", ""),
]


def write(path, data, mode=0o644):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(data)
    os.chmod(path, mode)


def build_env(base, kind, shell_src, rust_bin):
    shutil.rmtree(base, ignore_errors=True)
    mod = os.path.join(base, "mod")
    scripts = os.path.join(mod, "scripts")
    os.makedirs(scripts)
    write(os.path.join(mod, "module.prop"),
          "id=adaptive_module_hub\nname=Module Updater\nversion=beta1001\nversionCode=1001\n"
          "description=bench\n")
    write(os.path.join(mod, "mirrors.conf"),
          "direct|{URL}|3\ngh-proxy|https://gh-proxy.com/{URL}|3\nghfast|https://ghfast.top/{URL}|3\n"
          "moeyy|https://github.moeyy.xyz/{URL}|3\ngitmirror|https://hub.gitmirror.com/{URL}|3\n")
    write(os.path.join(mod, "mirror.mode"), "auto\n")
    write(os.path.join(mod, "options.conf"), "mode=0\n")
    if kind == "shell":
        for name in os.listdir(os.path.join(shell_src, "scripts")):
            if name.endswith(".sh"):
                shutil.copy2(os.path.join(shell_src, "scripts", name), os.path.join(scripts, name))
    else:
        shutil.copy2(rust_bin, os.path.join(scripts, "mu"))
        os.chmod(os.path.join(scripts, "mu"), 0o755)
    for mid, name, ver, code, uj in MODS:
        d = os.path.join(base, "modules", mid)
        os.makedirs(d)
        prop = "id=%s\nname=%s\nversion=%s\nversionCode=%s\n" % (mid, name, ver, code)
        if uj:
            prop += "updateJson=%s\n" % uj
        write(os.path.join(d, "module.prop"), prop)
    write(os.path.join(base, "modules", "mod_staged", "update"), "")
    write(os.path.join(base, "bin", "curl"), FAKE_CURL, 0o755)
    write(os.path.join(base, "bin", "ksud"), FAKE_KSUD, 0o755)
    os.makedirs(os.path.join(base, "tmp"))
    state = ("phase=done\ndone=6\ntotal=6\nupd=2\nerr=2\ninst=0\nfail=0\nstg=1\nts=1700000000\n")
    write(os.path.join(base, "tmp", "state"), state)
    write(os.path.join(base, "tmp", "result"),
          "mod_new\tNewMod\t1.0\t10\t2.0\t20\tdirect\tupdate\n")
    write(os.path.join(base, "tmp", "stream"),
          "mod_new\tNewMod\t1.0\t10\t2.0\t20\tdirect\tupdate\n")
    write(os.path.join(base, "tmp", "job.token"), "123")
    write(os.path.join(base, "tmp", "job.rc"), "0\n")
    write(os.path.join(base, "tmp", "job.out"), "BADGE\t2\nEND\n")
    return mod


def env_for(base, mod):
    env = dict(os.environ)
    env.update({
        "MODULES_DIR": os.path.join(base, "modules"),
        "MU_ROOT": mod,
        "MU_TMP_BASE": os.path.join(base, "tmp", "mu"),
        "MU_STATE": os.path.join(base, "tmp", "state"),
        "MU_RESULT": os.path.join(base, "tmp", "result"),
        "MU_STREAM": os.path.join(base, "tmp", "stream"),
        "MU_LOCK_DIR": os.path.join(base, "tmp", "lock"),
        "MU_JOB_OUT": os.path.join(base, "tmp", "job.out"),
        "MU_JOB_RC": os.path.join(base, "tmp", "job.rc"),
        "MU_JOB_ACTIVE": os.path.join(base, "tmp", "job.active"),
        "MU_JOB_TOKEN": os.path.join(base, "tmp", "job.token"),
        "KSUD": os.path.join(base, "bin", "ksud"),
        "CURL": os.path.join(base, "bin", "curl"),
        "KSU_LOG": os.path.join(base, "ksud.log"),
    })
    for k in ("MU_HUMAN", "MU_SCAN_GUARD", "MU_PREFETCH"):
        env.pop(k, None)
    return env


def cmd_for(kind, mod, name, args):
    if kind == "shell":
        return ["sh", os.path.join(mod, "scripts", name + ".sh")] + args
    return [os.path.join(mod, "scripts", "mu"), name] + args


def run_cmd(kind, mod, base, name, args=None):
    args = args or []
    env = env_for(base, mod)
    if name in ("check", "update"):
        shutil.rmtree(os.path.join(base, "tmp"), ignore_errors=True)
        os.makedirs(os.path.join(base, "tmp"))
        write(os.path.join(base, "tmp", "state"),
              "phase=done\ndone=6\ntotal=6\nupd=2\nerr=2\ninst=0\nfail=0\nstg=1\nts=1700000000\n")
    p = subprocess.run(cmd_for(kind, mod, name, args), env=env,
                       stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    return p.returncode, p.stdout.decode("utf-8", "replace")


def bench(kind, mod, base, name, args, runs, warmup=3):
    for _ in range(warmup):
        run_cmd(kind, mod, base, name, args)
    ts = []
    last = None
    for _ in range(runs):
        t0 = time.perf_counter_ns()
        rc, out = run_cmd(kind, mod, base, name, args)
        t1 = time.perf_counter_ns()
        if rc != 0:
            raise SystemExit("%s %s rc=%s" % (kind, name, rc))
        ts.append((t1 - t0) / 1e6)
        last = out
    ts.sort()
    n = len(ts)
    p95 = ts[min(n - 1, int(round(0.95 * (n - 1))))]
    return {
        "median_ms": round(statistics.median(ts), 2),
        "p95_ms": round(p95, 2),
        "min_ms": round(ts[0], 2),
        "n": n,
        "last_stdout_head": last.splitlines()[:3],
    }


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--shell-src", required=True)
    ap.add_argument("--rust-bin", required=True)
    ap.add_argument("--runs", type=int, default=40)
    ap.add_argument("--e2e-runs", type=int, default=12)
    ap.add_argument("--out", default=os.path.join(HERE, "out", "bench.json"))
    a = ap.parse_args()

    res = {}
    bases = {}
    for kind in ("shell", "rust"):
        base = os.path.join(TMP, kind)
        bases[kind] = (base, build_env(base, kind, a.shell_src, a.rust_bin))

    cases = [
        ("status", [], "runs"),
        ("poll", ["123"], "runs"),
        ("options", ["get"], "runs"),
        ("mirrors", ["get"], "runs"),
        ("check", [], "e2e"),
        ("update", [], "e2e"),
    ]
    for name, args, kind_runs in cases:
        r = a.runs if kind_runs == "runs" else a.e2e_runs
        res[name] = {}
        for kind in ("shell", "rust"):
            base, mod = bases[kind]
            res[name][kind] = bench(kind, mod, base, name, args, r)
        sh, ru = res[name]["shell"], res[name]["rust"]
        res[name]["delta_pct"] = round((ru["median_ms"] - sh["median_ms"]) / sh["median_ms"] * 100, 1)
        print("%-8s shell median=%.2fms p95=%.2fms | rust median=%.2fms p95=%.2fms | delta=%+.1f%%" % (
            name, sh["median_ms"], sh["p95_ms"], ru["median_ms"], ru["p95_ms"], res[name]["delta_pct"]))
    with open(a.out, "w", encoding="utf-8") as f:
        json.dump(res, f, ensure_ascii=False, indent=1)
    print("saved", a.out)


if __name__ == "__main__":
    main()
