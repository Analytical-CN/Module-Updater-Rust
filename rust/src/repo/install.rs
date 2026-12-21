//! 模块仓库安装任务：解析地址 → 镜像下载 → KernelSU 安装 → 状态与协议输出。

use std::fs;

use crate::ctx::Paths;
use crate::install;
use super::clean_line;
use super::resolve::{resolve_zip_pick, RepoPick};

/// 单行失败原因（供 `ZIPINSTALL` 第 5 列给 WebUI）：去换行/制表符并截断。
fn clip_reason(s: &str, max: usize) -> String {
    let c = clean_line(s);
    if c.is_empty() {
        "未知原因".into()
    } else {
        c.chars().take(max).collect()
    }
}

/// 下载仓库安装包到临时 zip（成功返回使用的镜像名；空串表示直连或未记录）。
fn download_repo_archive(
    paths: &Paths,
    id: &str,
    zipurl: &str,
    ctx: &mut crate::ctx::Ctx,
) -> Result<String, String> {
    ctx.out(&crate::protocol::log(format!("下载地址：{}", zipurl)));
    let zfile = paths.tmp_dir.join(format!("z.repo.{}", id));
    let errfile = paths.tmp_dir.join(format!("e.repo.{}", id));
    let mir = crate::mirrors::load(&paths.conf_file, &paths.mode_file, &paths.ksud);
    let (dl, used) = crate::fetch::download_via_mirrors(
        &paths.curl,
        &zfile,
        &errfile,
        zipurl,
        &mir.entries,
    );
    if dl {
        if !used.is_empty() {
            ctx.out(&crate::protocol::log(format!("下载镜像：{}", used)));
        }
        Ok(used)
    } else {
        Err("直连与所有镜像均未成功".into())
    }
}

/// 调 KernelSU 安装已下载的仓库模块包；失败原因统一返回。
fn install_repo_archive(paths: &Paths, id: &str, ctx: &mut crate::ctx::Ctx) -> Result<(), String> {
    let zfile = paths.tmp_dir.join(format!("z.repo.{}", id));
    let _ = crate::scan::repair_stale_staged(paths, id);
    let r = install::install_archive(paths, "repo", &zfile, false, |l| {
        ctx.out(&crate::protocol::log(l))
    });
    if r.ok {
        Ok(())
    } else {
        Err("KernelSU 安装器返回失败或超时".into())
    }
}

/// 写安装状态文件并清理任务临时目录（供 WebUI 轮询 ZIPDONE）。
fn finish_repo_task(paths: &Paths, total: usize, ok: usize, fail: usize) {
    let body = format!(
        "{}\ndone=1\ntotal={}\nok={}\nfail={}\n",
        crate::protocol::PHASE_DONE,
        total,
        ok,
        fail
    );
    let tmp = format!("{}.tmp", paths.inst_state.display());
    if fs::write(&tmp, body.as_bytes()).is_ok() {
        let _ = fs::rename(&tmp, &paths.inst_state);
    }
    let _ = fs::remove_dir_all(&paths.tmp_dir);
}

/// 解析仓库安装目标参数：
/// - 旧格式 `<id>`：Auto（按 id 本地优先）；
/// - `<id>~l~<base64(name)>`：本地索引精确 `(id, name)` 条目（同 id 多变体不歧义）；
/// - `<id>~o~<base64(name)>`（name 可省）：强制官方索引来源，跳过同 id 本地别名。
enum RepoChoice {
    Auto,
    Local(String),
    Official,
}

fn parse_repo_target(param: &str) -> Option<(String, RepoChoice)> {
    let Some((id, rest)) = param.split_once('~') else {
        return Some((param.to_string(), RepoChoice::Auto));
    };
    if id.is_empty() || !crate::scan_zips::safe_id(id) {
        return None;
    }
    let mut it = rest.split('~');
    let kind = it.next().unwrap_or("");
    let b64 = it.next().unwrap_or("");
    if it.next().is_some() {
        return None;
    }
    match kind {
        "o" => Some((id.to_string(), RepoChoice::Official)),
        "l" => {
            if b64.is_empty() {
                return None;
            }
            let bytes = crate::cmd_web::b64_decode(b64)?;
            let name = String::from_utf8(bytes).ok()?;
            if name.trim().is_empty() {
                return None;
            }
            Some((id.to_string(), RepoChoice::Local(name)))
        }
        _ => None,
    }
}

/// 后台任务：解析 zip → 镜像下载 → 安装。
/// `param` 见 `parse_repo_target`（兼容旧 `<id>`；WebUI 传带变体选择的编码参数）。
/// 输出协议：`ZIPINSTALL<TAB>0<TAB>id<TAB>OK` 成功；
/// `DLFAIL<TAB>原因` 获取下载地址/镜像下载失败；`FAIL<TAB>原因` 安装失败（避免下载失败被显示成安装失败）。
pub fn cmd_repo_install(paths: &Paths, param: &str, ctx: &mut crate::ctx::Ctx) -> i32 {
    let Some((id_owned, choice)) = parse_repo_target(param) else {
        eprintln!("非法模块 id / 仓库目标参数");
        return 1;
    };
    let id = id_owned.as_str();
    if !crate::scan_zips::safe_id(id) {
        eprintln!("非法模块 id");
        return 1;
    }
    let pick = match &choice {
        RepoChoice::Auto => RepoPick::Auto,
        RepoChoice::Local(name) => RepoPick::Local { name: name.as_str() },
        RepoChoice::Official => RepoPick::Official,
    };
    let _ = fs::create_dir_all(&paths.tmp_dir);
    let total = 1usize;
    let ok;
    let fail;
    match resolve_zip_pick(paths, id, pick) {
        Err(e) => {
            let why = clip_reason(&e, 120);
            ctx.out(&crate::protocol::log(format!("下载失败：{}", why)));
            ctx.out(&crate::protocol::zip_install_detail("0", id, crate::protocol::ST_DLFAIL, &why));
            ok = 0usize;
            fail = 1usize;
        }
        Ok(zipurl) => match download_repo_archive(paths, id, &zipurl, ctx) {
            Err(why) => {
                ctx.out(&crate::protocol::log(format!("下载失败（{}）", why)));
                ctx.out(&crate::protocol::zip_install_detail("0", id, crate::protocol::ST_DLFAIL, &why));
                ok = 0usize;
                fail = 1usize;
            }
            Ok(_) => match install_repo_archive(paths, id, ctx) {
                Ok(()) => {
                    ok = 1usize;
                    fail = 0usize;
                    if id != crate::ctx::MODULE_ID {
                        crate::support::add(paths, 1);
                    }
                    ctx.out(&crate::protocol::zip_install("0", id, crate::protocol::ST_OK));
                    let _ = fs::remove_file(&paths.result_file);
                    let _ = fs::remove_file(&paths.changelog_file);
                }
                Err(why) => {
                    ok = 0usize;
                    fail = 1usize;
                    ctx.out(&crate::protocol::log(format!("安装失败：{}", why)));
                    ctx.out(&crate::protocol::zip_install_detail("0", id, crate::protocol::ST_FAIL, &why));
                }
            },
        },
    }
    finish_repo_task(paths, total, ok, fail);
    ctx.out(&crate::protocol::zip_done(ok, fail));
    0
}

