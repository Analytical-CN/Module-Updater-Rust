//! ksud 安装公共管线（update / install-zips / repo-install 共用）。
//! 职责：安装前交互脚本提示、实时流式输出、无交互默认分支 PATH 垫片与超时终止。

use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::os::unix::fs::symlink;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::ctx::Paths;

extern "C" {
    fn kill(pid: i32, sig: i32) -> i32;
}

pub struct InstRes {
    pub ok: bool,
}

/// 无新输出的空闲超时（秒）：交互脚本停在按键提示或彻底卡死时兜底。
const DEFAULT_IDLE_SECS: u64 = 300;
/// 单次安装总时长上限（秒）：持续有输出的耗时安装（如 ancli 容器软件包）不被中途杀掉。
const DEFAULT_MAX_SECS: u64 = 1800;
const MAX_LOG_LINES: usize = 5000;

fn idle_timeout_secs() -> u64 {
    std::env::var("MU_INSTALL_TIMEOUT")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|&v| v > 0)
        .unwrap_or(DEFAULT_IDLE_SECS)
}

fn max_timeout_secs() -> u64 {
    let idle = idle_timeout_secs();
    std::env::var("MU_INSTALL_MAX_TIMEOUT")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|&v| v > 0)
        .unwrap_or(DEFAULT_MAX_SECS)
        .max(idle)
}

fn no_interactive_enabled(paths: &Paths) -> bool {
    crate::options::flag_value(&paths.no_interactive_file, &paths.ksud, "no_interactive") == 1
}

/// 构造隐藏 getevent 的 PATH：把包含 getevent 的目录复制成符号链接垫片目录（不含 getevent），
/// 其余 PATH 目录保持不变。脚本里 `command -v getevent` 失败后会走自带默认分支。
fn build_noinput_path(tmp: &Path) -> Option<String> {
    let cur = std::env::var("PATH").ok()?;
    let mut kept: Vec<String> = Vec::new();
    let mut hidden: Vec<String> = Vec::new();
    for d in cur.split(':') {
        if d.is_empty() {
            continue;
        }
        if Path::new(d).join("getevent").exists() {
            hidden.push(d.to_string());
        } else {
            kept.push(d.to_string());
        }
    }
    if hidden.is_empty() {
        return None;
    }
    let shim = tmp.join("noinput");
    if fs::create_dir_all(&shim).is_err() {
        return None;
    }
    for d in &hidden {
        if let Ok(rd) = fs::read_dir(d) {
            for e in rd.flatten() {
                let name = e.file_name();
                if name == "getevent" {
                    continue;
                }
                let dst = shim.join(&name);
                if !dst.exists() {
                    let _ = symlink(e.path(), &dst);
                }
            }
        }
    }
    let mut parts = vec![shim.to_string_lossy().into_owned()];
    parts.extend(kept);
    Some(parts.join(":"))
}

fn drain_lines(
    outfile: &Path,
    pos: &mut u64,
    pending: &mut Vec<u8>,
    emitted: &mut usize,
    flush_partial: bool,
    on_line: &mut dyn FnMut(&str),
) -> bool {
    let mut f = match File::open(outfile) {
        Ok(f) => f,
        Err(_) => return false,
    };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    if len < *pos || f.seek(SeekFrom::Start(*pos)).is_err() {
        return false;
    }
    let mut data = Vec::new();
    if f.read_to_end(&mut data).is_err() {
        return false;
    }
    let got_new = !data.is_empty();
    *pos += data.len() as u64;
    pending.extend_from_slice(&data);
    while let Some(i) = pending.iter().position(|&b| b == b'\n') {
        let line: Vec<u8> = pending.drain(..=i).collect();
        let s = String::from_utf8_lossy(&line[..line.len() - 1])
            .trim_end_matches('\r')
            .to_string();
        if !s.trim().is_empty() && *emitted < MAX_LOG_LINES {
            *emitted += 1;
            on_line(&s);
        }
    }
    if flush_partial && !pending.is_empty() {
        let s = String::from_utf8_lossy(pending)
            .trim_end_matches('\r')
            .to_string();
        pending.clear();
        if !s.trim().is_empty() && *emitted < MAX_LOG_LINES {
            *emitted += 1;
            on_line(&s);
        }
    }
    got_new
}

