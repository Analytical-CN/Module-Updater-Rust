//! WebUI / 管理器交互命令：status、poll、spawn（及内部 __job）、options、mirrors。

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::ctx::{env_or, Ctx, Paths};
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
/// 输出任务日志的有界视图：保留全部控制行（ZIPINSTALL/DONE/INSTALL/DL/MOD/SCAN 等），
/// 安装日志只保留最后 `tail_bytes` 字节，避免大日志（如 ancli 容器安装）超出 ksu.exec 传输上限。
fn emit_out_bounded(out: &mut String, path: &std::path::Path, tail_bytes: usize) {
    let content = read_text(path);
    let mut nonlog: Vec<String> = Vec::new();
    let mut logs: Vec<&str> = Vec::new();
    for l in split_lines(&content) {
        if crate::protocol::is_log_line(l) {
            logs.push(l);
        } else {
            nonlog.push(l.to_string());
        }
    }
    for l in &nonlog {
        out.push_str(l);
        out.push('\n');
    }
    let mut chosen: Vec<&str> = Vec::new();
    let mut bytes = 0usize;
    for l in logs.iter().rev() {
        let add = l.len() + 1;
        if bytes + add > tail_bytes && !chosen.is_empty() {
            break;
        }
        bytes += add;
        chosen.push(l);
    }
    for l in chosen.iter().rev() {
        out.push_str(l);
        out.push('\n');
    }
}

pub fn cmd_poll(args: &[String]) -> i32 {
    let jp = job_paths();
    let state = env_path("MU_STATE", "/data/local/tmp/module-updater.state");
    let want = args.first().cloned().unwrap_or_default();
    // 只有显式传 offset（第二个参数）才输出 ZIPS 段：避免仓库安装/普通任务轮询
    // 反复回传整份扫描清单（可达数十 KB，可能触发 ksu.exec 输出截断）。
    let zoff_opt: Option<usize> = args.get(1).and_then(|s| s.parse().ok());
    let mut out = String::new();

    if state.is_file() {
        emit_file_lines(&mut out, &state);
    }
    out.push_str("STREAM\n");
    if jp.stream.is_file() {
        emit_file_lines(&mut out, &jp.stream);
    }
    if let Some(zoff) = zoff_opt {
        if jp.zips.is_file() {
            out.push_str("ZIPS\n");
            let content = read_text(&jp.zips);
            for l in split_lines(&content).into_iter().skip(zoff) {
                out.push_str(l);
                out.push('\n');
            }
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
                out.push_str(&format!("{} done {}\n", crate::protocol::T_JOB, rc_val));
                out.push_str("OUT\n");
                if jp.out.is_file() {
                    emit_out_bounded(&mut out, &jp.out, 16 * 1024);
                }
                write_stdout(&out);
                return 0;
            } else if jp.active.is_file() {
                out.push_str(&format!("{} running\n", crate::protocol::T_JOB));
                // 运行中回传已产生的任务输出（边安装边读取日志；超时/交互提示可实时显示）
                out.push_str("OUT\n");
                if jp.out.is_file() {
                    emit_out_bounded(&mut out, &jp.out, 16 * 1024);
                }
                write_stdout(&out);
                return 0;
            }
        }
    }
    out.push_str(&format!("{} none\n", crate::protocol::T_JOB));
    write_stdout(&out);
    0
}

/// 当前真实有效的待重启模块 id 集合（以 modules_update/<id>/module.prop 为准）。
fn live_staged_ids(paths: &Paths) -> std::collections::HashSet<String> {
    let mut s = std::collections::HashSet::new();
    if let Ok(rd) = fs::read_dir(&paths.modules_update_dir) {
        for e in rd.flatten() {
            let id = e.file_name().to_string_lossy().into_owned();
            if !id.is_empty() && crate::scan::is_staged(paths, &id) {
                s.insert(id);
            }
        }
    }
    s
}

