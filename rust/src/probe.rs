//! 唯一的动态镜像探测引擎。
//!
//! 负责把「原始 GitHub 地址 + 镜像表条目」并发探测统一成一套协议：
//! - 镜像 ID 使用 `mirrors.conf` 的名称列（稳定字符串，不写进索引/缓存配置）；
//! - `{URL}` 模板在运行期展开，原始 URL 不预置任何镜像前缀；
//! - 统一 curl 调用、HTTP 状态/耗时解析、超时、取消、直连兜底、临时响应落盘；
//! - 调用方只提供「响应校验器」和「停止/择优策略」。
//!
//! 策略：
//! - `FirstValid { settle_ms }`：首个有效命中后立即返回（settle=0），或在首个有效后
//!   再等 settle_ms 收集竞争者（用于按实际耗时选最快）；
//! - `WaitAll { extra_ms }`：等全部镜像返回或超时（用于按 versionCode/publishedAt
//!   取最高、全部测速、HEAD 排序后再回退下载）。

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use crate::mirrors;

/// 唯一 curl 元信息标记；真实 curl 输出 `标记+http_code+time_total`，
/// 测试桩可能只输出裸 `code time` 或直接不输出（成功默认按 200 处理）。
const META_ARG: &str = "\n__MU_PROBE__%{http_code} %{time_total}";
const MARKER_TAG: &str = "__MU_PROBE__";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Method {
    Get,
    Head,
}

#[derive(Clone, Debug)]
pub struct Hit {
    /// 镜像在有效条目列表中的序号（稳定决胜）
    pub order: usize,
    /// 镜像稳定 ID = mirrors.conf 名称列
    pub mirror_id: String,
    /// 该镜像的 URL 模板
    pub template: String,
    /// 展开后的实际请求地址
    pub target: String,
    pub http_code: String,
    pub http_ok: bool,
    pub latency_ms: i64,
    pub body: Vec<u8>,
    pub valid: bool,
}

#[derive(Clone, Copy, Debug)]
pub enum Stop {
    /// settle_ms=0：首个有效命中立即返回；>0：首个有效后等 settle 再返回全部命中
    FirstValid { settle_ms: u64 },
    /// 等全部命中或超时（timeout_max 秒 + extra_ms）
    WaitAll { extra_ms: u64 },
}

pub struct Spec<'a> {
    pub url: &'a str,
    pub method: Method,
    pub entries: &'a [String],
    pub timeout_min: i64,
    pub timeout_max: i64,
    pub stop: Stop,
    pub capture_body: bool,
    /// 所有镜像均无有效命中时，以原始地址直连兜底一次（direct 条目已试过则不重复）
    pub direct_fallback: bool,
    /// 响应临时文件目录（缺省取 MU_TMP_BASE / /data/local/tmp / 系统临时目录）
    pub scratch: Option<&'a Path>,
    /// 内容校验器：仅当 http_ok 且本函数返回 true 才标记为 valid
    pub validate: &'a dyn Fn(&Hit) -> bool,
}

/// 有效探测条目：GitHub 地址用当前镜像模式条目；非 GitHub 或条目为空固定直连。
pub fn effective_entries(url: &str, entries: &[String]) -> Vec<String> {
    if mirrors::is_github(url) && !entries.is_empty() {
        entries.to_vec()
    } else {
        vec![mirrors::DIRECT_ENTRY.to_string()]
    }
}

fn default_scratch() -> PathBuf {
    if let Ok(v) = std::env::var("MU_TMP_BASE") {
        if !v.trim().is_empty() {
            return PathBuf::from(v.trim());
        }
    }
    let android = PathBuf::from("/data/local/tmp");
    if android.is_dir() {
        return android;
    }
    std::env::temp_dir()
}

