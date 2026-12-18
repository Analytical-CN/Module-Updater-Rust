//! 随三段式开关管理极简 LSPosed 小模块的安装/卸载（对应 hook_ctl.sh）。

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::ctx::{env_or, Paths};
use crate::util::is_exec;

pub const PKG: &str = "cn.analytical.modulesupdater.hook";

fn find_pm() -> Option<PathBuf> {
    let sys = PathBuf::from("/system/bin/pm");
    if is_exec(&sys) {
        return Some(sys);
    }
    if let Ok(path) = std::env::var("PATH") {
        for d in path.split(':') {
            if d.is_empty() {
                continue;
            }
            let p = Path::new(d).join("pm");
            if is_exec(&p) {
                return Some(p);
            }
        }
    }
    None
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
    let src = paths.root.join("hook").join("ModulesUpdaterHook.apk");
    let apk = PathBuf::from(env_or(
        "MU_APK_TMP",
        "/data/local/tmp/ModulesUpdaterHook.apk",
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
