//! 本机 zip 扫描（T1 白名单 / T2 全盘 / T3 应用私有）与多选批量安装。

use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::ctx::{Ctx, Paths};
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
    readme: bool,
    interactive: bool,
}

fn load_cache(p: &Path) -> HashMap<String, CacheRow> {
    let mut m = HashMap::new();
    for l in split_lines(&read_text(p)) {
        let f: Vec<&str> = l.split('\t').collect();
        if f.len() < 9 {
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
                readme: f[7] == "1",
                interactive: f[8] == "1",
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
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            r.path,
            r.size,
            r.mtime,
            r.id,
            r.name,
            r.version,
            r.code,
            if r.readme { 1 } else { 0 },
            if r.interactive { 1 } else { 0 }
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
                    readme: crate::zip::has_readme(path),
                    interactive: crate::zip::has_interactive_installer(path),
                };
                self.cache.insert(pstr.clone(), c.clone());
                c
            }
        };
        self.idx += 1;
        let inst = parse_prop(&self.paths.modules_dir.join(&row.id).join("module.prop"));
        let line = format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            self.idx,
            row.path,
            row.id,
            row.name,
            row.version,
            row.code,
            size,
            mtime,
            inst.version,
            inst.version_code,
            if row.readme { 1 } else { 0 },
            if row.interactive { 1 } else { 0 }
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

fn private_root() -> PathBuf {
    PathBuf::from(crate::ctx::env_or("MU_SCAN_PRIVATE_ROOT", "/data/user/0"))
}

/// 可移动/删除的源文件必须位于已配置的扫描根内（防止被篡改的 manifest 指向任意路径）。
fn canonical_roots() -> Vec<PathBuf> {
    let mut roots = scan_roots();
    roots.push(private_root());
    let mut out = Vec::new();
    for r in roots {
        if let Ok(c) = r.canonicalize() {
            if !out.contains(&c) {
                out.push(c);
            }
        }
    }
    out
}

/// 外置 SD 卡卷：/storage 下除 emulated/self 外的目录（典型卷名如 FD4C-49A5）；
/// 兜底补充 /mnt/media_rw 下挂载但 /storage 未出现的卷。测试用 MU_SCAN_SD_ROOTS（冒号分隔）覆盖。
fn sd_roots() -> Vec<PathBuf> {
    if let Ok(v) = std::env::var("MU_SCAN_SD_ROOTS") {
        let mut out: Vec<PathBuf> = v
            .split(':')
            .filter(|x| !x.is_empty())
            .map(PathBuf::from)
            .filter(|p| p.is_dir())
            .collect();
        out.sort();
        return out;
    }
    if std::env::var("MU_SCAN_ROOT")
        .map(|x| !x.is_empty())
        .unwrap_or(false)
    {
        return Vec::new();
    }
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir("/storage") {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.is_empty() || name.starts_with('.') || name == "emulated" || name == "self" {
                continue;
            }
            let p = e.path();
            if let Ok(md) = fs::symlink_metadata(&p) {
                if md.is_dir() && !out.contains(&p) {
                    out.push(p);
                }
            }
        }
    }
    if let Ok(rd) = fs::read_dir("/mnt/media_rw") {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.is_empty() || name.starts_with('.') {
                continue;
            }
            if Path::new("/storage").join(&name).is_dir() {
                continue;
            }
            let p = e.path();
            if let Ok(md) = fs::symlink_metadata(&p) {
                if md.is_dir() && !out.contains(&p) {
                    out.push(p);
                }
            }
        }
    }
    out.sort();
    out
}

/// 扫描卷列表：内置共享存储 + 已挂载的外置 SD 卡。
fn scan_roots() -> Vec<PathBuf> {
    let mut v = vec![root_dir()];
    for p in sd_roots() {
        if !v.contains(&p) {
            v.push(p);
        }
    }
    v
}

