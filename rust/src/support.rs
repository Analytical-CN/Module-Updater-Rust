//! 支持开发提示的累计计数：本模块每成功更新/安装 1 个其他模块计 1 次；
//! 每累计达到 10 次在状态里置 pending，前端下一次进入 WebUI 时自动打开「支持开发」弹层。
//! 用户点「不再提示」写入 optout 并清零，停止后续计数；未点则下个 10 次继续提示。
//! 状态写模块根 `support.conf`（count/pending/optout），同时写 KernelSU module config 持久化
//! （热安装后模块目录被重置时可从 config 回退恢复）。

use std::fs;

use crate::ctx::Paths;
use crate::options;

pub const THRESHOLD: u64 = 10;

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SupportState {
    pub count: u64,
    pub pending: bool,
    pub optout: bool,
}

fn parse_state(text: &str) -> SupportState {
    let mut st = SupportState::default();
    for raw in text.lines() {
        let line = raw.trim_end_matches('\r');
        if let Some(v) = line.strip_prefix("count=") {
            if let Ok(n) = v.trim().parse::<u64>() {
                st.count = n;
            }
        } else if let Some(v) = line.strip_prefix("pending=") {
            st.pending = v.trim() == "1";
        } else if let Some(v) = line.strip_prefix("optout=") {
            st.optout = v.trim() == "1";
        }
    }
    st
}

fn config_state(paths: &Paths) -> SupportState {
    let count = options::config_get(&paths.ksud, "support_count")
        .trim()
        .parse::<u64>()
        .unwrap_or(0);
    let pending = options::config_get(&paths.ksud, "support_pending").trim() == "1";
    let optout = options::config_get(&paths.ksud, "support_optout").trim() == "1";
    SupportState {
        count,
        pending,
        optout,
    }
}

/// 读取状态：模块根文件优先，文件不存在时回退 KernelSU module config。
pub fn load(paths: &Paths) -> SupportState {
    if paths.support_file.is_file() {
        let text = crate::util::read_text(&paths.support_file);
        parse_state(&text)
    } else {
        config_state(paths)
    }
}

/// 保存状态到模块根文件并同步 module config。
pub fn save(paths: &Paths, st: &SupportState) {
    let content = format!(
        "count={}\npending={}\noptout={}\n",
        st.count,
        if st.pending { 1 } else { 0 },
        if st.optout { 1 } else { 0 }
    );
    let _ = fs::write(&paths.support_file, content.as_bytes());
    options::config_set(&paths.ksud, "support_count", &st.count.to_string());
    options::config_set(
        &paths.ksud,
        "support_pending",
        if st.pending { "1" } else { "0" },
    );
    options::config_set(
        &paths.ksud,
        "support_optout",
        if st.optout { "1" } else { "0" },
    );
}

/// 热安装后模块目录被替换：只要 config 里存在任意支持状态键，就把 support.conf 回写恢复。
pub fn restore_file(paths: &Paths) {
    let has_any = !options::config_get(&paths.ksud, "support_count")
        .trim()
        .is_empty()
        || !options::config_get(&paths.ksud, "support_pending")
            .trim()
            .is_empty()
        || !options::config_get(&paths.ksud, "support_optout")
            .trim()
            .is_empty();
    if !has_any {
        return;
    }
    let st = config_state(paths);
    let content = format!(
        "count={}\npending={}\noptout={}\n",
        st.count,
        if st.pending { 1 } else { 0 },
        if st.optout { 1 } else { 0 }
    );
    let _ = fs::write(&paths.support_file, content.as_bytes());
}

/// 成功更新/安装其他模块后累加计数；达到 10 的整数倍时置 pending（每轮 10 个提示一次）。
/// 已点「不再提示」（optout）后完全停止计数。
pub fn add(paths: &Paths, n: u64) {
    if n == 0 {
        return;
    }
    let mut st = load(paths);
    if st.optout {
        return;
    }
    st.count = st.count.saturating_add(n);
    while st.count >= THRESHOLD {
        st.count -= THRESHOLD;
        st.pending = true;
    }
    save(paths, &st);
}

/// 前端已自动弹出本轮支持开发页：清除 pending，等待下一轮 10 个模块。
pub fn ack(paths: &Paths) {
    let mut st = load(paths);
    if st.pending {
        st.pending = false;
        save(paths, &st);
    }
}

/// 「不再提示」：永久停止自动弹出与计数（不影响设置页手动打开）。
pub fn optout(paths: &Paths) {
    let mut st = load(paths);
    st.optout = true;
    st.pending = false;
    st.count = 0;
    save(paths, &st);
}

/// `status` 追加字段：SUPPORT_COUNT / SUPPORT_PENDING / SUPPORT_OPTOUT。
pub fn status_lines(paths: &Paths) -> String {
    let st = load(paths);
    format!(
        "SUPPORT_COUNT={}\nSUPPORT_PENDING={}\nSUPPORT_OPTOUT={}\n",
        st.count,
        if st.pending { 1 } else { 0 },
        if st.optout { 1 } else { 0 }
    )
}

/// `mu support get|ack|optout|add <n>`。
pub fn cmd_support(paths: &Paths, args: &[String]) -> i32 {
    match args.first().map(String::as_str) {
        Some("get") | None => {
            print!("{}", status_lines(paths));
            0
        }
        Some("ack") => {
            ack(paths);
            let st = load(paths);
            println!("SUPPORT_PENDING={}", if st.pending { 1 } else { 0 });
            0
        }
        Some("optout") => {
            optout(paths);
            println!("SUPPORT_OPTOUT=1");
            0
        }
        Some("add") => {
            let n = args
                .get(1)
                .and_then(|s| s.trim().parse::<u64>().ok())
                .filter(|&v| v > 0 && v <= 1000)
                .unwrap_or(1);
            add(paths, n);
            print!("{}", status_lines(paths));
            0
        }
        _ => {
            eprintln!("用法: support get | ack | optout | add [n]");
            1
        }
    }
}
