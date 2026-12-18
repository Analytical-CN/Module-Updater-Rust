//! WebUI / 管理器交互命令：status、poll、spawn（及内部 __job）、options、mirrors。

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::ctx::{env_or, Ctx};
use crate::hookctl;
use crate::mirrors;
use crate::options;
use crate::util::{first_line, read_text, split_lines};

fn env_path(key: &str, def: &str) -> PathBuf {
    PathBuf::from(env_or(key, def))
}

struct JobPaths {
    out: PathBuf,
    rc: PathBuf,
    active: PathBuf,
    token: PathBuf,
    stream: PathBuf,
    zips: PathBuf,
    zipstate: PathBuf,
    inststate: PathBuf,
}

fn job_paths() -> JobPaths {
    JobPaths {
        out: env_path("MU_JOB_OUT", "/data/local/tmp/module-updater.job.out"),
        rc: env_path("MU_JOB_RC", "/data/local/tmp/module-updater.job.rc"),
        active: env_path("MU_JOB_ACTIVE", "/data/local/tmp/module-updater.job.active"),
        token: env_path("MU_JOB_TOKEN", "/data/local/tmp/module-updater.job.token"),
        stream: env_path("MU_STREAM", "/data/local/tmp/module-updater.stream"),
        zips: env_path("MU_ZIPS", "/data/local/tmp/module-updater.zips"),
        zipstate: env_path("MU_ZIPSTATE", "/data/local/tmp/module-updater.zipstate"),
        inststate: env_path("MU_INSTSTATE", "/data/local/tmp/module-updater.inststate"),
    }
}

fn emit_file_lines(out: &mut String, path: &Path) {
    let content = read_text(path);
    for l in split_lines(&content) {
        out.push_str(l);
        out.push('\n');
    }
}

fn emit_file_out(out: &mut String, path: &Path) {
    emit_file_lines(out, path);
}

fn write_stdout(buf: &str) {
    use std::io::Write;
    let mut o = std::io::stdout().lock();
    let _ = o.write_all(buf.as_bytes());
    let _ = o.flush();
}

/// 对应 poll.sh [token] [zips_offset]：输出一次快照；ZIPS 段只发 offset 之后的新增行。
pub fn cmd_poll(args: &[String]) -> i32 {
    let jp = job_paths();
    let state = env_path("MU_STATE", "/data/local/tmp/module-updater.state");
    let want = args.first().cloned().unwrap_or_default();
    let zoff: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(0);
    let mut out = String::new();

    if state.is_file() {
        emit_file_lines(&mut out, &state);
    }
    out.push_str("STREAM\n");
    if jp.stream.is_file() {
        emit_file_lines(&mut out, &jp.stream);
    }
    if jp.zips.is_file() {
        out.push_str("ZIPS\n");
        let content = read_text(&jp.zips);
        for l in split_lines(&content).into_iter().skip(zoff) {
            out.push_str(l);
            out.push('\n');
        }
    }
    if jp.zipstate.is_file() {
        out.push_str("ZIPSTATE\n");
        emit_file_lines(&mut out, &jp.zipstate);
    }
    if jp.inststate.is_file() {
        out.push_str("INSTSTATE\n");
        emit_file_lines(&mut out, &jp.inststate);
    }
    if !want.is_empty() && jp.token.is_file() {
        let tok = first_line(&jp.token);
        if tok == want {
            if jp.rc.is_file() {
                let rc = first_line(&jp.rc);
                let rc_val = if rc.is_empty() { "1".to_string() } else { rc };
                out.push_str(&format!("JOB done {}\n", rc_val));
                out.push_str("OUT\n");
                if jp.out.is_file() {
                    emit_file_lines(&mut out, &jp.out);
                }
                write_stdout(&out);
                return 0;
            } else if jp.active.is_file() {
                out.push_str("JOB running\n");
                write_stdout(&out);
                return 0;
            }
        }
    }
    out.push_str("JOB none\n");
    write_stdout(&out);
    0
}

/// 对应 status.sh。
pub fn cmd_status(ctx: &mut Ctx) -> i32 {
    let paths = ctx.paths.clone();
    ctx.mirrors = mirrors::load(&paths.conf_file, &paths.mode_file, &paths.ksud);
    ctx.options = options::load(&paths.opt_file, &paths.ksud);
    let mut out = String::new();
    out.push_str(&format!("MODE={}\n", ctx.mirrors.mode));
    out.push_str(&format!("OPT={}\n", ctx.options.mode));
    out.push_str(&format!(
        "BOOTCHECK={}\n",
        crate::cmd_hook::boot_check_value(&paths)
    ));
    if paths.state_file.is_file() {
        emit_file_out(&mut out, &paths.state_file);
    } else {
        out.push_str("phase=done\ndone=0\ntotal=0\nupd=0\nerr=0\ninst=0\nfail=0\nstg=0\nts=0\n");
    }
    out.push_str("MIRRORS\n");
    for ent in &ctx.mirrors.entries {
        let (n, t, to) = mirrors::parse_entry(ent);
        out.push_str(&format!("{}\t{}\t{}\n", n, t, to));
    }
    out.push_str("MODS\n");
    if paths.result_file.is_file() {
        emit_file_out(&mut out, &paths.result_file);
    }
    if paths.changelog_file.is_file() {
        out.push_str("CHANGELOG\n");
        emit_file_out(&mut out, &paths.changelog_file);
    }
    write_stdout(&out);
    0
}