/// 清理已失效的“待重启”缓存（用户手动删掉 modules_update 内容后）：
/// - done 状态文件里的 stg= 改为实时值
/// - result 缓存里失效的 staged 行改为 latest，并用当前安装的 module.prop 版本刷新本地版本列
fn reconcile_staged_cache(
    paths: &Paths,
    live: &std::collections::HashSet<String>,
) -> (String, Option<String>) {
    let live_n = live.len() as i64;
    let state_out = if paths.state_file.is_file() {
        let content = read_text(&paths.state_file);
        if content.contains(crate::protocol::PHASE_DONE) {
            let mut changed = false;
            let mut new_content = String::new();
            for l in split_lines(&content) {
                if let Some(v) = l.strip_prefix("stg=") {
                    if let Ok(old) = v.trim().parse::<i64>() {
                        if old != live_n {
                            new_content.push_str(&format!("stg={}\n", live_n));
                            changed = true;
                            continue;
                        }
                    }
                }
                new_content.push_str(l);
                new_content.push('\n');
            }
            if changed {
                let _ = fs::write(&paths.state_file, new_content.as_bytes());
            }
            new_content
        } else {
            let mut raw = String::new();
            for l in split_lines(&content) {
                raw.push_str(l);
                raw.push('\n');
            }
            raw
        }
    } else {
        format!(
            "{}\ndone=0\ntotal=0\nupd=0\nerr=0\ninst=0\nfail=0\nstg={}\nts=0\n",
            crate::protocol::PHASE_DONE,
            if paths.modules_update_dir.is_dir() {
                live_n
            } else {
                0
            }
        )
    };

    let result_out = if paths.result_file.is_file() {
        let content = read_text(&paths.result_file);
        let mut changed = false;
        let mut new_content = String::new();
        for l in split_lines(&content) {
            let mut f: Vec<String> = l.split('\t').map(|x| x.to_string()).collect();
            if f.len() >= 8 && f[7] == "staged" {
                let id = f[0].clone();
                // 已安装版本以 modules/<id>/module.prop 为准
                let inst =
                    crate::manifest::parse_prop(&paths.modules_dir.join(&id).join("module.prop"));
                if !inst.version.is_empty() && (f[2] != inst.version || f[3] != inst.version_code) {
                    f[2] = inst.version.clone();
                    f[3] = inst.version_code.clone();
                    changed = true;
                }
                if !live.contains(&id) {
                    // 暂存内容已手动删除：降为 latest
                    f[7] = "latest".to_string();
                    changed = true;
                } else if let Some(sp) = crate::scan::staged_prop(paths, &id) {
                    // 待重启版本以暂存清单为准，不能沿用远端清单里的旧版本
                    if !sp.version.is_empty() && (f[4] != sp.version || f[5] != sp.version_code) {
                        f[4] = sp.version.clone();
                        f[5] = sp.version_code.clone();
                        changed = true;
                    }
                }
            }
            new_content.push_str(&f.join("\t"));
            new_content.push('\n');
        }
        if changed {
            let tmp = format!("{}.{}", paths.result_file.display(), std::process::id());
            if fs::write(&tmp, new_content.as_bytes()).is_ok() {
                let _ = fs::rename(&tmp, &paths.result_file);
            }
        }
        Some(new_content)
    } else {
        None
    };
    (state_out, result_out)
}

