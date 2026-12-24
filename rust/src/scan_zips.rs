//! 本机 zip 扫描（T1 白名单 / T2 全盘 / T3 应用私有）与扫描清单输出；
//! 批量安装/移动/删除/README 等本地动作见 `zip_actions.rs`。

use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::ctx::Paths;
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

    /// 候选筛选：常规 `.zip` 后缀直接命中；`sniff` 开启时对非 `.zip` 文件做魔数嗅探，
    /// 兜住聊天软件改成无扩展名/伪扩展名哈希名的模块包。隐藏文件始终跳过。
    fn is_candidate(&self, path: &Path, name: &str, sniff: bool) -> bool {
        if name.starts_with('.') {
            return false;
        }
        if name.to_ascii_lowercase().ends_with(".zip") {
            return true;
        }
        sniff && crate::zip::is_zip_magic(path)
    }

    fn scan_flat(&mut self, dir: &Path, sniff: bool) {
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
                if !self.is_candidate(&e.path(), &name, sniff) {
                    continue;
                }
                self.process(&e.path());
            }
        }
    }

    fn scan_tree(&mut self, root: &Path, max_depth: usize, skip_names: &[&str], sniff: bool) {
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
                } else if ft.is_file() && self.is_candidate(&e.path(), &name, sniff) {
                    self.process(&e.path());
                }
            }
        }
    }
}

pub(crate) fn root_dir() -> PathBuf {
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
pub(crate) fn canonical_roots() -> Vec<PathBuf> {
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
            sc.scan_flat(base, true);
            for w in T1_RELS {
                if sc.stopped {
                    break;
                }
                let d = base.join(w.rel);
                if !d.is_dir() {
                    continue;
                }
                if w.depth <= 1 {
                    sc.scan_flat(&d, true);
                } else {
                    sc.scan_tree(&d, w.depth, w.skips, true);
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
                false,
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
                false,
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
                sc.scan_tree(&d, *depth, skips, true);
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
