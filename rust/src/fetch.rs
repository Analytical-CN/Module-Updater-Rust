//! 网络动作：并发探测镜像并取回更新清单（mu_pick_fetch）与 zip 下载（mu_download）。
//! 网络请求全部交给外部 curl（与打包/运行环境保持一致），本模块负责并发调度、
//! 选最快且内容有效的镜像、失败归因与提前取消。

use std::fs::{self, File};
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, Instant};

use crate::manifest::json_valid;
use crate::mirrors::{expand, parse_entry};
use crate::util::{read_text, to_ms};

struct Job {
    name: String,
    url: String,
    timeout: i64,
}

struct Probe {
    idx: usize,
    name: String,
    out: String,
}

/// 解析 curl `-w '%{http_code} %{time_total}'` 的输出：首行前两个空白分隔字段。
fn parse_probe_out(out: &str) -> (String, String) {
    let line = match out.find('\n') {
        Some(i) => &out[..i],
        None => out,
    };
    let mut it = line.split_whitespace();
    let code = it.next().unwrap_or("").to_string();
    let tm = it.next().unwrap_or("").to_string();
    (code, tm)
}

fn is_3digit(s: &str) -> bool {
    s.len() == 3 && s.bytes().all(|b| b.is_ascii_digit())
}

/// 对应 mu_pick_fetch：对每个镜像并发抓取 update.json，返回选中的镜像名 /
/// `http_xxx` / `bad_json` / 空串（全部不可达）。成功时清单落在 tmp/j.<id>.<mirror>。
pub fn pick_fetch(curl: &Path, tmp: &Path, id: &str, url: &str, entries: &[String]) -> String {
    let effective: Vec<String> = if crate::mirrors::is_github(url) {
        entries.to_vec()
    } else {
        vec!["direct|{URL}|3".to_string()]
    };
    let mut jobs: Vec<Job> = Vec::new();
    let mut direct_m: Option<String> = None;
    let mut max_to: i64 = 0;
    for ent in &effective {
        let (m, tpl, to) = parse_entry(ent);
        if m.is_empty() {
            continue;
        }
        if tpl == "{URL}" {
            direct_m = Some(m.clone());
        }
        if to > max_to {
            max_to = to;
        }
        let u = expand(&tpl, url);
        jobs.push(Job {
            name: m,
            url: u,
            timeout: to,
        });
    }
    if jobs.is_empty() {
        return String::new();
    }
    let n = jobs.len();

    let (tx, rx) = mpsc::channel::<Probe>();
    let cancel = Arc::new(AtomicBool::new(false));
    let mut handles = Vec::new();
    for (idx, job) in jobs.iter().enumerate() {
        let curl = curl.to_path_buf();
        let tmp = tmp.to_path_buf();
        let id = id.to_string();
        let cancel = cancel.clone();
        let tx = tx.clone();
        let name = job.name.clone();
        let url = job.url.clone();
        let timeout = job.timeout;
        handles.push(crate::util::spawn_small(move || {
            let jfile = tmp.join(format!("j.{}.{}", id, name));
            let pfile = tmp.join(format!("p.{}.{}", id, name));
            let mut cmd = Command::new(&curl);
            cmd.arg("-sS")
                .arg("-4")
                .arg("-L")
                .arg("-m")
                .arg(timeout.to_string())
                .arg("-o")
                .arg(&jfile)
                .arg("-w")
                .arg("%{http_code} %{time_total}\n")
                .arg(&url)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null());
            let mut child = match cmd.spawn() {
                Ok(c) => c,
                Err(_) => {
                    let _ = fs::write(&pfile, b"");
                    let _ = tx.send(Probe {
                        idx,
                        name,
                        out: String::new(),
                    });
                    return;
                }
            };
            let mut so = child.stdout.take();
            loop {
                if cancel.load(Ordering::Relaxed) {
                    let _ = child.kill();
                    let _ = child.wait();
                    return;
                }
                match child.try_wait() {
                    Ok(Some(_)) => break,
                    Ok(None) => thread::sleep(Duration::from_millis(5)),
                    Err(_) => break,
                }
            }
            let mut out = String::new();
            if let Some(ref mut s) = so {
                let mut buf = Vec::new();
                let _ = s.read_to_end(&mut buf);
                out = String::from_utf8_lossy(&buf).into_owned();
            }
            let _ = fs::write(&pfile, out.as_bytes());
            let _ = tx.send(Probe { idx, name, out });
        }));
    }
    drop(tx);

    let limit: i64 = max_to * 20 + 12;
    let mut done_n: usize = 0;
    let mut rounds: i64 = 0;
    let mut early: Option<String> = None;
    let mut bad_json = false;
    let mut best_any = false;
    let mut best_m = String::new();
    let mut best_ms: i64 = 999999999;
    let mut best_idx: usize = usize::MAX;

    loop {
        // 第一轮最多等 50ms 收集先返回的探测；首个有效结果到达后只再等 15ms 沉降，
        // 收齐几乎同时返回的对手用于按 time_total 择优，然后立即定论（不再等满 50ms 轮次）。
        let deadline = Instant::now() + Duration::from_millis(50);
        let mut settle: Option<Instant> = None;
        loop {
            let now = Instant::now();
            let eff = match settle {
                Some(s) if s < deadline => s,
                _ => deadline,
            };
            if now >= eff {
                break;
            }
            match rx.recv_timeout(eff - now) {
                Ok(p) => {
                    let (mut code, mut tm) = parse_probe_out(&p.out);
                    if !is_3digit(&code) {
                        code = "000".to_string();
                        tm = "999".to_string();
                    }
                    done_n += 1;
                    if code.starts_with('2') || code.starts_with('3') {
                        let jf = tmp.join(format!("j.{}.{}", id, p.name));
                        if json_valid(&jf) {
                            let ms = to_ms(&tm);
                            // 耗时相同按镜像表顺序取先者（与原实现按顺序扫描、严格小于才替换一致）
                            if ms < best_ms || (ms == best_ms && p.idx < best_idx) {
                                best_ms = ms;
                                best_idx = p.idx;
                                best_m = p.name.clone();
                            }
                            best_any = true;
                        } else {
                            bad_json = true;
                        }
                    } else if direct_m.as_deref() == Some(p.name.as_str())
                        && (code == "404" || code == "410")
                    {
                        // 原始地址明确 404/410：清单已失效，不必再等代理镜像超时
                        early = Some(format!("http_{}", code));
                    }
                    // 全部探测已返回或已可提前定论：立即结束本轮等待（结果与等满一轮一致）
                    if done_n >= n || early.is_some() {
                        break;
                    }
                    if best_any && settle.is_none() {
                        settle = Some(Instant::now() + Duration::from_millis(15));
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => break,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        if early.is_some() {
            break;
        }
        if best_any {
            break;
        }
        if done_n >= n {
            break;
        }
        rounds += 1;
        if rounds >= limit {
            break;
        }
    }

    if best_any || early.is_some() {
        if let Some(e) = early {
            best_m = e;
        }
    } else if done_n >= n || rounds >= limit {
        // 全部失败或兜底超时：优先保留明确的 HTTP 4xx/5xx，其次“200 但内容不是清单”
        let mut best = String::new();
        for job in jobs.iter() {
            let pfile = tmp.join(format!("p.{}.{}", id, job.name));
            let content = read_text(&pfile);
            if content.is_empty() {
                continue;
            }
            let (code, _) = parse_probe_out(&content);
            if code.len() == 3
                && (code.starts_with('4') || code.starts_with('5'))
                && code.bytes().all(|b| b.is_ascii_digit())
            {
                best = format!("http_{}", code);
                break;
            }
        }
        if best.is_empty() && bad_json {
            best = "bad_json".to_string();
        }
        best_m = best;
    }

    cancel.store(true, Ordering::Relaxed);
    for h in handles {
        let _ = h.join();
    }
    best_m
}

/// 下载到指定文件（仓库安装/更新共用）：成功要求 curl -f 成功且前两字节为 PK。
pub fn download_to(
    curl: &Path,
    zfile: &Path,
    efile: &Path,
    url: &str,
    tpl: Option<String>,
) -> bool {
    let tpl = match tpl {
        Some(t) if !t.is_empty() => t,
        _ => "{URL}".to_string(),
    };
    let u = expand(&tpl, url);
    let stderr = File::create(efile)
        .map(Stdio::from)
        .unwrap_or_else(|_| Stdio::null());
    let ok = Command::new(curl)
        .arg("-4")
        .arg("-fLsS")
        .arg("-m")
        .arg("180")
        // 连接超时与低速断流：线路卡住时 20 秒无 1KB/s 即中止，避免界面长时间停在下载阶段
        .arg("--connect-timeout")
        .arg("15")
        .arg("--speed-limit")
        .arg("1024")
        .arg("--speed-time")
        .arg("20")
        .arg("-o")
        .arg(zfile)
        .arg(&u)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(stderr)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    let mut pk = false;
    if ok {
        if let Ok(mut f) = File::open(zfile) {
            let mut b = [0u8; 2];
            if f.read_exact(&mut b).is_ok() && &b == b"PK" {
                pk = true;
            }
        }
    }
    if !pk {
        let _ = fs::remove_file(zfile);
    }
    pk
}

/// 仓库安装用：对 GitHub 下载地址并发 HEAD 探测当前镜像表中各候选，按耗时排序后
/// 依次尝试完整下载；非 GitHub 地址仅直连。返回 (成功?, 使用的镜像名)。
pub fn download_via_mirrors(
    curl: &Path,
    zfile: &Path,
    efile: &Path,
    url: &str,
    entries: &[String],
) -> (bool, String) {
    let effective: Vec<String> = if crate::mirrors::is_github(url) {
        if entries.is_empty() {
            vec!["direct|{URL}|3".to_string()]
        } else {
            entries.to_vec()
        }
    } else {
        vec!["direct|{URL}|3".to_string()]
    };
    let mut jobs: Vec<(String, String, i64)> = Vec::new();
    for ent in &effective {
        let (name, tpl, to) = parse_entry(ent);
        if !name.is_empty() {
            jobs.push((name, tpl, to));
        }
    }
    if jobs.is_empty() {
        return (false, String::new());
    }
    let (tx, rx) = mpsc::channel::<(i64, usize, String)>();
    let mut handles = Vec::new();
    for (idx, (name, tpl, to)) in jobs.iter().enumerate() {
        let curl = curl.to_path_buf();
        let u = expand(tpl, url);
        let name = name.clone();
        let tx = tx.clone();
        let timeout = (*to).clamp(1, 8);
        handles.push(crate::util::spawn_small(move || {
            let out = Command::new(&curl)
                .arg("-4")
                .arg("-sS")
                .arg("-L")
                .arg("-I")
                .arg("-m")
                .arg(timeout.to_string())
                .arg("-o")
                .arg("/dev/null")
                .arg("-w")
                .arg("%{http_code} %{time_total}")
                .arg(&u)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .output();
            let text = match out {
                Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).into_owned(),
                _ => return,
            };
            let (code, tm) = parse_probe_out(&text);
            if is_3digit(&code) && (code.starts_with('2') || code.starts_with('3')) {
                let ms = to_ms(&tm).max(1);
                let _ = tx.send((ms, idx, name));
            }
        }));
    }
    drop(tx);
    let max_ms = jobs.iter().map(|(_, _, to)| *to).max().unwrap_or(3).max(1) * 1000 + 500;
    let deadline = Instant::now() + Duration::from_millis(max_ms as u64);
    let mut ranked: Vec<(i64, usize, String)> = Vec::new();
    loop {
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        match rx.recv_timeout(deadline - now) {
            Ok(v) => ranked.push(v),
            Err(_) => break,
        }
    }
    for h in handles {
        let _ = h.join();
    }
    ranked.sort_by_key(|(ms, idx, _)| (*ms, *idx));
    let mut order: Vec<(String, String)> = Vec::new();
    for (_, idx, name) in ranked {
        let (_, tpl, _) = &jobs[idx];
        order.push((name, tpl.clone()));
    }
    // HEAD 失败的候选（含不支持 HEAD 的镜像/直连）按原顺序兜底
    for (name, tpl, _) in &jobs {
        if !order.iter().any(|(n, _)| n == name) {
            order.push((name.clone(), tpl.clone()));
        }
    }
    for (name, tpl) in order {
        if download_to(curl, zfile, efile, url, Some(tpl)) {
            return (true, name);
        }
    }
    (false, String::new())
}

/// 对应 mu_download：下载模块 zip 并写 DL_OK / DL_FAIL。
/// GitHub 地址统一走并发 HEAD 选最快镜像 + 依次回退，避免单个镜像/直连失效导致整包失败。
pub fn download(
    curl: &Path,
    tmp: &Path,
    id: &str,
    url: &str,
    tpl: Option<String>,
    entries: &[String],
) {
    let zfile = tmp.join(format!("z.{}", id));
    let efile = tmp.join(format!("e.{}", id));
    let pk = if crate::mirrors::is_github(url) && !entries.is_empty() {
        download_via_mirrors(curl, &zfile, &efile, url, entries).0
    } else {
        download_to(curl, &zfile, &efile, url, tpl)
    };
    let dlfile = tmp.join(format!("dl.{}", id));
    if pk {
        let _ = fs::write(&dlfile, b"DL_OK\n");
    } else {
        let _ = fs::write(&dlfile, b"DL_FAIL\n");
    }
}
