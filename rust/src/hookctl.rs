//! 随独立 LSPosed Hook 开关管理极简小模块的安装/卸载（对应 hook_ctl.sh）。
//! 安装前比对已装 versionCode 与随包版本（module.prop versionCode，发版同步），
//! 一致则跳过 pm install，避免每次热安装/更新都重复安装。

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::ctx::{env_or, Paths};
use crate::util::is_exec;

pub const PKG: &str = "cn.analytical.modulesupdater.hook";

fn find_tool(name: &str) -> Option<PathBuf> {
    let sys = PathBuf::from("/system/bin").join(name);
    if is_exec(&sys) {
        return Some(sys);
    }
    if let Ok(path) = std::env::var("PATH") {
        for d in path.split(':') {
            if d.is_empty() {
                continue;
            }
            let p = Path::new(d).join(name);
            if is_exec(&p) {
                return Some(p);
            }
        }
    }
    None
}

fn find_pm() -> Option<PathBuf> {
    find_tool("pm")
}

/// 已安装小模块的 versionCode（dumpsys package 输出解析）；不可用返回 None。
fn installed_version() -> Option<u64> {
    let dumpsys = find_tool("dumpsys")?;
    let out = Command::new(&dumpsys)
        .arg("package")
        .arg(PKG)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    for line in text.lines() {
        if let Some(pos) = line.find("versionCode=") {
            let digits: String = line[pos + "versionCode=".len()..]
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if !digits.is_empty() {
                return digits.parse::<u64>().ok();
            }
        }
    }
    None
}

/// 随包小模块的版本号：与 module.prop 的 versionCode 同步（发版脚本同时改写两者）。
fn bundled_version(paths: &Paths) -> Option<u64> {
    let p = crate::manifest::parse_prop(&paths.root.join("module.prop"));
    p.version_code.trim().parse::<u64>().ok()
}

fn installed(pm: &Path) -> bool {
    Command::new(pm)
        .arg("path")
        .arg(PKG)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// 执行 install / uninstall / status，返回退出码。
pub fn run(paths: &Paths, action: &str) -> i32 {
    let src = paths.root.join("hook").join("ModuleUpdaterHook.apk");
    let apk = PathBuf::from(env_or(
        "MU_APK_TMP",
        "/data/local/tmp/ModuleUpdaterHook.apk",
    ));
    let pm = find_pm();
    match action {
        "install" => {
            if !src.is_file() {
                return 0;
            }
            let pm = match pm {
                Some(p) => p,
                None => return 0,
            };
            // 已安装且 versionCode 一致：无需重复安装（热安装/更新不反复触发）
            if installed(&pm) {
                if let (Some(iv), Some(bv)) = (installed_version(), bundled_version(paths)) {
                    if iv == bv {
                        return 0;
                    }
                }
            }
            if fs::copy(&src, &apk).is_err() {
                return 1;
            }
            let _ = fs::set_permissions(&apk, fs::Permissions::from_mode(0o644));
            let out = Command::new(&pm)
                .arg("install")
                .arg("-r")
                .arg(&apk)
                .stdin(Stdio::null())
                .output();
            let _ = fs::remove_file(&apk);
            let (rc, text) = match out {
                Ok(o) => (
                    o.status.success(),
                    format!(
                        "{}{}",
                        String::from_utf8_lossy(&o.stdout),
                        String::from_utf8_lossy(&o.stderr)
                    ),
                ),
                Err(_) => (false, String::new()),
            };
            if !rc {
                return 1;
            }
            if text.contains("Success") {
                0
            } else {
                1
            }
        }
        "uninstall" => {
            let pm = match pm {
                Some(p) => p,
                None => return 0,
            };
            if installed(&pm) {
                let ok = Command::new(&pm)
                    .arg("uninstall")
                    .arg(PKG)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .map(|s| s.success())
                    .unwrap_or(false);
                if !ok {
                    return 1;
                }
            }
            0
        }
        "status" => {
            let ins = match pm {
                Some(ref p) => installed(p),
                None => false,
            };
            if ins {
                println!("HOOK=installed");
            } else {
                println!("HOOK=absent");
            }
            0
        }
        _ => {
            eprintln!("用法: hook_ctl.sh install|uninstall|status");
            1
        }
    }
}
