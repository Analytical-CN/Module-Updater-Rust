//! check / update 两个主链路命令。

use std::fs;

use crate::ctx::{env_or, Ctx};
use crate::desc;
use crate::fetch;
use crate::install;
use crate::options;
use crate::scan;
use crate::state;
use crate::util::parse_digits;

fn guard_from_env(def: i64) -> u64 {
    let s = env_or("MU_SCAN_GUARD", &def.to_string());
    match parse_digits(&s) {
        Some(n) if n > 0 => n as u64,
        _ => def as u64,
    }
}

/// 对应 check.sh：只检测，不回装。
pub fn cmd_check(ctx: &mut Ctx) -> i32 {
    let paths = ctx.paths.clone();
    ctx.options = options::load(&paths.opt_file, &paths.ksud);
    let guard = guard_from_env(1800);
    let st = match scan::scan_live(ctx, false, guard) {
        Some(s) => s,
        None => {
            ctx.out("LOG\t扫描初始化失败");
            return 1;
        }
    };
    let (total, upd, err, stg, mod_total) = (st.done, st.upd, st.err, st.stg, st.mod_total);
    scan::result_cache(&paths);
    let rows_for_chg = scan::read_result_rows(&paths);
    scan::write_changelog_cache(&paths, &rows_for_chg);
    let d = desc::scan_result_text(total, upd, err, stg);
    desc::set(&mut ctx.desc, &mut ctx.lock, &d, &paths.tmp_dir);
    if ctx.options.prompt && !ctx.options.auto && upd > 0 {
        let mut d2 = format!("{} 个模块可更新 · 打开 WebUI 确认是否更新", upd);
        if err > 0 {
            d2.push_str(&format!(" · {} 个无法确认", err));
        }
        if stg > 0 {
            d2.push_str(&format!(" · {} 个待重启生效", stg));
        }
        desc::set(&mut ctx.desc, &mut ctx.lock, &d2, &paths.tmp_dir);
    }
    state::write(
        &paths.state_file,
        "done",
        total,
        mod_total,
        upd,
        err,
        0,
        0,
        stg,
    );

    if ctx.human {
        ctx.human_line(&format!(
            "Module Updater：已检测 {} 个模块，{} 个可更新，{} 个无法确认。",
            total, upd, err
        ));
        if upd > 0 {
            if ctx.options.prompt && !ctx.options.auto {
                ctx.human_line(&format!(
                    "发现 {} 个可更新模块；打开 WebUI 会弹窗询问是否更新。",
                    upd
                ));
            } else {
                ctx.human_line("请打开 Module Updater 的 WebUI 点「更新全部」执行更新。");
            }
        } else {
            ctx.human_line("没有需要更新的模块。");
        }
        ctx.cleanup();
        return 0;
    }

    let result_rows = scan::read_result_rows(&paths);
    for row in &result_rows {
        if row.id == crate::ctx::MODULE_ID {
            ctx.out(&format!("SELF\t{}", row.line8()));
        }
    }
    ctx.out(&format!("BADGE\t{}", upd));
    ctx.out(&format!(
        "BEGIN\t{}\t{}\t{}\t{}\t{}",
        total, upd, err, stg, mod_total
    ));
    for row in &result_rows {
        if row.id != crate::ctx::MODULE_ID {
            ctx.out(&format!("MOD\t{}", row.line8()));
        }
    }
    ctx.out("END");
    ctx.cleanup();
    0
}

