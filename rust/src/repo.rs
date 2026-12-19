//! KernelSU 官方仓库索引（modules.kernelsu.org）缓存、列表、详情页解析与安装任务；
//! 另读取模块目录 `repo-indexes/*.conf` 下的多个本地索引（随包附带作者推荐索引，
//! 可通过 ADB 直接增删改，WebUI 不展示管理）。列表优先展示本地索引、其后官方索引、
//! 本模块自身置末；本地条目自带 zipUrl 或 updateJson 来源，列表零网络请求。

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use crate::ctx::{env_or, Paths};
use crate::install;
use crate::manifest::parse_prop;
use crate::util::{now_secs, read_text};

pub const INDEX_URL: &str = "https://modules.kernelsu.org/search/zh-CN.json";
pub const DETAIL_BASE: &str = "https://modules.kernelsu.org/zh-CN/modules/";
const RESOLVE_TTL: i64 = 12 * 3600;

#[derive(Debug, Clone)]
pub enum J {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
}
impl J {
    fn get(&self, k: &str) -> Option<&J> {
        match self {
            J::Obj(v) => v.iter().find(|(x, _)| x == k).map(|(_, y)| y),
            _ => None,
        }
    }
    fn as_str(&self) -> &str {
        match self {
            J::Str(s) => s,
            _ => "",
        }
    }
    fn as_arr(&self) -> &[J] {
        match self {
            J::Arr(a) => a,
            _ => &[],
        }
    }
    fn as_i64(&self) -> i64 {
        match self {
            J::Num(n) => *n as i64,
            J::Str(s) => s.parse().unwrap_or(0),
            _ => 0,
        }
    }
    fn as_bool(&self) -> bool {
        matches!(self, J::Bool(true))
    }
}

struct P<'a> {
    s: &'a [u8],
    i: usize,
}
impl<'a> P<'a> {
    fn ws(&mut self) {
        while self.i < self.s.len() && (self.s[self.i] as char).is_ascii_whitespace() {
            self.i += 1;
        }
    }
    fn val(&mut self, depth: usize) -> Result<J, String> {
        if depth > 48 {
            return Err("json too deep".into());
        }
        self.ws();
        let c = *self.s.get(self.i).ok_or("eof")?;
        match c {
            b'{' => {
                self.i += 1;
                let mut v = Vec::new();
                loop {
                    self.ws();
                    if *self.s.get(self.i).ok_or("eof")? == b'}' {
                        self.i += 1;
                        break;
                    }
                    let k = self.str()?;
                    self.ws();
                    if *self.s.get(self.i).ok_or("eof")? != b':' {
                        return Err("colon".into());
                    }
                    self.i += 1;
                    let x = self.val(depth + 1)?;
                    v.push((k, x));
                    self.ws();
                    match *self.s.get(self.i).ok_or("eof")? {
                        b',' => self.i += 1,
                        b'}' => {
                            self.i += 1;
                            break;
                        }
                        _ => return Err("obj".into()),
                    }
                }
                Ok(J::Obj(v))
            }
            b'[' => {
                self.i += 1;
                let mut v = Vec::new();
                loop {
                    self.ws();
                    if *self.s.get(self.i).ok_or("eof")? == b']' {
                        self.i += 1;
                        break;
                    }
                    v.push(self.val(depth + 1)?);
                    self.ws();
                    match *self.s.get(self.i).ok_or("eof")? {
                        b',' => self.i += 1,
                        b']' => {
                            self.i += 1;
                            break;
                        }
                        _ => return Err("arr".into()),
                    }
                }
                Ok(J::Arr(v))
            }
            b'"' => Ok(J::Str(self.str()?)),
            b't' => {
                if self.s.get(self.i..self.i + 4) == Some(b"true") {
                    self.i += 4;
                    Ok(J::Bool(true))
                } else {
                    Err("lit".into())
                }
            }
            b'f' => {
                if self.s.get(self.i..self.i + 5) == Some(b"false") {
                    self.i += 5;
                    Ok(J::Bool(false))
                } else {
                    Err("lit".into())
                }
            }
            b'n' => {
                if self.s.get(self.i..self.i + 4) == Some(b"null") {
                    self.i += 4;
                    Ok(J::Null)
                } else {
                    Err("lit".into())
                }
            }
            _ => {
                let st = self.i;
                while self.i < self.s.len() {
                    let ch = self.s[self.i];
                    if ch.is_ascii_digit()
                        || ch == b'-'
                        || ch == b'+'
                        || ch == b'.'
                        || ch == b'e'
                        || ch == b'E'
                    {
                        self.i += 1;
                    } else {
                        break;
                    }
                }
                let t = std::str::from_utf8(&self.s[st..self.i]).map_err(|_| "num")?;
                let n: f64 = t.parse().map_err(|_| "num")?;
                Ok(J::Num(n))
            }
        }
    }
    fn str(&mut self) -> Result<String, String> {
        if *self.s.get(self.i).ok_or("eof")? != b'"' {
            return Err("str".into());
        }
        self.i += 1;
        let mut out = String::new();
        while self.i < self.s.len() {
            let c = self.s[self.i];
            if c == b'"' {
                self.i += 1;
                return Ok(out);
            }
            if c == b'\\' {
                self.i += 1;
                let e = *self.s.get(self.i).ok_or("eof")?;
                self.i += 1;
                match e {
                    b'n' => out.push('\n'),
                    b't' => out.push('\t'),
                    b'r' => out.push('\r'),
                    b'b' => out.push('\u{8}'),
                    b'f' => out.push('\u{c}'),
                    b'u' => {
                        let h = std::str::from_utf8(self.s.get(self.i..self.i + 4).ok_or("eof")?)
                            .map_err(|_| "hex")?;
                        let v = u32::from_str_radix(h, 16).map_err(|_| "hex")?;
                        self.i += 4;
                        out.push(char::from_u32(v).unwrap_or(' '));
                    }
                    x => out.push(x as char),
                }
            } else {
                let rest = std::str::from_utf8(&self.s[self.i..]).map_err(|_| "utf8")?;
                let ch = rest.chars().next().ok_or("eof")?;
                out.push(ch);
                self.i += ch.len_utf8();
            }
        }
        Err("unterminated".into())
    }
}

