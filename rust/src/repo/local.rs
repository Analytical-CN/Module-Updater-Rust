//! 本地索引 `repo-indexes/*.conf` 解析、统一解析缓存与列表行组装。

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{mpsc, Arc, Mutex};

use crate::ctx::Paths;
use crate::util::{now_secs, read_text};

use super::{clean_line, push_repo_row};
use super::resolve::{
    fetch_gh_release_via, fetch_manifest_via, parse_gh_release, parse_manifest_json,
};

const LOCAL_INDEX_DIR: &str = "repo-indexes";

#[derive(Clone)]
pub(super) enum LocalSource {
    Zip(String),
    Json(String),
    /// GitHub 仓库 `owner/repo`：刷新时取最新 Release 的 zip 资产（无 updateJson 时使用）
    Gh(String),
}

/// 模块名称归一化：仅保留字母数字并转小写（屏蔽空格/标点/大小写差异）。
/// 用于同内核 id 多变体（如 zygisksu 的 Zygisk Next / NeoZygisk）的身份区分；
/// 归一后仍不同才视为两个模块。
pub(super) fn norm_module_name(s: &str) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        if ch.is_alphanumeric() {
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
        }
    }
    out
}

pub(super) fn same_module_name(a: &str, b: &str) -> bool {
    let na = norm_module_name(a);
    !na.is_empty() && na == norm_module_name(b)
}

#[derive(Clone)]
pub(super) struct LocalEntry {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) version: String,
    pub(super) version_code: String,
    pub(super) source: LocalSource,
    pub(super) authors: String,
    pub(super) summary: String,
    pub(super) updated: String,
}

#[derive(Clone)]
pub(super) struct ManifestMeta {
    pub(super) ver: String,
    pub(super) code: String,
    pub(super) zip: String,
    pub(super) fetched: i64,
    /// 最近一次解析胜出的镜像稳定 ID（mirrors.conf 名称列；仅溯源）
    pub(super) mirror: String,
}

pub(super) fn manifest_cache_path(paths: &Paths) -> std::path::PathBuf {
    std::path::PathBuf::from(format!("{}.manifests", paths.repo_zip.display()))
}

pub(super) fn load_manifest_cache(paths: &Paths) -> HashMap<String, ManifestMeta> {
    let mut map = HashMap::new();
    for l in crate::util::split_lines(&read_text(&manifest_cache_path(paths))) {
        let f: Vec<&str> = l.split('\t').collect();
        if f.len() >= 5 && !f[0].is_empty() {
            // 统一缓存协议：key 带类型前缀 `json:<url>` / `gh:<owner>/<repo>`；
            // 兼容旧版裸 URL key（读入时迁移为 json: 前缀）。
            let key = if f[0].starts_with("http://") || f[0].starts_with("https://") {
                format!("json:{}", f[0])
            } else {
                f[0].to_string()
            };
            map.insert(
                key,
                ManifestMeta {
                    ver: f[1].to_string(),
                    code: f[2].to_string(),
                    zip: f[3].to_string(),
                    fetched: f[4].parse().unwrap_or(0),
                    mirror: f.get(5).copied().unwrap_or("").to_string(),
                },
            );
        }
    }
    map
}

pub(super) fn save_manifest_cache(paths: &Paths, cache: &HashMap<String, ManifestMeta>) {
    let mut keys: Vec<&String> = cache.keys().collect();
    keys.sort();
    let mut out = String::new();
    for k in keys {
        if let Some(m) = cache.get(k) {
            out.push_str(&format!(
                "{}\t{}\t{}\t{}\t{}\t{}\n",
                k, m.ver, m.code, m.zip, m.fetched, m.mirror
            ));
        }
    }
    let p = manifest_cache_path(paths);
    let tmp = format!("{}.tmp", p.display());
    if fs::write(&tmp, out.as_bytes()).is_ok() {
        let _ = fs::rename(&tmp, &p);
    }
}

pub(super) fn local_index_dir(paths: &Paths) -> std::path::PathBuf {
    paths.root.join(LOCAL_INDEX_DIR)
}

