//! `mu check` 检测命令（更新流水线见 `update_run.rs`）。

use crate::ctx::{env_or, Ctx};
use crate::desc;
use crate::options;
use crate::scan;
use crate::state;
use crate::util::parse_digits;

pub use crate::update_run::{cmd_update, cmd_update_with};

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
            ctx.out(&crate::protocol::log("扫描初始化失败"));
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
            ctx.out(&crate::protocol::self_row(&row.line8()));
        }
    }
    ctx.out(&crate::protocol::badge(upd));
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
