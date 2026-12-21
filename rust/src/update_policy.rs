//! 更新链路纯策略：状态归类、暂态重试、防降级、下载动作与阶段标签。
//! 不做 IO、不启线程，便于单测且不与执行队列/状态机耦合。

use crate::scan::Row;

/// 归类为错误行的状态（网络/解析失败）。
pub fn is_err_status(s: &str) -> bool {
    matches!(s, "no_mirror" | "fetch_fail" | "no_zip") || s.starts_with("http_")
}

/// 仅对网络类暂态失败安排延迟重试；404/410、no_zip、清单结构错误不重试。
pub fn retryable_status(s: &str) -> bool {
    matches!(
        s,
        "no_mirror" | "fetch_fail" | "http_000" | "http_408" | "http_429"
    ) || (s.starts_with("http_5") && s.len() == 8)
}

/// 汇总结果行：(待更新, 错误, 待重启)。
pub fn counts<'a>(rows: impl IntoIterator<Item = &'a Row>) -> (i64, i64, i64) {
    let mut upd = 0i64;
    let mut err = 0i64;
    let mut stg = 0i64;
    for r in rows {
        match r.status.as_str() {
            "update" => upd += 1,
            "staged" => stg += 1,
            "latest" => {}
            s if is_err_status(s) => err += 1,
            _ => {}
        }
    }
    (upd, err, stg)
}

/// 目标版本号必须是有效正整数且严格高于当前已装版本（未安装允许）。
pub fn target_strictly_newer(target_code: &str, installed_code: Option<i64>) -> bool {
    let Some(target) = crate::util::parse_digits(target_code) else {
        return false;
    };
    if target <= 0 {
        return false;
    }
    match installed_code {
        Some(cur) => target > cur,
        None => true,
    }
}

/// 自动链路是否跳过该行：仅 `update` 行且目标不高于已装版本时降为 `latest`。
pub fn should_auto_skip(
    auto: bool,
    status: &str,
    target_code: &str,
    installed_code: Option<i64>,
) -> bool {
    auto && status == "update" && !target_strictly_newer(target_code, installed_code)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DlAction {
    /// 下载校验通过，交给串行安装队列
    Install,
    /// 本模块自身更新：等其它模块装完后最后安装
    HoldSelf,
    /// 首次下载/校验失败：延迟重试一次
    Retry,
    /// 重试仍失败或最终失败：输出 DL FAIL
    Fail,
}

/// 下载结果动作：attempts 为本次尝试序号（首次=1）；失败在 attempts<2 时重试一次。
pub fn download_action(ok: bool, attempts: u32, is_self: bool) -> DlAction {
    if !ok {
        if attempts < 2 {
            DlAction::Retry
        } else {
            DlAction::Fail
        }
    } else if is_self {
        DlAction::HoldSelf
    } else {
        DlAction::Install
    }
}

/// 运行阶段标签：扫描未完成或无事可做时 checking，否则 updating。
pub fn phase_label(
    scan_complete: bool,
    upd: i64,
    installed: i64,
    active_dl: usize,
    active_installs: usize,
) -> &'static str {
    if !scan_complete {
        "checking"
    } else if upd > 0 || installed > 0 || active_dl > 0 || active_installs > 0 {
        "updating"
    } else {
        "checking"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, st: &str) -> Row {
        Row {
            id: id.into(),
            status: st.into(),
            ..Row::default()
        }
    }

    #[test]
    fn status_classification() {
        assert!(is_err_status("no_mirror"));
        assert!(is_err_status("http_404"));
        assert!(!is_err_status("latest"));
        assert!(retryable_status("http_000"));
        assert!(retryable_status("http_503"));
        assert!(!retryable_status("http_404"));
        assert!(!retryable_status("bad"));
    }

    #[test]
    fn counts_rows() {
        let rows = vec![
            row("a", "update"),
            row("b", "update"),
            row("c", "staged"),
            row("d", "http_500"),
            row("e", "latest"),
        ];
        assert_eq!(counts(rows.iter()), (2, 1, 1));
    }

    #[test]
    fn auto_upgrade_guard() {
        assert!(target_strictly_newer("2", Some(1)));
        assert!(!target_strictly_newer("1", Some(1)));
        assert!(!target_strictly_newer("bad", None));
        assert!(target_strictly_newer("1", None));
        assert!(should_auto_skip(true, "update", "1", Some(2)));
        assert!(!should_auto_skip(false, "update", "1", Some(2)));
        assert!(should_auto_skip(true, "update", "1", Some(1)));
        assert!(!should_auto_skip(true, "update", "3", Some(2)));
        assert!(!should_auto_skip(true, "latest", "1", Some(2)));
    }

    #[test]
    fn download_actions() {
        assert_eq!(download_action(true, 1, false), DlAction::Install);
        assert_eq!(download_action(true, 1, true), DlAction::HoldSelf);
        assert_eq!(download_action(false, 1, false), DlAction::Retry);
        assert_eq!(download_action(false, 2, false), DlAction::Fail);
    }

    #[test]
    fn phase_labels() {
        assert_eq!(phase_label(false, 0, 0, 0, 0), "checking");
        assert_eq!(phase_label(true, 1, 0, 0, 0), "updating");
        assert_eq!(phase_label(true, 0, 0, 1, 0), "updating");
        assert_eq!(phase_label(true, 0, 0, 0, 0), "checking");
    }
}
