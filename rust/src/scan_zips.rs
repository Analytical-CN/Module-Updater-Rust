//! 本机 zip 扫描（T1 白名单 / T2 全盘 / T3 应用私有）与多选批量安装。

use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::ctx::Paths;
use crate::install;
use crate::lock::Lock;
use crate::manifest::{parse_prop, parse_prop_text};
use crate::util::{now_secs, read_text, split_lines};

const MAX_CACHE: usize = 500;

pub fn write_zip_state(
    paths: &Paths,
    phase: &str,
    tier: &str,
    scanned: usize,
    found: usize,
    skipped: usize,
) {
    let tmp = format!("{}.tmp", paths.zip_state.display());
    let body = format!(
        "phase={}\ntier={}\nscanned={}\nfound={}\nskipped={}\n",
        phase, tier, scanned, found, skipped
    );
    if fs::write(&tmp, body.as_bytes()).is_ok() {
        let _ = fs::rename(&tmp, &paths.zip_state);
    }
}

fn write_inst_state(paths: &Paths, phase: &str, done: usize, total: usize, ok: usize, fail: usize) {
    let tmp = format!("{}.tmp", paths.inst_state.display());
    let body = format!(
        "phase={}\ndone={}\ntotal={}\nok={}\nfail={}\n",
        phase, done, total, ok, fail
    );
    if fs::write(&tmp, body.as_bytes()).is_ok() {
        let _ = fs::rename(&tmp, &paths.inst_state);
    }
}

/// 只允许安全模块 id，防路径穿越/控制字符。
pub fn safe_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'.')
        && !s.contains("..")
}

#[derive(Clone)]
struct CacheRow {
    path: String,
    size: u64,
    mtime: i64,
    id: String,
    name: String,
    version: String,
    code: String,
}

fn load_cache(p: &Path) -> HashMap<String, CacheRow> {
    let mut m = HashMap::new();
    for l in split_lines(&read_text(p)) {
        let f: Vec<&str> = l.split('\t').collect();
        if f.len() < 7 {
            continue;
        }
        let size = f[1].parse::<u64>().unwrap_or(0);
        let mtime = f[2].parse::<i64>().unwrap_or(0);
        m.insert(
            f[0].to_string(),
            CacheRow {
                path: f[0].to_string(),
                size,
                mtime,
                id: f[3].to_string(),
                name: f[4].to_string(),
                version: f[5].to_string(),
                code: f[6].to_string(),
            },
        );
    }
    m
}

fn save_cache(p: &Path, m: &HashMap<String, CacheRow>) {
    let mut v: Vec<&CacheRow> = m.values().collect();
    v.sort_by_key(|r| r.mtime);
    if v.len() > MAX_CACHE {
        v = v[v.len() - MAX_CACHE..].to_vec();
    }
    let mut s = String::new();
    for r in v {
        s.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            r.path, r.size, r.mtime, r.id, r.name, r.version, r.code
        ));
    }
    let tmp = format!("{}.tmp", p.display());
    if fs::write(&tmp, s.as_bytes()).is_ok() {
        let _ = fs::rename(&tmp, p);
    }
}

struct ScanCtx<'a> {
    paths: &'a Paths,
    tiers: String,
    cache: HashMap<String, CacheRow>,
    seen: HashSet<(u64, u64)>,
    manifest: fs::File,
    scanned: usize,
    found: usize,
    skipped: usize,
    idx: usize,
    last_state: Instant,
    stopped: bool,
}

impl<'a> ScanCtx<'a> {
    fn check_stop(&mut self) -> bool {
        if self.paths.zip_stop.exists() {
            self.stopped = true;
        }
        self.stopped
    }

