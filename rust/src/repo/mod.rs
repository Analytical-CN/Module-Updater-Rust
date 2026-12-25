//! KernelSU 仓库与本地索引：模块文档、列表/刷新命令、输出行与子模块路由。
//!
//! 子模块：
//! - `json`：零依赖 JSON 解析；
//! - `local`：`repo-indexes/*.conf` 解析、统一解析缓存（`MU_REPO_ZIP.manifests` 6 列）；
//! - `resolve`：`zip=` / `json=` / `gh=` 与官方详情页解析；
//! - `official`：官方索引抓取校验与单次 curl；
//! - `install`：仓库安装任务。

mod autosync;
mod install;
mod json;
mod local;
mod official;
mod resolve;

pub use autosync::{cmd_repo_sync, cmd_repo_token};
pub use install::cmd_repo_install;
pub use resolve::resolve_zip;

use std::collections::HashMap;
use std::fs;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::ctx::Paths;
use crate::manifest::parse_prop;
use crate::util::{now_secs, read_text};

use json::parse_json;
use local::{
    load_local_index, load_manifest_cache, push_local_row, refresh_local_manifests,
    same_module_name, stale_source_count,
};
use official::{curl_get, validate_index, INDEX_URL};

pub(super) fn clean_line(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c == '\t' || c == '\n' || c == '\r' {
                ' '
            } else {
                c
            }
        })
        .collect::<String>()
        .trim()
        .to_string()
}

/// 输出一行仓库索引 TSV（16 列）：1-12 同原格式，13 `local`，14 目标 versionCode，
/// 15 同 id 已装的其他变体名称（变体不匹配时），16 同 id 待重启的其他变体名称。
/// 身份 = (id, name)：同 id 只有名称一致才视为同一模块；同 id 不同名（如 zygisksu 的
/// Zygisk Next 与 NeoZygisk）各自成行，且已装/待重启状态按变体名称归因。
#[allow(clippy::too_many_arguments)]
fn push_repo_row(
    out: &mut String,
    paths: &Paths,
    id: &str,
    name: &str,
    version: &str,
    version_code: &str,
    authors: &str,
    stars: i64,
    updated: &str,
    meta: bool,
    summary: &str,
    local: bool,
    peers: &HashMap<String, Vec<String>>,
) {
    let inst = parse_prop(&paths.modules_dir.join(id).join("module.prop"));
    let stg = parse_prop(&paths.modules_update_dir.join(id).join("module.prop"));
    let peer_names = peers.get(id).map(Vec::as_slice).unwrap_or(&[]);
    let multi_variant = peer_names.len() > 1;
    let inst_id_ok = inst.id == id;
    // 同 id 多变体时必须名称匹配；单候选保留按 id 归因（索引展示名与 module.prop name 可能不同）
    let inst_match = inst_id_ok && (!multi_variant || same_module_name(&inst.name, name));
    let stg_exists =
        stg.id == id && (!stg.version.is_empty() || !stg.version_code.is_empty());
    let stg_own = stg_exists && (!multi_variant || same_module_name(&stg.name, name));
    // 同版本热安装/重装残留（同一名称且暂存版本号与已装一致）不算待重启
    let stg_same_as_installed = stg_own
        && inst_match
        && !stg.version_code.trim().is_empty()
        && stg.version_code.trim() == inst.version_code.trim()
        && stg.version.trim() == inst.version.trim();
    let staged = stg_own && !stg_same_as_installed;
    let (inst_v, inst_c) = if inst_match {
        (inst.version.clone(), inst.version_code.clone())
    } else {
        (String::new(), String::new())
    };
    let (stg_v, stg_c) = if staged {
        (stg.version.clone(), stg.version_code.clone())
    } else {
        (String::new(), String::new())
    };
    let other_inst = if inst_id_ok && !inst_match {
        inst.name.clone()
    } else {
        String::new()
    };
    // 待重启模块属于同 id 另一变体：供本条目提示互斥/将被替换
    let other_staged = if stg_exists
        && !stg_own
        && !(inst_id_ok
            && same_module_name(&stg.name, &inst.name)
            && stg.version.trim() == inst.version.trim()
            && stg.version_code.trim() == inst.version_code.trim())
    {
        stg.name.clone()
    } else {
        String::new()
    };
    out.push_str(&format!(
        "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
        id,
        name,
        version,
        authors,
        stars,
        updated,
        if meta { "1" } else { "0" },
        summary,
        inst_v,
        inst_c,
        stg_v,
        stg_c,
        if local { "local" } else { "" },
        version_code,
        other_inst,
        other_staged
    ));
}


