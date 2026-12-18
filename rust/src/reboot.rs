//! 更新/安装结束后的重启能力：与 KernelSU 管理器的重启判定保持一致。
//!
//! 判定依据（对应 KernelSU 管理器 `isSoftRebootPreferred()` / `reboot(reason)`）：
//! - 越狱模式（late-load：KernelSU 以 ko 晚加载，内核信息带 `KSU_GET_INFO_FLAG_LATE_LOAD`，
//!   `ksud debug info` 输出 `late_load: true`）→ **软重启**：`ksud soft-reboot`，只重启
//!   Android 用户空间并重新执行模块/属性/挂载阶段，不重启内核，保留 root；
//! - 普通模式（内置/普通 LKM）→ **硬重启**：`/system/bin/svc power reboot`，失败退回
//!   `/system/bin/reboot`（与 KernelSU 管理器相同命令）；
//! - 无法识别（旧版 ksud 没有 `debug info`）→ 保守走软重启，避免在越狱环境硬重启丢 root。

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::ctx::Paths;

/// 解析 `ksud debug info` 输出：Some(true)=越狱/晚加载模式，Some(false)=普通模式。
fn parse_late_load(text: &str) -> Option<bool> {
    let mut late: Option<bool> = None;
    for raw in text.lines() {
        let line = raw.trim();
        if let Some(v) = line.strip_prefix("late_load:") {
            let v = v.trim().to_ascii_lowercase();
            late = Some(matches!(v.as_str(), "true" | "1" | "yes"));
        } else if let Some(v) = line.strip_prefix("runtime_mode:") {
            let v = v.trim().to_ascii_lowercase();
            if v.contains("late") || v.contains("jailbreak") {
                late = Some(true);
            } else if late.is_none() && (v.contains("built") || v.contains("lkm")) {
                late = Some(false);
            }
        }
    }
    late
}

/// 读取内核信息判定是否越狱（late-load）模式；命令不可用或输出异常返回 None。
pub fn detect_late_load(paths: &Paths) -> Option<bool> {
    let out = Command::new(&paths.ksud)
        .arg("debug")
        .arg("info")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    parse_late_load(&String::from_utf8_lossy(&out.stdout))
}

/// 重启方式与是否成功识别越狱模式：(soft|hard, detected)。
pub fn preferred_mode(paths: &Paths) -> (&'static str, bool) {
    match detect_late_load(paths) {
        Some(true) => ("soft", true),
        Some(false) => ("hard", true),
        // 旧版 ksud 无法确认：软重启不丢越狱 root，也不影响模块生效
        None => ("soft", false),
    }
}

/// 当前真实有效的待重启模块数量（`modules_update/<id>/module.prop` 有效且 id 匹配）。
pub fn pending_count(paths: &Paths) -> usize {
    let mut n = 0usize;
    if let Ok(rd) = std::fs::read_dir(&paths.modules_update_dir) {
        for e in rd.flatten() {
            let id = e.file_name().to_string_lossy().into_owned();
            if !id.is_empty() && crate::scan::is_staged(paths, &id) {
                n += 1;
            }
        }
    }
    n
}

fn run_cmd(prog: &str, args: &[&str]) -> bool {
    if prog.starts_with('/') && !Path::new(prog).is_file() {
        return false;
    }
    match Command::new(prog).args(args).stdin(Stdio::null()).status() {
        Ok(s) => s.success(),
        Err(_) => false,
    }
}

/// `mu reboot-info`：输出 `REBOOT=soft|hard`、`DETECTED=1|0`、`PENDING=<n>`（只读）。
pub fn cmd_reboot_info(paths: &Paths) -> i32 {
    let (mode, detected) = preferred_mode(paths);
    println!("REBOOT={}", mode);
    println!("DETECTED={}", if detected { 1 } else { 0 });
    println!("PENDING={}", pending_count(paths));
    0
}

/// `mu reboot [auto|soft|hard]`：执行重启；auto 按 KernelSU 管理器原则选择软/硬重启。
pub fn cmd_reboot(paths: &Paths, arg: &str) -> i32 {
    let req = if arg.is_empty() { "auto" } else { arg };
    let mode = match req {
        "auto" => preferred_mode(paths).0,
        "soft" => "soft",
        "hard" => "hard",
        _ => {
            eprintln!("用法: reboot [auto|soft|hard]");
            return 2;
        }
    };
    println!("REBOOT={}", mode);
    let _ = std::io::stdout().flush();
    if mode == "soft" {
        match Command::new(&paths.ksud)
            .arg("soft-reboot")
            .stdin(Stdio::null())
            .status()
        {
            Ok(s) if s.success() => 0,
            Ok(s) => {
                eprintln!("软重启失败（ksud soft-reboot 退出码 {:?}）", s.code());
                1
            }
            Err(e) => {
                eprintln!("无法执行软重启：{}", e);
                1
            }
        }
    } else {
        if run_cmd("/system/bin/svc", &["power", "reboot"]) || run_cmd("svc", &["power", "reboot"])
        {
            return 0;
        }
        if run_cmd("/system/bin/reboot", &[]) || run_cmd("reboot", &[]) {
            return 0;
        }
        eprintln!("硬重启失败：svc/reboot 均不可用");
        1
    }
}
