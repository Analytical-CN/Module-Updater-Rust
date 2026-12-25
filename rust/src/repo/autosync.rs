//! 本地索引自动同步（`mu repo sync`）：运行时从上游清单生成/更新本地索引，
//! 免去手动重跑脚本 + 发版；随包 `repo-indexes/*.conf` 始终保留为离线种子。
//!
//! 上游：
//! - KernelSU 官方清单 `modules.kernelsu.org/search/zh-CN.json` → 缓存到 `paths.repo_index`
//!   （`repo list` 的官方条目直接消费；`gh=` 直链行仍由随包 `ksu-official.conf` 提供）；
//! - Magisk-Modules-Alt-Repo（MMA）清单 `modules.json` → 按仓库拉取 `module.prop`
//!   并探测 `update.json`（仅收录有有效清单的仓库，且不与非 MMA 索引同 id），
//!   生成 `json=` 行写入 `paths.repo_auto`（`load_local_index` 在随包索引之后并入）。
//!
//! 并发与增量（控制多请求并发，避免拖慢 UI 与设备）：
//! - 增量：以 MMA 清单的 `last_update` 为仓库版本，未变化仓库复用上次状态
//!   （`<auto>.state`），稳定后每次同步仅 1 个清单请求；失败不覆盖旧状态，下次重试；
//! - 模板复用：清单请求经统一探测引擎并发测速一次并记录获胜镜像模板，后续请求
//!   只复用该模板（单 curl），失败才按模板顺序切换；非 GitHub 地址始终直连；
//! - 仓库级并发上限 `WORKERS`（4），每个请求全程至多 1 个 curl 子进程；
//! - 后台分离进程执行（`repo sync --run`），WebUI 只调度 + 轻量轮询 `SYNC fresh`，
//!   不阻塞列表首屏与渲染。

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Write as _;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};

use crate::ctx::{Paths, MODULE_ID};
use crate::manifest::parse_prop_text;
use crate::util::{now_secs, read_text, spawn_small};

use super::json::parse_json;
use super::local::parse_local_line;
use super::resolve::{parse_gh_release, parse_manifest_json};
use super::refresh_official_cache;

const MMA_ORG: &str = "Magisk-Modules-Alt-Repo";
const MMA_MANIFEST_URL: &str =
    "https://raw.githubusercontent.com/Magisk-Modules-Alt-Repo/json/main/modules.json";
/// 可选 GitHub Token 时额外同步的 Magisk 旧官方库组织（release 资产走 gh= 行）。
const MMR_ORG: &str = "Magisk-Modules-Repo";
const MMR_API: &str = "https://api.github.com";
/// 自动索引新鲜期（秒）；到期后 WebUI 再次触发调度。
pub(super) const SYNC_TTL_DEFAULT: i64 = 12 * 3600;
/// 仓库级并发工作线程上限（每个请求内部只有 1 个 curl）。
const WORKERS: usize = 4;
/// 单请求超时上限（秒）。
const REQ_TIMEOUT_MAX: i64 = 6;

#[derive(Clone)]
struct MmaRepo {
    id: String,
    last_update: String,
    prop_url: String,
}

/// Magisk-Modules-Repo 组织下的仓库（Token 模式下自动发现）。
#[derive(Clone)]
struct MmrRepo {
    id: String,
    pushed_at: String,
    desc: String,
}

enum MmrOut {
    Ok { tag: String, published: String },
    Skip,
}

struct MmrRes {
    id: String,
    pushed_at: String,
    desc: String,
    out: Option<MmrOut>,
}

/// 同步元数据（`<auto>.meta`）：新鲜期 + 两类索引条数 / MMR 失败标记（供状态查询）。
#[derive(Default, Clone, Copy)]
struct SyncMeta {
    fetched: i64,
    count: i64,
    mmr: i64,
    mmr_err: i32,
}

#[derive(Clone, Default)]
struct RepoState {
    last_update: String,
    ok: bool,
    line: String,
}

enum Outcome {
    Ok(String),
    Skip,
}

struct JobRes {
    id: String,
    last_update: String,
    out: Option<Outcome>,
}

enum FetchRes {
    Ok(String),
    NotFound,
    /// 响应 2xx 但内容未通过校验（文件存在但无效，如 zipUrl 为空）
    Invalid,
    Fail,
}

pub(super) fn sync_lock_dir(paths: &Paths) -> PathBuf {
    PathBuf::from(format!("{}.sync", paths.lock_dir.display()))
}
fn meta_path(paths: &Paths) -> PathBuf {
    PathBuf::from(format!("{}.meta", paths.repo_auto.display()))
}
fn state_path(paths: &Paths) -> PathBuf {
    PathBuf::from(format!("{}.state", paths.repo_auto.display()))
}
fn mmr_path(paths: &Paths) -> PathBuf {
    paths.repo_auto_mmr.clone()
}
fn mmr_state_path(paths: &Paths) -> PathBuf {
    PathBuf::from(format!("{}.state", paths.repo_auto_mmr.display()))
}
fn token_path(paths: &Paths) -> PathBuf {
    paths.root.join("github_token")
}

fn load_meta(paths: &Paths) -> SyncMeta {
    let mut m = SyncMeta::default();
    for l in read_text(&meta_path(paths)).lines() {
        let Some((k, v)) = l.split_once('=') else {
            continue;
        };
        let v = v.trim().parse::<i64>().unwrap_or(0);
        match k.trim() {
            "fetched" => m.fetched = v,
            "count" => m.count = v,
            "mmr" => m.mmr = v,
            "mmr_err" => m.mmr_err = v as i32,
            _ => {}
        }
    }
    m
}