pub fn cmd_scan_zips(paths: &Paths, tiers: &str) -> i32 {
    let tiers_norm = tiers.to_ascii_lowercase();
    let t1 = tiers_norm.contains('1');
    let t2 = tiers_norm.contains('2');
    let t3 = tiers_norm.contains('3');
    let t4 = tiers_norm.contains('4');
    if !t1 && !t2 && !t3 && !t4 {
        eprintln!("用法: mu scan-zips t1|t2|t3|t4[,t2,t3]");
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
    let roots = scan_roots();
    if t1 {
        // T1 快速白名单：只列各下载工具/网盘/浏览器/聊天应用实际落盘目录（2026-12 联网核实）。
        // 说明：Download 用深度 3 一次覆盖 Download/QQ、Download/WeiXin、Download/QuarkDownloads、
        // Download/UCDownloads、Download/123云盘、Download/QQBrowser 等子目录，不再单列重复项；
        // 浏览器/通用下载工具默认写公共 Download，用 Download（或根顶层 zip）覆盖即可，
        // 不再为它们配置额外的 Android/data 路径。
        struct Wl {
            rel: &'static str,
            depth: usize,
            skips: &'static [&'static str],
        }
        const NONE: &[&str] = &[];
        const T1_RELS: &[Wl] = &[
            // 公共/标准下载目录（浏览器、系统下载器、QQ/微信手动保存等）
            Wl {
                rel: "Download",
                depth: 3,
                skips: &[".thumbnails"],
            },
            // 聊天应用公共目录与 Android/data
            Wl {
                rel: "tencent/QQfile_recv",
                depth: 2,
                skips: NONE,
            },
            Wl {
                rel: "tencent/MicroMsg/Download",
                depth: 2,
                skips: NONE,
            },
            Wl {
                rel: "Android/data/com.tencent.mobileqq/Tencent/QQfile_recv",
                depth: 4,
                skips: &["cache"],
            },
            Wl {
                rel: "Android/data/com.tencent.mobileqq/files/QQfile_recv",
                depth: 3,
                skips: &["cache"],
            },
            Wl {
                rel: "Android/data/com.tencent.mm/MicroMsg",
                depth: 3,
                skips: &["cache", "webview_tmpl", "xlog"],
            },
            // 浏览器 / 下载工具
            Wl {
                rel: "UCDownloads",
                depth: 3,
                skips: NONE,
            },
            Wl {
                rel: "Android/data/com.UCMobile/files/UCDownloads",
                depth: 2,
                skips: NONE,
            },
            Wl {
                rel: "Android/data/com.UCMobile/files/Download",
                depth: 2,
                skips: NONE,
            },
            Wl {
                rel: "QQBrowser",
                depth: 3,
                skips: NONE,
            },
            Wl {
                rel: "ThunderDownload",
                depth: 2,
                skips: NONE,
            },
            Wl {
                rel: "Android/data/com.xunlei.downloadprovider/files/ThunderDownload",
                depth: 2,
                skips: NONE,
            },
            Wl {
                rel: "Android/data/com.xunlei.downloadprovider/files/Download",
                depth: 2,
                skips: NONE,
            },
            Wl {
                rel: "Quark",
                depth: 4,
                skips: NONE,
            },
            Wl {
                rel: "Android/data/com.quark.browser/files/Download",
                depth: 2,
                skips: NONE,
            },
            Wl {
                rel: "Android/data/com.quark.browser/files/download",
                depth: 2,
                skips: NONE,
            },
            Wl {
                rel: "Android/data/alook.browser/files/Download",
                depth: 2,
                skips: NONE,
            },
            Wl {
                rel: "Android/data/com.microsoft.emmx/files/Download",
                depth: 2,
                skips: NONE,
            },
            Wl {
                rel: "Android/data/com.coolapk.market/files/Download",
                depth: 2,
                skips: NONE,
            },
            // 网盘：百度 / 阿里 / 123 / 天翼 / 微云 / 115 / PikPak / Telegram
            Wl {
                rel: "BaiduNetdisk",
                depth: 3,
                skips: NONE,
            },
            Wl {
                rel: "BaiduNetdiskDownload",
                depth: 3,
                skips: NONE,
            },
            Wl {
                rel: "Android/data/com.baidu.netdisk/files/bddownload",
                depth: 2,
                skips: NONE,
            },
            Wl {
                rel: "Android/data/com.baidu.netdisk/files/Download",
                depth: 2,
                skips: NONE,
            },
            Wl {
                rel: "AliYunPan",
                depth: 3,
                skips: NONE,
            },
            Wl {
                rel: "MyDocuments/AliYunPan_Download",
                depth: 3,
                skips: NONE,
            },
            Wl {
                rel: "123云盘",
                depth: 3,
                skips: NONE,
            },
            Wl {
                rel: "ecloud",
                depth: 4,
                skips: NONE,
            },
            Wl {
                rel: "com/cn21/ecloud/file/download/finished",
                depth: 1,
                skips: NONE,
            },
            Wl {
                rel: "微云保存的文件",
                depth: 3,
                skips: NONE,
            },
            Wl {
                rel: "Android/data/com.qq.qcloud/files/Tencent/weiyun",
                depth: 4,
                skips: NONE,
            },
            Wl {
                rel: "Android/data/com.qq.qcloud/files/file",
                depth: 1,
                skips: NONE,
            },
            Wl {
                rel: "115wangpan/download",
                depth: 2,
                skips: NONE,
            },
            Wl {
                rel: "115",
                depth: 2,
                skips: NONE,
            },
            Wl {
                rel: "Android/data/com.pikcloud.pikpak/files/PikPak",
                depth: 3,
                skips: NONE,
            },
            Wl {
                rel: "Telegram",
                depth: 3,
                skips: NONE,
            },
            Wl {
                rel: "Android/data/org.telegram.messenger/files/Telegram",
                depth: 3,
                skips: NONE,
            },
            // 本地模块收集目录
            Wl {
                rel: "Magisk模块",
                depth: 3,
                skips: NONE,
            },
        ];
        for base in &roots {
            if sc.stopped {
                break;
            }
            // 卷根目录下的顶层 zip（如根目录直放的模块包；内置与 SD 卡都扫）
            sc.scan_flat(base);
            for w in T1_RELS {
                if sc.stopped {
                    break;
                }
                let d = base.join(w.rel);
                if !d.is_dir() {
                    continue;
                }
                if w.depth <= 1 {
                    sc.scan_flat(&d);
                } else {
                    sc.scan_tree(&d, w.depth, w.skips);
                }
                sc.maybe_progress();
            }
        }
    }
    if t2 && !sc.stopped {
        // T2 默认扫描里的全盘部分：内置共享存储 + 所有 SD 卡，深度上限 5；
        // 白名单 t1 负责覆盖更深的应用接收目录（如 QQfile_recv 嵌套目录）。
        for base in &roots {
            if sc.stopped {
                break;
            }
            sc.scan_tree(
                base,
                5,
                &["System Volume Information", "$RECYCLE.BIN", "Lost.Dir"],
            );
        }
    }
    if t4 && !sc.stopped {
        // T4 全盘扫描：内置共享存储 + 所有 SD 卡递归全部子目录（不限深度，包含 Android/data）；
        // 仅跳过隐藏目录（scan_tree 内置）与 Windows 卷系统目录。
        for base in &roots {
            if sc.stopped {
                break;
            }
            sc.scan_tree(
                base,
                usize::MAX,
                &["System Volume Information", "$RECYCLE.BIN", "Lost.Dir"],
            );
        }
    }
    if t3 && !sc.stopped {
        // T3 应用私有区（/data/user/0），只扫经核实的接收目录，跳过缓存/资源目录
        let priv_root = private_root();
        let roots: &[(&str, usize, &[&str])] = &[
            ("com.tencent.mobileqq/files/QQfile_recv", 4, &["cache"]),
            (
                "com.tencent.mm/MicroMsg",
                3,
                &["cache", "webview_tmpl", "xlog", "appbrand"],
            ),
            ("com.quark.browser/files/filedownloader", 2, &["cache"]),
        ];
        for (rel, depth, skips) in roots {
            let d = priv_root.join(rel);
            if d.is_dir() {
                sc.scan_tree(&d, *depth, skips);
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

/// `mu zips-readme <idx>`：读取扫描清单对应模块包根目录的 README.md（只读，校验扫描根）。
pub fn cmd_zips_readme(paths: &Paths, idx: &str) -> i32 {
    let manifest = read_manifest(paths);
    let (p, _id) = match manifest.get(idx) {
        Some(v) => v,
        None => {
            eprintln!("索引无效");
            return 1;
        }
    };
    let allowed = canonical_roots();
    let canon = match validate_local_action(Path::new(p), &allowed) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{}", e);
            return 1;
        }
    };
    match crate::zip::read_readme(&canon) {
        Some(t) => {
            print!("{}", t);
            0
        }
        None => {
            eprintln!("该模块包没有可读取的 README.md");
            1
        }
    }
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

fn select_manifest(paths: &Paths, csv: &str) -> Result<Vec<(String, String, String)>, String> {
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
            None => return Err(format!("列表含无效索引：{}", k)),
        }
    }
    if list.is_empty() || list.len() > 20 {
        return Err("列表为空或超过 20 项".to_string());
    }
    Ok(list)
}

fn rewrite_manifest(
    paths: &Paths,
    updates: &HashMap<String, Option<String>>,
) -> Result<(), String> {
    let content = read_text(&paths.zip_manifest);
    let lines = split_lines(&content);
    let mut out = String::new();
    for l in lines {
        let mut f: Vec<String> = l.split('\t').map(|x| x.to_string()).collect();
        if f.len() >= 10 {
            if let Some(u) = updates.get(&f[0]) {
                match u {
                    Some(p) => f[1] = p.clone(),
                    None => continue,
                }
            }
        }
        out.push_str(&f.join("\t"));
        out.push('\n');
    }
    let tmp = format!("{}.tmp", paths.zip_manifest.display());
    fs::write(&tmp, out.as_bytes()).map_err(|_| "更新清单失败".to_string())?;
    fs::rename(&tmp, &paths.zip_manifest).map_err(|_| "更新清单失败".to_string())?;
    Ok(())
}

/// 校验本地操作源文件：存在、普通文件、.zip、位于扫描根内、确实是根级 module.prop 的模块包。
fn validate_local_action(path: &Path, allowed: &[PathBuf]) -> Result<PathBuf, String> {
    let md = fs::symlink_metadata(path).map_err(|_| "文件不存在".to_string())?;
    if !md.file_type().is_file() {
        return Err("不是普通文件".into());
    }
    if !path
        .to_string_lossy()
        .to_ascii_lowercase()
        .ends_with(".zip")
    {
        return Err("不是 zip 文件".into());
    }
    let canon = path.canonicalize().map_err(|_| "路径无效".to_string())?;
    if !allowed.iter().any(|r| canon.starts_with(r)) {
        return Err("路径不在扫描目录内".into());
    }
    if crate::zip::read_module_prop(&canon).is_none() {
        return Err("不是有效模块包".into());
    }
    Ok(canon)
}

fn unique_dest(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let (stem, ext) = match name.rfind('.') {
        Some(i) => (&name[..i], &name[i..]),
        None => (name, ""),
    };
    for n in 1..10000 {
        let cand = dir.join(format!("{}-{}{}", stem, n, ext));
        if !cand.exists() {
            return cand;
        }
    }
    dir.join(format!("{}-{}{}", stem, std::process::id(), ext))
}

fn move_file(src: &Path, dst: &Path) -> Result<(), String> {
    if fs::rename(src, dst).is_ok() {
        let _ = fs::set_permissions(dst, fs::Permissions::from_mode(0o644));
        return Ok(());
    }
    // 跨文件系统（SD 卡 / 应用私有区 → 内置存储）回退为复制后校验再删源
    let tmp = dst.with_extension(format!("part{}", std::process::id()));
    match fs::copy(src, &tmp) {
        Ok(n) => {
            let src_len = fs::metadata(src).map(|m| m.len()).unwrap_or(n);
            if n != src_len {
                let _ = fs::remove_file(&tmp);
                return Err("复制不完整".into());
            }
            if fs::rename(&tmp, dst).is_err() {
                let _ = fs::remove_file(&tmp);
                return Err("写入目标失败".into());
            }
            let _ = fs::set_permissions(dst, fs::Permissions::from_mode(0o644));
            if fs::remove_file(src).is_err() {
                return Err("已复制但删除原文件失败".into());
            }
            Ok(())
        }
        Err(_) => {
            let _ = fs::remove_file(&tmp);
            Err("移动失败".into())
        }
    }
}

pub fn cmd_install_zips(paths: &Paths, csv: &str, ctx: &mut Ctx) -> i32 {
    let _ = fs::create_dir_all(&paths.tmp_dir);
    let list = match select_manifest(paths, csv) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("{}", e);
            return 1;
        }
    };
    let total = list.len();
    let mut lock = Lock::new(paths.lock_dir.clone());
    write_inst_state(paths, "installing", 0, total, 0, 0);
    if !lock.acquire(3) {
        ctx.out("LOG\t另一个安装链路正在安装，请稍后再试。");
        ctx.out("ZIPDONE\t0\t0");
        write_inst_state(paths, "done", 0, total, 0, 0);
        return 1;
    }
    let mut ok = 0usize;
    let mut fail = 0usize;
    let mut done = 0usize;
    for (idx, path, id) in &list {
        done += 1;
        let mut res_ok = false;
        if Path::new(path).is_file() && safe_id(id) {
            let _ = crate::scan::repair_stale_staged(paths, id);
            let r = install::install_archive(
                paths,
                &format!("z{}", idx),
                Path::new(path),
                false,
                |l| ctx.out(&format!("LOG\t{}", l)),
            );
            res_ok = r.ok;
        }
        if res_ok {
            ok += 1;
            if id != crate::ctx::MODULE_ID {
                crate::support::add(paths, 1);
            }
            ctx.out(&format!("ZIPINSTALL\t{}\t{}\tOK", idx, id));
        } else {
            fail += 1;
            ctx.out(&format!("ZIPINSTALL\t{}\t{}\tFAIL", idx, id));
        }
        write_inst_state(paths, "installing", done, total, ok, fail);
    }
    write_inst_state(paths, "done", total, total, ok, fail);
    lock.release();
    let _ = fs::remove_file(&paths.result_file);
    let _ = fs::remove_dir_all(&paths.tmp_dir);
    ctx.out(&format!("ZIPDONE\t{}\t{}", ok, fail));
    0
}

