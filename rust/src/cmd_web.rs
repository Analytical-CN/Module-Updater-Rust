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
}

fn job_paths() -> JobPaths {
    JobPaths {
        out: env_path("MU_JOB_OUT", "/data/local/tmp/modules-updater.job.out"),
        rc: env_path("MU_JOB_RC", "/data/local/tmp/modules-updater.job.rc"),
        active: env_path(
            "MU_JOB_ACTIVE",
            "/data/local/tmp/modules-updater.job.active",
        ),
        token: env_path("MU_JOB_TOKEN", "/data/local/tmp/modules-updater.job.token"),
        stream: env_path("MU_STREAM", "/data/local/tmp/modules-updater.stream"),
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

/// 对应 poll.sh [token]：整段输出一次性写出（减少 WebView 轮询路径上的系统调用）。
pub fn cmd_poll(args: &[String]) -> i32 {
    let jp = job_paths();
    let state = env_path("MU_STATE", "/data/local/tmp/modules-updater.state");
    let want = args.first().cloned().unwrap_or_default();
    let mut out = String::new();

    if state.is_file() {
        emit_file_lines(&mut out, &state);
    }
    out.push_str("STREAM\n");
    if jp.stream.is_file() {
        emit_file_lines(&mut out, &jp.stream);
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
    if paths.state_file.is_file() {
        emit_file_out(&mut out, &paths.state_file);
    } else {
        out.push_str("phase=done\ndone=0\ntotal=0\nupd=0\nerr=0\ninst=0\nfail=0\nstg=0\nts=0\n");
    }
    out.push_str("MODS\n");
    if paths.result_file.is_file() {
        emit_file_out(&mut out, &paths.result_file);
    }
    write_stdout(&out);
    0
}

/// 对应 spawn.sh check|update <token>：后台拉起任务并立即返回。
pub fn cmd_spawn(args: &[String]) -> i32 {
    let jp = job_paths();
    let kind = args.first().map(String::as_str).unwrap_or("");
    let mut token = args.get(1).cloned().unwrap_or_else(|| "0".to_string());
    if token.is_empty() || !token.bytes().all(|b| b.is_ascii_digit()) {
        token = "0".to_string();
    }
    if kind != "check" && kind != "update" {
        eprintln!("用法: spawn.sh check|update <token>");
        return 2;
    }
    let _ = fs::remove_file(&jp.out);
    let _ = fs::remove_file(&jp.rc);
    let _ = fs::remove_file(&jp.active);
    let _ = fs::remove_file(&jp.token);
    // 同步清空上一次的流式结果，避免新任务启动瞬间 WebUI 闪出旧列表
    let _ = fs::write(&jp.stream, b"");
    let _ = fs::write(&jp.active, b"");
    let _ = fs::write(&jp.token, token.as_bytes());

    // 子任务脱离父进程组，ksu.exec 立即收到结束标记返回
    let exe = match std::env::current_exe() {
        Ok(e) => e,
        Err(_) => return 1,
    };
    let mut cmd = Command::new(exe);
    cmd.arg("__job")
        .arg(kind)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    use std::os::unix::process::CommandExt;
    cmd.process_group(0);
    let _ = cmd.spawn();
    println!("SPAWNED");
    0
}

/// 内部命令 `__job <kind>`：把任务输出直接写入 JOB_OUT（进程内执行，不再二次 exec），
/// 结束后写入 JOB_RC 并清理 JOB_ACTIVE。
pub fn cmd_job(args: &[String]) -> i32 {
    let jp = job_paths();
    let kind = args.first().map(String::as_str).unwrap_or("");
    if kind != "check" && kind != "update" {
        return 2;
    }
    let mut ctx = Ctx::new();
    if let Ok(f) = File::create(&jp.out) {
        ctx.set_output_file(f);
    }
    let rc = if kind == "check" {
        crate::cmd_scan::cmd_check(&mut ctx)
    } else {
        crate::cmd_scan::cmd_update(&mut ctx)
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
            if !mirrors::valid_mode(&m) {
                eprintln!("不支持的镜像模式");
                return 1;
            }
            if fs::write(&paths.mode_file, format!("{}\n", m).as_bytes()).is_err() {
                return 1;
            }
            options::config_set(&paths.ksud, "mirror_mode", &m);
            0
        }
        _ => {
            eprintln!("用法: mirrors.sh get | set <auto|direct|镜像名>");
            1
        }
    }
}