pub fn parse_json(s: &str) -> Result<J, String> {
    let mut p = P {
        s: s.as_bytes(),
        i: 0,
    };
    let v = p.val(0)?;
    p.ws();
    if p.i != p.s.len() {
        return Err("trailing".into());
    }
    Ok(v)
}

fn clean_line(s: &str) -> String {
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

fn curl_get(
    curl: &Path,
    url: &str,
    out: &Path,
    timeout: u32,
    max_bytes: u64,
) -> Result<(), String> {
    let st = Command::new(curl)
        .arg("-4")
        .arg("-fLsS")
        .arg("-m")
        .arg(timeout.to_string())
        .arg("-o")
        .arg(out)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("无法启动 curl: {}", e))?;
    if !st.success() {
        return Err("网络请求失败".into());
    }
    let len = fs::metadata(out).map(|m| m.len()).unwrap_or(0);
    if len == 0 || len > max_bytes {
        return Err("响应大小异常".into());
    }
    Ok(())
}

fn validate_index(text: &str) -> Result<J, String> {
    let j = parse_json(text)?;
    if j.get("schemaVersion").map(|v| v.as_i64()) != Some(1) {
        return Err("索引 schemaVersion 不匹配".into());
    }
    let mods = j.get("modules").map(|v| v.as_arr()).unwrap_or(&[]);
    if mods.is_empty() {
        return Err("索引 modules 为空".into());
    }
    if mods
        .iter()
        .any(|m| m.get("id").map(|x| x.as_str()).unwrap_or("").is_empty())
    {
        return Err("索引条目缺少 id".into());
    }
    Ok(j)
}

/// 输出一行仓库索引 TSV（13 列）：前 12 列同原格式，第 13 列 `local` 标记本地索引来源。
#[allow(clippy::too_many_arguments)]
fn push_repo_row(
    out: &mut String,
    paths: &Paths,
    id: &str,
    name: &str,
    version: &str,
    authors: &str,
    stars: i64,
    updated: &str,
    meta: bool,
    summary: &str,
    local: bool,
) {
    let inst = parse_prop(&paths.modules_dir.join(id).join("module.prop"));
    let staged = parse_prop(&paths.modules_update_dir.join(id).join("module.prop"));
    // 只有真实完整的 modules_update/<id>/module.prop 才算待重启；孤立 update 标记不显示
    let (stg_v, stg_c) =
        if staged.id == id && (!staged.version.is_empty() || !staged.version_code.is_empty()) {
            (staged.version.clone(), staged.version_code.clone())
        } else {
            (String::new(), String::new())
        };
    out.push_str(&format!(
        "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
        id,
        name,
        version,
        authors,
        stars,
        updated,
        if meta { "1" } else { "0" },
        summary,
        inst.version,
        inst.version_code,
        stg_v,
        stg_c,
        if local { "local" } else { "" }
    ));
}

