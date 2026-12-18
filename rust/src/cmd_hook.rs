//! 其余入口：hook.sh、action.sh、hotinstall.sh、uninstall.sh 与 mu_prop 查询。

use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::cmd_scan::{cmd_check, cmd_update};
use crate::cmd_web::run_hook_ctl;
use crate::ctx::Ctx;
use crate::hookctl;
use crate::mirrors;
use crate::options;
use crate::util::{is_exec, read_text, split_lines, strip_one_cr};

/// 对应 hook.sh urls|trigger|update。
pub fn cmd_hook(ctx: &mut Ctx, args: &[String]) -> i32 {
    let paths = ctx.paths.clone();
    let cmd = args.first().map(String::as_str).unwrap_or("");
    if cmd == "urls" {
        let mut dirs: Vec<(String, std::path::PathBuf)> = Vec::new();
        if let Ok(rd) = fs::read_dir(&paths.modules_dir) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') {
                    continue;
                }
                dirs.push((name, e.path()));
            }
        }
        dirs.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
        for (_, dir) in dirs {
            let f = dir.join("module.prop");
            if !f.is_file() {
                continue;
            }
            let content = read_text(&f);
            for line in split_lines(&content) {
                if let Some(u) = line.strip_prefix("updateJson=") {
                    let u = strip_one_cr(u);
                    if !u.is_empty() {
                        println!("{}", u);
                    }
                }
            }
        }
        return 0;
    }
    ctx.options = options::load(&paths.opt_file, &paths.ksud);
    match cmd {
        "trigger" => match ctx.options.mode {
            1 => {
                ctx.out("MU_HOOK\tPROMPT");
                cmd_check(ctx)
            }
            2 => {
                ctx.out("MU_HOOK\tAUTO");
                cmd_update(ctx)
            }
            _ => {
                ctx.out("MU_HOOK\tSKIP");
                0
            }
        },
        "update" => cmd_update(ctx),
        _ => {
            eprintln!("用法: hook.sh urls|trigger|update");
            1
        }
    }
}

/// 对应 action.sh：管理器模块页「执行」按钮，默认只检测，自动安装模式才直接更新。
pub fn cmd_action(ctx: &mut Ctx) -> i32 {
    let paths = ctx.paths.clone();
    ctx.options = options::load(&paths.opt_file, &paths.ksud);
    ctx.human = true;
    if ctx.options.auto {
        cmd_update(ctx)
    } else {
        cmd_check(ctx)
    }
}

fn hook_ctl_available(ctx: &Ctx) -> bool {
    let scripts = ctx.paths.root.join("scripts");
    scripts.join("hook_ctl.sh").is_file() || scripts.join("mu").is_file()
}

/// 对应 hotinstall.sh：热安装回执，恢复本地缓存并按开关同步小模块 APK。
pub fn cmd_hotinstall(ctx: &mut Ctx) -> i32 {
    let paths = ctx.paths.clone();
    // 从 KernelSU module config 回读选项（等价于原实现调用 options.sh get 并校验 OPT=0|1|2）
    let opt_line = options::get_output_line(&paths.opt_file, &paths.ksud);
    let opt_mode = options::parse_opt_line(&opt_line).unwrap_or_default();
    if options::parse_opt_line(&opt_line).is_some() {
        let _ = fs::write(
            paths.root.join("options.conf"),
            format!("mode={}\n", opt_mode).as_bytes(),
        );
    }
    let ms = mirrors::load(&paths.conf_file, &paths.mode_file, &paths.ksud);
    if !ms.mode.is_empty() {
        let _ = fs::write(
            paths.root.join("mirror.mode"),
            format!("{}\n", ms.mode).as_bytes(),
        );
    }
    if hook_ctl_available(ctx) {
        if opt_mode != 0 {
            run_hook_ctl(ctx, "install");
        } else {
            run_hook_ctl(ctx, "uninstall");
        }
    }
    println!("[Modules Updater] beta1001 已热安装，无需重启。");
    0
}

fn matches_uninstall_target(name: &str) -> bool {
    if let Some(rest) = name.strip_prefix("mu.") {
        if rest
            .as_bytes()
            .first()
            .map(|b| b.is_ascii_digit())
            .unwrap_or(false)
        {
            return true;
        }
    }
    matches!(
        name,
        "modules-updater.state"
            | "modules-updater.result"
            | "modules-updater.stream"
            | "modules-updater.lock"
    ) || name.starts_with("modules-updater.job.")
        || name.starts_with("modules_updater.")
}

/// 对应 uninstall.sh：只清自己的运行残留与偏好，绝不碰其他模块。
pub fn cmd_uninstall(ctx: &mut Ctx) -> i32 {
    let dir = Path::new("/data/local/tmp");
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if !matches_uninstall_target(&name) {
                continue;
            }
            let p = e.path();
            if p.is_dir() {
                let _ = fs::remove_dir_all(&p);
            } else {
                let _ = fs::remove_file(&p);
            }
        }
    }
    // 顺带卸载随开关安装的小模块
    let sh = ctx.paths.root.join("scripts").join("hook_ctl.sh");
    if sh.is_file() {
        let _ = Command::new("sh")
            .arg(&sh)
            .arg("uninstall")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    } else if ctx.paths.root.join("scripts").join("mu").is_file() {
        let _ = hookctl::run(&ctx.paths, "uninstall");
    }
    // 清除 KernelSU module config 里的偏好：重装后回到默认「关闭」
    let ksud = Path::new("/data/adb/ksu/bin/ksud");
    if is_exec(ksud) {
        for key in ["options_mode", "mirror_mode"] {
            let _ = Command::new(ksud)
                .arg("module")
                .arg("config")
                .arg("delete")
                .arg(key)
                .env("KSU_MODULE", "modules_updater")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
    0
}

/// 对应 core.sh 的 mu_prop <file> <key>：取 module.prop 单个字段（无尾随换行）。
pub fn cmd_prop(args: &[String]) -> i32 {
    let file = match args.first() {
        Some(f) => Path::new(f),
        None => return 0,
    };
    let key = args.get(1).map(String::as_str).unwrap_or("");
    let content = read_text(file);
    for line in split_lines(&content) {
        let t = line.trim_start_matches(|c: char| c.is_ascii_whitespace());
        if let Some(rest) = t.strip_prefix(key) {
            let rest = rest.trim_start_matches(|c: char| c.is_ascii_whitespace());
            if let Some(val) = rest.strip_prefix('=') {
                let val = val.trim_start_matches(|c: char| c.is_ascii_whitespace());
                let val: String = val.chars().filter(|&c| c != '\r' && c != '\n').collect();
                use std::io::Write;
                let mut o = std::io::stdout();
                let _ = o.write_all(val.as_bytes());
                let _ = o.flush();
                return 0;
            }
        }
    }
    0
}
