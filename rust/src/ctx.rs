//! 运行上下文：路径解析、环境变量、协议输出与临时目录。
//!
//! 路径全部沿用原 shell 脚本的环境变量约定（MU_ROOT / MODULES_DIR / KSUD / CURL /
//! MU_TMP_BASE / MU_STATE / MU_RESULT / MU_STREAM / MU_LOCK_DIR 等），
//! 空值等同未设置（shell 的 `:-` 语义）。

use std::cell::RefCell;
use std::fs;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::PathBuf;

/// KernelSU 模块 id（显示名仍为 Module Updater；id 选择保证排在常见普通模块前）。
pub const MODULE_ID: &str = "adaptive_module_hub";

use crate::desc::Desc;
use crate::lock::Lock;
use crate::mirrors::MirrorsState;
use crate::options::Options;

/// 环境变量取值：未设置或为空时用默认值。
pub fn env_or(key: &str, def: &str) -> String {
    match std::env::var(key) {
        Ok(v) if !v.is_empty() => v,
        _ => def.to_string(),
    }
}

/// 环境变量取值：未设置或为空时返回 None。
pub fn env_opt(key: &str) -> Option<String> {
    match std::env::var(key) {
        Ok(v) if !v.is_empty() => Some(v),
        _ => None,
    }
}

/// 所有子任务（扫描线程、下载、安装）共享的只读路径集合。
#[derive(Clone)]
pub struct Paths {
    pub root: PathBuf,
    pub modules_dir: PathBuf,
    pub modules_update_dir: PathBuf,
    pub ksud: PathBuf,
    pub curl: PathBuf,
    pub tmp_dir: PathBuf,
    pub state_file: PathBuf,
    pub result_file: PathBuf,
    pub stream_file: PathBuf,
    pub lock_dir: PathBuf,
    pub opt_file: PathBuf,
    pub mode_file: PathBuf,
    pub conf_file: PathBuf,
    pub zip_manifest: PathBuf,
    pub zip_cache: PathBuf,
    pub zip_state: PathBuf,
    pub zip_stop: PathBuf,
    pub inst_state: PathBuf,
    pub repo_index: PathBuf,
    pub repo_zip: PathBuf,
    /// 运行时自动同步生成的 MMA 本地索引（`mu repo sync` 写入，随包索引之后并入）
    pub repo_auto: PathBuf,
    /// 可选 GitHub Token 时自动同步生成的 Magisk 旧官方库索引（MMR，同 MMA 机制并入）
    pub repo_auto_mmr: PathBuf,
    pub changelog_file: PathBuf,
    pub boot_check_file: PathBuf,
    pub lsp_hook_file: PathBuf,
    pub no_interactive_file: PathBuf,
    pub support_file: PathBuf,
    pub dev_build_file: PathBuf,
}

impl Paths {
    /// 热安装开发构建标记（仅热安装打包写入，正式 Release 包不含）。
    pub fn is_dev_build(&self) -> bool {
        self.dev_build_file.is_file()
    }

    pub fn detect() -> Paths {
        let root = detect_root();
        let tmp_base = env_or("MU_TMP_BASE", "/data/local/tmp/mu");
        let pid = std::process::id();
        let modules_dir = PathBuf::from(env_or("MODULES_DIR", "/data/adb/modules"));
        let modules_update_dir = match env_opt("MODULES_UPDATE_DIR") {
            Some(v) => PathBuf::from(v),
            None => modules_dir
                .parent()
                .map(|p| p.join("modules_update"))
                .unwrap_or_else(|| PathBuf::from("/data/adb/modules_update")),
        };
        Paths {
            modules_dir,
            modules_update_dir,
            ksud: PathBuf::from(env_or("KSUD", "/data/adb/ksu/bin/ksud")),
            curl: PathBuf::from(env_or("CURL", "/system/bin/curl")),
            conf_file: root.join("mirrors.conf"),
            mode_file: root.join("mirror.mode"),
            opt_file: root.join("options.conf"),
            tmp_dir: PathBuf::from(format!("{}.{}", tmp_base, pid)),
            state_file: PathBuf::from(env_or("MU_STATE", "/data/local/tmp/module-updater.state")),
            result_file: PathBuf::from(env_or(
                "MU_RESULT",
                "/data/local/tmp/module-updater.result",
            )),
            stream_file: PathBuf::from(env_or(
                "MU_STREAM",
                "/data/local/tmp/module-updater.stream",
            )),
            lock_dir: PathBuf::from(env_or("MU_LOCK_DIR", "/data/local/tmp/module-updater.lock")),
            zip_manifest: PathBuf::from(env_or("MU_ZIPS", "/data/local/tmp/module-updater.zips")),
            zip_cache: PathBuf::from(format!(
                "{}.cache",
                env_or("MU_ZIPS", "/data/local/tmp/module-updater.zips")
            )),
            zip_state: PathBuf::from(env_or(
                "MU_ZIPSTATE",
                "/data/local/tmp/module-updater.zipstate",
            )),
            zip_stop: PathBuf::from(env_or(
                "MU_ZIPSTOP",
                "/data/local/tmp/module-updater.zipstop",
            )),
            inst_state: PathBuf::from(env_or(
                "MU_INSTSTATE",
                "/data/local/tmp/module-updater.inststate",
            )),
            repo_index: PathBuf::from(env_or(
                "MU_REPO_INDEX",
                "/data/local/tmp/module-updater.repo-index",
            )),
            repo_zip: PathBuf::from(env_or(
                "MU_REPO_ZIP",
                "/data/local/tmp/module-updater.repo-zips",
            )),
            repo_auto: PathBuf::from(env_or(
                "MU_REPO_AUTO",
                "/data/local/tmp/module-updater.repo-auto",
            )),
            repo_auto_mmr: PathBuf::from(env_or(
                "MU_REPO_AUTO_MMR",
                "/data/local/tmp/module-updater.repo-auto-mmr",
            )),
            changelog_file: PathBuf::from(env_or(
                "MU_CHANGELOG",
                "/data/local/tmp/module-updater.changelog",
            )),
            boot_check_file: root.join("boot_check"),
            lsp_hook_file: root.join("lsp_hook"),
            no_interactive_file: root.join("no_interactive"),
            support_file: root.join("support.conf"),
            dev_build_file: root.join("dev_build"),
            root,
        }
    }
}

