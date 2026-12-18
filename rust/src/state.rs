//! WebUI 轮询用的进度快照（原子替换写入）。

use std::fs;
use std::path::Path;

use crate::util::now_secs;

/// 对应 mu_state_write：先写临时文件再 rename，避免轮询读到半截内容。
#[allow(clippy::too_many_arguments)]
pub fn write(
    state_file: &Path,
    phase: &str,
    done: i64,
    total: i64,
    upd: i64,
    err: i64,
    inst: i64,
    fail: i64,
    stg: i64,
) {
    let tmp = format!("{}.{}", state_file.display(), std::process::id());
    let now = now_secs();
    let content = format!(
        "phase={}\ndone={}\ntotal={}\nupd={}\nerr={}\ninst={}\nfail={}\nstg={}\nts={}\n",
        phase, done, total, upd, err, inst, fail, stg, now
    );
    if fs::write(&tmp, content.as_bytes()).is_ok() {
        let _ = fs::rename(&tmp, state_file);
    }
}