pub(super) fn valid_gh_repo(s: &str) -> bool {
    let mut it = s.split('/');
    let (Some(a), Some(b), None) = (it.next(), it.next(), it.next()) else {
        return false;
    };
    let ok = |x: &str| {
        !x.is_empty()
            && x.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    };
    ok(a) && ok(b)
}

pub(super) fn json_key(url: &str) -> String {
    format!("json:{}", url)
}

pub(super) fn gh_key(repo: &str) -> String {
    format!("gh:{}", repo)
}

/// 解析单行本地索引（`repo-indexes/*.conf`）：
/// `id|name|version|versionCode|source|authors|summary|updatedAt[|device]`
/// - `source`：`zip=<url>` 直接安装包地址；`json=<url>` update.json（安装时解析 zipUrl）；
///   `gh=<owner>/<repo>` 原仓库在 GitHub 且无 updateJson，刷新时取最新 Release 的 zip 资产
/// - 可选第 9 列 `device`：仅当本机 `ro.product.model`（`MU_MODEL` 可覆盖）匹配时生效
pub(super) fn parse_local_line(line: &str) -> Option<(LocalEntry, String)> {
    let s = line.trim();
    if s.is_empty() || s.starts_with('#') {
        return None;
    }
    let f: Vec<&str> = s.split('|').map(str::trim).collect();
    if f.len() < 8 {
        return None;
    }
    let id = f[0];
    if id.is_empty() || !crate::scan_zips::safe_id(id) {
        return None;
    }
    if !f[3].is_empty() && !f[3].chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let (kind, uri) = f[4].split_once('=')?;
    let source = if kind == "gh" {
        if !valid_gh_repo(uri) {
            return None;
        }
        LocalSource::Gh(uri.to_string())
    } else {
        if !(uri.starts_with("https://") || uri.starts_with("http://")) {
            return None;
        }
        match kind {
            "zip" => LocalSource::Zip(uri.to_string()),
            "json" => LocalSource::Json(uri.to_string()),
            _ => return None,
        }
    };
    let device = f.get(8).copied().unwrap_or("").to_string();
    let name = if f[1].is_empty() {
        id.to_string()
    } else {
        clean_line(f[1])
    };
    let entry = LocalEntry {
        id: id.to_string(),
        name,
        version: clean_line(f[2]),
        version_code: f[3].to_string(),
        source,
        authors: clean_line(f[5]),
        summary: clean_line(f[6]),
        updated: clean_line(f[7]),
    };
    Some((entry, device))
}

/// 重复身份（同 id 同归一化 name）时的胜者判定：
/// 双方 `versionCode` 都能解析为非负整数且新值更大 → 后条顶替先条；
/// 相等、或任一方 versionCode 缺失/非法 → 保持先出现的（文件序稳定语义，
/// 手工精选文件天然排在官方索引之前）。
fn should_replace(old_code: &str, new_code: &str) -> bool {
    match (old_code.parse::<u64>(), new_code.parse::<u64>()) {
        (Ok(a), Ok(b)) => b > a,
        _ => false,
    }
}