/// 对应 spawn.sh：后台拉起任务并立即返回。
/// 用法：`spawn check|update <token>` / `spawn scan-zips <tiers> <token>` /
/// `spawn install-zips <csv> <token>` / `spawn repo-install <id> <token>`。
pub fn cmd_spawn(args: &[String]) -> i32 {
    let jp = job_paths();
    let kind = args.first().map(String::as_str).unwrap_or("");
    const KINDS: &[&str] = &[
        "check",
        "update",
        "scan-zips",
        "install-zips",
        "repo-install",
    ];
    if !KINDS.contains(&kind) {
        eprintln!("用法: spawn check|update|scan-zips|install-zips|repo-install ... <token>");
        return 2;
    }
    let need = if kind == "check" || kind == "update" {
        1
    } else {
        2
    };
    if args.len() != need + 1 {
        eprintln!("参数数量错误");
        return 2;
    }
    let mut token = args.last().cloned().unwrap_or_default();
    if token.is_empty() || !token.bytes().all(|b| b.is_ascii_digit()) {
        token = "0".to_string();
    }
    let param = if need == 2 {
        args.get(1).cloned()
    } else {
        None
    };
    let _ = fs::remove_file(&jp.out);
    let _ = fs::remove_file(&jp.rc);
    let _ = fs::remove_file(&jp.active);
    let _ = fs::remove_file(&jp.token);
    let _ = fs::write(&jp.stream, b"");
    let _ = fs::write(&jp.active, b"");
    let _ = fs::write(&jp.token, token.as_bytes());
    // 新任务若涉及扫描/安装，清掉旧进度状态避免误显
    let _ = fs::remove_file(&jp.inststate);

    let exe = match std::env::current_exe() {
        Ok(e) => e,
        Err(_) => return 1,
    };
    let mut cmd = Command::new(exe);
    cmd.arg("__job").arg(kind);
    if let Some(p) = param {
        cmd.arg(p);
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    use std::os::unix::process::CommandExt;
    cmd.process_group(0);
    let _ = cmd.spawn();
    println!("SPAWNED");
    0
}

/// 内部命令 `__job <kind> [param]`：输出写入 JOB_OUT，结束后写 JOB_RC 并清 JOB_ACTIVE。
pub fn cmd_job(args: &[String]) -> i32 {
    let jp = job_paths();
    let kind = args.first().map(String::as_str).unwrap_or("");
    let param = args.get(1).cloned().unwrap_or_default();
    let paths = crate::ctx::Paths::detect();
    let mut ctx = Ctx::new();
    if let Ok(f) = File::create(&jp.out) {
        ctx.set_output_file(f);
    }
    let rc = match kind {
        "check" => crate::cmd_scan::cmd_check(&mut ctx),
        "update" => crate::cmd_scan::cmd_update(&mut ctx),
        "scan-zips" => crate::scan_zips::cmd_scan_zips(&paths, &param),
        "install-zips" => crate::scan_zips::cmd_install_zips(&paths, &param),
        "repo-install" => crate::repo::cmd_repo_install(&paths, &param),
        _ => 2,
    };
    ctx.finish_output();
    let _ = fs::write(&jp.rc, format!("{}\n", rc).as_bytes());
    let _ = fs::remove_file(&jp.active);
    0
}

fn hook_ctl_available(ctx: &Ctx) -> bool {
    let scripts = ctx.paths.root.join("scripts");
    scripts.join("hook_ctl.sh").is_file() || scripts.join("mu").is_file()
}

/// 触发小模块安装/卸载：优先沿用原 hook_ctl.sh（兼容垫片），否则直接调用内置实现。
pub fn run_hook_ctl(ctx: &Ctx, action: &str) {
    let scripts = ctx.paths.root.join("scripts");
    let sh = scripts.join("hook_ctl.sh");
    if sh.is_file() {
        let _ = Command::new("sh")
            .arg(&sh)
            .arg(action)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    } else {
        let _ = hookctl::run(&ctx.paths, action);
    }
}

/// 对应 options.sh get|set。
pub fn cmd_options(ctx: &mut Ctx, args: &[String]) -> i32 {
    let paths = ctx.paths.clone();
    match args.first().map(String::as_str) {
        Some("get") => {
            ctx.options = options::load(&paths.opt_file, &paths.ksud);
            ctx.out(&format!("OPT={}", ctx.options.mode));
            0
        }
        Some("set") => {
            let m = args.get(1).cloned().unwrap_or_default();
            let mode = match options::parse_mode(&m) {
                Some(v) => v,
                None => {
                    eprintln!("参数错误：mode 只能是 0（关闭）、1（弹窗询问）或 2（自动安装）");
                    return 1;
                }
            };
            ctx.options = options::load(&paths.opt_file, &paths.ksud);
            let old = ctx.options.mode;
            if !options::save_mode(&paths.opt_file, mode) {
                return 1;
            }
            options::config_set(&paths.ksud, "options_mode", &m);
            // 事件触发小模块随开关安装/卸载：关闭↔任一自动更新时切换
            if old != mode && hook_ctl_available(ctx) {
                if mode == 0 {
                    run_hook_ctl(ctx, "uninstall");
                } else if old == 0 {
                    run_hook_ctl(ctx, "install");
                }
            }
            ctx.out(&format!("OPT={}", m));
            0
        }
        _ => {
            eprintln!("用法: options.sh get | set <0|1|2>");
            1
        }
    }
}

/// 对应 mirrors.sh get|set。
fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut buf: u32 = 0;
    let mut n = 0;
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\n' | b'\r' => continue,
            _ => return None,
        };
        buf = (buf << 6) | v as u32;
        n += 1;
        if n == 4 {
            out.push((buf >> 16) as u8);
            out.push((buf >> 8) as u8);
            out.push(buf as u8);
            buf = 0;
            n = 0;
        }
    }
    if n == 2 {
        out.push((buf >> 4) as u8);
    } else if n == 3 {
        out.push((buf >> 10) as u8);
        out.push((buf >> 2) as u8);
    } else if n != 0 {
        return None;
    }
    Some(out)
}

