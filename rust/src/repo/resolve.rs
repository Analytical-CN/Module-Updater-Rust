//! 仓库模块地址解析：本地 json=/gh=、官方详情页解析与缓存回退。

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use crate::ctx::Paths;
use super::json::parse_json;
use super::local::{
    find_local_entry, find_local_entry_named, gh_key, json_key, load_manifest_cache,
    save_manifest_cache, LocalEntry, LocalSource, ManifestMeta,
};
use super::official::{curl_get, DETAIL_BASE};
use crate::util::{now_secs, read_text};

const RESOLVE_TTL: i64 = 12 * 3600;

pub(super) fn parse_manifest_json(text: &str) -> Option<(String, String, String)> {
    let j = parse_json(text).ok()?;
    let v = j.get("version").map(|x| x.as_str()).unwrap_or("");
    let c = j.get("versionCode").map(|x| x.as_i64()).unwrap_or(0);
    let z = j.get("zipUrl").map(|x| x.as_str()).unwrap_or("");
    if v.is_empty() || z.is_empty() {
        return None;
    }
    Some((
        v.to_string(),
        if c > 0 { c.to_string() } else { String::new() },
        z.to_string(),
    ))
}

/// 按当前镜像模式经统一探测引擎并发抓取 update.json 清单：各镜像短超时（≤4s）GET，
/// 校验为有效清单后取 versionCode 最大者（避免代理旧缓存），全部失败由引擎直连兜底一次。
/// 返回 (version, versionCode, zipUrl, 获胜镜像 ID)。
pub(super) fn fetch_manifest_url(paths: &Paths, url: &str) -> Option<(String, String, String, String)> {
    let st = crate::mirrors::load(&paths.conf_file, &paths.mode_file, &paths.ksud);
    let scratch = paths
        .repo_zip
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| std::path::PathBuf::from("/data/local/tmp"));
    let validate = |h: &crate::probe::Hit| {
        let text = String::from_utf8_lossy(&h.body);
        parse_manifest_json(&text).is_some()
    };
    let hits = crate::probe::probe(
        &paths.curl,
        &crate::probe::Spec {
            url,
            method: crate::probe::Method::Get,
            entries: &st.entries,
            timeout_min: 1,
            timeout_max: 4,
            stop: crate::probe::Stop::WaitAll { extra_ms: 500 },
            capture_body: true,
            direct_fallback: true,
            scratch: Some(&scratch),
            validate: &validate,
        },
    );
    let best = crate::probe::max_valid_by(&hits, |h| {
        let text = String::from_utf8_lossy(&h.body);
        parse_manifest_json(&text)
            .map(|(_, code, _)| code.parse::<i64>().unwrap_or(0))
            .unwrap_or(-1)
    })?;
    let text = String::from_utf8_lossy(&best.body);
    let (ver, code, zip) = parse_manifest_json(&text)?;
    Some((ver, code, zip, best.mirror_id.clone()))
}

pub(super) struct GhRelease {
    pub(super) tag: String,
    pub(super) zip: String,
    pub(super) published: String,
    pub(super) mirror: String,
}