/// `mu repo warm [ttl_secs]`：进入 WebUI 后由页面异步调用，预热本地索引动态源（`json=`/`gh=`）
/// 的解析缓存，为下一次打开提供更新的版本信息（不阻塞首屏）。
/// - 所有动态源缓存都在 ttl（默认 1800 秒）内且完整：打印 `WARM fresh` 立即退出；
/// - 有过期/缺失：以分离子进程启动 `repo warm --run <ttl>`（stdout/stderr 丢弃）并立即
///   打印 `WARM scheduled`，真实网络刷新在后台执行；`--run` 用独立锁（`<lock_dir>.warm`）
///   互斥，重复调度只会有一个进程真正刷新。
pub fn cmd_repo_warm(paths: &Paths, args: &[String]) -> i32 {
    let run = args.first().map(String::as_str) == Some("--run");
    let ttl_arg = if run { args.get(1) } else { args.first() };
    let ttl = ttl_arg
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(1800)
        .max(60);
    if run {
        let mut lock = crate::lock::Lock::new(warm_lock_dir(paths));
        if !lock.acquire(0) {
            return 0;
        }
        if stale_source_count(paths, ttl) > 0 {
            refresh_local_manifests(paths);
        }
        lock.release();
        return 0;
    }
    if stale_source_count(paths, ttl) == 0 {
        println!("WARM fresh");
        return 0;
    }
    let exe = match std::env::current_exe() {
        Ok(e) => e,
        Err(_) => return 1,
    };
    let mut cmd = Command::new(exe);
    cmd.arg("repo")
        .arg("warm")
        .arg("--run")
        .arg(ttl.to_string());
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    cmd.process_group(0);
    match cmd.spawn() {
        Ok(_) => {
            println!("WARM scheduled");
            0
        }
        Err(_) => 1,
    }
}

fn warm_lock_dir(paths: &Paths) -> std::path::PathBuf {
    std::path::PathBuf::from(format!("{}.warm", paths.lock_dir.display()))
}

/// 热安装/升级时清理旧缓存与残留临时文件（保留当前有效缓存由调用方决定）。
/// 清理：`*.manifests`（旧解析缓存）、旧 `*.builtin`、`*.ghdl.*`/`*.gh.*`/`*.manifest.*`/
/// `*.manifests.tmp`（历史中断残留）；不改索引 `repo-indexes/` 与官方索引缓存。
pub fn cleanup_stale_cache(paths: &Paths) {
    let _ = fs::remove_file(format!("{}.manifests", paths.repo_zip.display()));
    let Some(dir) = paths.repo_zip.parent() else {
        return;
    };
    let Some(base) = paths.repo_zip.file_name().and_then(|x| x.to_str()) else {
        return;
    };
    let builtin = format!("{}.builtin", base);
    let tmp_manifest = format!("{}.manifests.tmp", base);
    let prefixes = [
        format!("{}.ghdl.", base),
        format!("{}.gh.", base),
        format!("{}.manifest.", base),
    ];
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for ent in rd.flatten() {
        let name = ent.file_name();
        let Some(name) = name.to_str() else { continue };
        if name == builtin
            || name == tmp_manifest
            || prefixes.iter().any(|pfx| name.starts_with(pfx))
        {
            let _ = fs::remove_file(ent.path());
        }
    }
}

/// 拉取并校验官方索引清单写入缓存（不刷新本地清单缓存）；供 `repo refresh` /
/// `repo sync` / 首次 `repo list` 复用。
pub(super) fn refresh_official_cache(paths: &Paths) -> Result<(), String> {
    let tmp = format!("{}.tmp", paths.repo_index.display());
    if let Err(e) = curl_get(&paths.curl, INDEX_URL, Path::new(&tmp), 20, 8 * 1024 * 1024) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("索引刷新失败：{}", e));
    }
    let text = read_text(Path::new(&tmp));
    if let Err(e) = validate_index(&text) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("索引校验失败：{}", e));
    }
    if fs::rename(&tmp, &paths.repo_index).is_err() {
        let _ = fs::remove_file(&tmp);
        return Err("索引写入失败".into());
    }
    let _ = fs::write(
        format!("{}.meta", paths.repo_index.display()),
        format!("fetched={}\n", now_secs()),
    );
    Ok(())
}