fn sanitize(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// 解析 curl 元信息：优先 `__MU_PROBE__` 标记；兼容测试桩的裸 `code time` / 空输出。
fn parse_meta(stdout: &[u8], success: bool, elapsed_ms: i64) -> (String, i64, bool) {
    let raw = String::from_utf8_lossy(stdout);
    let rest = match raw.rfind(MARKER_TAG) {
        Some(pos) => {
            let p = pos + MARKER_TAG.len();
            raw[p..].trim()
        }
        None => raw.trim(),
    };
    let mut it = rest.split_whitespace();
    let first = it.next().unwrap_or("");
    let second = it.next().unwrap_or("");
    let has_code = first.len() == 3 && first.bytes().all(|b| b.is_ascii_digit());
    let code = if has_code {
        first.to_string()
    } else if success {
        "200".to_string()
    } else {
        "000".to_string()
    };
    let latency = if second.is_empty() {
        elapsed_ms.max(1)
    } else {
        crate::util::to_ms(second).max(1)
    };
    let http_ok = success && (code.starts_with('2') || code.starts_with('3'));
    (code, latency, http_ok)
}

#[allow(clippy::too_many_arguments)]
fn run_one(
    curl: &Path,
    order: usize,
    mirror_id: String,
    template: String,
    target: String,
    method: Method,
    timeout: i64,
    capture_body: bool,
    body_path: Option<PathBuf>,
    cancel: Arc<AtomicBool>,
) -> Option<Hit> {
    let t0 = Instant::now();
    let mut cmd = Command::new(curl);
    cmd.arg("-4").arg("-sS").arg("-L");
    if method == Method::Head {
        cmd.arg("-I");
    }
    cmd.arg("-m").arg(timeout.to_string());
    cmd.arg("--connect-timeout").arg("3");
    if capture_body {
        if let Some(p) = &body_path {
            cmd.arg("-o").arg(p);
        } else {
            cmd.arg("-o").arg("/dev/null");
        }
    } else {
        cmd.arg("-o").arg("/dev/null");
    }
    cmd.arg("-w").arg(META_ARG);
    cmd.arg(&target)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(_) => {
            return Some(Hit {
                order,
                mirror_id,
                template,
                target,
                http_code: "000".into(),
                http_ok: false,
                latency_ms: 1,
                body: Vec::new(),
                valid: false,
            });
        }
    };
    let mut stdout = child.stdout.take();
    let success = loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        match child.try_wait() {
            Ok(Some(s)) => break s.success(),
            Ok(None) => std::thread::sleep(Duration::from_millis(5)),
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                break false;
            }
        }
    };
    let elapsed_ms = t0.elapsed().as_millis() as i64;
    let mut out = Vec::new();
    if let Some(ref mut s) = stdout {
        let _ = s.read_to_end(&mut out);
    }
    let (http_code, latency_ms, http_ok) = parse_meta(&out, success, elapsed_ms);
    let mut body = Vec::new();
    if capture_body {
        if let Some(p) = &body_path {
            if let Ok(md) = fs::metadata(p) {
                if md.len() <= 8 * 1024 * 1024 {
                    body = fs::read(p).unwrap_or_default();
                }
            }
        }
    }
    Some(Hit {
        order,
        mirror_id,
        template,
        target,
        http_code,
        http_ok,
        latency_ms,
        body,
        valid: false,
    })
}

/// 有效命中里按实际耗时最短选优（同耗时按镜像表顺序）。
pub fn fastest_valid(hits: &[Hit]) -> Option<&Hit> {
    hits.iter()
        .filter(|h| h.valid)
        .min_by_key(|h| (h.latency_ms, h.order))
}

/// 有效命中里按 key 最大选优（同值保留先到者；用于 versionCode / publishedAt 等）。
pub fn max_valid_by<K: Ord>(hits: &[Hit], key: impl Fn(&Hit) -> K) -> Option<&Hit> {
    let mut best: Option<(&Hit, K)> = None;
    for h in hits.iter().filter(|h| h.valid) {
        let k = key(h);
        if best.as_ref().is_none_or(|(_, bk)| k > *bk) {
            best = Some((h, k));
        }
    }
    best.map(|(h, _)| h)
}