const LOCAL_INDEX_DIR: &str = "repo-indexes";

#[derive(Clone)]
enum LocalSource {
    Zip(String),
    Json(String),
}

#[derive(Clone)]
struct LocalEntry {
    id: String,
    name: String,
    version: String,
    source: LocalSource,
    authors: String,
    summary: String,
    updated: String,
}

fn local_index_dir(paths: &Paths) -> std::path::PathBuf {
    paths.root.join(LOCAL_INDEX_DIR)
}

/// 解析单行本地索引（`repo-indexes/*.conf`）：
/// `id|name|version|versionCode|source|authors|summary|updatedAt[|device]`
/// - `source`：`zip=<url>` 直接安装包地址；`json=<url>` update.json（安装时解析 zipUrl）
/// - 可选第 9 列 `device`：仅当本机 `ro.product.model`（`MU_MODEL` 可覆盖）匹配时生效
fn parse_local_line(line: &str) -> Option<(LocalEntry, String)> {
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
    let valid_url = |u: &str| u.starts_with("https://") || u.starts_with("http://");
    let (kind, uri) = f[4].split_once('=')?;
    if !valid_url(uri) {
        return None;
    }
    let source = match kind {
        "zip" => LocalSource::Zip(uri.to_string()),
        "json" => LocalSource::Json(uri.to_string()),
        _ => return None,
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
        source,
        authors: clean_line(f[5]),
        summary: clean_line(f[6]),
        updated: clean_line(f[7]),
    };
    Some((entry, device))
}

/// 读取模块目录 `repo-indexes/*.conf` 的全部本地索引（文件名排序、文件内行序）：
/// 过滤设备不匹配条目、同 id 仅保留首个（后者不覆盖前者，多文件/多行冲突取先出现的）。
fn load_local_index(paths: &Paths) -> Vec<LocalEntry> {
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
    let mut seen: HashSet<String> = HashSet::new();
    for fp in files {
        let text = read_text(&fp);
        for line in crate::util::split_lines(&text) {
            let Some((e, device)) = parse_local_line(line) else {
                continue;
            };
            if !device.is_empty() && device != model {
                continue;
            }
            if seen.insert(e.id.clone()) {
                out.push(e);
            }
        }
    }
    out
}

fn find_local_entry(paths: &Paths, id: &str) -> Option<LocalEntry> {
    load_local_index(paths).into_iter().find(|e| e.id == id)
}