    fn process(&mut self, path: &Path) {
        if self.check_stop() {
            return;
        }
        self.scanned += 1;
        let md = match fs::symlink_metadata(path) {
            Ok(m) if m.is_file() => m,
            _ => return,
        };
        let dev = md.dev();
        let ino = md.ino();
        if !self.seen.insert((dev, ino)) {
            return;
        }
        let pstr = path.to_string_lossy().into_owned();
        if pstr.contains('\t') || pstr.contains('\n') || pstr.contains('\r') {
            self.skipped += 1;
            return;
        }
        let size = md.len();
        let mtime = md.mtime();
        let row = match self.cache.get(&pstr) {
            Some(c) if c.size == size && c.mtime == mtime => c.clone(),
            _ => {
                let text = match crate::zip::read_module_prop(path) {
                    Some(t) => t,
                    None => {
                        self.skipped += 1;
                        self.maybe_progress();
                        return;
                    }
                };
                let pr = parse_prop_text(&text);
                if !safe_id(&pr.id) {
                    self.skipped += 1;
                    self.maybe_progress();
                    return;
                }
                let name = if pr.name.is_empty() {
                    pr.id.clone()
                } else {
                    pr.name.clone()
                };
                let c = CacheRow {
                    path: pstr.clone(),
                    size,
                    mtime,
                    id: pr.id.clone(),
                    name: name.clone(),
                    version: pr.version.clone(),
                    code: pr.version_code.clone(),
                };
                self.cache.insert(pstr.clone(), c.clone());
                c
            }
        };
        self.idx += 1;
        let inst = parse_prop(&self.paths.modules_dir.join(&row.id).join("module.prop"));
        let line = format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            self.idx,
            row.path,
            row.id,
            row.name,
            row.version,
            row.code,
            size,
            mtime,
            inst.version,
            inst.version_code
        );
        let _ = self.manifest.write_all(line.as_bytes());
        let _ = self.manifest.flush();
        self.found += 1;
        self.maybe_progress();
    }

    fn maybe_progress(&mut self) {
        if self.last_state.elapsed() >= Duration::from_millis(100) {
            write_zip_state(
                self.paths,
                "scanning",
                &self.tiers,
                self.scanned,
                self.found,
                self.skipped,
            );
            self.last_state = Instant::now();
        }
    }

    fn scan_flat(&mut self, dir: &Path) {
        if let Ok(rd) = fs::read_dir(dir) {
            for e in rd.flatten() {
                if self.check_stop() {
                    return;
                }
                let ft = match e.file_type() {
                    Ok(t) => t,
                    Err(_) => continue,
                };
                if !ft.is_file() {
                    continue;
                }
                let name = e.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') || !name.to_ascii_lowercase().ends_with(".zip") {
                    continue;
                }
                self.process(&e.path());
            }
        }
    }

    fn scan_tree(&mut self, root: &Path, max_depth: usize, skip_names: &[&str]) {
        let mut stack: Vec<(PathBuf, usize)> = vec![(root.to_path_buf(), 0)];
        while let Some((dir, depth)) = stack.pop() {
            if self.check_stop() {
                return;
            }
            let rd = match fs::read_dir(&dir) {
                Ok(r) => r,
                Err(_) => continue,
            };
            for e in rd.flatten() {
                if self.check_stop() {
                    return;
                }
                let ft = match e.file_type() {
                    Ok(t) => t,
                    Err(_) => continue,
                };
                let name = e.file_name().to_string_lossy().into_owned();
                if ft.is_symlink() {
                    continue;
                }
                if ft.is_dir() {
                    if name.starts_with('.') || skip_names.iter().any(|s| *s == name) {
                        continue;
                    }
                    if depth < max_depth {
                        stack.push((e.path(), depth + 1));
                    }
                } else if ft.is_file()
                    && !name.starts_with('.')
                    && name.to_ascii_lowercase().ends_with(".zip")
                {
                    self.process(&e.path());
                }
            }
        }
    }
}

fn root_dir() -> PathBuf {
    if let Ok(v) = std::env::var("MU_SCAN_ROOT") {
        if !v.is_empty() {
            return PathBuf::from(v);
        }
    }
    for c in ["/data/media/0", "/sdcard"] {
        let p = PathBuf::from(c);
        if p.is_dir() {
            return p;
        }
    }
    PathBuf::from("/data/media/0")
}

pub fn cmd_scan_zips(paths: &Paths, tiers: &str) -> i32 {
    let tiers_norm = tiers.to_ascii_lowercase();
    let t1 = tiers_norm.contains('1');
    let t2 = tiers_norm.contains('2');
    let t3 = tiers_norm.contains('3');
    if !t1 && !t2 && !t3 {
        eprintln!("用法: mu scan-zips t1|t2|t3[,t2,t3]");
        return 2;
    }
    let _ = fs::write(&paths.zip_manifest, b"");
    let _ = fs::remove_file(&paths.zip_stop);
    let manifest = match OpenOptions::new()
        .create(true)
        .append(true)
        .open(&paths.zip_manifest)
    {
        Ok(f) => f,
        Err(_) => {
            write_zip_state(paths, "error", &tiers_norm, 0, 0, 0);
            return 1;
        }
    };
    let cache = load_cache(&paths.zip_cache);
    let mut sc = ScanCtx {
        paths,
        tiers: tiers_norm.clone(),
        cache,
        seen: HashSet::new(),
        manifest,
        scanned: 0,
        found: 0,
        skipped: 0,
        idx: 0,
        last_state: Instant::now() - Duration::from_secs(1),
        stopped: false,
    };
    write_zip_state(paths, "scanning", &tiers_norm, 0, 0, 0);
    let root = root_dir();
    if t1 {
        let rels = [
            "Download",
            "Download/QQ",
            "Download/WeiXin",
            "UCDownloads",
            "ThunderDownload",
            "Xunlei",
            "BaiduNetdisk",
            "BaiduNetdiskDownload",
            "Quark",
            "QuarkDownloads",
            "QuarkDownloads/Download",
            "123pan",
            "123Pan",
            "QQBrowser",
            "QQBrowser/下载",
            "Android/data/com.tencent.mobileqq/Tencent/QQfile_recv",
            "Android/data/com.tencent.mobileqq/files/QQfile_recv",
            "Android/data/com.tencent.mm/files",
            "Android/data/com.tencent.mm/MicroMsg",
            "Android/data/com.quark.browser/files/Download",
            "Android/data/com.xunlei.downloadprovider/files/Download",
            "Android/data/com.xunlei.downloadprovider/files/download",
            "Android/data/com.baidu.netdisk/files/Download",
            "Android/data/com.baidu.netdisk/Download",
            "Android/data/org.telegram.messenger/files/Telegram",
            "Android/data/org.telegram.messenger/files/Telegram/Telegram Documents",
        ];
        for rel in rels {
            let d = root.join(rel);
            if !d.is_dir() {
                continue;
            }
            if rel == "Android/data/com.tencent.mm/MicroMsg"
                || rel == "Android/data/com.tencent.mm/files"
            {
                sc.scan_tree(&d, 2, &["cache", "webview_tmpl"]);
            } else {
                sc.scan_flat(&d);
            }
            sc.maybe_progress();
            if sc.stopped {
                break;
            }
        }
    }
    if t2 && !sc.stopped {
        sc.scan_tree(
            &root,
            4,
            &["Android", "Lost.Dir", "System Volume Information"],
        );
    }
    if t3 && !sc.stopped {
        let priv_root = PathBuf::from(crate::ctx::env_or("MU_SCAN_PRIVATE_ROOT", "/data/user/0"));
        let roots = [
            ("com.tencent.mobileqq/files/QQfile_recv", 1usize),
            ("com.tencent.mobileqq/Tencent/QQfile_recv", 1),
            ("com.tencent.mm/files", 2),
            ("com.tencent.mm/MicroMsg", 3),
            ("com.quark.browser/files/Download", 1),
            ("com.xunlei.downloadprovider/files", 2),
        ];
        for (rel, depth) in roots {
            let d = priv_root.join(rel);
            if d.is_dir() {
                sc.scan_tree(
                    &d,
                    depth,
                    &[
                        "cache",
                        "webview_tmpl",
                        "appbrand",
                        "resource_downloader",
                        "cdn",
                        "weapp_core",
                        "log",
                    ],
                );
            }
            if sc.stopped {
                break;
            }
        }
    }
    save_cache(&paths.zip_cache, &sc.cache);
    let phase = if sc.stopped { "cancelled" } else { "done" };
    write_zip_state(paths, phase, &tiers_norm, sc.scanned, sc.found, sc.skipped);
    let _ = fs::remove_file(&paths.zip_stop);
    0
}

