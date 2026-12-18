//! 镜像表读取与 {URL} 展开（对应 core.sh 的 mu_mirrors_load / mu_mirror_tpl_set 等）。

use std::path::Path;

use crate::options::config_get;
use crate::util::{first_line, read_text, split_lines, strip_one_cr};

pub const DEFAULT_MIRRORS: &str = "direct|{URL}|3 gh-proxy|https://gh-proxy.com/{URL}|3 ghfast|https://ghfast.top/{URL}|3 moeyy|https://github.moeyy.xyz/{URL}|3 gitmirror|https://hub.gitmirror.com/{URL}|3";

/// 允许的镜像模式白名单。
pub fn valid_mode(m: &str) -> bool {
    matches!(
        m,
        "auto" | "direct" | "gh-proxy" | "ghfast" | "moeyy" | "gitmirror"
    )
}

#[derive(Default, Clone)]
pub struct MirrorsState {
    pub loaded: bool,
    pub mode: String,
    pub entries: Vec<String>,
}

/// 对应 mu_mirrors_load。
pub fn load(conf_file: &Path, mode_file: &Path, ksud: &Path) -> MirrorsState {
    let mut mode = String::new();
    if mode_file.is_file() {
        mode = strip_one_cr(&first_line(mode_file)).to_string();
    }
    if mode.is_empty() {
        mode = config_get(ksud, "mirror_mode");
    }
    if !valid_mode(&mode) {
        mode = "auto".to_string();
    }
    let mut entries: Vec<String> = Vec::new();
    if conf_file.is_file() {
        let content = read_text(conf_file);
        for raw in split_lines(&content) {
            let line = strip_one_cr(raw);
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let m = line.split('|').next().unwrap_or("");
            if m.is_empty() {
                continue;
            }
            if mode != "auto" && m != mode {
                continue;
            }
            entries.push(line.to_string());
        }
    } else {
        for line in DEFAULT_MIRRORS.split_whitespace() {
            let m = line.split('|').next().unwrap_or("");
            if mode != "auto" && m != mode {
                continue;
            }
            entries.push(line.to_string());
        }
    }
    MirrorsState {
        loaded: true,
        mode,
        entries,
    }
}

/// 取某镜像的 URL 模板；找不到返回 None（调用方回退 {URL}）。
pub fn mirror_tpl(entries: &[String], name: &str) -> Option<String> {
    for ent in entries {
        let m = ent.split('|').next().unwrap_or("");
        if m != name {
            continue;
        }
        let rest = match ent.find('|') {
            Some(i) => &ent[i + 1..],
            None => ent.as_str(),
        };
        let tpl = match rest.rfind('|') {
            Some(i) => &rest[..i],
            None => rest,
        };
        return Some(tpl.to_string());
    }
    None
}

/// 纯文本替换 {URL}（只替换第一次出现），不会把 URL 里的 & 当特殊字符。
pub fn expand(tpl: &str, url: &str) -> String {
    tpl.replacen("{URL}", url, 1)
}

/// 代理镜像只对 GitHub / GitHubusercontent 有意义。
pub fn is_github(url: &str) -> bool {
    url.contains("github.com") || url.contains("githubusercontent.com")
}

/// 解析一条镜像表条目：返回 (名称, URL 模板, 超时秒)。
pub fn parse_entry(ent: &str) -> (String, String, i64) {
    let (m, rest) = match ent.find('|') {
        Some(i) => (&ent[..i], &ent[i + 1..]),
        None => (ent, ent),
    };
    let (tpl, to_s) = match rest.rfind('|') {
        Some(i) => (&rest[..i], &rest[i + 1..]),
        None => (rest, rest),
    };
    let to = crate::util::parse_digits(to_s).unwrap_or(3);
    let tpl = if tpl.is_empty() { "{URL}" } else { tpl };
    (m.to_string(), tpl.to_string(), to)
}