fn auto_fresh(paths: &Paths, ttl: i64) -> bool {
    if ttl <= 0 || !paths.repo_auto.is_file() {
        return false;
    }
    let fetched = load_meta(paths).fetched;
    fetched > 0 && now_secs() - fetched < ttl
}

fn count_index_lines(path: &Path) -> usize {
    crate::util::split_lines(&read_text(path))
        .into_iter()
        .filter(|l| {
            let t = l.trim();
            !t.is_empty() && !t.starts_with('#')
        })
        .count()
}

fn valid_token(t: &str) -> bool {
    (20..=255).contains(&t.len())
        && t.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn read_github_token(paths: &Paths) -> Option<String> {
    let s = read_text(&token_path(paths));
    let t = s.trim();
    if valid_token(t) {
        return Some(t.to_string());
    }
    // 模块目录被更新重置时回退 KernelSU module config 备份（与选项开关同一持久化通道）
    let c = crate::options::config_get(&paths.ksud, "github_token");
    let c = c.trim();
    if valid_token(c) {
        Some(c.to_string())
    } else {
        None
    }
}

/// `mu repo token [set <token>|clear]`：查看/设置/清除可选 GitHub Token。
/// 状态输出不含 Token 本身；保存文件仅 root 可读（0600）。
pub fn cmd_repo_token(paths: &Paths, args: &[String]) -> i32 {
    match args.first().map(String::as_str) {
        Some("set") => {
            let tok = args.get(1).map(String::as_str).unwrap_or("").trim();
            if !valid_token(tok) {
                eprintln!("无效 Token：需 20–255 位字母、数字、_ 或 -");
                return 1;
            }
            let p = token_path(paths);
            let res = fs::OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .mode(0o600)
                .open(&p)
                .and_then(|mut f| f.write_all(tok.as_bytes()));
            match res {
                Ok(_) => {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = fs::set_permissions(&p, fs::Permissions::from_mode(0o600));
                    crate::options::config_set(&paths.ksud, "github_token", tok);
                    println!("TOKEN set");
                    0
                }
                Err(e) => {
                    eprintln!("写入 Token 失败：{}", e);
                    1
                }
            }
        }
        Some("clear") => {
            let _ = fs::remove_file(token_path(paths));
            let _ = fs::remove_file(mmr_path(paths));
            let _ = fs::remove_file(mmr_state_path(paths));
            crate::options::config_set(&paths.ksud, "github_token", "");
            println!("TOKEN cleared");
            0
        }
        _ => {
            println!(
                "TOKEN {}",
                if read_github_token(paths).is_some() {
                    "set"
                } else {
                    "none"
                }
            );
            0
        }
    }
}

fn print_sync_status(paths: &Paths) -> i32 {
    let meta = load_meta(paths);
    let running = i32::from(crate::lock::is_held(&sync_lock_dir(paths)));
    println!(
        "SYNC fetched={} count={} mmr={} mmr_err={} running={}",
        meta.fetched, meta.count, meta.mmr, meta.mmr_err, running
    );
    0
}

/// `mu repo sync [ttl]`：检查自动索引是否新鲜；不新鲜时以分离子进程调度刷新并立即返回
/// （`SYNC fresh` / `SYNC running` / `SYNC scheduled`），不阻塞调用方。
/// `mu repo sync --run [ttl]`：后台子进程真正执行同步（独立锁 `<lock_dir>.sync` 互斥）。
pub fn cmd_repo_sync(paths: &Paths, args: &[String]) -> i32 {
    if args.first().map(String::as_str) == Some("status") {
        return print_sync_status(paths);
    }
    let run = args.first().map(String::as_str) == Some("--run");
    let ttl_arg = if run { args.get(1) } else { args.first() };
    let ttl = ttl_arg
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(SYNC_TTL_DEFAULT)
        .max(0);
    if run {
        let mut lock = crate::lock::Lock::new(sync_lock_dir(paths));
        if !lock.acquire(0) {
            return 0;
        }
        if ttl == 0 || !auto_fresh(paths, ttl) {
            let _ = sync_once(paths);
        }
        lock.release();
        return 0;
    }
    if auto_fresh(paths, ttl) {
        println!("SYNC fresh");
        return 0;
    }
    if crate::lock::is_held(&sync_lock_dir(paths)) {
        println!("SYNC running");
        return 0;
    }
    let exe = match std::env::current_exe() {
        Ok(e) => e,
        Err(_) => return 1,
    };
    let mut cmd = Command::new(exe);
    cmd.arg("repo")
        .arg("sync")
        .arg("--run")
        .arg(ttl.to_string());
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    cmd.process_group(0);
    match cmd.spawn() {
        Ok(_) => {
            // 短暂等待子进程拿到锁，缩小 WebUI 状态查询的启动竞态
            for _ in 0..15 {
                if crate::lock::is_held(&sync_lock_dir(paths)) {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            println!("SYNC scheduled");
            0
        }
        Err(_) => 1,
    }
}

pub(super) fn sync_once(paths: &Paths) -> bool {
    // 官方索引与 MMA 索引互不依赖：并行执行，缩短后台同步总耗时。
    let p2 = paths.clone();
    let official = spawn_small(move || {
        let _ = refresh_official_cache(&p2);
    });
    let res = sync_mma(paths);
    let _ = official.join();
    let Some(count) = res else {
        return false;
    };
    // 可选 GitHub Token：配置后额外同步 Magisk 旧官方库（MMR），受限流保护按仓库 pushed_at 增量。
    // 未配置 Token 时清除历史 MMR 自动快照（回退随包 magisk-official.conf 种子）。
    let (mmr, mmr_err) = match read_github_token(paths) {
        Some(tok) => match sync_mmr(paths, &tok) {
            Some(c) => (c, 0),
            None => (count_index_lines(&mmr_path(paths)), 1),
        },
        None => {
            let _ = fs::remove_file(mmr_path(paths));
            let _ = fs::remove_file(mmr_state_path(paths));
            (0, 0)
        }
    };
    write_atomic(
        &meta_path(paths),
        format!(
            "fetched={}\ncount={}\nmmr={}\nmmr_err={}\n",
            now_secs(),
            count,
            mmr,
            mmr_err
        ),
    );
    true
}

fn parse_mma_manifest(text: &str) -> Vec<MmaRepo> {
    let Ok(j) = parse_json(text) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for m in j.get("modules").map(|v| v.as_arr()).unwrap_or(&[]) {
        let id = m.get("id").map(|x| x.as_str()).unwrap_or("").trim();
        let prop_url = m.get("prop_url").map(|x| x.as_str()).unwrap_or("").trim();
        if id.is_empty() || !prop_url.starts_with("http") {
            continue;
        }
        let lu = m.get("last_update").map(|x| x.as_i64()).unwrap_or(0);
        let last_update = if lu > 0 {
            lu.to_string()
        } else {
            String::new()
        };
        out.push(MmaRepo {
            id: id.to_string(),
            last_update,
            prop_url: prop_url.to_string(),
        });
    }
    out
}

fn parse_state(text: &str) -> HashMap<String, RepoState> {
    let mut m = HashMap::new();
    for l in crate::util::split_lines(text) {
        let f: Vec<&str> = l.split('\t').collect();
        if f.len() < 4 || f[0].is_empty() {
            continue;
        }
        let ok = f[2] == "ok";
        let line = if ok { f[3].to_string() } else { String::new() };
        m.insert(
            f[0].to_string(),
            RepoState {
                last_update: f[1].to_string(),
                ok,
                line,
            },
        );
    }
    m
}

fn render_state(map: &HashMap<String, RepoState>) -> String {
    let mut keys: Vec<&String> = map.keys().collect();
    keys.sort();
    let mut out = String::new();
    for k in keys {
        let s = &map[k];
        out.push_str(&format!(
            "{}\t{}\t{}\t{}\n",
            k,
            s.last_update,
            if s.ok { "ok" } else { "skip" },
            if s.ok { s.line.as_str() } else { "" }
        ));
    }
    out
}

fn write_atomic(path: &Path, data: String) -> bool {
    if let Some(p) = path.parent() {
        let _ = fs::create_dir_all(p);
    }
    let tmp = format!("{}.{}.tmp", path.display(), std::process::id());
    if fs::write(&tmp, data.as_bytes()).is_err() {
        return false;
    }
    if fs::rename(&tmp, path).is_err() {
        let _ = fs::remove_file(&tmp);
        return false;
    }
    true
}

/// 当前设备随包索引（除 `magisk-alt.conf` 外）已占用的模块 id：与 `gen_official_index.py`
/// 的查重语义一致（MMA 的 id 即仓库名，同 id 即视为重复，避免与社区精选等并存重复行）。
fn non_mma_ids(paths: &Paths) -> HashSet<String> {
    let mut ids = HashSet::new();
    let Ok(rd) = fs::read_dir(paths.root.join("repo-indexes")) else {
        return ids;
    };
    let mut files: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension().and_then(|x| x.to_str()) == Some("conf")
                && p.file_name().and_then(|x| x.to_str()) != Some("magisk-alt.conf")
        })
        .collect();
    files.sort();
    for fp in files {
        for line in crate::util::split_lines(&read_text(&fp)) {
            if let Some((e, _)) = parse_local_line(line) {
                ids.insert(e.id);
            }
        }
    }
    ids
}

fn clean_field(s: &str, limit: usize) -> String {
    let t: String = s
        .chars()
        .map(|c| {
            if c == '|' {
                '/'
            } else if c == '\t' || c == '\n' || c == '\r' {
                ' '
            } else {
                c
            }
        })
        .collect();
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    t.chars().take(limit).collect::<String>().trim().to_string()
}

fn prop_field(text: &str, key: &str) -> String {
    for line in crate::util::split_lines(text) {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if let Some((k, v)) = line.split_once('=') {
            if k.trim() == key {
                return v.trim().to_string();
            }
        }
    }
    String::new()
}

/// 毫秒时间戳转 UTC 日期 `YYYY-MM-DD`（无第三方依赖；<=0 返回空串）。
fn ms_to_date(ms: i64) -> String {
    if ms <= 0 {
        return String::new();
    }
    let days = ms / 1000 / 86400;
    let z = days + 719468;
    let era = z / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{:04}-{:02}-{:02}", y, m, d)
}

#[allow(clippy::too_many_arguments)]
fn build_line(
    id: &str,
    name: &str,
    version: &str,
    code: &str,
    upd_url: &str,
    authors: &str,
    summary: &str,
    updated: &str,
) -> String {
    format!(
        "{}|{}|{}|{}|json={}|{}|{}|{}",
        id, name, version, code, upd_url, authors, summary, updated
    )
}

/// 无 updateJson 的 GitHub 仓库行（`gh=owner/repo`，versionCode 留空）。
fn build_gh_line(
    id: &str,
    name: &str,
    version: &str,
    repo: &str,
    authors: &str,
    summary: &str,
    updated: &str,
) -> String {
    format!(
        "{}|{}|{}||gh={}|{}|{}|{}",
        id, name, version, repo, authors, summary, updated
    )
}

/// 从 MMA 清单生成各行并写自动索引/状态/元数据；成功返回收录条数。
fn sync_mma(paths: &Paths) -> Option<usize> {
    let st = crate::mirrors::load(&paths.conf_file, &paths.mode_file, &paths.ksud);
    let scratch = paths
        .repo_zip
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("/data/local/tmp"));
    let _ = fs::create_dir_all(&scratch);

    // 1) 清单：并发探测取最快有效响应，胜出模板作为后续请求首选
    let (manifest_text, chosen_tpl) = {
        let validate = |h: &crate::probe::Hit| {
            !parse_mma_manifest(&String::from_utf8_lossy(&h.body)).is_empty()
        };
        let hits = crate::probe::probe(
            &paths.curl,
            &crate::probe::Spec {
                url: MMA_MANIFEST_URL,
                method: crate::probe::Method::Get,
                entries: &st.entries,
                timeout_min: 2,
                timeout_max: 8,
                stop: crate::probe::Stop::FirstValid { settle_ms: 50 },
                capture_body: true,
                direct_fallback: true,
                scratch: Some(&scratch),
                validate: &validate,
            },
        );
        let best = crate::probe::fastest_valid(&hits)?;
        (
            String::from_utf8_lossy(&best.body).into_owned(),
            if best.template.is_empty() {
                "{URL}".to_string()
            } else {
                best.template.clone()
            },
        )
    };
    let repos = parse_mma_manifest(&manifest_text);
    if repos.is_empty() {
        return None;
    }
    // 后续请求模板：首个为清单胜出模板（后续按镜像表顺序兜底）
    let mut templates: Vec<String> = vec![chosen_tpl];
    for ent in crate::probe::effective_entries(MMA_MANIFEST_URL, &st.entries) {
        let (_, tpl, _) = crate::mirrors::parse_entry(&ent);
        let tpl = if tpl.is_empty() {
            "{URL}".to_string()
        } else {
            tpl
        };
        if !templates.contains(&tpl) {
            templates.push(tpl);
        }
    }
    if !templates.contains(&"{URL}".to_string()) {
        templates.push("{URL}".to_string());
    }

    let prev = parse_state(&read_text(&state_path(paths)));
    let existing = non_mma_ids(paths);
    let mut new_state: HashMap<String, RepoState> = HashMap::new();
    let mut jobs: Vec<MmaRepo> = Vec::new();
    for m in &repos {
        if existing.contains(&m.id) || m.id == MODULE_ID {
            new_state.insert(
                m.id.clone(),
                RepoState {
                    last_update: m.last_update.clone(),
                    ok: false,
                    line: String::new(),
                },
            );
            continue;
        }
        if let Some(p) = prev.get(&m.id) {
            if !m.last_update.is_empty()
                && p.last_update == m.last_update
                && (!p.ok || parse_local_line(&p.line).is_some())
            {
                new_state.insert(m.id.clone(), p.clone());
                continue;
            }
        }
        jobs.push(m.clone());
    }

    if !jobs.is_empty() {
        let (jtx, jrx) = mpsc::channel::<MmaRepo>();
        for m in &jobs {
            let _ = jtx.send(m.clone());
        }
        drop(jtx);
        let (rtx, rrx) = mpsc::channel::<JobRes>();
        let jrx = Arc::new(Mutex::new(jrx));
        let templates = Arc::new(templates);
        let scratch = Arc::new(scratch);
        let paths_arc = Arc::new(paths.clone());
        let mut handles = Vec::new();
        for _ in 0..WORKERS.min(jobs.len()) {
            let jrx = jrx.clone();
            let rtx = rtx.clone();
            let paths = paths_arc.clone();
            let templates = templates.clone();
            let scratch = scratch.clone();
            handles.push(spawn_small(move || loop {
                let job = match jrx.lock() {
                    Ok(g) => match g.recv() {
                        Ok(j) => j,
                        Err(_) => break,
                    },
                    Err(_) => break,
                };
                let out = fetch_repo_job(&paths, &scratch, &templates, &job);
                if rtx
                    .send(JobRes {
                        id: job.id,
                        last_update: job.last_update,
                        out,
                    })
                    .is_err()
                {
                    break;
                }
            }));
        }
        drop(rtx);
        for jr in rrx {
            match jr.out {
                Some(Outcome::Ok(line)) => {
                    new_state.insert(
                        jr.id,
                        RepoState {
                            last_update: jr.last_update,
                            ok: true,
                            line,
                        },
                    );
                }
                Some(Outcome::Skip) => {
                    new_state.insert(
                        jr.id,
                        RepoState {
                            last_update: jr.last_update,
                            ok: false,
                            line: String::new(),
                        },
                    );
                }
                None => {
                    // 瞬时失败：保留旧状态（旧 last_update 便于下次重试），不写 skip 缓存
                    if let Some(p) = prev.get(&jr.id) {
                        new_state.insert(jr.id, p.clone());
                    }
                }
            }
        }
        for h in handles {
            let _ = h.join();
        }
    }

    let mut lines: Vec<&String> = new_state
        .values()
        .filter(|s| s.ok)
        .map(|s| &s.line)
        .collect();
    lines.sort();
    let mut out = String::from(
        "# MMA 自动索引（mu repo sync 运行时生成，勿手改；上游变化自动跟随）\n",
    );
    for l in &lines {
        out.push_str(l);
        out.push('\n');
    }
    if !write_atomic(&paths.repo_auto, out) {
        return None;
    }
    if !write_atomic(&state_path(paths), render_state(&new_state)) {
        return None;
    }
    Some(lines.len())
}