/// 读取模块目录 `repo-indexes/*.conf` 的全部本地索引（文件名排序、文件内行序）：
/// 过滤设备不匹配条目；身份 = `(id, 归一化 name)`，同 id 不同名视为两个模块，
/// 同 id 同名去重——versionCode 更高者胜出并**原地顶替**（列表位置不变，
/// 其余情况保持先出现的条目）。
///
/// 运行时自动同步生成的 MMA 索引（`paths.repo_auto`，见 `repo/autosync.rs`）在全部
/// 随包 conf 之后并入：同身份更高 versionCode 原地顶替、新条目追加在末尾；
/// 文件缺失/损坏静默忽略，随包索引始终可离线兜底。
pub(super) fn load_local_index(paths: &Paths) -> Vec<LocalEntry> {
    let dir = local_index_dir(paths);
    let mut files: Vec<std::path::PathBuf> = match fs::read_dir(&dir) {
        Ok(rd) => rd
            .filter_map(|e| e.ok().map(|x| x.path()))
            .filter(|p| p.is_file() && p.extension().and_then(|x| x.to_str()) == Some("conf"))
            .collect(),
        Err(_) => Vec::new(),
    };
    files.sort();
    let model = device_model();
    let mut out: Vec<LocalEntry> = Vec::new();
    // 身份 → 在 out 中的占位下标；重复时按 versionCode 判定是否顶替
    let mut seen: HashMap<(String, String), usize> = HashMap::new();
    let mma_ready = auto_index_ready(&paths.repo_auto);
    let mmr_ready = auto_index_ready(&paths.repo_auto_mmr);
    for fp in files {
        // 自动同步快照就绪时，对应随包索引仅作离线种子不再并入（MMA→magisk-alt，
        // MMR→magisk-official）：上游删除/改名不会留下静态旧行或双行。
        if let Some(name) = fp.file_name().and_then(|x| x.to_str()) {
            if (name == "magisk-alt.conf" && mma_ready)
                || (name == "magisk-official.conf" && mmr_ready)
            {
                continue;
            }
        }
        load_index_file(&fp, &model, &mut out, &mut seen);
    }
    if mma_ready {
        load_index_file(&paths.repo_auto, &model, &mut out, &mut seen);
    }
    if mmr_ready {
        load_index_file(&paths.repo_auto_mmr, &model, &mut out, &mut seen);
    }
    out
}

/// 自动索引快照就绪判定：索引文件与状态文件同时存在（一次完整同步成功写入）。
fn auto_index_ready(path: &std::path::Path) -> bool {
    path.is_file()
        && std::path::PathBuf::from(format!("{}.state", path.display())).is_file()
}

fn load_index_file(
    fp: &std::path::Path,
    model: &str,
    out: &mut Vec<LocalEntry>,
    seen: &mut HashMap<(String, String), usize>,
) {
    let text = read_text(fp);
    for line in crate::util::split_lines(&text) {
        let Some((e, device)) = parse_local_line(line) else {
            continue;
        };
        if !device.is_empty() && device != model {
            continue;
        }
        let key = (e.id.clone(), norm_module_name(&e.name));
        match seen.get(&key) {
            None => {
                seen.insert(key, out.len());
                out.push(e);
            }
            Some(&idx) => {
                if should_replace(&out[idx].version_code, &e.version_code) {
                    out[idx] = e;
                }
            }
        }
    }
}

pub(super) fn find_local_entry(paths: &Paths, id: &str) -> Option<LocalEntry> {
    load_local_index(paths).into_iter().find(|e| e.id == id)
}

/// 按 `(id, name)` 精确匹配本地条目（同名归一后比较）；`name=None` 等价按 id 取首个。
pub(super) fn find_local_entry_named(
    paths: &Paths,
    id: &str,
    name: Option<&str>,
) -> Option<LocalEntry> {
    load_local_index(paths).into_iter().find(|e| {
        e.id == id && name.is_none_or(|n| same_module_name(&e.name, n))
    })
}

/// 当前设备型号（`ro.product.model`）；`MU_MODEL` 环境变量可覆盖（测试）。
pub(super) fn device_model() -> String {
    if let Ok(v) = std::env::var("MU_MODEL") {
        let t = v.trim();
        if !t.is_empty() {
            return t.to_string();
        }
    }
    if let Ok(o) = Command::new("/system/bin/getprop")
        .arg("ro.product.model")
        .output()
    {
        if o.status.success() {
            let t = String::from_utf8_lossy(&o.stdout).trim().to_string();
            if !t.is_empty() {
                return t;
            }
        }
    }
    String::new()
}