/// 把选中的模块 zip 移到内置共享存储 Download/modules（同名自动加 -N，跨文件系统复制后删源）。
pub fn cmd_move_zips(paths: &Paths, csv: &str, ctx: &mut Ctx) -> i32 {
    let list = match select_manifest(paths, csv) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("{}", e);
            return 1;
        }
    };
    let dst_dir = root_dir().join("Download").join("modules");
    if let Err(e) = fs::create_dir_all(&dst_dir) {
        eprintln!("创建目标目录失败：{}", e);
        return 1;
    }
    let dst_dir = dst_dir.canonicalize().unwrap_or(dst_dir);
    let allowed = canonical_roots();
    let mut ok = 0usize;
    let mut fail = 0usize;
    let mut updates: HashMap<String, Option<String>> = HashMap::new();
    for (idx, path, _id) in &list {
        let src = match validate_local_action(Path::new(path), &allowed) {
            Ok(p) => p,
            Err(e) => {
                fail += 1;
                ctx.out(&format!("ZIPFILE\t{}\tFAIL\t{}", idx, e));
                continue;
            }
        };
        if src.parent() == Some(dst_dir.as_path()) {
            ok += 1;
            ctx.out(&format!("ZIPFILE\t{}\tOK\t{}", idx, src.display()));
            continue;
        }
        let name = match src.file_name().and_then(|n| n.to_str()) {
            Some(n) if !n.is_empty() => n.to_string(),
            _ => {
                fail += 1;
                ctx.out(&format!("ZIPFILE\t{}\tFAIL\t文件名无效", idx));
                continue;
            }
        };
        let dst = unique_dest(&dst_dir, &name);
        match move_file(&src, &dst) {
            Ok(()) => {
                ok += 1;
                let ds = dst.to_string_lossy().into_owned();
                ctx.out(&format!("ZIPFILE\t{}\tOK\t{}", idx, ds));
                updates.insert(idx.clone(), Some(ds));
            }
            Err(e) => {
                fail += 1;
                ctx.out(&format!("ZIPFILE\t{}\tFAIL\t{}", idx, e));
            }
        }
    }
    if !updates.is_empty() {
        let _ = rewrite_manifest(paths, &updates);
    }
    ctx.out(&format!("ZIPDONE\t{}\t{}", ok, fail));
    0
}