/// 对应 status.sh。
pub fn cmd_status(ctx: &mut Ctx) -> i32 {
    let paths = ctx.paths.clone();
    ctx.mirrors = mirrors::load(&paths.conf_file, &paths.mode_file, &paths.ksud);
    ctx.options = options::load(&paths.opt_file, &paths.ksud);
    let live = live_staged_ids(&paths);
    let (state_text, result_text) = reconcile_staged_cache(&paths, &live);
    let mut out = String::new();
    out.push_str(&format!("MODE={}\n", ctx.mirrors.mode));
    out.push_str(&format!("OPT={}\n", ctx.options.mode));
    out.push_str(&format!(
        "BOOTCHECK={}\n",
        crate::cmd_hook::boot_check_value(&paths)
    ));
    out.push_str(&format!(
        "LSPHOOK={}\n",
        crate::cmd_hook::lsp_hook_value(&paths)
    ));
    out.push_str(&format!(
        "NOINTERACTIVE={}\n",
        crate::cmd_hook::no_interactive_value(&paths)
    ));
    out.push_str(&crate::support::status_lines(&paths));
    out.push_str(&state_text);
    out.push_str("MIRRORS\n");
    for ent in &mirrors::all_entries(&paths.conf_file) {
        let (n, t, to) = mirrors::parse_entry(ent);
        out.push_str(&format!("{}\t{}\t{}\n", n, t, to));
    }
    out.push_str("SELF\n");
    if let Some(rt) = &result_text {
        for l in split_lines(rt) {
            let r = crate::scan::Row::from_line(l);
            if r.id == crate::ctx::MODULE_ID {
                out.push_str(&r.line8());
                out.push('\n');
            }
        }
    }
    out.push_str("MODS\n");
    if let Some(rt) = &result_text {
        for l in split_lines(rt) {
            let r = crate::scan::Row::from_line(l);
            if r.id != crate::ctx::MODULE_ID {
                out.push_str(&r.line8());
                out.push('\n');
            }
        }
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
/// `spawn install-zips <csv> <token>` / `spawn repo-install <id> <token>` /
/// `spawn mirrors-test <token>` / `spawn move-zips <csv> <token>` / `spawn delete-zips <csv> <token>`。
pub fn cmd_spawn(args: &[String]) -> i32 {
    let jp = job_paths();
    let kind = args.first().map(String::as_str).unwrap_or("");
    const KINDS: &[&str] = &[
        "check",
        "update",
        "scan-zips",
        "install-zips",
        "repo-install",
        "mirrors-test",
        "move-zips",
        "delete-zips",
    ];
    if !KINDS.contains(&kind) {
        eprintln!(
            "用法: spawn check|update|scan-zips|install-zips|repo-install|mirrors-test|move-zips|delete-zips ... <token>"
        );
        return 2;
    }
    let need = if kind == "check" || kind == "mirrors-test" {
        1
    } else {
        2
    };
    // update 额外支持：spawn update [silent|manual] [reuse] <token>（默认 silent）
    let update_ok = if kind == "update" {
        let mut mode_seen = false;
        let mut reuse_seen = false;
        let mut ok = args.len() >= 2 && args.len() <= 4;
        if ok {
            for a in &args[1..args.len() - 1] {
                match a.as_str() {
                    "silent" | "manual" if !mode_seen => mode_seen = true,
                    "reuse" if !reuse_seen => reuse_seen = true,
                    _ => ok = false,
                }
            }
        }
        ok
    } else {
        args.len() == need + 1
    };
    if !update_ok {
        eprintln!("参数数量错误");
        return 2;
    }
    let mut token = args.last().cloned().unwrap_or_default();
    if token.is_empty() || !token.bytes().all(|b| b.is_ascii_digit()) {
        token = "0".to_string();
    }
    let param = if kind == "update" {
        let mut mode = "silent".to_string();
        let mut reuse = false;
        for a in &args[1..args.len() - 1] {
            if a == "reuse" {
                reuse = true;
            } else {
                mode = a.clone();
            }
        }
        if reuse {
            Some(format!("{},reuse", mode))
        } else {
            Some(mode)
        }
    } else if need == 2 {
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
    if kind == "scan-zips" {
        // 先清空旧 manifest/进度，避免子进程尚未启动时首轮 poll 读到上一次扫描结果与旧 offset 错位
        let _ = fs::write(&jp.zips, b"");
        let _ = fs::remove_file(&jp.zipstate);
    }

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
    if let Err(e) = cmd.spawn() {
        let _ = fs::remove_file(&jp.active);
        let _ = fs::remove_file(&jp.token);
        eprintln!("无法启动后台任务: {}", e);
        return 1;
    }
    println!("{}", crate::protocol::T_SPAWNED);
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
        "update" => {
            let mut parts = param.split(',');
            let mode = parts.next().unwrap_or("silent");
            let reuse = parts.next() == Some("reuse");
            let silent = mode != "manual";
            crate::cmd_scan::cmd_update_with(&mut ctx, silent, reuse)
        }
        "scan-zips" => crate::scan_zips::cmd_scan_zips(&paths, &param),
        "install-zips" => crate::zip_actions::cmd_install_zips(&paths, &param, &mut ctx),
        "repo-install" => crate::repo::cmd_repo_install(&paths, &param, &mut ctx),
        "move-zips" => crate::zip_actions::cmd_move_zips(&paths, &param, &mut ctx),
        "delete-zips" => crate::zip_actions::cmd_delete_zips(&paths, &param, &mut ctx),
        "mirrors-test" => run_mirrors_test(&mut ctx),
        _ => 2,
    };
    ctx.finish_output();
    let _ = fs::write(&jp.rc, format!("{}\n", rc).as_bytes());
    let _ = fs::remove_file(&jp.active);
    0
}

/// 触发小模块安装/卸载：优先沿用原 hook_ctl.sh（兼容垫片），否则直接调用内置实现。
pub fn run_hook_ctl(ctx: &Ctx, action: &str) -> i32 {
    let scripts = ctx.paths.root.join("scripts");
    let sh = scripts.join("hook_ctl.sh");
    if sh.is_file() {
        Command::new("sh")
            .arg(&sh)
            .arg(action)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.code().unwrap_or(1))
            .unwrap_or(1)
    } else {
        hookctl::run(&ctx.paths, action)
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
                    eprintln!("参数错误：mode 只能是 0（关闭）、1（仅检查）、2（弹窗询问）或 3（自动安装）");
                    return 1;
                }
            };
            if !options::save_mode(&paths.opt_file, mode) {
                return 1;
            }
            let ms = mode.to_string();
            options::config_set(&paths.ksud, "options_mode", &ms);
            options::config_set(&paths.ksud, "options_schema", "2");
            ctx.out(&format!("OPT={}", m));
            0
        }
        _ => {
            eprintln!("用法: options.sh get | set <0|1|2|3>");
            1
        }
    }
}

