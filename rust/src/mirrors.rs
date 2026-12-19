//! 镜像表读取与 {URL} 展开（对应 core.sh 的 mu_mirrors_load / mu_mirror_tpl_set 等）。

use std::path::Path;

use crate::options::config_get;
use crate::util::{first_line, read_text, split_lines, strip_one_cr};

pub const DEFAULT_MIRRORS: &str = "direct|{URL}|3 gh-proxy|https://gh-proxy.com/{URL}|3 fastgit|https://fastgit.cc/{URL}|3 xsadwsd|https://xsadwsd.kdns.fr/{URL}|3 imciel|https://ghproxy.imciel.com/{URL}|3 gh-proxy-org|https://gh-proxy.org/{URL}|3";

pub const DEFAULT_CONF: &str = "# Module Updater 镜像表  ——  格式：名称|URL模板|超时秒
# {URL} 会被替换成模块 updateJson / zipUrl 的原始地址。
# 只有 GitHub / GitHubusercontent 地址才会走下面的代理镜像；其他地址固定直连。
# 用户可在 WebUI 里切换模式（auto / direct / 单个镜像），结果写到 mirror.mode。
# 默认代理于 2026-12 实测可用（gh-proxy / gh-proxy-org / fastgit / xsadwsd / imciel）；
# 可在 WebUI 自定义或恢复默认。
direct|{URL}|3
gh-proxy|https://gh-proxy.com/{URL}|3
fastgit|https://fastgit.cc/{URL}|3
xsadwsd|https://xsadwsd.kdns.fr/{URL}|3
imciel|https://ghproxy.imciel.com/{URL}|3
gh-proxy-org|https://gh-proxy.org/{URL}|3
";

/// 镜像测试探针：固定到 gitignore 仓库提交的 raw 小文件（内容稳定，用于校验代理返回的是真实内容而非 200 错误页）。
pub const PROBE_URL: &str = "https://raw.githubusercontent.com/github/gitignore/2dd7806f98e9d52e8568c52afe126c0721f38dcf/Global/macOS.gitignore";

/// 校验探针响应内容前缀（防止返回 200 HTML 错误页的镜像被误判为可用）。
const PROBE_PREFIX: &[u8] = b"# General\n.DS_Store\n";

/// 读取 mirrors.conf 的全部条目；文件缺失或为空时回退内置默认表。
pub fn all_entries(conf_file: &Path) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    if conf_file.is_file() {
        for raw in split_lines(&read_text(conf_file)) {
            let line = strip_one_cr(raw);
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let m = line.split('|').next().unwrap_or("");
            if !m.is_empty() {
                v.push(line.to_string());
            }
        }
    }
    if v.is_empty() {
        for line in DEFAULT_MIRRORS.split_whitespace() {
            if let Some(m) = line.split('|').next() {
                if !m.is_empty() {
                    v.push(line.to_string());
                }
            }
        }
    }
    v
}

#[derive(Default, Clone)]
pub struct MirrorsState {
    pub loaded: bool,
    pub mode: String,
    pub entries: Vec<String>,
}

/// 对应 mu_mirrors_load。返回的 entries 为指定模式下参与探测的条目（auto 为全部）。
pub fn load(conf_file: &Path, mode_file: &Path, ksud: &Path) -> MirrorsState {
    let mut mode = String::new();
    if mode_file.is_file() {
        mode = strip_one_cr(&first_line(mode_file)).to_string();
    }
    if mode.is_empty() {
        mode = config_get(ksud, "mirror_mode");
    }
    let all = all_entries(conf_file);
    let names: Vec<String> = all
        .iter()
        .filter_map(|l| l.split('|').next().map(|x| x.to_string()))
        .filter(|x| !x.is_empty())
        .collect();
    if mode != "auto" && !names.contains(&mode) {
        mode = "auto".to_string();
    }
    let entries: Vec<String> = if mode == "auto" {
        all
    } else {
        all.into_iter()
            .filter(|l| l.split('|').next() == Some(mode.as_str()))
            .collect()
    };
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

/// 校验并解析自定义镜像表文本；失败返回带行号的错误。
pub fn parse_conf_strict(text: &str) -> Result<Vec<(String, String, i64)>, String> {
    if text.len() > 4096 {
        return Err("配置过长（上限 4KB）".into());
    }
    let mut out: Vec<(String, String, i64)> = Vec::new();
    let mut names = std::collections::HashSet::new();
    for (ln, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = line.split('|').collect();
        if parts.len() != 3 {
            return Err(format!("第 {} 行：格式应为 名称|URL模板|超时秒", ln + 1));
        }
        let (name, tpl, tos) = (parts[0], parts[1], parts[2]);
        if name.is_empty()
            || name.len() > 24
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'.')
            || name == "auto"
        {
            return Err(format!("第 {} 行：镜像名非法或为保留字", ln + 1));
        }
        if !names.insert(name.to_string()) {
            return Err(format!("第 {} 行：镜像名重复", ln + 1));
        }
        if tpl == "{URL}" {
            // direct 直连模板
        } else {
            let ok_scheme = tpl.starts_with("https://") || tpl.starts_with("http://");
            if !ok_scheme
                || !tpl.contains("{URL}")
                || tpl
                    .chars()
                    .any(|c| c.is_whitespace() || c.is_control() || c == '|')
            {
                return Err(format!(
                    "第 {} 行：URL 模板必须是 http(s):// 且包含 {{{{URL}}}}",
                    ln + 1
                ));
            }
        }
        let to: i64 = tos
            .parse()
            .map_err(|_| format!("第 {} 行：超时秒必须是 1–30 的整数", ln + 1))?;
        if !(1..=30).contains(&to) {
            return Err(format!("第 {} 行：超时秒必须是 1–30 的整数", ln + 1));
        }
        out.push((name.to_string(), tpl.to_string(), to));
        if out.len() > 8 {
            return Err("镜像条目最多 8 条".into());
        }
    }
    if out.is_empty() {
        return Err("镜像表为空".into());
    }
    Ok(out)
}