/// 调用 `ksud module install <zpath>`，边运行边把安装器输出逐行回调给 `on_line`。
/// 检测到音量键交互脚本时：仅在**静默安装**（silent=true）且开启「无交互安装」时
/// 隐藏 getevent 走脚本默认分支；WebUI 界面手动安装（silent=false）不启用该开关，
/// 由实时日志提示用户在平板上按音量键作答；超时后终止进程组避免无限等待。
pub fn install_archive(
    paths: &Paths,
    key: &str,
    zpath: &Path,
    silent: bool,
    mut on_line: impl FnMut(&str),
) -> InstRes {
    let tmp = &paths.tmp_dir;
    let interactive = crate::zip::has_interactive_installer(zpath);
    let use_noinput = interactive && silent && no_interactive_enabled(paths);
    if interactive {
        let secs = idle_timeout_secs();
        if use_noinput {
            on_line(
                "检测到音量键交互脚本：静默安装且已开启「无交互安装」，隐藏 getevent，脚本将走自带默认分支",
            );
        } else if !silent {
            on_line(&format!(
                "检测到音量键交互脚本：当前为界面安装，请在平板上按音量键作答（{} 秒无操作自动终止；无交互安装仅作用于静默/自动安装，本次不启用）",
                secs
            ));
        } else {
            on_line(&format!(
                "检测到音量键交互脚本：静默安装会等待音量键，请在平板上按音量键作答（{} 秒无操作自动终止）；也可在设置开启「无交互安装」",
                secs
            ));
        }
    }
    let outfile = tmp.join(format!("out.{}", key));
    let file = match File::create(&outfile) {
        Ok(f) => f,
        Err(_) => return InstRes { ok: false },
    };
    let f2 = file.try_clone().ok();
    let mut cmd = Command::new(&paths.ksud);
    cmd.arg("module").arg("install").arg(zpath);
    cmd.stdin(Stdio::null()).stdout(Stdio::from(file));
    if let Some(f2) = f2 {
        cmd.stderr(Stdio::from(f2));
    } else {
        cmd.stderr(Stdio::null());
    }
    if use_noinput {
        if let Some(path_env) = build_noinput_path(tmp) {
            cmd.env("PATH", path_env);
        }
    }
    cmd.process_group(0);
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(_) => {
            let _ = fs::remove_file(&outfile);
            on_line("无法启动 KernelSU 安装器（ksud）");
            return InstRes { ok: false };
        }
    };
    let idle_secs = idle_timeout_secs();
    let max_secs = max_timeout_secs();
    let started = Instant::now();
    let mut last_output = Instant::now();
    let mut timeout_reason: Option<(u64, &'static str)> = None;
    let mut pos: u64 = 0;
    let mut pending: Vec<u8> = Vec::new();
    let mut emitted: usize = 0;
    let mut status_ok = false;
    let mut timed_out = false;
    loop {
        let got = drain_lines(
            &outfile,
            &mut pos,
            &mut pending,
            &mut emitted,
            false,
            &mut on_line,
        );
        if got {
            last_output = Instant::now();
        }
        match child.try_wait() {
            Ok(Some(st)) => {
                status_ok = st.success();
                break;
            }
            Ok(None) => {}
            Err(_) => {
                status_ok = false;
                break;
            }
        }
        let now = Instant::now();
        if now.duration_since(last_output) >= Duration::from_secs(idle_secs) {
            timeout_reason = Some((idle_secs, "无新输出/可能等待音量键交互"));
            timed_out = true;
        } else if now.duration_since(started) >= Duration::from_secs(max_secs) {
            timeout_reason = Some((max_secs, "达到安装总时长上限"));
            timed_out = true;
        }
        if timed_out {
            let pid = child.id() as i32;
            // 子进程在新进程组内（pgid=pid），连同 busybox sh/getevent 一起终止
            unsafe {
                kill(-pid, 9);
            }
            let _ = child.kill();
            let _ = child.wait();
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    drain_lines(
        &outfile,
        &mut pos,
        &mut pending,
        &mut emitted,
        true,
        &mut on_line,
    );
    let _ = fs::remove_file(&outfile);
    if timed_out {
        let (secs, why) = timeout_reason.unwrap_or((idle_secs, "超时"));
        on_line(&format!(
            "安装超时（{} 秒，{}）：已终止；交互脚本请在平板按音量键，或在设置开启「无交互安装」（仅静默安装生效）；长安装请查看上方实时进度",
            secs, why
        ));
        status_ok = false;
    } else if !status_ok && emitted == 0 {
        on_line("安装失败（KernelSU 安装器返回失败）");
    }
    let _ = interactive;
    InstRes { ok: status_ok }
}
