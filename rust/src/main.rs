//! Module Updater Rust 实现入口。
//!
//! 支持两种调用形态：
//! 1. 子命令：`mu check` / `mu update` / `mu status` / `mu poll [token]` / `mu spawn <kind> <token>` /
//!    `mu options get|set <m>` / `mu mirrors get|set <m>` / `mu hook urls|trigger|update` /
//!    `mu hook-ctl install|uninstall|status` / `mu action` / `mu hotinstall` / `mu uninstall` /
//!    `mu prop <file> <key>`。
//! 2. 多调用（busybox 风格）：可执行文件改名为 `check.sh` / `poll.sh` / `hook_ctl.sh` 等，
//!    自动按同名子命令分发，调用方无需改参数。

mod cmd_hook;
mod cmd_scan;
mod cmd_web;
mod ctx;
mod desc;
mod fetch;
mod hookctl;
mod install;
mod lock;
mod manifest;
mod mirrors;
mod net_shim;
mod options;
mod probe;
mod protocol;
mod reboot;
mod repo;
mod scan;
mod scan_zips;
mod state;
mod support;
mod update_policy;
mod update_run;
mod util;
mod zip;
mod zip_actions;

use std::path::Path;

fn usage() -> i32 {
    eprintln!(
        "用法: mu <check|update|status|poll|spawn|options|mirrors|hook|hook-ctl|action|hotinstall|uninstall|prop> [参数...]"
    );
    2
}

fn main() {
    let code = run();
    std::process::exit(code);
}