/// gh Release 标签与索引静态版本是否属于同一版本：Release 标签通常省略 module.prop
/// 版本串末尾的 `(版本号)` 说明（如静态 `v2.2.3 (7982)` ↔ 标签 `v2.2.3`）。
/// 比较时循环去掉尾部括号说明、前导 `v/V` 并转小写；一致时静态 versionCode 可兜底为
/// 列表目标版本号（避免 WebUI 在 versionCode 缺失时把同版本误判为可更新/降级）。
pub(super) fn same_version_label(a: &str, b: &str) -> bool {
    fn norm(s: &str) -> String {
        let mut base = s.trim();
        loop {
            let t = base.trim_end();
            if !t.ends_with(')') {
                base = t;
                break;
            }
            let Some(i) = t.rfind('(') else {
                base = t;
                break;
            };
            let head = t[..i].trim_end();
            if head.is_empty() {
                base = t;
                break;
            }
            base = head;
        }
        let mut t = base.trim();
        if t.len() > 1
            && (t.starts_with('v') || t.starts_with('V'))
            && t.as_bytes()[1].is_ascii_digit()
        {
            t = &t[1..];
        }
        t.to_lowercase()
    }
    let x = norm(a);
    let y = norm(b);
    !x.is_empty() && x == y
}

pub(super) fn push_local_row(
    out: &mut String,
    paths: &Paths,
    e: &LocalEntry,
    cache: &HashMap<String, ManifestMeta>,
    peers: &HashMap<String, Vec<String>>,
) {
    let mut version = e.version.clone();
    let mut code = e.version_code.clone();
    let cache_key = match &e.source {
        LocalSource::Json(u) => Some(json_key(u)),
        LocalSource::Gh(r) => Some(gh_key(r)),
        LocalSource::Zip(_) => None,
    };
    if let Some(k) = cache_key {
        if let Some(m) = cache.get(&k) {
            let is_gh = matches!(&e.source, LocalSource::Gh(_));
            if !m.ver.is_empty() {
                version = m.ver.clone();
            }
            if !m.code.is_empty() {
                code = m.code.clone();
            } else if is_gh && !same_version_label(&version, &e.version) {
                // gh= 只解析 Release 标签与 zip 地址，不下载资产；标签变化后旧 versionCode
                // 不再可信，清空交给 WebUI 不做降级判定（静态列仅在标签一致时兜底）。
                code.clear();
            }
        }
    }
    let summary: String = e.summary.chars().take(200).collect();
    push_repo_row(
        out,
        paths,
        &e.id,
        &e.name,
        &version,
        &code,
        &e.authors,
        0,
        &e.updated,
        false,
        &summary,
        true,
        peers,
    );
}

/// 动态源刷新任务（按 key 去重）。
#[derive(Clone)]
enum RefreshJob {
    Json(String),
    Gh(String),
}
impl RefreshJob {
    fn key(&self) -> String {
        match self {
            RefreshJob::Json(u) => json_key(u),
            RefreshJob::Gh(r) => gh_key(r),
        }
    }
    fn url(&self) -> String {
        match self {
            RefreshJob::Json(u) => u.clone(),
            RefreshJob::Gh(r) => format!("https://api.github.com/repos/{}/releases/latest", r),
        }
    }
}

/// 为某类动态源（json 清单 / gh Release）选出模板顺序：先探测样本地址取最快有效镜像，
/// 其模板排首位，其余镜像按配置顺序兜底，最后直达直连。json 与 gh 的样本域名不同
/// （raw.githubusercontent.com / github.com vs api.github.com），需各自选择以免镜像不兼容。
fn pick_templates(
    paths: &Paths,
    entries: &[String],
    scratch: &Path,
    surl: &str,
    is_gh: bool,
) -> Vec<(String, String)> {
    let mut templates: Vec<(String, String)> = Vec::new(); // (模板, 镜像 ID)
    let validate = |h: &crate::probe::Hit| {
        let t = String::from_utf8_lossy(&h.body);
        if is_gh {
            parse_gh_release(&t).is_some()
        } else {
            parse_manifest_json(&t).is_some()
        }
    };
    let hits = crate::probe::probe(
        &paths.curl,
        &crate::probe::Spec {
            url: surl,
            method: crate::probe::Method::Get,
            entries,
            timeout_min: 1,
            timeout_max: 4,
            stop: crate::probe::Stop::FirstValid { settle_ms: 50 },
            capture_body: true,
            direct_fallback: true,
            scratch: Some(scratch),
            validate: &validate,
        },
    );
    if let Some(best) = crate::probe::fastest_valid(&hits) {
        let tpl = if best.template.is_empty() {
            "{URL}".to_string()
        } else {
            best.template.clone()
        };
        templates.push((tpl, best.mirror_id.clone()));
    }
    // 其余镜像按配置顺序兜底
    for ent in crate::probe::effective_entries(surl, entries) {
        let (name, tpl, _) = crate::mirrors::parse_entry(&ent);
        if !name.is_empty() && !templates.iter().any(|(t, _)| t == &tpl) {
            templates.push((tpl, name));
        }
    }
    if !templates.iter().any(|(t, _)| t == "{URL}") {
        templates.push(("{URL}".to_string(), "direct".to_string()));
    }
    templates
}