/// 解析 GitHub `releases/latest` JSON：取 tag、发布时间，并在 zip 资产中选最合适的
/// （排除 debug，优先含 release/arm64/module 字样的资产）。
pub(super) fn parse_gh_release(text: &str) -> Option<GhRelease> {
    let j = parse_json(text).ok()?;
    let tag = j.get("tag_name").map(|x| x.as_str()).unwrap_or("").to_string();
    if tag.is_empty() {
        return None;
    }
    let published = j
        .get("published_at")
        .map(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let assets = j.get("assets").map(|x| x.as_arr()).unwrap_or(&[]);
    let mut best: Option<(i32, String)> = None;
    for a in assets {
        let name = a.get("name").map(|x| x.as_str()).unwrap_or("");
        let url = a.get("browser_download_url").map(|x| x.as_str()).unwrap_or("");
        let low = name.to_ascii_lowercase();
        if url.is_empty() || !low.ends_with(".zip") || low.contains("debug") {
            continue;
        }
        let mut score = 0;
        if low.contains("release") {
            score += 4;
        }
        if low.contains("arm64") {
            score += 2;
        }
        if low.contains("module") {
            score += 1;
        }
        if best.as_ref().is_none_or(|(s, _)| score > *s) {
            best = Some((score, url.to_string()));
        }
    }
    let (_, zip) = best?;
    Some(GhRelease {
        tag,
        zip,
        published,
        mirror: String::new(),
    })
}

/// 经当前镜像模式经统一探测引擎请求 GitHub API `releases/latest`（短超时≤4s），
/// 选发布时间最新的有效结果；全部镜像失败由引擎直连兜底一次。URL 始终为原始 api.github.com。
pub(super) fn fetch_gh_release_info(paths: &Paths, repo: &str) -> Option<GhRelease> {
    let st = crate::mirrors::load(&paths.conf_file, &paths.mode_file, &paths.ksud);
    let url = format!("https://api.github.com/repos/{}/releases/latest", repo);
    let scratch = paths
        .repo_zip
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| std::path::PathBuf::from("/data/local/tmp"));
    let validate = |h: &crate::probe::Hit| {
        let text = String::from_utf8_lossy(&h.body);
        parse_gh_release(&text).is_some()
    };
    let hits = crate::probe::probe(
        &paths.curl,
        &crate::probe::Spec {
            url: &url,
            method: crate::probe::Method::Get,
            entries: &st.entries,
            timeout_min: 1,
            timeout_max: 4,
            stop: crate::probe::Stop::WaitAll { extra_ms: 500 },
            capture_body: true,
            direct_fallback: true,
            scratch: Some(&scratch),
            validate: &validate,
        },
    );
    let best = crate::probe::max_valid_by(&hits, |h| {
        let text = String::from_utf8_lossy(&h.body);
        parse_gh_release(&text)
            .map(|r| r.published)
            .unwrap_or_default()
    })?;
    let text = String::from_utf8_lossy(&best.body);
    let mut r = parse_gh_release(&text)?;
    r.mirror = best.mirror_id.clone();
    Some(r)
}

/// 解析 `gh=` 条目：只取最新 Release 的标签与 zip 资产地址（不下载资产，刷新轻量快速）。
/// 清单缓存不保存 versionCode；列表在标签与索引静态列一致时回退静态 versionCode，
/// 标签变化则清空，避免旧版本号造成误判降级。
pub(super) fn fetch_gh_release(paths: &Paths, repo: &str) -> Option<ManifestMeta> {
    let rel = fetch_gh_release_info(paths, repo)?;
    Some(ManifestMeta {
        ver: rel.tag,
        code: String::new(),
        zip: rel.zip,
        fetched: now_secs(),
        mirror: rel.mirror,
    })
}

/// 单请求文本抓取（批量刷新用）：按 `(模板, 镜像ID)` 顺序逐个单 curl（每次至多 1 个 curl 子进程），
/// 首个有效响应即返回；某模板明确 404 表示文件缺失，立即终止不再浪费后续请求。
/// 非 GitHub 地址固定直连。返回 `(响应文本, 生效镜像ID)`。
fn fetch_text_via(
    paths: &Paths,
    url: &str,
    templates: &[(String, String)],
    timeout_max: i64,
    scratch: &Path,
    validate: &dyn Fn(&str) -> bool,
) -> Option<(String, String)> {
    let list: Vec<(String, String)> = if crate::mirrors::is_github(url) {
        templates.to_vec()
    } else {
        vec![("{URL}".to_string(), "direct".to_string())]
    };
    let v = |h: &crate::probe::Hit| validate(&String::from_utf8_lossy(&h.body));
    for (tpl, mirror) in list {
        let ent = format!("{}|{}|3", mirror, tpl);
        let entries = [ent];
        let hits = crate::probe::probe(
            &paths.curl,
            &crate::probe::Spec {
                url,
                method: crate::probe::Method::Get,
                entries: &entries,
                timeout_min: 1,
                timeout_max,
                stop: crate::probe::Stop::FirstValid { settle_ms: 0 },
                capture_body: true,
                direct_fallback: false,
                scratch: Some(scratch),
                validate: &v,
            },
        );
        if let Some(h) = crate::probe::fastest_valid(&hits) {
            return Some((
                String::from_utf8_lossy(&h.body).into_owned(),
                h.mirror_id.clone(),
            ));
        }
        if hits.iter().any(|h| h.http_code == "404") {
            return None;
        }
    }
    None
}

