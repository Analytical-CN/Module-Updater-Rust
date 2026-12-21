//! 其余入口：hook.sh、action.sh、hotinstall.sh、uninstall.sh 与 mu_prop 查询。

use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::cmd_scan::{cmd_check, cmd_update};
use crate::cmd_web::run_hook_ctl;
use crate::ctx::{env_opt, env_or, Ctx, Paths};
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
                // 仅检查：自动检测并回写 module.prop 描述，不弹窗、不安装
                ctx.out("MU_HOOK\tCHECK");
                cmd_check(ctx)
            }
            2 => {
                ctx.out("MU_HOOK\tPROMPT");
                cmd_check(ctx)
            }
            3 => {
                ctx.out("MU_HOOK\tAUTO");
                cmd_update(ctx, true)
            }
            _ => {
                ctx.out("MU_HOOK\tSKIP");
                0
            }
        },
        "update" => cmd_update(ctx, true),
        _ => {
            eprintln!("用法: hook.sh urls|trigger|update");
            1
        }
    }
}

/// 对应 action.sh：管理器模块页「执行」按钮，按四段式模式执行：关闭跳过、仅检查/弹窗先检测、自动安装直接更新。
pub fn cmd_action(ctx: &mut Ctx) -> i32 {
    let paths = ctx.paths.clone();
    ctx.options = options::load(&paths.opt_file, &paths.ksud);
    ctx.human = true;
    match ctx.options.mode {
        1 | 2 => cmd_check(ctx),
        3 => cmd_update(ctx, true),
        _ => {
            ctx.human_line("Module Updater：自动更新已关闭，未执行检测。");
            0
        }
    }
}

fn hook_ctl_available(ctx: &Ctx) -> bool {
    let scripts = ctx.paths.root.join("scripts");
    scripts.join("hook_ctl.sh").is_file() || scripts.join("mu").is_file()
}

/// 读取 LSPosed Hook 开关：模块目录文件优先，缺失时回退 KernelSU module config，默认 0。
pub fn lsp_hook_value(paths: &Paths) -> u8 {
    let t = read_text(&paths.lsp_hook_file);
    if let Some(v) = options::parse_switch(t.trim()) {
        return v;
    }
    options::parse_switch(&options::config_get(&paths.ksud, "lsp_hook")).unwrap_or(0)
}

/// `mu lsp-hook get|set <0|1>`：独立控制随包 LSPosed 小模块的安装/卸载。
pub fn cmd_lsp_hook(ctx: &mut Ctx, args: &[String]) -> i32 {
    let paths = ctx.paths.clone();
    match args.first().map(String::as_str) {
        Some("get") => {
            ctx.out(&format!("LSPHOOK={}", lsp_hook_value(&paths)));
            0
        }
        Some("set") => {
            let val = match options::parse_switch(args.get(1).map(String::as_str).unwrap_or("")) {
                Some(v) => v,
                None => {
                    eprintln!("用法: lsp-hook set <0|1>");
                    return 1;
                }
            };
            if hook_ctl_available(ctx) {
                let action = if val == 1 { "install" } else { "uninstall" };
                let rc = run_hook_ctl(ctx, action);
                if rc != 0 {
                    eprintln!(
                        "LSPosed Hook {}失败",
                        if val == 1 { "安装" } else { "卸载" }
                    );
                    return 1;
                }
            }
            if fs::write(&paths.lsp_hook_file, format!("{}\n", val).as_bytes()).is_err() {
                return 1;
            }
            options::config_set(&paths.ksud, "lsp_hook", &val.to_string());
            ctx.out(&format!("LSPHOOK={}", val));
            0
        }
        _ => {
            eprintln!("用法: lsp-hook get | set <0|1>");
            1
        }
    }
}

/// 读取无交互安装开关：模块目录文件优先，缺失时回退 module config，默认 0。
pub fn no_interactive_value(paths: &Paths) -> u8 {
    options::flag_value(&paths.no_interactive_file, &paths.ksud, "no_interactive")
}

/// `mu no-interactive get|set <0|1>`：安装时隐藏 getevent，让音量键脚本走默认分支。
pub fn cmd_no_interactive(ctx: &mut Ctx, args: &[String]) -> i32 {
    let paths = ctx.paths.clone();
    match args.first().map(String::as_str) {
        Some("get") => {
            ctx.out(&format!("NOINTERACTIVE={}", no_interactive_value(&paths)));
            0
        }
        Some("set") => {
            let val = match options::parse_switch(args.get(1).map(String::as_str).unwrap_or("")) {
                Some(v) => v,
                None => {
                    eprintln!("用法: no-interactive set <0|1>");
                    return 1;
                }
            };
            if fs::write(&paths.no_interactive_file, format!("{}\n", val).as_bytes()).is_err() {
                return 1;
            }
            options::config_set(&paths.ksud, "no_interactive", &val.to_string());
            ctx.out(&format!("NOINTERACTIVE={}", val));
            0
        }
        _ => {
            eprintln!("用法: no-interactive get | set <0|1>");
            1
        }
    }
}