pub fn probe(curl: &Path, spec: &Spec) -> Vec<Hit> {
    use std::sync::atomic::AtomicU64;
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let entries = effective_entries(spec.url, spec.entries);
    let scratch = spec
        .scratch
        .map(PathBuf::from)
        .unwrap_or_else(default_scratch);
    let mut jobs: Vec<(usize, String, String, String, i64)> = Vec::new();
    for (idx, ent) in entries.iter().enumerate() {
        let (name, tpl, to) = mirrors::parse_entry(ent);
        if name.is_empty() {
            continue;
        }
        let target = mirrors::expand(&tpl, spec.url);
        let timeout = to.clamp(spec.timeout_min, spec.timeout_max);
        jobs.push((idx, name, tpl, target, timeout));
    }
    if jobs.is_empty() {
        return Vec::new();
    }
    let cancel = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::channel::<Hit>();
    let mut handles = Vec::new();
    for (idx, name, tpl, target, timeout) in jobs.iter() {
        let curl = curl.to_path_buf();
        let cancel = cancel.clone();
        let tx = tx.clone();
        let order = *idx;
        let mirror_id = name.clone();
        let template = tpl.clone();
        let target = target.clone();
        let timeout = *timeout;
        let capture_body = spec.capture_body;
        let method = spec.method;
        let body_path = if capture_body {
            let dir = scratch.clone();
            let _ = fs::create_dir_all(&dir);
            Some(dir.join(format!(
                "mu_probe.{}.{}.{}.tmp",
                std::process::id(),
                SEQ.fetch_add(1, Ordering::Relaxed),
                sanitize(name)
            )))
        } else {
            None
        };
        handles.push(crate::util::spawn_small(move || {
            let bp = body_path.clone();
            let hit = run_one(
                &curl,
                order,
                mirror_id,
                template,
                target,
                method,
                timeout,
                capture_body,
                body_path,
                cancel,
            );
            if let Some(p) = bp {
                let _ = fs::remove_file(p);
            }
            if let Some(hit) = hit {
                let _ = tx.send(hit);
            }
        }));
    }
    drop(tx);

    let mut hits: Vec<Hit> = Vec::new();
    let start = Instant::now();
    match spec.stop {
        Stop::FirstValid { settle_ms } => {
            let overall = Duration::from_millis((spec.timeout_max.max(1) as u64) * 1000 + 600);
            let mut got_valid = false;
            let mut settle_deadline: Option<Instant> = None;
            loop {
                let now = Instant::now();
                let deadline = settle_deadline.unwrap_or(start + overall);
                if now >= deadline {
                    break;
                }
                match rx.recv_timeout(deadline - now) {
                    Ok(mut h) => {
                        h.valid = h.http_ok && (spec.validate)(&h);
                        let v = h.valid;
                        hits.push(h);
                        if v && !got_valid {
                            got_valid = true;
                            if settle_ms == 0 {
                                break;
                            }
                            settle_deadline =
                                Some(Instant::now() + Duration::from_millis(settle_ms));
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => break,
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
        }
        Stop::WaitAll { extra_ms } => {
            let deadline = start
                + Duration::from_millis((spec.timeout_max.max(1) as u64) * 1000 + extra_ms);
            loop {
                let now = Instant::now();
                if now >= deadline {
                    break;
                }
                match rx.recv_timeout(deadline - now) {
                    Ok(mut h) => {
                        h.valid = h.http_ok && (spec.validate)(&h);
                        hits.push(h);
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => break,
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
        }
    }
    // 停止接收后杀掉尚未返回的 curl，避免残留子进程/临时文件
    cancel.store(true, Ordering::Relaxed);
    for h in handles {
        let _ = h.join();
    }

    if spec.direct_fallback && !hits.iter().any(|h| h.valid) {
        let tried_direct = hits
            .iter()
            .any(|h| h.mirror_id == "direct" && h.target == spec.url);
        if !tried_direct {
            let direct = vec![mirrors::DIRECT_ENTRY.to_string()];
            let sub = Spec {
                url: spec.url,
                method: spec.method,
                entries: &direct,
                timeout_min: spec.timeout_min,
                timeout_max: spec.timeout_max,
                stop: Stop::WaitAll { extra_ms: 300 },
                capture_body: spec.capture_body,
                direct_fallback: false,
                scratch: spec.scratch,
                validate: spec.validate,
            };
            let mut more = probe(curl, &sub);
            for h in &mut more {
                h.order = usize::MAX / 2;
            }
            hits.extend(more);
        }
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(order: usize, mirror: &str, code: &str, http_ok: bool, latency: i64, valid: bool) -> Hit {
        Hit {
            order,
            mirror_id: mirror.into(),
            template: "{URL}".into(),
            target: "https://github.com/a/b".into(),
            http_code: code.into(),
            http_ok,
            latency_ms: latency,
            body: Vec::new(),
            valid,
        }
    }

    #[test]
    fn meta_marker_and_plain_and_empty() {
        let (code, ms, ok) = parse_meta(b"\n__MU_PROBE__200 0.123456", true, 999);
        assert_eq!((code.as_str(), ms, ok), ("200", 123, true));
        // 测试桩裸 code time
        let (code, ms, ok) = parse_meta(b"404 0.010000", true, 99);
        assert_eq!((code.as_str(), ms, ok), ("404", 10, false));
        // 桩忽略 -w 无输出：成功默认 200、耗时回退墙钟；失败默认 000
        let (code, ms, ok) = parse_meta(b"", true, 42);
        assert_eq!((code.as_str(), ms, ok), ("200", 42, true));
        let (code, _, ok) = parse_meta(b"", false, 7);
        assert_eq!((code.as_str(), ok), ("000", false));
    }

    #[test]
    fn effective_entries_rules() {
        let ms = vec!["direct|{URL}|3".to_string(), "gh-proxy|https://gh-proxy.com/{URL}|3".to_string()];
        assert_eq!(effective_entries("https://github.com/a/b", &ms), ms);
        assert_eq!(effective_entries("https://github.com/a/b", &[]), vec!["direct|{URL}|3"]);
        assert_eq!(effective_entries("https://example.com/a.json", &ms), vec!["direct|{URL}|3"]);
    }

    #[test]
    fn selection_policies() {
        let hits = vec![
            hit(0, "a", "200", true, 50, true),
            hit(1, "b", "200", true, 20, true),
            hit(2, "c", "200", true, 10, false),
            hit(3, "d", "500", false, 5, false),
        ];
        assert_eq!(fastest_valid(&hits).map(|h| h.mirror_id.as_str()), Some("b"));
        assert_eq!(
            max_valid_by(&hits, |h| h.order).map(|h| h.mirror_id.as_str()),
            Some("b")
        );
        assert!(fastest_valid(&hits[2..]).is_none());
    }
}