/// 对应 update.sh：扫描 → 并发下载 → 逐个安装（串行 + 跨进程锁）。
/// silent=true 用于自动更新 / LSPosed Hook / 管理器 Action 等无界面静默链路；
/// WebUI 手动「更新全部」传 false，不受「无交互安装」开关影响。
pub fn cmd_update(ctx: &mut Ctx, silent: bool) -> i32 {
    if ctx.human {
        // 原实现把 fd1/fd2 重定向到 /dev/null，仅通过 fd3 回结论
        ctx.proto = false;
    }
    let paths = ctx.paths.clone();

    let st = match scan::scan_live(ctx, true, 4800) {
        Some(s) => s,
        None => {
            ctx.out("LOG\t扫描初始化失败");
            if ctx.human {
                ctx.human_line("Module Updater：扫描初始化失败。");
            }
            return 1;
        }
    };
    let (total, upd, err, stg_old, mod_total) = (st.done, st.upd, st.err, st.stg, st.mod_total);
    ctx.out(&format!("SCAN\t{}\t{}\t{}\t{}", total, upd, err, stg_old));
    let rows = scan::read_result_rows(&paths);
    for row in &rows {
        if row.id == crate::ctx::MODULE_ID {
            ctx.out(&format!("SELF\t{}", row.line8()));
        }
    }
    for row in &rows {
        if row.id != crate::ctx::MODULE_ID {
            ctx.out(&format!("MOD\t{}", row.line8()));
        }
    }

    if upd == 0 {
        scan::result_cache(&paths);
        let d = desc::scan_result_text(total, 0, err, stg_old);
        desc::set(&mut ctx.desc, &mut ctx.lock, &d, &paths.tmp_dir);
        state::write(
            &paths.state_file,
            "done",
            total,
            mod_total,
            0,
            err,
            0,
            0,
            stg_old,
        );
        ctx.out("LOG\t没有需要更新的模块。");
        ctx.out("BADGE\t0");
        ctx.out("DONE\t0\t0\t0\t0");
        if ctx.human {
            ctx.human_line(&format!(
                "Module Updater：已检测 {} 个模块，没有需要更新的模块。",
                total
            ));
        }
        ctx.cleanup();
        return 0;
    }

    // 扫描阶段已预取的跳过；未预取的（异常兜底）在此并发下载
    let mut dl_handles = Vec::new();
    for row in &rows {
        if row.status != "update" || row.zipurl == "-" {
            continue;
        }
        if paths.tmp_dir.join(format!("dl.{}", row.id)).exists() {
            continue;
        }
        let paths2 = paths.clone();
        let entries = ctx.mirrors.entries.clone();
        let id = row.id.clone();
        let zipurl = row.zipurl.clone();
        let mirror = row.mirror.clone();
        dl_handles.push(crate::util::spawn_small(move || {
            let tpl = crate::mirrors::mirror_tpl(&entries, &mirror);
            fetch::download(&paths2.curl, &paths2.tmp_dir, &id, &zipurl, tpl);
        }));
    }
    for h in dl_handles {
        let _ = h.join();
    }

    let mut ok: i64 = 0;
    let mut fail: i64 = 0;
    for row in &rows {
        if row.status != "update" {
            continue;
        }
        let dl = scan::read_dl(&paths, &row.id);
        if dl == "DL_OK" {
            ctx.out(&format!("DL\t{}\tOK", row.id));
            ok += 1;
        } else {
            ctx.out(&format!("DL\t{}\tFAIL", row.id));
            fail += 1;
        }
    }

    // ksud 安装没有全局锁：同一瞬间两个安装进程可能互相清理 modules_update/<id>
    if !ctx.lock.acquire(180) {
        ctx.out("LOG\t另一个更新链路正在安装，本次已取消，请稍后再试。");
        ctx.out("DONE\t0\t0\t0\t0");
        if ctx.human {
            ctx.human_line("Module Updater：另一个更新链路正在安装，本次已取消。");
        }
        ctx.cleanup();
        return 1;
    }

    let d = format!("正在更新 {} 个模块……已安装 0/{}", upd, upd);
    desc::set(&mut ctx.desc, &mut ctx.lock, &d, &paths.tmp_dir);
    state::write(
        &paths.state_file,
        "updating",
        total,
        mod_total,
        upd,
        err,
        0,
        0,
        stg_old,
    );

    let mut installed: i64 = 0;
    let mut failed: i64 = 0;
    let mut new_stg: i64 = 0;
    for row in &rows {
        if row.status != "update" {
            continue;
        }
        let zfile = paths.tmp_dir.join(format!("z.{}", row.id));
        if !zfile.exists() {
            continue;
        }
        ctx.out(&format!("INSTALL\t{}\tSTART", row.id));
        let _ = scan::repair_stale_staged(&paths, &row.id);
        let r = install::install_archive(&paths, &row.id, &zfile, silent, |l| {
            ctx.out(&format!("LOG\t{}", l))
        });
        let rc = r.ok;
        if rc {
            ctx.out(&format!("INSTALL\t{}\tOK", row.id));
            if row.id != crate::ctx::MODULE_ID {
                crate::support::add(&paths, 1);
            }
            installed += 1;
            if scan::is_staged(&paths, &row.id) {
                new_stg += 1;
            }
        } else {
            ctx.out(&format!("INSTALL\t{}\tFAIL", row.id));
            failed += 1;
        }
        let d = format!("正在更新 {} 个模块……已安装 {}/{}", upd, installed, upd);
        desc::set(&mut ctx.desc, &mut ctx.lock, &d, &paths.tmp_dir);
        state::write(
            &paths.state_file,
            "updating",
            total,
            mod_total,
            upd,
            err,
            installed,
            failed,
            stg_old,
        );
    }

    let mut remain = upd - installed;
    if remain < 0 {
        remain = 0;
    }
    let stg_total = stg_old + new_stg;
    let mut desc_text = format!("已更新 {} 个模块", installed);
    if failed > 0 {
        desc_text.push_str(&format!(" · {} 个安装失败", failed));
    }
    if remain > 0 {
        desc_text.push_str(&format!(" · 仍有 {} 个待更新", remain));
    } else if failed > 0 {
        desc_text.push_str(" · 其余已是最新");
    } else if new_stg > 0 {
        desc_text.push_str(&format!(" · {} 个待重启生效", new_stg));
    } else {
        desc_text.push_str(" · 全部模块已是最新");
    }
    desc::set(&mut ctx.desc, &mut ctx.lock, &desc_text, &paths.tmp_dir);
    state::write(
        &paths.state_file,
        "done",
        total,
        mod_total,
        remain,
        err,
        installed,
        failed,
        stg_total,
    );
    // 安装后的状态（待重启/已最新）需要重新检测才有准确明细，旧缓存不再可信
    let _ = fs::remove_file(&paths.result_file);
    let _ = fs::remove_file(&paths.changelog_file);
    ctx.out(&format!("STG\t{}", stg_total));
    ctx.out(&format!("BADGE\t{}", remain));
    ctx.lock.release();
    ctx.out(&format!(
        "DONE\t{}\t{}\t{}\t{}",
        ok, fail, installed, failed
    ));
    if ctx.human {
        ctx.human_line(&format!("Module Updater：{}。", desc_text));
    }
    ctx.cleanup();
    0
}