fn refresh_lock_dir(paths: &Paths) -> std::path::PathBuf {
    std::path::PathBuf::from(format!("{}.refresh", paths.lock_dir.display()))
}

fn refresh_done_path(paths: &Paths) -> std::path::PathBuf {
    std::path::PathBuf::from(format!("{}.refresh.done", paths.lock_dir.display()))
}

fn now_ms() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn read_refresh_done(paths: &Paths) -> u128 {
    read_text(&refresh_done_path(paths))
        .trim()
        .parse::<u128>()
        .unwrap_or(0)
}

/// `mu repo refresh`：随包/自动索引的本地清单缓存强制刷新。
/// - 无参数：保持既有同步语义（拉官方索引缓存 + 刷新全部动态源清单，失败返回非 0），
///   供 CLI 与 `repo list` 缺缓存兜底使用；
/// - `--sched`：WebUI 用调度入口——立即返回（`REFRESH running|scheduled base=<ms>`），
///   实际刷新在分离后台进程执行，不阻塞界面；
/// - `--run`：后台进程实际执行（独立锁 `<lock_dir>.refresh`）；内部并行两路：
///   自动索引同步（官方缓存 + MMA/MMR，持 `sync` 锁，锁被占说明已有同步在跑则跳过）
///   与本地动态源清单刷新（持 `warm` 锁与 `repo warm` 互斥）。完成后写完成时间戳；
/// - `status`：输出 `REFRESH running=0|1 done=<ms>`，供 WebUI 轮询判断结束。
pub fn cmd_repo_refresh(paths: &Paths, args: &[String]) -> i32 {
    match args.first().map(String::as_str) {
        Some("status") => {
            let running = i32::from(crate::lock::is_held(&refresh_lock_dir(paths)));
            println!("REFRESH running={} done={}", running, read_refresh_done(paths));
            return 0;
        }
        Some("--sched") => return sched_refresh(paths),
        Some("--run") => return run_refresh(paths),
        _ => {}
    }
    if let Err(e) = refresh_official_cache(paths) {
        eprintln!("{}", e);
        return 1;
    }
    refresh_local_manifests(paths);
    0
}