pub fn cmd_zips_cancel(paths: &Paths) -> i32 {
    let _ = fs::write(&paths.zip_stop, now_secs().to_string());
    0
}

/// 读 manifest：idx -> (path,id)。无效行忽略。
pub fn read_manifest(paths: &Paths) -> HashMap<String, (String, String)> {
    let mut m = HashMap::new();
    for l in split_lines(&read_text(&paths.zip_manifest)) {
        let f: Vec<&str> = l.split('\t').collect();
        if f.len() >= 10 {
            m.insert(f[0].to_string(), (f[1].to_string(), f[2].to_string()));
        }
    }
    m
}

pub fn cmd_install_zips(paths: &Paths, csv: &str) -> i32 {
    let _ = fs::create_dir_all(&paths.tmp_dir);
    let manifest = read_manifest(paths);
    let mut list: Vec<(String, String, String)> = Vec::new();
    let mut seen = HashSet::new();
    for raw in csv.split(',') {
        let k = raw.trim();
        if k.is_empty() || !seen.insert(k.to_string()) {
            continue;
        }
        match manifest.get(k) {
            Some((p, id)) => list.push((k.to_string(), p.clone(), id.clone())),
            None => {
                eprintln!("安装列表含无效索引：{}", k);
                return 1;
            }
        }
    }
    let total = list.len();
    if total == 0 || total > 20 {
        eprintln!("安装列表为空或超过 20 项");
        return 1;
    }
    let mut lock = Lock::new(paths.lock_dir.clone());
    println!("ZIPSTATE");
    write_inst_state(paths, "installing", 0, total, 0, 0);
    if !lock.acquire(3) {
        println!("LOG\t另一个安装链路正在安装，请稍后再试。");
        println!("ZIPDONE\t0\t0");
        write_inst_state(paths, "done", 0, total, 0, 0);
        return 1;
    }
    let mut ok = 0usize;
    let mut fail = 0usize;
    let mut done = 0usize;
    for (idx, path, id) in &list {
        done += 1;
        let mut res_ok = false;
        if Path::new(path).is_file() && crate::scan_zips::safe_id(id) {
            let r = install::install_archive(
                &paths.ksud,
                &paths.tmp_dir,
                &format!("z{}", idx),
                Path::new(path),
                20,
            );
            for l in &r.lines {
                println!("LOG\t{}", l);
            }
            res_ok = r.ok;
        }
        if res_ok {
            ok += 1;
            println!("ZIPINSTALL\t{}\t{}\tOK", idx, id);
        } else {
            fail += 1;
            println!("ZIPINSTALL\t{}\t{}\tFAIL", idx, id);
        }
        write_inst_state(paths, "installing", done, total, ok, fail);
    }
    write_inst_state(paths, "done", total, total, ok, fail);
    lock.release();
    let _ = fs::remove_file(&paths.result_file);
    let _ = fs::remove_dir_all(&paths.tmp_dir);
    println!("ZIPDONE\t{}\t{}", ok, fail);
    0
}