pub fn cmd_mirrors(ctx: &mut Ctx, args: &[String]) -> i32 {
    let paths = ctx.paths.clone();
    match args.first().map(String::as_str) {
        Some("get") => {
            ctx.mirrors = mirrors::load(&paths.conf_file, &paths.mode_file, &paths.ksud);
            ctx.out(&ctx.mirrors.mode.clone());
            0
        }
        Some("set") => {
            let m = args.get(1).cloned().unwrap_or_default();
            let conf_names: Vec<String> = {
                let txt = crate::util::read_text(&paths.conf_file);
                let mut v: Vec<String> = crate::util::split_lines(&txt)
                    .into_iter()
                    .filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
                    .filter_map(|l| l.split('|').next().map(|x| x.to_string()))
                    .filter(|x| !x.is_empty())
                    .collect();
                if v.is_empty() {
                    v = mirrors::DEFAULT_MIRRORS
                        .split_whitespace()
                        .filter_map(|l| l.split('|').next().map(|x| x.to_string()))
                        .collect();
                }
                v
            };
            if m != "auto" && !conf_names.contains(&m) {
                eprintln!("不支持的镜像模式");
                return 1;
            }
            if fs::write(&paths.mode_file, format!("{}\n", m).as_bytes()).is_err() {
                return 1;
            }
            options::config_set(&paths.ksud, "mirror_mode", &m);
            0
        }
        Some("test") => {
            ctx.mirrors = mirrors::load(&paths.conf_file, &paths.mode_file, &paths.ksud);
            let lines = mirrors::test_entries(&paths.curl, &ctx.mirrors.entries);
            for l in lines {
                ctx.out(&l);
            }
            0
        }
        Some("set-conf") => {
            let b = args.get(1).cloned().unwrap_or_default();
            let raw = match b64_decode(&b) {
                Some(v) => v,
                None => {
                    eprintln!("配置编码非法");
                    return 1;
                }
            };
            let text = match String::from_utf8(raw) {
                Ok(t) => t,
                Err(_) => {
                    eprintln!("配置不是有效 UTF-8");
                    return 1;
                }
            };
            match mirrors::set_conf(&paths.conf_file, &text) {
                Ok(()) => 0,
                Err(e) => {
                    eprintln!("{}", e);
                    1
                }
            }
        }
        Some("reset-conf") => match mirrors::reset_conf(&paths.conf_file) {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("{}", e);
                1
            }
        },
        _ => {
            eprintln!("用法: mirrors.sh get | set <模式> | test | set-conf <base64> | reset-conf");
            1
        }
    }
}