fn parse_org_repos(text: &str) -> Option<Vec<MmrRepo>> {
    if !text.trim_start().starts_with('[') {
        return None;
    }
    let j = parse_json(text).ok()?;
    let mut out = Vec::new();
    for r in j.as_arr() {
        let id = r.get("name").map(|x| x.as_str()).unwrap_or("").trim();
        if id.is_empty() || !crate::scan_zips::safe_id(id) {
            continue;
        }
        let mut pushed = r
            .get("pushed_at")
            .map(|x| x.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if pushed.is_empty() {
            pushed = r
                .get("updated_at")
                .map(|x| x.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
        }
        let desc = r
            .get("description")
            .map(|x| x.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        out.push(MmrRepo {
            id: id.to_string(),
            pushed_at: pushed,
            desc,
        });
    }
    Some(out)
}

fn fetch_org_repos(paths: &Paths, scratch: &Path, token: &str) -> Option<Vec<MmrRepo>> {
    let mut all: Vec<MmrRepo> = Vec::new();
    for page in 1..=10 {
        let url = format!(
            "{}/orgs/{}/repos?per_page=100&page={}&sort=pushed",
            MMR_API, MMR_ORG, page
        );
        let text = match api_get(&paths.curl, &url, token, scratch, 15) {
            FetchRes::Ok(t) => t,
            _ => return None,
        };
        let batch = parse_org_repos(&text)?;
        let n = batch.len();
        for r in batch {
            if !all.iter().any(|x| x.id == r.id) {
                all.push(r);
            }
        }
        if n < 100 {
            break;
        }
    }
    if all.is_empty() {
        return None;
    }
    Some(all)
}

fn api_code(stdout: &[u8]) -> String {
    let raw = String::from_utf8_lossy(stdout);
    let tag = "__MU_PROBE__";
    let Some(pos) = raw.rfind(tag) else {
        return String::new();
    };
    raw[pos + tag.len()..]
        .trim()
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .take(3)
        .collect()
}

/// 直连 GitHub API（带 Authorization: Bearer，不经过任何第三方镜像，避免 Token 外泄）。
/// 仅按 HTTP 状态区分：200→Ok / 404→NotFound / 其余（含限流 403、5xx、超时）→Fail。
fn api_get(
    curl: &Path,
    url: &str,
    token: &str,
    scratch: &Path,
    timeout_max: i64,
) -> FetchRes {
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let _ = fs::create_dir_all(scratch);
    let f = scratch.join(format!(
        "mu_api.{}.{}.tmp",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let out = Command::new(curl)
        .arg("-4")
        .arg("-sS")
        .arg("-L")
        .arg("-m")
        .arg(timeout_max.to_string())
        .arg("--connect-timeout")
        .arg("4")
        .arg("-H")
        .arg(format!("Authorization: Bearer {}", token))
        .arg("-H")
        .arg("Accept: application/vnd.github+json")
        .arg("-H")
        .arg("User-Agent: module-updater-index-sync")
        .arg("-o")
        .arg(&f)
        .arg("-w")
        .arg("\n__MU_PROBE__%{http_code}")
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output();
    let res = match out {
        Ok(o) => {
            let code = api_code(&o.stdout);
            if code == "200" {
                let text = read_text(&f);
                if text.is_empty() {
                    FetchRes::Fail
                } else {
                    FetchRes::Ok(text)
                }
            } else if code == "404" {
                FetchRes::NotFound
            } else {
                FetchRes::Fail
            }
        }
        Err(_) => FetchRes::Fail,
    };
    let _ = fs::remove_file(&f);
    res
}

fn fetch_mmr_release(
    paths: &Paths,
    scratch: &Path,
    token: &str,
    id: &str,
) -> Option<MmrOut> {
    let url = format!("{}/repos/{}/{}/releases/latest", MMR_API, MMR_ORG, id);
    match api_get(&paths.curl, &url, token, scratch, 12) {
        FetchRes::Ok(text) => {
            if parse_json(&text).is_err() {
                return None;
            }
            match parse_gh_release(&text) {
                Some(rel) => Some(MmrOut::Ok {
                    tag: rel.tag,
                    published: rel.published,
                }),
                None => Some(MmrOut::Skip),
            }
        }
        FetchRes::NotFound | FetchRes::Invalid => Some(MmrOut::Skip),
        FetchRes::Fail => None,
    }
}

/// 随包 `magisk-official.conf` 里的手写中文简介（自动 MMR 行按 id 复用）。
fn curated_mmr_summaries(paths: &Paths) -> HashMap<String, String> {
    let p = paths.root.join("repo-indexes").join("magisk-official.conf");
    let mut m = HashMap::new();
    for l in crate::util::split_lines(&read_text(&p)) {
        if let Some((e, _)) = parse_local_line(l) {
            if !e.summary.is_empty() {
                m.insert(e.id, e.summary);
            }
        }
    }
    m
}

/// 已被其它本地索引占用的 id（排除 magisk-official.conf 自身，含 MMA 自动索引）：
/// MMR 行是仓库占位名，同 id 即视为重复，避免与社区/MMA 索引并存重复行。
fn non_mmr_ids(paths: &Paths) -> HashSet<String> {
    let mut ids = HashSet::new();
    let dir = paths.root.join("repo-indexes");
    if let Ok(rd) = fs::read_dir(&dir) {
        let mut files: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && p.extension().and_then(|x| x.to_str()) == Some("conf")
                    && p.file_name().and_then(|x| x.to_str()) != Some("magisk-official.conf")
            })
            .collect();
        files.sort();
        for fp in files {
            for l in crate::util::split_lines(&read_text(&fp)) {
                if let Some((e, _)) = parse_local_line(l) {
                    ids.insert(e.id);
                }
            }
        }
    }
    for l in crate::util::split_lines(&read_text(&paths.repo_auto)) {
        if let Some((e, _)) = parse_local_line(l) {
            ids.insert(e.id);
        }
    }
    ids
}

/// MMR 自动同步：组织仓库清单（增量按 pushed_at 复用）→ 变化仓库拉 releases/latest。
/// 仅 Token 可用时执行；成功返回收录条数，失败（限流/网络）返回 None 保留旧快照。
fn sync_mmr(paths: &Paths, token: &str) -> Option<usize> {
    let scratch = paths
        .repo_zip
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("/data/local/tmp"));
    let _ = fs::create_dir_all(&scratch);
    let repos = fetch_org_repos(paths, &scratch, token)?;
    let prev = parse_state(&read_text(&mmr_state_path(paths)));
    let existing = non_mmr_ids(paths);
    let curated = curated_mmr_summaries(paths);
    let mut new_state: HashMap<String, RepoState> = HashMap::new();
    let mut jobs: Vec<MmrRepo> = Vec::new();
    for r in &repos {
        if existing.contains(&r.id) || r.id == MODULE_ID {
            new_state.insert(
                r.id.clone(),
                RepoState {
                    last_update: r.pushed_at.clone(),
                    ok: false,
                    line: String::new(),
                },
            );
            continue;
        }
        if let Some(p) = prev.get(&r.id) {
            if !r.pushed_at.is_empty()
                && p.last_update == r.pushed_at
                && (!p.ok || parse_local_line(&p.line).is_some())
            {
                new_state.insert(r.id.clone(), p.clone());
                continue;
            }
        }
        jobs.push(r.clone());
    }

    if !jobs.is_empty() {
        let (jtx, jrx) = mpsc::channel::<MmrRepo>();
        for r in &jobs {
            let _ = jtx.send(r.clone());
        }
        drop(jtx);
        let (rtx, rrx) = mpsc::channel::<MmrRes>();
        let jrx = Arc::new(Mutex::new(jrx));
        let scratch = Arc::new(scratch);
        let paths_arc = Arc::new(paths.clone());
        let token_arc = Arc::new(token.to_string());
        let mut handles = Vec::new();
        for _ in 0..WORKERS.min(jobs.len()) {
            let jrx = jrx.clone();
            let rtx = rtx.clone();
            let paths = paths_arc.clone();
            let token = token_arc.clone();
            let scratch = scratch.clone();
            handles.push(spawn_small(move || loop {
                let job = match jrx.lock() {
                    Ok(g) => match g.recv() {
                        Ok(j) => j,
                        Err(_) => break,
                    },
                    Err(_) => break,
                };
                let out = fetch_mmr_release(&paths, &scratch, &token, &job.id);
                if rtx
                    .send(MmrRes {
                        id: job.id,
                        pushed_at: job.pushed_at,
                        desc: job.desc,
                        out,
                    })
                    .is_err()
                {
                    break;
                }
            }));
        }
        drop(rtx);
        for jr in rrx {
            match jr.out {
                Some(MmrOut::Ok { tag, published }) => {
                    let repo_slug = format!("{}/{}", MMR_ORG, jr.id);
                    let version = clean_field(&tag, 80);
                    let summary = curated.get(&jr.id).cloned().unwrap_or_else(|| {
                        let d = clean_field(&jr.desc, 180);
                        format!(
                            "Magisk 官方旧仓库：{}",
                            if d.is_empty() {
                                "见仓库主页".to_string()
                            } else {
                                d
                            }
                        )
                    });
                    let updated = clean_field(&published, 10);
                    let line = build_gh_line(
                        &jr.id,
                        &jr.id,
                        &version,
                        &repo_slug,
                        MMR_ORG,
                        &summary,
                        &updated,
                    );
                    if parse_local_line(&line).is_some() {
                        new_state.insert(
                            jr.id,
                            RepoState {
                                last_update: jr.pushed_at,
                                ok: true,
                                line,
                            },
                        );
                    } else if let Some(p) = prev.get(&jr.id) {
                        new_state.insert(jr.id, p.clone());
                    }
                }
                Some(MmrOut::Skip) => {
                    new_state.insert(
                        jr.id,
                        RepoState {
                            last_update: jr.pushed_at,
                            ok: false,
                            line: String::new(),
                        },
                    );
                }
                None => {
                    if let Some(p) = prev.get(&jr.id) {
                        new_state.insert(jr.id, p.clone());
                    }
                }
            }
        }
        for h in handles {
            let _ = h.join();
        }
    }

    let mut lines: Vec<&String> = new_state
        .values()
        .filter(|s| s.ok)
        .map(|s| &s.line)
        .collect();
    lines.sort();
    let mut out = String::from(
        "# MMR 自动索引（需 GitHub Token；mu repo sync 运行时生成，勿手改）\n",
    );
    for l in &lines {
        out.push_str(l);
        out.push('\n');
    }
    if !write_atomic(&mmr_path(paths), out) {
        return None;
    }
    if !write_atomic(&mmr_state_path(paths), render_state(&new_state)) {
        return None;
    }
    Some(lines.len())
}

fn fetch_repo_job(
    paths: &Paths,
    scratch: &Path,
    templates: &[String],
    m: &MmaRepo,
) -> Option<Outcome> {
    if !crate::scan_zips::safe_id(&m.id) {
        return Some(Outcome::Skip);
    }
    let prop_text = match fetch_text(paths, scratch, &m.prop_url, templates, REQ_TIMEOUT_MAX, &|t| {
        t.contains('=')
    }) {
        FetchRes::Ok(t) => t,
        FetchRes::Fail => return None,
        // 404 或内容无效：确定不可用，记 skip 缓存避免每次重试
        _ => return Some(Outcome::Skip),
    };
    let prop = parse_prop_text(&prop_text);
    if prop.id.is_empty() {
        return Some(Outcome::Skip);
    }
    let name = {
        let n = clean_field(&prop.name, 120);
        if n.is_empty() {
            clean_field(&m.id, 120)
        } else {
            n
        }
    };
    let version = clean_field(&prop.version, 80);
    let code = {
        let c = clean_field(&prop.version_code, 32);
        if !c.is_empty() && c.bytes().all(|b| b.is_ascii_digit()) {
            c
        } else {
            String::new()
        }
    };
    let authors = {
        let a = clean_field(&prop_field(&prop_text, "author"), 80);
        if a.is_empty() {
            "MMA".to_string()
        } else {
            a
        }
    };
    let desc = {
        let d = clean_field(&prop_field(&prop_text, "description"), 200);
        if d.is_empty() {
            "见仓库主页".to_string()
        } else {
            d
        }
    };
    let summary = format!("MMA 社区替代库收录：{}", desc);

    // update.json 候选（优先 module.prop 自带 updateJson，再按仓库分支/主干构造）
    let mut cands: Vec<String> = Vec::new();
    let mut add = |u: String| {
        let u = u.trim().to_string();
        if (u.starts_with("http://") || u.starts_with("https://")) && !cands.contains(&u) {
            cands.push(u);
        }
    };
    add(prop.update_json.clone());
    if let Some(base) = m.prop_url.strip_suffix("/module.prop") {
        add(format!("{}/update.json", base));
    }
    add(format!(
        "https://raw.githubusercontent.com/{}/{}/main/update.json",
        MMA_ORG, m.id
    ));
    add(format!(
        "https://raw.githubusercontent.com/{}/{}/master/update.json",
        MMA_ORG, m.id
    ));
    let mut upd_url: Option<String> = None;
    let mut indeterminate = false;
    for u in cands {
        match fetch_text(paths, scratch, &u, templates, REQ_TIMEOUT_MAX, &|t| {
            parse_manifest_json(t).is_some()
        }) {
            FetchRes::Ok(_) => {
                upd_url = Some(u);
                break;
            }
            // 404/内容无效：该候选确定不可用，继续下一个
            FetchRes::NotFound | FetchRes::Invalid => continue,
            FetchRes::Fail => {
                indeterminate = true;
                continue;
            }
        }
    }
    let Some(upd) = upd_url else {
        // 全部候选都是确定的 404/无效内容 → 确实无可用清单，缓存 skip；
        // 出现传输失败则本次不缓存结果（保留旧状态，下次重试）
        return if indeterminate {
            None
        } else {
            Some(Outcome::Skip)
        };
    };
    let line = build_line(
        &m.id,
        &name,
        &version,
        &code,
        &upd,
        &authors,
        &summary,
        &ms_to_date(m.last_update.parse::<i64>().unwrap_or(0)),
    );
    parse_local_line(&line)?;
    Some(Outcome::Ok(line))
}

/// 单请求文本抓取：GitHub 地址按模板顺序逐个尝试（每次单 curl），首个有效返回；
/// 非 GitHub 地址始终直连。返回值区分：
/// - `NotFound`：任一模板明确 404（文件缺失，立即结束，避免多余的镜像请求）；
/// - `Invalid`：所有尝试均为 2xx 但内容未通过校验（文件存在但无效）；
/// - `Fail`：传输/超时/5xx 等瞬时失败（本次不缓存 skip，下次重试）。
fn fetch_text(
    paths: &Paths,
    scratch: &Path,
    url: &str,
    templates: &[String],
    timeout_max: i64,
    validate: &dyn Fn(&str) -> bool,
) -> FetchRes {
    let list: Vec<String> = if crate::mirrors::is_github(url) {
        templates.to_vec()
    } else {
        vec!["{URL}".to_string()]
    };
    let mut saw_invalid = false;
    let v = |h: &crate::probe::Hit| validate(&String::from_utf8_lossy(&h.body));
    for tpl in list {
        let ent = format!("sync|{}|3", tpl);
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
            return FetchRes::Ok(String::from_utf8_lossy(&h.body).into_owned());
        }
        let any_404 = hits.iter().any(|h| h.http_code == "404");
        if any_404 {
            return FetchRes::NotFound;
        }
        // 本模板拿到 2xx 但内容未过校验：记无效并换下一个模板再试
        if hits.iter().any(|h| h.http_ok) {
            saw_invalid = true;
        }
    }
    // 所有模板都未有效：出现 2xx 无效内容记 Invalid，否则按传输失败处理
    if saw_invalid {
        FetchRes::Invalid
    } else {
        FetchRes::Fail
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mma_manifest_parse() {
        let text = r#"{"modules":[
            {"id":"mod_a","last_update":1701132905000,"prop_url":"https://raw.githubusercontent.com/Magisk-Modules-Alt-Repo/mod_a/main/module.prop"},
            {"id":"mod_b","last_update":0,"prop_url":"https://raw.githubusercontent.com/Magisk-Modules-Alt-Repo/mod_b/14/module.prop"},
            {"id":"","last_update":1,"prop_url":"https://raw.githubusercontent.com/x/y/main/module.prop"},
            {"id":"mod_c","last_update":1,"prop_url":"not-a-url"}
        ]}"#;
        let v = parse_mma_manifest(text);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].id, "mod_a");
        assert_eq!(v[0].last_update, "1701132905000");
        assert_eq!(v[1].id, "mod_b");
    }

    #[test]
    fn date_format_known_values() {
        assert_eq!(ms_to_date(0), "");
        assert_eq!(ms_to_date(-5), "");
        assert_eq!(ms_to_date(1701132905000), "2023-11-28");
        // 2026-06-15T00:00:00Z
        assert_eq!(ms_to_date(1781481600000), "2026-06-15");
    }

    #[test]
    fn state_roundtrip() {
        let mut m = HashMap::new();
        m.insert(
            "b_mod".to_string(),
            RepoState {
                last_update: "20".into(),
                ok: true,
                line: "b_mod|B|v2|20|json=https://example.com/u.json|A|简介|2026-06-15".into(),
            },
        );
        m.insert(
            "a_mod".to_string(),
            RepoState {
                last_update: "10".into(),
                ok: false,
                line: String::new(),
            },
        );
        let text = render_state(&m);
        assert_eq!(
            text,
            "a_mod\t10\tskip\t\nb_mod\t20\tok\tb_mod|B|v2|20|json=https://example.com/u.json|A|简介|2026-06-15\n"
        );
        let back = parse_state(&text);
        assert_eq!(back.len(), 2);
        assert!(!back["a_mod"].ok);
        assert_eq!(back["b_mod"].last_update, "20");
        assert_eq!(back["b_mod"].line, m["b_mod"].line);
    }

    #[test]
    fn build_line_cleans_and_parses() {
        let line = build_line(
            "mod_a",
            &clean_field("Name|with|pipes\tand\nnewline", 120),
            &clean_field("v1.2.3", 80),
            "123",
            "https://raw.githubusercontent.com/Magisk-Modules-Alt-Repo/mod_a/main/update.json",
            &clean_field("Author|X", 80),
            &format!("MMA 社区替代库收录：{}", clean_field("desc|有竖线", 200)),
            "2023-11-28",
        );
        // 必需列 8 个字段且可被本地索引解析
        assert_eq!(line.split('|').count(), 8);
        let (e, _) = parse_local_line(&line).expect("生成的行应可被本地索引解析");
        assert_eq!(e.id, "mod_a");
        assert_eq!(e.name, "Name/with/pipes and newline");
        assert_eq!(e.version, "v1.2.3");
        assert_eq!(e.version_code, "123");
        assert_eq!(e.authors, "Author/X");
        assert!(e.summary.contains("desc/有竖线"));
        assert_eq!(e.updated, "2023-11-28");
    }

    #[test]
    fn org_repos_parse_and_gh_line() {
        let text = r#"[
            {"name":"mmr_a","pushed_at":"2026-12-20T00:00:00Z","description":"desc | a"},
            {"name":"mmr_b","updated_at":"2026-12-19T00:00:00Z","description":null},
            {"name":"","pushed_at":"x"},
            {"name":"bad/name","pushed_at":"x"}
        ]"#;
        let v = parse_org_repos(text).expect("合法数组应解析");
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].id, "mmr_a");
        assert_eq!(v[0].pushed_at, "2026-12-20T00:00:00Z");
        assert_eq!(v[1].pushed_at, "2026-12-19T00:00:00Z");
        assert!(parse_org_repos(r#"{"message":"rate limited"}"#).is_none());

        let line = build_gh_line(
            "mmr_a",
            "mmr_a",
            "v1.2",
            "Magisk-Modules-Repo/mmr_a",
            "Magisk-Modules-Repo",
            "手写中文简介",
            "2026-12-20",
        );
        assert_eq!(line.split('|').count(), 8);
        let (e, _) = parse_local_line(&line).expect("gh 行可解析");
        assert_eq!(e.id, "mmr_a");
        assert_eq!(e.version, "v1.2");
        assert_eq!(e.version_code, "");
        assert!(matches!(e.source, super::super::local::LocalSource::Gh(_)));
        assert_eq!(e.updated, "2026-12-20");
    }

    #[test]
    fn token_validation() {
        assert!(valid_token(&format!("ghp_{}", "a".repeat(30))));
        assert!(valid_token(&format!("github_pat_{}", "B_9-".repeat(8))));
        assert!(!valid_token("short"));
        assert!(!valid_token(&format!("tok en{}", "a".repeat(30))));
        assert!(!valid_token(&format!("bad\n{}", "a".repeat(30))));
        assert!(!valid_token(&format!("{}", "a".repeat(300))));
    }

    #[test]
    fn api_code_parses_marker() {
        assert_eq!(api_code(b"\n__MU_PROBE__200"), "200");
        assert_eq!(api_code(b"\n__MU_PROBE__404 0.01"), "404");
        assert_eq!(api_code(b"junk"), "");
        assert_eq!(api_code(b"junk __MU_PROBE__500"), "500");
    }
}