/// 当前设备型号（`ro.product.model`）；`MU_MODEL` 环境变量可覆盖（测试）。
fn device_model() -> String {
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

fn parse_manifest_json(text: &str) -> Option<(String, String, String)> {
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

/// 按当前镜像模式抓取 update.json 清单（复用镜像逻辑，解析失败再直连兜底一次）。
fn fetch_manifest_url(paths: &Paths, url: &str) -> Option<(String, String, String)> {
    let st = crate::mirrors::load(&paths.conf_file, &paths.mode_file, &paths.ksud);
    let base = format!(
        "{}.manifest.{}",
        paths.repo_zip.display(),
        std::process::id()
    );
    let zpath = std::path::PathBuf::from(format!("{}.tmp", base));
    let epath = std::path::PathBuf::from(format!("{}.err", base));
    let (ok, _) = crate::fetch::download_via_mirrors(&paths.curl, &zpath, &epath, url, &st.entries);
    let body = if ok { Some(read_text(&zpath)) } else { None };
    let _ = fs::remove_file(&zpath);
    let _ = fs::remove_file(&epath);
    if let Some(t) = body {
        if let Some(r) = parse_manifest_json(&t) {
            return Some(r);
        }
    }
    if let Ok(t) = curl_capture_timeout(&paths.curl, url, 8) {
        if let Some(r) = parse_manifest_json(&t) {
            return Some(r);
        }
    }
    None
}

fn push_local_row(out: &mut String, paths: &Paths, e: &LocalEntry) {
    let summary: String = e.summary.chars().take(200).collect();
    push_repo_row(
        out, paths, &e.id, &e.name, &e.version, &e.authors, 0, &e.updated, false, &summary, true,
    );
}

pub fn cmd_repo_refresh(paths: &Paths) -> i32 {
    let tmp = format!("{}.tmp", paths.repo_index.display());
    if let Err(e) = curl_get(&paths.curl, INDEX_URL, Path::new(&tmp), 20, 8 * 1024 * 1024) {
        let _ = fs::remove_file(&tmp);
        eprintln!("索引刷新失败：{}", e);
        return 1;
    }
    let text = read_text(Path::new(&tmp));
    if let Err(e) = validate_index(&text) {
        let _ = fs::remove_file(&tmp);
        eprintln!("索引校验失败：{}", e);
        return 1;
    }
    if fs::rename(&tmp, &paths.repo_index).is_err() {
        let _ = fs::remove_file(&tmp);
        eprintln!("索引写入失败");
        return 1;
    }
    let _ = fs::write(
        format!("{}.meta", paths.repo_index.display()),
        format!("fetched={}\n", now_secs()),
    );
    0
}

pub fn cmd_repo_list(paths: &Paths) -> i32 {
    let locals = load_local_index(paths);
    // 官方索引缓存缺失时先刷新；离线或损坏时若存在本地索引仍继续输出本地条目
    if !paths.repo_index.is_file() {
        let _ = cmd_repo_refresh(paths);
    }
    let official_raw: Option<String> = if paths.repo_index.is_file() {
        Some(read_text(&paths.repo_index))
    } else {
        None
    };
    let mut official = String::new();
    if let Some(text) = official_raw {
        match parse_json(&text) {
            Ok(j) => {
                for m in j.get("modules").map(|v| v.as_arr()).unwrap_or(&[]) {
                    let id = m.get("id").map(|x| x.as_str()).unwrap_or("");
                    if id.is_empty() {
                        continue;
                    }
                    // 本地索引优先：同 id 已有本地条目时不再输出官方行
                    if locals.iter().any(|e| e.id == id) {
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
                    let updated = m.get("updatedAt").map(|x| x.as_str()).unwrap_or("");
                    let meta = m.get("metamodule").map(|x| x.as_bool()).unwrap_or(false);
                    let summary = clean_line(m.get("summary").map(|x| x.as_str()).unwrap_or(""));
                    let summary: String = summary.chars().take(200).collect();
                    push_repo_row(
                        &mut official,
                        paths,
                        id,
                        &name,
                        &version,
                        &authors,
                        stars,
                        updated,
                        meta,
                        &summary,
                        false,
                    );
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
    // 排序：本地索引条目在前（文件/行顺序）→ 官方索引 → 本模块自身置末
    let mut out = String::new();
    for e in locals.iter().filter(|e| e.id != crate::ctx::MODULE_ID) {
        push_local_row(&mut out, paths, e);
    }
    out.push_str(&official);
    for e in locals.iter().filter(|e| e.id == crate::ctx::MODULE_ID) {
        push_local_row(&mut out, paths, e);
    }
    use std::io::Write;
    let mut o = std::io::stdout().lock();
    let _ = o.write_all(out.as_bytes());
    let _ = o.flush();
    0
}

/// 解析详情页 HTML 里的 GitHub release zip 链接（优先非 log 包）。
pub fn extract_zip_url(html: &str) -> Option<String> {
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

fn load_zip_cache(paths: &Paths) -> HashMap<String, (String, i64)> {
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

pub fn resolve_zip(paths: &Paths, id: &str) -> Result<String, String> {
    if id.is_empty() || !crate::scan_zips::safe_id(id) {
        return Err("非法模块 id".into());
    }
    // 本地索引优先：zip= 直接返回地址；json= 拉取 update.json 取 zipUrl（不写详情页缓存）
    if let Some(e) = find_local_entry(paths, id) {
        return match e.source {
            LocalSource::Zip(u) => Ok(u),
            LocalSource::Json(u) => fetch_manifest_url(paths, &u)
                .map(|(_, _, z)| z)
                .ok_or_else(|| format!("{} 的更新清单暂不可用，请稍后重试", e.name)),
        };
    }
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

fn curl_capture(curl: &Path, url: &str) -> Result<String, String> {
    curl_capture_timeout(curl, url, 15)
}

fn curl_capture_timeout(curl: &Path, url: &str, secs: u32) -> Result<String, String> {
    let o = Command::new(curl)
        .arg("-4")
        .arg("-fLsS")
        .arg("-m")
        .arg(secs.to_string())
        .arg(url)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    if !o.status.success() {
        return Err("网络请求失败".into());
    }
    Ok(String::from_utf8_lossy(&o.stdout).into_owned())
}

/// 后台任务：解析官方 zip → 镜像下载 → 安装。
pub fn cmd_repo_install(paths: &Paths, id: &str, ctx: &mut crate::ctx::Ctx) -> i32 {
    if !crate::scan_zips::safe_id(id) {
        eprintln!("非法模块 id");
        return 1;
    }
    let _ = fs::create_dir_all(&paths.tmp_dir);
    let total = 1usize;
    let mut ok = 0usize;
    let fail;
    // 确保索引存在（用于日志/存在性非必需）
    let _ = INDEX_URL;
    match resolve_zip(paths, id) {
        Err(e) => {
            ctx.out(&format!("LOG\t{}", e));
            ctx.out(&format!("ZIPINSTALL\t0\t{}\tFAIL", id));
            fail = 1usize;
        }
        Ok(zipurl) => {
            ctx.out(&format!("LOG\t下载地址：{}", zipurl));
            let zfile = paths.tmp_dir.join(format!("z.repo.{}", id));
            let errfile = paths.tmp_dir.join(format!("e.repo.{}", id));
            let mir = crate::mirrors::load(&paths.conf_file, &paths.mode_file, &paths.ksud);
            let (dl, used) = crate::fetch::download_via_mirrors(
                &paths.curl,
                &zfile,
                &errfile,
                &zipurl,
                &mir.entries,
            );
            if !dl {
                ctx.out("LOG\t下载失败（直连与所有镜像均未成功）");
                ctx.out(&format!("ZIPINSTALL\t0\t{}\tFAIL", id));
                fail = 1usize;
            } else {
                if !used.is_empty() {
                    ctx.out(&format!("LOG\t下载镜像：{}", used));
                }
                let _ = crate::scan::repair_stale_staged(paths, id);
                let r = install::install_archive(paths, "repo", &zfile, false, |l| {
                    ctx.out(&format!("LOG\t{}", l))
                });
                if r.ok {
                    ok = 1;
                    if id != crate::ctx::MODULE_ID {
                        crate::support::add(paths, 1);
                    }
                    ctx.out(&format!("ZIPINSTALL\t0\t{}\tOK", id));
                    let _ = fs::remove_file(&paths.result_file);
                    let _ = fs::remove_file(&paths.changelog_file);
                    fail = 0;
                } else {
                    fail = 1;
                    ctx.out(&format!("ZIPINSTALL\t0\t{}\tFAIL", id));
                }
            }
        }
    }
    // 写安装状态（供 UI 轮询）
    let body = format!(
        "phase=done\ndone=1\ntotal={}\nok={}\nfail={}\n",
        total, ok, fail
    );
    let tmp = format!("{}.tmp", paths.inst_state.display());
    if fs::write(&tmp, body.as_bytes()).is_ok() {
        let _ = fs::rename(&tmp, &paths.inst_state);
    }
    let _ = fs::remove_dir_all(&paths.tmp_dir);
    let _ = curl_capture; // 预留：其他元数据抓取
    ctx.out(&format!("ZIPDONE\t{}\t{}", ok, fail));
    0
}

/// 供测试/调试：抓取文本（未在命令路径使用）。
#[allow(dead_code)]
pub fn fetch_text(curl: &Path, url: &str) -> Result<String, String> {
    curl_capture(curl, url)
}

#[allow(dead_code)]
pub fn sleep_ms(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

#[allow(dead_code)]
pub fn env_curl() -> std::path::PathBuf {
    std::path::PathBuf::from(env_or("CURL", "/system/bin/curl"))
}