/// 并发刷新本地索引中 `json=` 条目的清单与 `gh=` 条目的最新 Release 并写缓存：
/// - json 清单与 gh Release 各选一次最快镜像模板（并行探测），后续请求只用对应模板单 curl
///   （失败才顺序回退其余模板；明确 404 即停），避免每个源都对全部镜像做 WaitAll 探测；
/// - 有界工作池（`REFRESH_WORKERS`）共享任务队列，请求数受控、不因索引扩充无限开线程；
/// - 单个失败保留旧缓存；同 URL/仓库去重；请求完成后合并最新缓存再写盘。
pub(super) fn refresh_local_manifests(paths: &Paths) {
    const REFRESH_WORKERS: usize = 6;
    let locals = load_local_index(paths);
    let mut jobs: Vec<RefreshJob> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    let mut add_job = |job: RefreshJob| {
        let k = job.key();
        if !seen.contains(&k) {
            seen.push(k);
            jobs.push(job);
        }
    };
    for e in &locals {
        match &e.source {
            LocalSource::Json(u) => add_job(RefreshJob::Json(u.clone())),
            LocalSource::Gh(r) => add_job(RefreshJob::Gh(r.clone())),
            LocalSource::Zip(_) => {}
        }
    }
    drop(add_job);
    if jobs.is_empty() {
        return;
    }
    let st = crate::mirrors::load(&paths.conf_file, &paths.mode_file, &paths.ksud);
    let scratch = paths
        .repo_zip
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("/data/local/tmp"));
    let _ = fs::create_dir_all(&scratch);

    let direct_tpl = || vec![("{URL}".to_string(), "direct".to_string())];
    let json_sample = jobs.iter().find_map(|j| match j {
        RefreshJob::Json(u) if crate::mirrors::is_github(u) => Some(u.clone()),
        _ => None,
    });
    let gh_sample = jobs
        .iter()
        .find_map(|j| match j {
            RefreshJob::Gh(_) => Some(j.url()),
            _ => None,
        });
    // 1) json / gh 两类镜像模板并行探测（最多 2 次探测，非请求数线性增长）
    let (json_tpl, gh_tpl) = match (json_sample, gh_sample) {
        (Some(ju), Some(gu)) => {
            let p1 = paths.clone();
            let e1 = st.entries.clone();
            let sc1 = scratch.clone();
            let h = crate::util::spawn_small(move || pick_templates(&p1, &e1, &sc1, &ju, false));
            let ghv = pick_templates(paths, &st.entries, &scratch, &gu, true);
            (h.join().unwrap_or_else(|_| direct_tpl()), ghv)
        }
        (Some(ju), None) => (
            pick_templates(paths, &st.entries, &scratch, &ju, false),
            direct_tpl(),
        ),
        (None, Some(gu)) => (
            direct_tpl(),
            pick_templates(paths, &st.entries, &scratch, &gu, true),
        ),
        (None, None) => (direct_tpl(), direct_tpl()),
    };
    let json_tpl = Arc::new(json_tpl);
    let gh_tpl = Arc::new(gh_tpl);

    // 2) 有界工作池：共享任务队列，每个请求全程至多 1 个 curl 子进程
    let (jtx, jrx) = mpsc::channel::<RefreshJob>();
    for j in &jobs {
        let _ = jtx.send(j.clone());
    }
    drop(jtx);
    let jrx = Arc::new(Mutex::new(jrx));
    let (rtx, rrx) =
        mpsc::channel::<(String, Option<(String, String, String, String)>)>();
    let paths_arc = Arc::new(paths.clone());
    let scratch_arc = Arc::new(scratch);
    let mut handles = Vec::new();
    for _ in 0..REFRESH_WORKERS.min(jobs.len()) {
        let jrx = jrx.clone();
        let rtx = rtx.clone();
        let paths = paths_arc.clone();
        let json_tpl = json_tpl.clone();
        let gh_tpl = gh_tpl.clone();
        let scratch = scratch_arc.clone();
        handles.push(crate::util::spawn_small(move || loop {
            let job = match jrx.lock() {
                Ok(g) => match g.recv() {
                    Ok(j) => j,
                    Err(_) => break,
                },
                Err(_) => break,
            };
            let key = job.key();
            let r = match job {
                RefreshJob::Json(u) => fetch_manifest_via(&paths, &u, &json_tpl, &scratch),
                RefreshJob::Gh(repo) => fetch_gh_release_via(&paths, &repo, &gh_tpl, &scratch)
                    .map(|m| (m.ver, m.code, m.zip, m.mirror)),
            };
            if rtx.send((key, r)).is_err() {
                break;
            }
        }));
    }
    drop(rtx);
    let mut results: Vec<(String, (String, String, String, String))> = Vec::new();
    for (key, r) in rrx {
        if let Some(v) = r {
            results.push((key, v));
        }
    }
    for h in handles {
        let _ = h.join();
    }
    if results.is_empty() {
        return;
    }
    let now = now_secs();
    // 请求完成后读取最新缓存再合并，避免与另一端刷新互相覆盖
    let mut cache = load_manifest_cache(paths);
    let mut changed = false;
    for (key, (ver, code, zip, mirror)) in results {
        if !ver.is_empty() && !zip.is_empty() {
            cache.insert(
                key,
                ManifestMeta {
                    ver,
                    code,
                    zip,
                    fetched: now,
                    mirror,
                },
            );
            changed = true;
        }
    }
    if changed {
        save_manifest_cache(paths, &cache);
    }
}

