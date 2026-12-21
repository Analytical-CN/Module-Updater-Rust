//! 本地扫描清单动作：批量安装、移动到 Download/modules、删除、读 README。

use std::collections::{HashMap, HashSet};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use crate::ctx::{Ctx, Paths};
use crate::install;
use crate::lock::Lock;
use crate::protocol;
use crate::util::{read_text, split_lines};
use crate::scan_zips::{canonical_roots, root_dir, safe_id};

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
        ctx.out(&protocol::log("另一个安装链路正在安装，请稍后再试。"));
        ctx.out(&protocol::zip_done(0, 0));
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
                |l| ctx.out(&protocol::log(l)),
            );
            res_ok = r.ok;
        }
        if res_ok {
            ok += 1;
            if id != crate::ctx::MODULE_ID {
                crate::support::add(paths, 1);
            }
            ctx.out(&protocol::zip_install(idx, id, protocol::ST_OK));
        } else {
            fail += 1;
            ctx.out(&protocol::zip_install(idx, id, protocol::ST_FAIL));
        }
        write_inst_state(paths, "installing", done, total, ok, fail);
    }
    write_inst_state(paths, "done", total, total, ok, fail);
    lock.release();
    let _ = fs::remove_file(&paths.result_file);
    let _ = fs::remove_dir_all(&paths.tmp_dir);
    ctx.out(&protocol::zip_done(ok, fail));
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
                ctx.out(&protocol::zip_file(idx, protocol::ST_FAIL, &e));
                continue;
            }
        };
        if src.parent() == Some(dst_dir.as_path()) {
            ok += 1;
            ctx.out(&protocol::zip_file(idx, protocol::ST_OK, &src.to_string_lossy()));
            continue;
        }
        let name = match src.file_name().and_then(|n| n.to_str()) {
            Some(n) if !n.is_empty() => n.to_string(),
            _ => {
                fail += 1;
                ctx.out(&protocol::zip_file(idx, protocol::ST_FAIL, "文件名无效"));
                continue;
            }
        };
        let dst = unique_dest(&dst_dir, &name);
        match move_file(&src, &dst) {
            Ok(()) => {
                ok += 1;
                let ds = dst.to_string_lossy().into_owned();
                ctx.out(&protocol::zip_file(idx, protocol::ST_OK, &ds));
                updates.insert(idx.clone(), Some(ds));
            }
            Err(e) => {
                fail += 1;
                ctx.out(&protocol::zip_file(idx, protocol::ST_FAIL, &e));
            }
        }
    }
    if !updates.is_empty() {
        let _ = rewrite_manifest(paths, &updates);
    }
    ctx.out(&protocol::zip_done(ok, fail));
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
                ctx.out(&protocol::zip_file(idx, protocol::ST_FAIL, &e));
                continue;
            }
        };
        match fs::remove_file(&src) {
            Ok(()) => {
                ok += 1;
                ctx.out(&protocol::zip_file(idx, protocol::ST_OK, "-"));
                updates.insert(idx.clone(), None);
            }
            Err(_) => {
                fail += 1;
                ctx.out(&protocol::zip_file(idx, protocol::ST_FAIL, "删除失败"));
            }
        }
    }
    if !updates.is_empty() {
        let _ = rewrite_manifest(paths, &updates);
    }
    ctx.out(&protocol::zip_done(ok, fail));
    0
}