/// 删除选中的模块 zip（不可恢复；仅限扫描根内且确实为模块包的文件）。
pub fn cmd_delete_zips(paths: &Paths, csv: &str, ctx: &mut Ctx) -> i32 {
    let list = match select_manifest(paths, csv) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("{}", e);
            return 1;
        }
    };
    let allowed = canonical_roots();
    let mut ok = 0usize;
    let mut fail = 0usize;
    let mut updates: HashMap<String, Option<String>> = HashMap::new();
    for (idx, path, _id) in &list {
        let src = match validate_local_action(Path::new(path), &allowed) {
            Ok(p) => p,
            Err(e) => {
                fail += 1;
                ctx.out(&format!("ZIPFILE\t{}\tFAIL\t{}", idx, e));
                continue;
            }
        };
        match fs::remove_file(&src) {
            Ok(()) => {
                ok += 1;
                ctx.out(&format!("ZIPFILE\t{}\tOK\t-", idx));
                updates.insert(idx.clone(), None);
            }
            Err(_) => {
                fail += 1;
                ctx.out(&format!("ZIPFILE\t{}\tFAIL\t删除失败", idx));
            }
        }
    }
    if !updates.is_empty() {
        let _ = rewrite_manifest(paths, &updates);
    }
    ctx.out(&format!("ZIPDONE\t{}\t{}", ok, fail));
    0
}