/// 批量刷新专用：复用已选定的最快镜像模板抓 `update.json`（失败才顺序回退其余模板）。
pub(super) fn fetch_manifest_via(
    paths: &Paths,
    url: &str,
    templates: &[(String, String)],
    scratch: &Path,
) -> Option<(String, String, String, String)> {
    let (text, mirror) = fetch_text_via(paths, url, templates, 4, scratch, &|t| {
        parse_manifest_json(t).is_some()
    })?;
    let (ver, code, zip) = parse_manifest_json(&text)?;
    Some((ver, code, zip, mirror))
}

/// 批量刷新专用：复用已选定的最快镜像模板抓 GitHub `releases/latest`。
pub(super) fn fetch_gh_release_via(
    paths: &Paths,
    repo: &str,
    templates: &[(String, String)],
    scratch: &Path,
) -> Option<ManifestMeta> {
    let url = format!("https://api.github.com/repos/{}/releases/latest", repo);
    let (text, mirror) = fetch_text_via(paths, &url, templates, 4, scratch, &|t| {
        parse_gh_release(t).is_some()
    })?;
    let r = parse_gh_release(&text)?;
    Some(ManifestMeta {
        ver: r.tag,
        code: String::new(),
        zip: r.zip,
        fetched: now_secs(),
        mirror,
    })
}

/// 并发刷新本地索引中 `json=` 条目的清单与 `gh=` 条目的最新 Release 并写缓存：
/// 全部走镜像逻辑，单个失败保留旧缓存；同 URL/仓库去重，避免刷新拖到前端超时。
/// 解析详情页 HTML 里的 GitHub release zip 链接（优先非 log 包）。
pub(super) fn extract_zip_url(html: &str) -> Option<String> {
    let mut fallback: Option<String> = None;
    let mut from = 0usize;
    while let Some(pos) = html[from..].find("https://github.com/") {
        let start = from + pos;
        let rest = &html[start..];
        let end = rest
            .find(|c: char| c == '"' || c == '\'' || c == '<' || c == '>' || c.is_whitespace())
            .unwrap_or(rest.len());
        let u = &rest[..end];
        if u.contains("/releases/download/") && u.to_ascii_lowercase().ends_with(".zip") {
            let low = u.to_ascii_lowercase();
            if !low.contains("log.zip") && !low.contains("-log-") {
                return Some(u.to_string());
            }
            if fallback.is_none() {
                fallback = Some(u.to_string());
            }
        }
        from = start + 1;
    }
    fallback
}

pub(super) fn load_zip_cache(paths: &Paths) -> HashMap<String, (String, i64)> {
    let mut m = HashMap::new();
    for l in crate::util::split_lines(&read_text(&paths.repo_zip)) {
        let f: Vec<&str> = l.split('\t').collect();
        if f.len() >= 3 {
            m.insert(
                f[0].to_string(),
                (f[1].to_string(), f[2].parse().unwrap_or(0)),
            );
        }
    }
    m
}

