//! 安装子进程网络垫片：当 `mu` 以 `curl` / `wget` 名称被调用时包装真实命令。
//!
//! 行为：
//! - 注入 IPv4（curl）与连接/低速断流超时（脚本未显式指定时）；
//! - GitHub / GitHubusercontent 地址按当前镜像模式并发 HEAD 选最快并回退直连；
//! - 全部日志写 stderr（`[net] ...`），保持 stdout 与真实命令语义不变；
//! - 只改路由不改内容，不触碰 TLS 与响应体，避免破坏安装脚本自带校验。

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::ctx::Paths;
use crate::mirrors;

struct UrlRef {
    idx: usize,
    prefix: String,
    url: String,
}

#[derive(Default)]
struct FlagsInfo {
    ip: bool,
    connect_timeout: bool,
    speed_limit: bool,
    speed_time: bool,
    out_file: bool,
    timeout: bool,
}

fn is_exec(p: &Path) -> bool {
    fs::metadata(p)
        .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

fn is_http_url(s: &str) -> bool {
    s.starts_with("http://") || s.starts_with("https://")
}

/// 在原始 PATH 中查找真实工具，跳过自身（垫片符号链接解析到当前 mu）。
fn find_real(kind: &str, path_env: &str) -> Option<PathBuf> {
    let me = std::env::current_exe()
        .ok()
        .and_then(|p| fs::canonicalize(p).ok());
    for d in path_env.split(':') {
        if d.is_empty() {
            continue;
        }
        let p = Path::new(d).join(kind);
        if !is_exec(&p) {
            continue;
        }
        if let Ok(c) = fs::canonicalize(&p) {
            if me.as_ref() == Some(&c) {
                continue;
            }
        }
        return Some(p);
    }
    None
}

fn curl_short_takes_value(c: char) -> bool {
    matches!(
        c,
        'A' | 'b'
            | 'c'
            | 'C'
            | 'd'
            | 'D'
            | 'e'
            | 'E'
            | 'F'
            | 'H'
            | 'K'
            | 'm'
            | 'o'
            | 'P'
            | 'Q'
            | 'r'
            | 'T'
            | 'u'
            | 'U'
            | 'w'
            | 'x'
            | 'X'
            | 'Y'
            | 'y'
            | 'z'
    )
}

fn curl_long_takes_value(name: &str) -> bool {
    matches!(
        name,
        "url" | "output"
            | "max-time"
            | "connect-timeout"
            | "retry"
            | "retry-delay"
            | "retry-max-time"
            | "speed-limit"
            | "speed-time"
            | "header"
            | "data"
            | "data-raw"
            | "data-binary"
            | "data-urlencode"
            | "data-ascii"
            | "user"
            | "proxy"
            | "proxy-user"
            | "request"
            | "upload-file"
            | "cookie"
            | "cookie-jar"
            | "referer"
            | "user-agent"
            | "form"
            | "config"
            | "range"
            | "continue-at"
            | "write-out"
            | "dump-header"
            | "resolve"
            | "connect-to"
            | "cacert"
            | "cert"
            | "key"
            | "capath"
            | "ciphers"
            | "limit-rate"
            | "max-filesize"
            | "max-redirs"
            | "interface"
            | "output-dir"
            | "proxy-header"
            | "noproxy"
            | "expect100-timeout"
            | "happy-eyeballs-timeout-ms"
            | "dns-servers"
            | "local-port"
            | "oauth2-bearer"
            | "pass"
            | "pinnedpubkey"
            | "tls-max"
            | "unix-socket"
            | "abstract-unix-socket"
            | "variable"
            | "trace"
            | "trace-ascii"
            | "stderr"
            | "etag-save"
            | "etag-compare"
            | "time-cond"
            | "url-query"
            | "mail-from"
            | "mail-rcpt"
            | "ftp-port"
            | "quote"
            | "telnet-option"
            | "cert-type"
            | "key-type"
            | "key-pass"
    )
}

fn wget_short_takes_value(c: char) -> bool {
    matches!(c, 'O' | 'o' | 'P' | 'U' | 'T' | 't' | 'e' | 'B' | 'a' | 'i' | 'w')
}

fn wget_long_takes_value(name: &str) -> bool {
    matches!(
        name,
        "output-document"
            | "output-file"
            | "directory-prefix"
            | "user-agent"
            | "timeout"
            | "tries"
            | "header"
            | "post-data"
            | "post-file"
            | "http-user"
            | "http-password"
            | "user"
            | "password"
            | "execute"
            | "wait"
            | "bind-address"
            | "ca-certificate"
            | "certificate"
            | "private-key"
            | "input-file"
            | "base"
            | "level"
            | "accept"
            | "reject"
            | "domains"
            | "exclude-directories"
            | "include-directories"
    )
}

/// 解析参数，收集 URL 位置与已存在的超时/输出选项。
fn parse_args(kind: &str, args: &[String]) -> (Vec<UrlRef>, FlagsInfo) {
    let mut urls: Vec<UrlRef> = Vec::new();
    let mut f = FlagsInfo::default();
    let is_curl = kind == "curl";
    let mut i = 0usize;
    while i < args.len() {
        let t = &args[i];
        if t == "--" {
            for (j, a) in args.iter().enumerate().skip(i + 1) {
                if is_http_url(a) {
                    urls.push(UrlRef {
                        idx: j,
                        prefix: String::new(),
                        url: a.clone(),
                    });
                }
            }
            break;
        }
        if let Some(rest) = t.strip_prefix("--") {
            let (name, val) = match rest.split_once('=') {
                Some((n, v)) => (n, Some(v)),
                None => (rest, None),
            };
            match name {
                "ipv4" | "ipv6" => f.ip = true,
                "connect-timeout" => f.connect_timeout = true,
                "speed-limit" => f.speed_limit = true,
                "speed-time" => f.speed_time = true,
                "timeout" => f.timeout = true,
                "output" if is_curl => {
                    if let Some(v) = val {
                        if v != "-" {
                            f.out_file = true;
                        }
                    } else if args.get(i + 1).map(|s| s.as_str()) != Some("-") {
                        f.out_file = true;
                    }
                }
                "remote-name" | "remote-name-all" if is_curl => f.out_file = true,
                "output-document" if !is_curl => {
                    let v = val.or_else(|| args.get(i + 1).map(|s| s.as_str()));
                    if v.map(|s| s != "-").unwrap_or(false) {
                        f.out_file = true;
                    }
                }
                "url" if is_curl => {
                    if let Some(v) = val {
                        if is_http_url(v) {
                            let pre = format!("--{}=", name);
                            urls.push(UrlRef {
                                idx: i,
                                prefix: pre,
                                url: v.to_string(),
                            });
                        }
                    } else if let Some(v) = args.get(i + 1) {
                        if is_http_url(v) {
                            urls.push(UrlRef {
                                idx: i + 1,
                                prefix: String::new(),
                                url: v.clone(),
                            });
                        }
                        i += 1;
                    }
                }
                _ => {
                    let takes = if is_curl {
                        curl_long_takes_value(name)
                    } else {
                        wget_long_takes_value(name)
                    };
                    if takes && val.is_none() {
                        i += 1;
                    }
                }
            }
            i += 1;
            continue;
        }
        if t.starts_with('-') && t.len() > 1 {
            let chars: Vec<char> = t.chars().skip(1).collect();
            let mut consumed_next = false;
            for (ci, &ch) in chars.iter().enumerate() {
                match ch {
                    '4' | '6' => f.ip = true,
                    'Y' => {
                        f.speed_limit = true;
                        if ci + 1 >= chars.len() {
                            consumed_next = true;
                        }
                        break;
                    }
                    'y' => {
                        f.speed_time = true;
                        if ci + 1 >= chars.len() {
                            consumed_next = true;
                        }
                        break;
                    }
                    'T' if !is_curl => {
                        f.timeout = true;
                        if ci + 1 >= chars.len() {
                            consumed_next = true;
                        }
                        break;
                    }
                    'm' if is_curl => {
                        if ci + 1 >= chars.len() {
                            consumed_next = true;
                        }
                        break;
                    }
                    _ => {
                        let takes = if is_curl {
                            curl_short_takes_value(ch)
                        } else {
                            wget_short_takes_value(ch)
                        };
                        if takes {
                            if (ch == 'o' && is_curl) || (ch == 'O' && !is_curl) {
                                let val: String = if ci + 1 < chars.len() {
                                    chars[ci + 1..].iter().collect()
                                } else {
                                    args.get(i + 1).cloned().unwrap_or_default()
                                };
                                if val != "-" {
                                    f.out_file = true;
                                }
                            }
                            if ci + 1 >= chars.len() {
                                consumed_next = true;
                            }
                            break;
                        }
                    }
                }
            }
            if consumed_next {
                i += 1;
            }
            i += 1;
            continue;
        }
        if is_http_url(t) {
            urls.push(UrlRef {
                idx: i,
                prefix: String::new(),
                url: t.clone(),
            });
        }
        i += 1;
    }
    (urls, f)
}

/// 前置安全参数；返回插入的参数个数（用于修正 URL 下标）。
fn inject_flags(kind: &str, args: &mut Vec<String>, f: &FlagsInfo) -> usize {
    let mut pre: Vec<String> = Vec::new();
    if kind == "curl" {
        if !f.ip {
            pre.push("-4".into());
        }
        if !f.connect_timeout {
            pre.push("--connect-timeout".into());
            pre.push("15".into());
        }
        if !f.speed_limit {
            pre.push("--speed-limit".into());
            pre.push("1024".into());
        }
        if !f.speed_time {
            pre.push("--speed-time".into());
            pre.push("20".into());
        }
    } else if !f.timeout {
        pre.push("-T".into());
        pre.push("30".into());
    }
    let n = pre.len();
    if n > 0 {
        pre.append(args);
        *args = pre;
    }
    n
}

fn apply_url(args: &mut [String], u: &UrlRef, new_url: &str) {
    if u.prefix.is_empty() {
        args[u.idx] = new_url.to_string();
    } else {
        args[u.idx] = format!("{}{}", u.prefix, new_url);
    }
}

fn exit_code(st: std::process::ExitStatus) -> i32 {
    if let Some(c) = st.code() {
        c
    } else if let Some(sig) = st.signal() {
        128 + sig
    } else {
        1
    }
}

pub fn run(kind: &str, args: &[String]) -> i32 {
    let real_path = std::env::var("MU_NET_REAL_PATH")
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| std::env::var("PATH").ok())
        .unwrap_or_default();
    let Some(real) = find_real(kind, &real_path) else {
        eprintln!("[net] 找不到真实 {}", kind);
        return 127;
    };
    let paths = Paths::detect();
    let (urls, flags) = parse_args(kind, args);
    let mut base: Vec<String> = args.to_vec();
    let shift = inject_flags(kind, &mut base, &flags);
    let refs: Vec<UrlRef> = urls
        .into_iter()
        .map(|mut u| {
            u.idx += shift;
            u
        })
        .collect();

    // GitHub 地址按当前镜像模式并发 HEAD 选优，生成逐级回退候选；非 GitHub 保持直连
    let mut gh_plans: Vec<Vec<(String, String)>> = Vec::new();
    let gh_ref_idx: Vec<usize> = refs
        .iter()
        .enumerate()
        .filter(|(_, u)| mirrors::is_github(&u.url))
        .map(|(i, _)| i)
        .collect();
    if !gh_ref_idx.is_empty() {
        let ms = mirrors::load(&paths.conf_file, &paths.mode_file, &paths.ksud);
        let probe_curl = if kind == "curl" {
            real.clone()
        } else {
            find_real("curl", &real_path).unwrap_or_else(|| paths.curl.clone())
        };
        for &ri in &gh_ref_idx {
            gh_plans.push(mirrors::rank_download_urls(
                &probe_curl,
                &refs[ri].url,
                &ms.entries,
            ));
        }
    }

    let max_steps = if gh_plans.is_empty() {
        1
    } else {
        gh_plans.iter().map(|p| p.len()).max().unwrap_or(1).max(1)
    };
    let mut last_code = 0i32;
    for step in 0..max_steps {
        let mut vargs = base.clone();
        let mut parts: Vec<String> = Vec::new();
        for (ri, u) in refs.iter().enumerate() {
            if let Some(k) = gh_ref_idx.iter().position(|x| *x == ri) {
                let orig = &u.url;
                let (name, target) = gh_plans[k]
                    .get(step)
                    .cloned()
                    .unwrap_or_else(|| ("direct".to_string(), orig.clone()));
                apply_url(&mut vargs, u, &target);
                if target == *orig {
                    parts.push(format!("直连 {}", orig));
                } else {
                    parts.push(format!("镜像 {} {}", name, target));
                }
            } else {
                parts.push(format!("直连 {}", u.url));
            }
        }
        if !parts.is_empty() {
            if step == 0 {
                eprintln!("[net] {} -> {}", kind, parts.join(" | "));
            } else {
                eprintln!("[net] {} 回退第 {} 次 -> {}", kind, step + 1, parts.join(" | "));
            }
        }
        match Command::new(&real).args(&vargs).status() {
            Ok(st) if st.success() => return 0,
            Ok(st) => {
                last_code = exit_code(st);
                if step + 1 < max_steps {
                    eprintln!(
                        "[net] {} 第 {} 次尝试失败（退出码 {}），回退",
                        kind,
                        step + 1,
                        last_code
                    );
                }
            }
            Err(e) => {
                eprintln!("[net] 无法启动 {}: {}", real.display(), e);
                return 126;
            }
        }
    }
    last_code
}
