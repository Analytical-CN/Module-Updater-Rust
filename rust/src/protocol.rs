//! 输出协议单一事实源：更新/安装/仓库/扫描任务写出的 TSV 标签与行构造。
//! WebUI 解析侧只读同一份格式（`test/fixtures/protocol_stream.txt` 为双方契约样例，
//! `test/protocol_contract_test.js` 校验页面解析函数与 Rust 构造输出一致）。
//! 变更任何标签或列序时同步更新本文件、fixture 与页面解析。

pub const T_LOG: &str = "LOG";
pub const T_ERROR: &str = "ERROR";
pub const T_SCAN: &str = "SCAN";
pub const T_SELF: &str = "SELF";
pub const T_MOD: &str = "MOD";
pub const T_DL: &str = "DL";
pub const T_INSTALL: &str = "INSTALL";
pub const T_STG: &str = "STG";
pub const T_BADGE: &str = "BADGE";
pub const T_DONE: &str = "DONE";
pub const T_ZIPINSTALL: &str = "ZIPINSTALL";
pub const T_ZIPFILE: &str = "ZIPFILE";
pub const T_ZIPDONE: &str = "ZIPDONE";
pub const T_JOB: &str = "JOB";
pub const T_SPAWNED: &str = "SPAWNED";

pub const ST_START: &str = "START";
pub const ST_OK: &str = "OK";
pub const ST_FAIL: &str = "FAIL";
pub const ST_DLFAIL: &str = "DLFAIL";

pub const PHASE_DONE: &str = "phase=done";

/// 区分日志行（LOG/ERROR）与任务控制行；`poll` 截断时控制行必须全部保留。
pub fn is_log_line(line: &str) -> bool {
    matches!(line.split_once('\t'), Some((tag, _)) if tag == T_LOG || tag == T_ERROR)
}

pub fn log(msg: impl AsRef<str>) -> String {
    format!("{}\t{}", T_LOG, msg.as_ref())
}

pub fn scan(total: i64, upd: i64, err: i64, stg: i64) -> String {
    format!("{}\t{}\t{}\t{}\t{}", T_SCAN, total, upd, err, stg)
}

pub fn self_row(line8: &str) -> String {
    format!("{}\t{}", T_SELF, line8)
}

pub fn mod_row(line8: &str) -> String {
    format!("{}\t{}", T_MOD, line8)
}

pub fn dl(id: &str, ok: bool) -> String {
    format!("{}\t{}\t{}", T_DL, id, if ok { ST_OK } else { ST_FAIL })
}

pub fn install_start(id: &str) -> String {
    format!("{}\t{}\t{}", T_INSTALL, id, ST_START)
}

pub fn install(id: &str, ok: bool) -> String {
    format!(
        "{}\t{}\t{}",
        T_INSTALL,
        id,
        if ok { ST_OK } else { ST_FAIL }
    )
}

pub fn stg(n: i64) -> String {
    format!("{}\t{}", T_STG, n)
}

pub fn badge(n: i64) -> String {
    format!("{}\t{}", T_BADGE, n)
}

pub fn done(ok: i64, fail: i64, installed: i64, install_fail: i64) -> String {
    format!("{}\t{}\t{}\t{}\t{}", T_DONE, ok, fail, installed, install_fail)
}

pub fn zip_install(idx: &str, id: &str, status: &str) -> String {
    format!("{}\t{}\t{}\t{}", T_ZIPINSTALL, idx, id, status)
}

pub fn zip_install_detail(idx: &str, id: &str, status: &str, detail: &str) -> String {
    format!(
        "{}\t{}\t{}\t{}\t{}",
        T_ZIPINSTALL, idx, id, status, detail
    )
}

pub fn zip_file(idx: &str, status: &str, detail: &str) -> String {
    format!("{}\t{}\t{}\t{}", T_ZIPFILE, idx, status, detail)
}

pub fn zip_done(ok: usize, fail: usize) -> String {
    format!("{}\t{}\t{}", T_ZIPDONE, ok, fail)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../../test/fixtures/protocol_stream.txt");

    #[test]
    fn stream_fixture_matches_rust_writers() {
        let mut out = String::new();
        out.push_str(&log("开始检测"));
        out.push('\n');
        out.push_str(&scan(3, 2, 1, 0));
        out.push('\n');
        out.push_str(&self_row("adaptive_module_hub\tModule Updater\tbeta1004\tAnalytical_CN\t0\t2026-12-21\t0\t自更新\tbeta1003\t1003\t\t\t\t1004"));
        out.push('\n');
        out.push_str(&mod_row("demo_mod\t演示模块\tv2.0\tA,B\t42\t2026-12-21\t0\t演示\t1.0\t5\t\t\t\t20"));
        out.push('\n');
        out.push_str(&dl("demo_mod", true));
        out.push('\n');
        out.push_str(&log("重新安装：demo_mod"));
        out.push('\n');
        out.push_str(&install_start("demo_mod"));
        out.push('\n');
        out.push_str(&install("demo_mod", true));
        out.push('\n');
        out.push_str(&dl("old_mod", false));
        out.push('\n');
        out.push_str(&log("下载失败：old_mod"));
        out.push('\n');
        out.push_str(&stg(1));
        out.push('\n');
        out.push_str(&badge(1));
        out.push('\n');
        out.push_str(&done(1, 1, 1, 0));
        out.push('\n');
        out.push_str(&zip_install("1", "demo_mod", ST_OK));
        out.push('\n');
        out.push_str(&zip_install_detail("2", "bad_mod", ST_DLFAIL, "直连不可用"));
        out.push('\n');
        out.push_str(&zip_file("1", ST_OK, "-"));
        out.push('\n');
        out.push_str(&zip_done(1, 1));
        out.push('\n');
        assert_eq!(out, FIXTURE);
    }

    #[test]
    fn log_line_predicate() {
        assert!(is_log_line("LOG\tx"));
        assert!(is_log_line("ERROR\tboom"));
        assert!(!is_log_line("DL\ta\tOK"));
        assert!(!is_log_line("LOGX"));
    }
}