const LEGACY_MODULE_IDS: &[&str] = &["module_updater", "modules_updater"];

/// 旧 id 迁移与残留清理（仅正式新 id 根目录执行，宿主测试根目录名不匹配时自动跳过）：
///
/// - 新命名空间缺失的偏好从旧 module config 继承；
/// - 移除同级旧模块目录、旧配置目录与旧 id 的 KernelSU hot_install_trash 备份目录；
/// - 保留新 id 自己的回收站与状态文件。
fn cleanup_legacy_install(paths: &Paths) {
    let cur = paths
        .root
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    if cur != crate::ctx::MODULE_ID {
        return;
    }
    let ksu_root = paths.ksud.parent().and_then(|p| p.parent());
    if let Some(ksu_root) = ksu_root {
        let trash = ksu_root.join("hot_install_trash");
        if let Ok(rd) = fs::read_dir(&trash) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if LEGACY_MODULE_IDS
                    .iter()
                    .any(|id| name.starts_with(&format!("{}.", id)))
                {
                    let _ = fs::remove_dir_all(e.path());
                }
            }
        }
    }
    let mut old_module_dir: Option<std::path::PathBuf> = None;
    let mut old_cfg_dirs: Vec<std::path::PathBuf> = Vec::new();
    if let Some(parent) = paths.root.parent() {
        for old in LEGACY_MODULE_IDS {
            let d = parent.join(old);
            if d != paths.root && d.is_dir() {
                old_module_dir = Some(d);
            }
        }
    }
    if let Some(ksu_root) = ksu_root {
        for old in LEGACY_MODULE_IDS {
            let d = ksu_root.join("module_configs").join(old);
            if d.is_dir() {
                old_cfg_dirs.push(d);
            }
        }
    }
    if old_module_dir.is_none() && old_cfg_dirs.is_empty() {
        return;
    }
    for key in [
        "options_mode",
        "options_schema",
        "mirror_mode",
        "boot_check",
        "lsp_hook",
        "no_interactive",
    ] {
        if !options::config_get(&paths.ksud, key).trim().is_empty() {
            continue;
        }
        for old in LEGACY_MODULE_IDS {
            let v = options::config_get_for(&paths.ksud, old, key);
            let v = v.trim();
            if !v.is_empty() {
                options::config_set(&paths.ksud, key, v);
                break;
            }
        }
    }
    if let Some(d) = old_module_dir {
        let _ = fs::remove_dir_all(&d);
    }
    for d in old_cfg_dirs {
        let _ = fs::remove_dir_all(&d);
    }
}