/// 模块根目录：MU_ROOT 环境变量优先，其次按可执行文件位置推断
/// （位于 scripts/ 下取上一级；位于含 module.prop 的目录取自身），最后回落安装默认路径。
pub fn detect_root() -> PathBuf {
    if let Some(v) = env_opt("MU_ROOT") {
        return PathBuf::from(v);
    }
    if let Ok(exe) = std::env::current_exe() {
        let exe = fs::canonicalize(&exe).unwrap_or(exe);
        if let Some(dir) = exe.parent() {
            if dir.file_name().map(|s| s == "scripts").unwrap_or(false) {
                if let Some(p) = dir.parent() {
                    return p.to_path_buf();
                }
            }
            if dir.join("module.prop").is_file() {
                return dir.to_path_buf();
            }
        }
    }
    PathBuf::from(format!("/data/adb/modules/{}", MODULE_ID))
}

/// 运行上下文（主线程持有；工作线程只拿 Paths 的克隆）。
pub struct Ctx {
    pub paths: Paths,
    /// 协议输出开关：update 的 MU_HUMAN 模式会把 stdout 重定向到 /dev/null，对应这里关闭。
    pub proto: bool,
    /// MU_HUMAN=1：输出面向人的结论。
    pub human: bool,
    pub options: Options,
    pub mirrors: MirrorsState,
    pub lock: Lock,
    pub desc: Desc,
    /// 非空时协议输出写入该文件而不是 stdout（对应 `spawn` 任务把 stdout 重定向到 JOB_OUT）。
    out_file: Option<RefCell<BufWriter<File>>>,
}

impl Ctx {
    pub fn new() -> Ctx {
        let paths = Paths::detect();
        let human = env_or("MU_HUMAN", "0") == "1";
        Ctx {
            lock: Lock::new(paths.lock_dir.clone()),
            desc: Desc::new(paths.root.clone(), paths.ksud.clone()),
            paths,
            proto: true,
            human,
            options: Options::default(),
            mirrors: MirrorsState::default(),
            out_file: None,
        }
    }

    /// 把协议输出重定向到文件（缓冲写，结束前调用 flush_output）。
    pub fn set_output_file(&mut self, f: File) {
        self.out_file = Some(RefCell::new(BufWriter::new(f)));
    }

    fn write_line(&self, line: &str) {
        match &self.out_file {
            Some(buf) => {
                let mut w = buf.borrow_mut();
                let _ = w.write_all(line.as_bytes());
                let _ = w.write_all(b"\n");
                // 任务输出逐行落盘：轮询可在任务运行中读取实时安装日志
                let _ = w.flush();
            }
            None => println!("{}", line),
        }
    }

    /// 写一行协议输出（受 proto 开关控制）。
    pub fn out(&self, line: &str) {
        if self.proto {
            self.write_line(line);
        }
    }

    /// 面向人的结论行：不受 proto 开关影响（对应 fd 3 / 直接 printf）。
    pub fn human_line(&self, line: &str) {
        self.write_line(line);
    }

    /// 初始化本次运行的临时目录（mkdir -p）。
    pub fn init_tmp(&self) -> bool {
        fs::create_dir_all(&self.paths.tmp_dir).is_ok()
    }

    /// 清理本次运行的临时目录。
    pub fn cleanup(&self) {
        let _ = fs::remove_dir_all(&self.paths.tmp_dir);
    }

    /// 结束前把文件输出刷盘（stdout 不需要）。
    pub fn flush_output(&self) {
        if let Some(buf) = &self.out_file {
            let _ = buf.borrow_mut().flush();
        }
    }

    pub fn finish_output(&self) {
        self.flush_output();
    }
}