/// 仓库条目选择：
/// - `Auto`：兼容旧行为（按 id 本地优先，本地没有则官方）；
/// - `Local { name }`：仅从本地索引取 `(id, name)` 精确匹配的条目（同 id 多变体不歧义）；
/// - `Official`：跳过本地索引，只走官方详情页解析（同 id 被本地别名占用时仍可装官方版）。
#[derive(Clone, Copy)]
pub enum RepoPick<'a> {
    Auto,
    Local { name: &'a str },
    Official,
}

/// 解析本地条目的下载地址（zip= 零网络；json=/gh= 经镜像实时解析缓存回退）。
fn resolve_local_entry(paths: &Paths, e: &LocalEntry) -> Result<String, String> {
    match &e.source {
        LocalSource::Zip(u) => Ok(u.clone()),
        LocalSource::Json(u) => {
            let key = json_key(u);
            if let Some((ver, code, zip, mirror)) = fetch_manifest_url(paths, u) {
                let mut cache = load_manifest_cache(paths);
                cache.insert(
                    key.clone(),
                    ManifestMeta {
                        ver,
                        code,
                        zip: zip.clone(),
                        fetched: now_secs(),
                        mirror,
                    },
                );
                save_manifest_cache(paths, &cache);
                return Ok(zip);
            }
            if let Some(m) = load_manifest_cache(paths).get(&key) {
                if !m.zip.is_empty() {
                    return Ok(m.zip.clone());
                }
            }
            Err(format!("{} 的更新清单暂不可用，请稍后重试", e.name))
        }
        LocalSource::Gh(repo) => {
            let key = gh_key(repo);
            if let Some(m) = fetch_gh_release(paths, repo) {
                let mut cache = load_manifest_cache(paths);
                let zip = m.zip.clone();
                cache.insert(key, m);
                save_manifest_cache(paths, &cache);
                return Ok(zip);
            }
            if let Some(m) = load_manifest_cache(paths).get(&key) {
                if !m.zip.is_empty() {
                    return Ok(m.zip.clone());
                }
            }
            Err(format!(
                "{} 的 GitHub Release 暂不可用，请稍后重试",
                e.name
            ))
        }
    }
}

pub fn resolve_zip_pick(paths: &Paths, id: &str, pick: RepoPick<'_>) -> Result<String, String> {
    if id.is_empty() || !crate::scan_zips::safe_id(id) {
        return Err("非法模块 id".into());
    }
    let local = match pick {
        RepoPick::Auto => find_local_entry(paths, id),
        RepoPick::Local { name } => match find_local_entry_named(paths, id, Some(name)) {
            Some(e) => Some(e),
            None => {
                return Err(format!("本地索引未找到模块 {}（{}）", id, name));
            }
        },
        RepoPick::Official => None,
    };
    if let Some(e) = local {
        return resolve_local_entry(paths, &e);
    }
    // 官方索引详情页（12h zip 地址缓存）
    let mut cache = load_zip_cache(paths);
    if let Some((u, ts)) = cache.get(id) {
        if now_secs() - ts < RESOLVE_TTL {
            return Ok(u.clone());
        }
    }
    let tmp = format!("{}.tmp", paths.repo_zip.display());
    let url = format!("{}{}/", DETAIL_BASE, id);
    curl_get(&paths.curl, &url, Path::new(&tmp), 15, 512 * 1024)?;
    let html = read_text(Path::new(&tmp));
    let _ = fs::remove_file(&tmp);
    let z = extract_zip_url(&html).ok_or_else(|| "详情页未找到下载地址".to_string())?;
    cache.insert(id.to_string(), (z.clone(), now_secs()));
    let mut s = String::new();
    for (k, (v, ts)) in &cache {
        s.push_str(&format!("{}\t{}\t{}\n", k, v, ts));
    }
    let _ = fs::write(&paths.repo_zip, s.as_bytes());
    Ok(z)
}

pub fn resolve_zip(paths: &Paths, id: &str) -> Result<String, String> {
    resolve_zip_pick(paths, id, RepoPick::Auto)
}