/// 校验并原子写 mirrors.conf；失败不改文件。
pub fn set_conf(conf_file: &Path, text: &str) -> Result<(), String> {
    parse_conf_strict(text)?;
    let mut body = text.trim_end().to_string();
    body.push('\n');
    let tmp = format!("{}.tmp", conf_file.display());
    std::fs::write(&tmp, body.as_bytes()).map_err(|_| "写入失败".to_string())?;
    std::fs::rename(&tmp, conf_file).map_err(|_| "写入失败".to_string())
}

pub fn reset_conf(conf_file: &Path) -> Result<(), String> {
    let tmp = format!("{}.tmp", conf_file.display());
    std::fs::write(&tmp, DEFAULT_CONF.as_bytes()).map_err(|_| "写入失败".to_string())?;
    std::fs::rename(&tmp, conf_file).map_err(|_| "写入失败".to_string())
}

/// 并发测速：每镜像请求固定提交的探针并校验响应内容（排除 200 错误页），输出 TSV 行。
pub fn test_entries(curl: &Path, entries: &[String]) -> Vec<String> {
    let mut handles = Vec::new();
    for ent in entries {
        let (name, tpl, timeout) = parse_entry(ent);
        if name.is_empty() {
            continue;
        }
        let u = expand(&tpl, PROBE_URL);
        let curl = curl.to_path_buf();
        handles.push((
            name,
            crate::util::spawn_small(move || {
                let t0 = std::time::Instant::now();
                let out = std::process::Command::new(&curl)
                    .arg("-4")
                    .arg("-sS")
                    .arg("-L")
                    .arg("-m")
                    .arg(timeout.clamp(1, 10).to_string())
                    .arg("-w")
                    .arg("\n__MU_META__%{http_code} %{time_total}")
                    .arg(&u)
                    .stdin(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .output();
                let dt = t0.elapsed().as_millis() as i64;
                match out {
                    Ok(o) if o.status.success() => {
                        let raw = o.stdout;
                        let marker = b"__MU_META__";
                        let pos = raw.windows(marker.len()).rposition(|w| w == marker);
                        let (body, meta) = match pos {
                            Some(i) => (
                                &raw[..i],
                                String::from_utf8_lossy(&raw[i + marker.len()..]).into_owned(),
                            ),
                            None => (&raw[..0], String::new()),
                        };
                        let mut it = meta.split_whitespace();
                        let code = it.next().unwrap_or("000").to_string();
                        let tm = it.next().unwrap_or("");
                        let ms = crate::util::to_ms(tm).min(dt.max(1));
                        let http_ok = code.starts_with('2') || code.starts_with('3');
                        if pos.is_none() {
                            return (false, 0, "badbody".to_string());
                        }
                        let content_ok = body.len() >= 16
                            && body.len() <= 4096
                            && body.starts_with(PROBE_PREFIX);
                        if http_ok && !content_ok {
                            return (false, ms, "badbody".to_string());
                        }
                        let ok = http_ok && content_ok;
                        (ok, ms, code)
                    }
                    _ => (false, 0, "000".to_string()),
                }
            }),
        ));
    }
    let mut lines = Vec::new();
    for (name, h) in handles {
        let (ok, ms, code) = h.join().unwrap_or((false, 0, "000".into()));
        lines.push(if ok {
            format!("{}\tOK\t{}\t{}", name, ms, code)
        } else {
            format!("{}\tFAIL\t0\t{}", name, code)
        });
    }
    lines
}

/// 打开 GitHub 页面时选择最快镜像：按当前镜像模式并发 GET 探活（2xx/3xx 有效），
/// 返回最先有效响应的 (镜像名, 展开地址)；全部失败返回 None（调用方回退原地址）。
/// 仅单条 direct 模式零请求直接返回原地址。
pub fn pick_open_url(curl: &Path, url: &str, entries: &[String]) -> Option<(String, String)> {
    if entries.len() == 1 {
        let (name, tpl, _) = parse_entry(&entries[0]);
        if name == "direct" && tpl == "{URL}" {
            return Some((name, url.to_string()));
        }
    }
    let (tx, rx) = std::sync::mpsc::channel::<(String, String)>();
    let mut spawned = 0usize;
    for ent in entries {
        let (name, tpl, timeout) = parse_entry(ent);
        if name.is_empty() {
            continue;
        }
        let target = expand(&tpl, url);
        let tx = tx.clone();
        let curl = curl.to_path_buf();
        spawned += 1;
        crate::util::spawn_small(move || {
            let out = std::process::Command::new(&curl)
                .arg("-4")
                .arg("-sS")
                .arg("-L")
                .arg("-m")
                .arg(timeout.clamp(2, 8).to_string())
                .arg("-o")
                .arg("/dev/null")
                .arg("-w")
                .arg("%{http_code}")
                .arg(&target)
                .stdin(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .output();
            if let Ok(o) = out {
                if o.status.success() {
                    let code = String::from_utf8_lossy(&o.stdout);
                    let code = code.trim();
                    if code.starts_with('2') || code.starts_with('3') {
                        let _ = tx.send((name.clone(), target.clone()));
                    }
                }
            }
        });
    }
    drop(tx);
    if spawned == 0 {
        return None;
    }
    rx.recv().ok()
}