fn sched_refresh(paths: &Paths) -> i32 {
    // base 在 spawn 前读取：子进程完成后重写 done 时间戳，WebUI 以 done 变化判定结束
    let base = read_refresh_done(paths);
    if crate::lock::is_held(&refresh_lock_dir(paths)) {
        println!("REFRESH running base={}", base);
        return 0;
    }
    let exe = match std::env::current_exe() {
        Ok(e) => e,
        Err(_) => return 1,
    };
    let mut cmd = Command::new(exe);
    cmd.arg("repo").arg("refresh").arg("--run");
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    cmd.process_group(0);
    match cmd.spawn() {
        Ok(_) => {
            // 短暂等待子进程拿到刷新锁，缩小 WebUI 轮询状态的启动竞态
            for _ in 0..15 {
                if crate::lock::is_held(&refresh_lock_dir(paths)) {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            println!("REFRESH scheduled base={}", base);
            0
        }
        Err(_) => 1,
    }
}

fn run_refresh(paths: &Paths) -> i32 {
    let mut lock = crate::lock::Lock::new(refresh_lock_dir(paths));
    if !lock.acquire(0) {
        return 0;
    }
    // 两路并行：自动索引同步（官方缓存 + MMA/MMR 自动索引）与本地动态源清单刷新。
    // 写文件互不重叠（索引/自动索引 vs 解析缓存），sync 锁与 warm 锁保证同一工作不重复并发。
    let p_sync = paths.clone();
    let h_sync = crate::util::spawn_small(move || {
        let mut sl = crate::lock::Lock::new(autosync::sync_lock_dir(&p_sync));
        if sl.acquire(0) {
            let _ = autosync::sync_once(&p_sync);
            sl.release();
        }
    });
    let p_local = paths.clone();
    let h_local = crate::util::spawn_small(move || {
        let mut wl = crate::lock::Lock::new(warm_lock_dir(&p_local));
        // 等待可能正在运行的预热结束（最多约 30 秒，每秒 10 次），再强制刷新一次
        let mut got = false;
        for _ in 0..300 {
            if wl.acquire(0) {
                got = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        if got {
            refresh_local_manifests(&p_local);
            wl.release();
        }
    });
    let _ = h_sync.join();
    let _ = h_local.join();
    let _ = fs::write(refresh_done_path(paths), format!("{}\n", now_ms()));
    lock.release();
    0
}

pub fn cmd_repo_list(paths: &Paths) -> i32 {
    let locals = load_local_index(paths);
    // 官方索引缓存缺失时先刷新；离线或损坏时若存在本地索引仍继续输出本地条目
    if !paths.repo_index.is_file() {
        let _ = cmd_repo_refresh(paths, &[]);
    }
    let official_raw: Option<String> = if paths.repo_index.is_file() {
        Some(read_text(&paths.repo_index))
    } else {
        None
    };
    struct OfficialRow {
        id: String,
        name: String,
        version: String,
        authors: String,
        stars: i64,
        updated: String,
        meta: bool,
        summary: String,
    }
    let mut official_rows: Vec<OfficialRow> = Vec::new();
    if let Some(text) = official_raw {
        match parse_json(&text) {
            Ok(j) => {
                for m in j.get("modules").map(|v| v.as_arr()).unwrap_or(&[]) {
                    let id = m.get("id").map(|x| x.as_str()).unwrap_or("");
                    if id.is_empty() {
                        continue;
                    }
                    let name = clean_line(m.get("name").map(|x| x.as_str()).unwrap_or(id));
                    let version = clean_line(m.get("version").map(|x| x.as_str()).unwrap_or(""));
                    let authors: Vec<String> = m
                        .get("authors")
                        .map(|a| {
                            a.as_arr()
                                .iter()
                                .map(|x| x.as_str().to_string())
                                .filter(|s| !s.is_empty())
                                .collect()
                        })
                        .unwrap_or_default();
                    let authors = clean_line(&authors.join(","));
                    let stars = m.get("stars").map(|x| x.as_i64()).unwrap_or(0);
                    let updated = m
                        .get("updatedAt")
                        .map(|x| x.as_str())
                        .unwrap_or("")
                        .to_string();
                    let meta = m.get("metamodule").map(|x| x.as_bool()).unwrap_or(false);
                    let summary = clean_line(m.get("summary").map(|x| x.as_str()).unwrap_or(""));
                    let summary: String = summary.chars().take(200).collect();
                    official_rows.push(OfficialRow {
                        id: id.to_string(),
                        name,
                        version,
                        authors,
                        stars,
                        updated,
                        meta,
                        summary,
                    });
                }
            }
            Err(e) => {
                if locals.is_empty() {
                    eprintln!("索引缓存损坏：{}；请刷新索引", e);
                    return 1;
                }
                eprintln!("索引缓存损坏：{}；仅显示本地索引", e);
            }
        }
    } else if locals.is_empty() {
        return 1;
    }
    // 同 id 候选名称集合（归一化去重）：用于多变体已装/待重启归因。
    let mut peers: HashMap<String, Vec<String>> = HashMap::new();
    let mut add_peer = |id: &str, name: &str| {
        let v = peers.entry(id.to_string()).or_default();
        if !v.iter().any(|x| same_module_name(x, name)) {
            v.push(name.to_string());
        }
    };
    for e in &locals {
        add_peer(&e.id, &e.name);
    }
    for r in &official_rows {
        add_peer(&r.id, &r.name);
    }
    let manifest_cache = load_manifest_cache(paths);
    let mut out = String::new();
    let mut official = String::new();
    // 排序：本地索引条目在前（文件/行顺序）→ 官方索引 → 本模块自身置末。
    // 同名同 id 合并（本地优先覆盖官方）；同 id 不同名视为两个模块，两者都展示。
    for e in locals.iter().filter(|e| e.id != crate::ctx::MODULE_ID) {
        push_local_row(&mut out, paths, e, &manifest_cache, &peers);
    }
    for r in &official_rows {
        if locals
            .iter()
            .any(|e| e.id == r.id && same_module_name(&e.name, &r.name))
        {
            continue;
        }
        push_repo_row(
            &mut official,
            paths,
            &r.id,
            &r.name,
            &r.version,
            "",
            &r.authors,
            r.stars,
            &r.updated,
            r.meta,
            &r.summary,
            false,
            &peers,
        );
    }
    out.push_str(&official);
    for e in locals.iter().filter(|e| e.id == crate::ctx::MODULE_ID) {
        push_local_row(&mut out, paths, e, &manifest_cache, &peers);
    }
    use std::io::Write;
    let mut o = std::io::stdout().lock();
    let _ = o.write_all(out.as_bytes());
    let _ = o.flush();
    0
}