fn run() -> i32 {
    let raw: Vec<String> = std::env::args().collect();
    let argv0 = raw.first().cloned().unwrap_or_default();
    let base = Path::new(&argv0)
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    // 安装子进程网络垫片：以 curl / wget 名称调用时进入包装模式（不依赖子命令参数）
    if base == "curl" || base == "wget" {
        return net_shim::run(&base, &raw[1..]);
    }
    let stem = base.strip_suffix(".sh").unwrap_or(&base).replace('_', "-");

    const KNOWN: &[&str] = &[
        "check",
        "update",
        "status",
        "poll",
        "spawn",
        "options",
        "mirrors",
        "hook",
        "hook-ctl",
        "action",
        "hotinstall",
        "uninstall",
        "prop",
        "scan-zips",
        "zips-cancel",
        "zips-readme",
        "install-zips",
        "move-zips",
        "delete-zips",
        "repo",
        "bootcheck",
        "bootcheck-run",
        "lsp-hook",
        "no-interactive",
        "reboot-info",
        "reboot",
        "support",
    ];

    let (sub, args): (String, Vec<String>) = if KNOWN.contains(&stem.as_str()) {
        (stem, raw[1..].to_vec())
    } else {
        match raw.get(1) {
            Some(s) => (s.clone(), raw[2..].to_vec()),
            None => return usage(),
        }
    };

    match sub.as_str() {
        "check" => {
            let mut ctx = ctx::Ctx::new();
            cmd_scan::cmd_check(&mut ctx)
        }
        "update" => {
            let mut ctx = ctx::Ctx::new();
            cmd_scan::cmd_update(&mut ctx, true)
        }
        "status" => {
            let mut ctx = ctx::Ctx::new();
            cmd_web::cmd_status(&mut ctx)
        }
        "poll" => cmd_web::cmd_poll(&args),
        "spawn" => cmd_web::cmd_spawn(&args),
        "__job" => cmd_web::cmd_job(&args),
        "options" => {
            let mut ctx = ctx::Ctx::new();
            cmd_web::cmd_options(&mut ctx, &args)
        }
        "mirrors" => {
            let mut ctx = ctx::Ctx::new();
            cmd_web::cmd_mirrors(&mut ctx, &args)
        }
        "hook" => {
            let mut ctx = ctx::Ctx::new();
            cmd_hook::cmd_hook(&mut ctx, &args)
        }
        "hook-ctl" | "hookctl" => {
            let paths = ctx::Paths::detect();
            let action = args.first().map(String::as_str).unwrap_or("");
            hookctl::run(&paths, action)
        }
        "action" => {
            let mut ctx = ctx::Ctx::new();
            cmd_hook::cmd_action(&mut ctx)
        }
        "hotinstall" => {
            let mut ctx = ctx::Ctx::new();
            cmd_hook::cmd_hotinstall(&mut ctx)
        }
        "uninstall" => {
            let mut ctx = ctx::Ctx::new();
            cmd_hook::cmd_uninstall(&mut ctx)
        }
        "prop" => cmd_hook::cmd_prop(&args),
        "scan-zips" => {
            let paths = ctx::Paths::detect();
            let tiers = args.first().map(String::as_str).unwrap_or("t1");
            scan_zips::cmd_scan_zips(&paths, tiers)
        }
        "zips-cancel" => {
            let paths = ctx::Paths::detect();
            scan_zips::cmd_zips_cancel(&paths)
        }
        "zips-readme" => {
            let paths = ctx::Paths::detect();
            let idx = args.first().map(String::as_str).unwrap_or("");
            zip_actions::cmd_zips_readme(&paths, idx)
        }
        "install-zips" => {
            let paths = ctx::Paths::detect();
            let csv = args.first().map(String::as_str).unwrap_or("");
            let mut c = ctx::Ctx::new();
            zip_actions::cmd_install_zips(&paths, csv, &mut c)
        }
        "move-zips" => {
            let paths = ctx::Paths::detect();
            let csv = args.first().map(String::as_str).unwrap_or("");
            let mut c = ctx::Ctx::new();
            zip_actions::cmd_move_zips(&paths, csv, &mut c)
        }
        "delete-zips" => {
            let paths = ctx::Paths::detect();
            let csv = args.first().map(String::as_str).unwrap_or("");
            let mut c = ctx::Ctx::new();
            zip_actions::cmd_delete_zips(&paths, csv, &mut c)
        }
        "repo" => {
            let paths = ctx::Paths::detect();
            match args.first().map(String::as_str).unwrap_or("") {
                "refresh" => repo::cmd_repo_refresh(&paths, &args[1..]),
                "list" => repo::cmd_repo_list(&paths),
                "warm" => repo::cmd_repo_warm(&paths, &args[1..]),
                "sync" => repo::cmd_repo_sync(&paths, &args[1..]),
                "token" => repo::cmd_repo_token(&paths, &args[1..]),
                "install" => {
                    let mut c = ctx::Ctx::new();
                    repo::cmd_repo_install(
                        &paths,
                        args.get(1).map(String::as_str).unwrap_or(""),
                        &mut c,
                    )
                }
                "resolve" => {
                    match repo::resolve_zip(&paths, args.get(1).map(String::as_str).unwrap_or("")) {
                        Ok(u) => {
                            println!("{}", u);
                            0
                        }
                        Err(e) => {
                            eprintln!("{}", e);
                            1
                        }
                    }
                }
                _ => {
                    eprintln!("用法: repo refresh [--sched|--run|status] | list | warm [ttl] | sync [ttl|status] | token [set <token>|clear] | install <id>");
                    1
                }
            }
        }
        "bootcheck" => {
            let mut ctx = ctx::Ctx::new();
            cmd_hook::cmd_bootcheck(&mut ctx, &args)
        }
        "lsp-hook" => {
            let mut ctx = ctx::Ctx::new();
            cmd_hook::cmd_lsp_hook(&mut ctx, &args)
        }
        "no-interactive" => {
            let mut ctx = ctx::Ctx::new();
            cmd_hook::cmd_no_interactive(&mut ctx, &args)
        }
        "bootcheck-run" => {
            let mut ctx = ctx::Ctx::new();
            cmd_hook::cmd_bootcheck_run(&mut ctx)
        }
        "reboot-info" => {
            let paths = ctx::Paths::detect();
            reboot::cmd_reboot_info(&paths)
        }
        "reboot" => {
            let paths = ctx::Paths::detect();
            reboot::cmd_reboot(&paths, args.first().map(String::as_str).unwrap_or(""))
        }
        "support" => {
            let paths = ctx::Paths::detect();
            support::cmd_support(&paths, &args)
        }
        _ => usage(),
    }
}