/// 统计本地索引动态源（`json=`/`gh=`）中缓存缺失或已超过 `ttl_secs` 的条目数（按缓存 key 去重）。
pub(super) fn stale_source_count(paths: &Paths, ttl_secs: i64) -> usize {
    let locals = load_local_index(paths);
    let cache = load_manifest_cache(paths);
    let now = now_secs();
    let mut keys: Vec<String> = Vec::new();
    for e in &locals {
        let key = match &e.source {
            LocalSource::Json(u) => json_key(u),
            LocalSource::Gh(r) => gh_key(r),
            LocalSource::Zip(_) => continue,
        };
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    keys.iter()
        .filter(|k| match cache.get(*k) {
            Some(m) => {
                m.zip.is_empty() || m.fetched <= 0 || ttl_secs <= 0 || now - m.fetched >= ttl_secs
            }
            None => true,
        })
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn should_replace_only_on_higher_valid_code() {
        // 后条更高 → 顶替；相等/更低 → 保留先条
        assert!(should_replace("100", "200"));
        assert!(!should_replace("200", "100"));
        assert!(!should_replace("200", "200"));
        // 任一方 versionCode 缺失或非法 → 无法比较，保持先条
        assert!(!should_replace("", "200"));
        assert!(!should_replace("200", ""));
        assert!(!should_replace("abc", "200"));
        assert!(!should_replace("200", "-1"));
        // 大 versionCode（如 LSPosed 7982）不溢出
        assert!(should_replace("7981", "7982"));
    }

    /// 最小 Paths：仅 root 指向临时目录，其余字段空置。
    fn test_paths(dir: &std::path::Path) -> Paths {
        Paths {
            root: dir.to_path_buf(),
            modules_dir: PathBuf::new(),
            modules_update_dir: PathBuf::new(),
            ksud: PathBuf::new(),
            curl: PathBuf::new(),
            tmp_dir: PathBuf::new(),
            state_file: PathBuf::new(),
            result_file: PathBuf::new(),
            stream_file: PathBuf::new(),
            lock_dir: PathBuf::new(),
            opt_file: PathBuf::new(),
            mode_file: PathBuf::new(),
            conf_file: PathBuf::new(),
            zip_manifest: PathBuf::new(),
            zip_cache: PathBuf::new(),
            zip_state: PathBuf::new(),
            zip_stop: PathBuf::new(),
            inst_state: PathBuf::new(),
            repo_index: PathBuf::new(),
            repo_zip: PathBuf::new(),
            repo_auto: PathBuf::new(),
            repo_auto_mmr: PathBuf::new(),
            changelog_file: PathBuf::new(),
            boot_check_file: PathBuf::new(),
            lsp_hook_file: PathBuf::new(),
            no_interactive_file: PathBuf::new(),
            support_file: PathBuf::new(),
            dev_build_file: PathBuf::new(),
        }
    }

    fn temp_root(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "mu_local_test_{}_{}",
            tag,
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("repo-indexes")).unwrap();
        d
    }

    #[test]
    fn duplicate_identity_higher_code_replaces_in_place() {
        let root = temp_root("replace");
        let idx = root.join("repo-indexes");
        // a.conf 先出现（低版本），b.conf 后出现（高版本）→ 后者顶替前者
        std::fs::write(
            idx.join("a.conf"),
            "m1|Old Name|v1|100|json=https://example.com/a.json|A|旧简介|2026-01-01\nm2|Solo|v1|5|zip=https://example.com/solo.zip|A||\n",
        )
        .unwrap();
        std::fs::write(
            idx.join("b.conf"),
            "m1|old name|v2|200|gh=example/old|B|新简介|2026-12-01\n",
        )
        .unwrap();
        let out = load_local_index(&test_paths(&root));
        assert_eq!(out.len(), 2, "同 id 同名去重后只保留一条 m1");
        // 归一化 name 相同（old name == Old Name），高 versionCode 顶替
        assert_eq!(out[0].version_code, "200");
        assert_eq!(out[0].version, "v2");
        // 占位不变：m1 仍在列表首位，m2 次序不受影响
        assert_eq!(out[1].id, "m2");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn duplicate_identity_lower_or_missing_code_keeps_first() {
        let root = temp_root("keep");
        let idx = root.join("repo-indexes");
        std::fs::write(
            idx.join("a.conf"),
            "m1|Mod|v1|300|json=https://example.com/a.json|A|先条|2026-01-01\n",
        )
        .unwrap();
        // 后条版本更低 → 不顶替；code 缺失 → 不顶替；不同名 → 并存
        std::fs::write(
            idx.join("b.conf"),
            "m1|Mod|v0|100|gh=example/low|B|低版本|2026-01-02\nm1|Mod|v9||gh=example/nocode|B|无code|2026-01-03\nm1|Renamed|v9|999|gh=example/other|B|别名并存|2026-01-04\n",
        )
        .unwrap();
        let out = load_local_index(&test_paths(&root));
        assert_eq!(out.len(), 2, "m1|Mod 保留先条，m1|Renamed 并存");
        assert_eq!(out[0].version_code, "300");
        assert_eq!(out[0].version, "v1");
        assert_eq!(out[1].name, "Renamed");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn auto_index_merges_after_package_conf() {
        let root = temp_root("auto");
        let idx = root.join("repo-indexes");
        std::fs::write(
            idx.join("a.conf"),
            "old_mma|MMA 模块|v1.0|10|json=https://example.com/a.json|A|旧|2026-01-01\nkeep|保持|v1|1|zip=https://example.com/k.zip|K|保持|2026-01-01\n",
        )
        .unwrap();
        // 自动同步文件：old_mma 更高版本 → 原地顶替（位置不变）；new_mma 追加末尾
        std::fs::write(
            root.join("auto.conf"),
            "# 自动索引\nold_mma|MMA 模块|v2.0|20|json=https://example.com/a.json|A|新|2026-02-01\nnew_mma|新模块|v1|5|json=https://example.com/n.json|B|新增|2026-02-02\n",
        )
        .unwrap();
        std::fs::write(
            root.join("auto.conf.state"),
            "",
        )
        .unwrap();
        let mut p = test_paths(&root);
        p.repo_auto = root.join("auto.conf");
        let out = load_local_index(&p);
        assert_eq!(out.len(), 3);
        assert_eq!(out[0].id, "old_mma");
        assert_eq!(out[0].version_code, "20");
        assert_eq!(out[0].summary, "新");
        assert_eq!(out[1].id, "keep", "原有条目占位不变");
        assert_eq!(out[2].id, "new_mma", "新条目追加末尾");
        // 自动状态文件缺失（未完成同步）/自动文件缺失 → 仅随包索引（离线兜底）
        std::fs::remove_file(root.join("auto.conf.state")).unwrap();
        let out2 = load_local_index(&p);
        assert_eq!(out2.len(), 2);
        assert_eq!(out2[0].version_code, "10");
        std::fs::remove_file(root.join("auto.conf")).unwrap();
        let out2 = load_local_index(&p);
        assert_eq!(out2.len(), 2);
        assert_eq!(out2[0].version_code, "10");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn auto_snapshot_supersedes_package_indexes() {
        let root = temp_root("authority");
        let idx = root.join("repo-indexes");
        std::fs::write(
            idx.join("magisk-alt.conf"),
            "mma_old|MMA 旧名|v1|1|json=https://example.com/old.json|A|旧|2026-01-01\n",
        )
        .unwrap();
        std::fs::write(
            idx.join("magisk-official.conf"),
            "mmr_old|MMR 旧名|v1||gh=Magisk-Modules-Repo/mmr_old|M|旧|2026-01-01\n",
        )
        .unwrap();
        let mut p = test_paths(&root);
        p.repo_auto = root.join("auto.conf");
        p.repo_auto_mmr = root.join("auto-mmr.conf");
        // 无自动快照：静态种子可见
        let out = load_local_index(&p);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].id, "mma_old");
        assert_eq!(out[1].id, "mmr_old");

        // MMA 快照就绪（索引 + 状态文件）：静态 magisk-alt 整份隐藏（含上游已删除旧行）
        std::fs::write(
            p.repo_auto.clone(),
            "mma_new|MMA 新名|v2|2|json=https://example.com/new.json|B|新|2026-02-01\n",
        )
        .unwrap();
        std::fs::write(root.join("auto.conf.state"), "").unwrap();
        let out = load_local_index(&p);
        let ids: Vec<&str> = out.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, vec!["mmr_old", "mma_new"]);

        // 只有索引文件、无状态文件 → 视为未完成同步，仍回退静态种子
        std::fs::remove_file(root.join("auto.conf.state")).unwrap();
        let out = load_local_index(&p);
        let ids: Vec<&str> = out.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, vec!["mma_old", "mmr_old"]);
        std::fs::write(root.join("auto.conf.state"), "").unwrap();

        // MMR 快照就绪：静态 magisk-official 整份隐藏
        std::fs::write(
            p.repo_auto_mmr.clone(),
            "mmr_new|MMR 新名|v2||gh=Magisk-Modules-Repo/mmr_new|M|新|2026-02-01\n",
        )
        .unwrap();
        std::fs::write(root.join("auto-mmr.conf.state"), "").unwrap();
        let out = load_local_index(&p);
        let ids: Vec<&str> = out.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, vec!["mma_new", "mmr_new"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn version_label_match_tolerates_build_suffix() {
        assert!(same_version_label("v2.2.3 (7982)", "v2.2.3"));
        assert!(same_version_label("v1.7.0 (172-9ce1894-release)", "V1.7.0"));
        assert!(same_version_label(" v2.4.0 (875) ", "v2.4.0"));
        assert!(same_version_label("ver2.0.0 (179)", "ver2.0.0"));
        assert!(same_version_label("2.0.0", "v2.0.0"));
        assert!(!same_version_label("v2.2.4", "v2.2.3 (7982)"));
        assert!(!same_version_label("ver2.1.0", "ver2.0.0 (179)"));
        assert!(!same_version_label("", "v1"));
        assert!(!same_version_label("(875)", "875"));
    }
}