/// 对应 mirrors.sh get|set。
pub(crate) fn b64_decode(s: &str) -> Option<Vec<u8>> {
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

/// 并发测速当前模式下的镜像；输出行经 ctx（CLI 或后台任务输出文件）。
fn run_mirrors_test(ctx: &mut Ctx) -> i32 {
    let paths = ctx.paths.clone();
    ctx.mirrors = mirrors::load(&paths.conf_file, &paths.mode_file, &paths.ksud);
    let entries = ctx.mirrors.entries.clone();
    let lines = mirrors::test_entries(&paths.curl, &entries);
    for l in lines {
        ctx.out(&l);
    }
    0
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
        Some("open") => {
            let url = args.get(1).cloned().unwrap_or_default();
            if !url.starts_with("https://github.com/")
                || url.chars().any(|c| c.is_control() || c.is_whitespace())
            {
                eprintln!("只支持 https://github.com/ 页面链接");
                return 2;
            }
            let st = mirrors::load(&paths.conf_file, &paths.mode_file, &paths.ksud);
            match mirrors::pick_open_url(&paths.curl, &url, &st.entries) {
                Some((_, target)) => ctx.out(&target),
                None => ctx.out(&url),
            }
            0
        }
        Some("test") => run_mirrors_test(ctx),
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
            eprintln!("用法: mirrors get | set <模式> | open <github-url> | test | set-conf <base64> | reset-conf");
            1
        }
    }
}