/// 对应 hotinstall.sh：热安装回执，恢复本地缓存与偏好，并按独立 LSPosed Hook 开关同步小模块 APK。
pub fn cmd_hotinstall(ctx: &mut Ctx) -> i32 {
    let paths = ctx.paths.clone();
    cleanup_legacy_install(&paths);
    // 升级后旧清单缓存可能落后于本模块新版本：清掉缓存与历史中断临时文件，
    // 让仓库列表先显示新兜底版本，刷新/安装时重建缓存
    crate::repo::cleanup_stale_cache(&paths);
    // 是否为旧三段式（无 schema=2 标记）；旧版开启自动更新时曾自动安装 hook APK，
    // 迁移时把独立 LSPosed Hook 开关沿用为开启，避免升级后 Hook 意外失效。
    let file_exists = paths.opt_file.is_file();
    let file_new = options::file_has_schema(&paths.opt_file);
    let cfg_new = options::config_get(&paths.ksud, "options_schema").trim() == "2";
    let was_new = if file_exists { file_new } else { cfg_new };
    let opt = options::load(&paths.opt_file, &paths.ksud);
    let opt_mode = opt.mode;
    let _ = options::save_mode(&paths.opt_file, opt_mode);
    options::config_set(&paths.ksud, "options_mode", &opt_mode.to_string());
    options::config_set(&paths.ksud, "options_schema", "2");

    let ms = mirrors::load(&paths.conf_file, &paths.mode_file, &paths.ksud);
    if !ms.mode.is_empty() {
        let _ = fs::write(
            paths.root.join("mirror.mode"),
            format!("{}\n", ms.mode).as_bytes(),
        );
    }
    // 回读开机检查开关（模块目录被热安装重置）
    if let Some(b) =
        crate::options::parse_boot_check(&crate::options::config_get(&paths.ksud, "boot_check"))
    {
        let _ = fs::write(&paths.boot_check_file, format!("{}\n", b).as_bytes());
    }
    // 回读无交互安装开关（模块目录文件被热安装重置，从 module config 恢复）
    if let Some(v) = options::parse_switch(&options::config_get(&paths.ksud, "no_interactive")) {
        let _ = fs::write(&paths.no_interactive_file, format!("{}\n", v).as_bytes());
    }
    // 恢复支持开发累计计数（热安装替换模块目录后从 module config 回写 support.conf）
    crate::support::restore_file(&paths);
    // 回读/迁移独立 LSPosed Hook 开关
    let lsp_src = options::parse_switch(read_text(&paths.lsp_hook_file).trim())
        .or_else(|| options::parse_switch(&options::config_get(&paths.ksud, "lsp_hook")));
    let lsp_val = match lsp_src {
        Some(v) => v,
        None => {
            if !was_new && opt_mode != 0 {
                1
            } else {
                0
            }
        }
    };
    let _ = fs::write(&paths.lsp_hook_file, format!("{}\n", lsp_val).as_bytes());
    options::config_set(&paths.ksud, "lsp_hook", &lsp_val.to_string());
    if hook_ctl_available(ctx) {
        if lsp_val == 1 {
            let _ = run_hook_ctl(ctx, "install");
        } else {
            let _ = run_hook_ctl(ctx, "uninstall");
        }
    }
    println!("[Module Updater] beta1005 已热安装，无需重启。");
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
        "module-updater.state"
            | "module-updater.result"
            | "module-updater.stream"
            | "module-updater.lock"
    ) || name.starts_with("module-updater.job.")
        || name.starts_with("module_updater.")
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
        for key in [
            "options_mode",
            "options_schema",
            "mirror_mode",
            "boot_check",
            "lsp_hook",
            "no_interactive",
            "support_count",
            "support_pending",
            "support_optout",
        ] {
            let _ = Command::new(ksud)
                .arg("module")
                .arg("config")
                .arg("delete")
                .arg(key)
                .env("KSU_MODULE", crate::ctx::MODULE_ID)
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

/// 读取开机检查开关：模块目录文件优先，缺失时回退 KernelSU module config，默认 0。
pub fn boot_check_value(paths: &Paths) -> u8 {
    let t = crate::util::read_text(&paths.boot_check_file);
    if let Some(v) = crate::options::parse_boot_check(t.trim()) {
        return v;
    }
    crate::options::parse_boot_check(&crate::options::config_get(&paths.ksud, "boot_check"))
        .unwrap_or(0)
}

/// `mu bootcheck get|set <0|1>`：读写开关（文件 + module config）。
pub fn cmd_bootcheck(ctx: &mut Ctx, args: &[String]) -> i32 {
    let paths = ctx.paths.clone();
    match args.first().map(String::as_str) {
        Some("get") => {
            ctx.out(&format!("BOOTCHECK={}", boot_check_value(&paths)));
            0
        }
        Some("set") => {
            let v = args.get(1).cloned().unwrap_or_default();
            if v != "0" && v != "1" {
                eprintln!("用法: bootcheck set <0|1>");
                return 1;
            }
            if fs::write(&paths.boot_check_file, format!("{}\n", v).as_bytes()).is_err() {
                return 1;
            }
            crate::options::config_set(&paths.ksud, "boot_check", &v);
            ctx.out(&format!("BOOTCHECK={}", v));
            0
        }
        _ => {
            eprintln!("用法: bootcheck get | set <0|1>");
            1
        }
    }
}

fn boot_completed() -> bool {
    if let Some(f) = env_opt("MU_BOOTCOMPLETED_FILE") {
        return crate::util::read_text(Path::new(&f)).trim() == "1";
    }
    Command::new("getprop")
        .arg("sys.boot_completed")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "1")
        .unwrap_or(false)
}

fn net_probe(curl: &Path) -> bool {
    let url = env_or(
        "MU_NETCHECK_URL",
        "https://raw.githubusercontent.com/github/gitignore/main/Global/macOS.gitignore",
    );
    Command::new(curl)
        .arg("-4")
        .arg("-fsS")
        .arg("-m")
        .arg("3")
        .arg("-o")
        .arg("/dev/null")
        .arg(&url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// `service.sh` 调用的开机一次性检查：等开机（可跳过）→ 探网（可超时静默）→ 只 check，不自动安装。
pub fn cmd_bootcheck_run(ctx: &mut Ctx) -> i32 {
    let paths = ctx.paths.clone();
    if boot_check_value(&paths) != 1 {
        return 0;
    }
    if env_opt("MU_SKIP_BOOT_WAIT").is_none() {
        let wait = crate::util::parse_digits(&env_or("MU_BOOT_WAIT_SECS", "120"))
            .unwrap_or(120)
            .max(0) as u64;
        let t0 = std::time::Instant::now();
        while !boot_completed() {
            if t0.elapsed().as_secs() >= wait {
                return 0;
            }
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
    }
    let net_wait = crate::util::parse_digits(&env_or("MU_NET_WAIT_SECS", "90"))
        .unwrap_or(90)
        .max(0) as u64;
    let t0 = std::time::Instant::now();
    let mut backoff = 1u64;
    while !net_probe(&paths.curl) {
        if t0.elapsed().as_secs() >= net_wait {
            return 0;
        }
        std::thread::sleep(std::time::Duration::from_secs(backoff));
        backoff = (backoff * 2).min(8);
    }
    ctx.proto = false;
    ctx.human = false;
    let _ = crate::cmd_scan::cmd_check(ctx);
    0
}
