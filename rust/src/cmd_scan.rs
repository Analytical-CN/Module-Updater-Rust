//! check / update 两个主链路命令。

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::ctx::{env_or, Ctx, Paths};
use crate::desc;
use crate::fetch;
use crate::install;
use crate::manifest::parse_prop;
use crate::mirrors;
use crate::options;
use crate::scan::{self, ModEntry, Row};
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

/// 下载并发上限（可通过 MU_DL_CONCURRENCY 覆盖）：并发太多会互相抢带宽，反而拖慢首个可安装项。
fn env_usize(key: &str, def: usize) -> usize {
    std::env::var(key)
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .filter(|&v| v > 0)
        .unwrap_or(def)
}

fn env_ms(key: &str, def: u64) -> u64 {
    std::env::var(key)
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|&v| v > 0)
        .unwrap_or(def)
}

fn is_err_status(s: &str) -> bool {
    matches!(s, "no_mirror" | "fetch_fail" | "no_zip") || s.starts_with("http_")
}

/// 仅对网络类暂态失败安排延迟重试；404/410、no_zip、清单结构错误不重试。
fn retryable_status(s: &str) -> bool {
    matches!(
        s,
        "no_mirror" | "fetch_fail" | "http_000" | "http_408" | "http_429"
    ) || (s.starts_with("http_5") && s.len() == 8)
}

fn row_name(row: &Row) -> &str {
    if row.name.is_empty() {
        row.id.as_str()
    } else {
        row.name.as_str()
    }
}

fn read_res_row(paths: &Paths, id: &str) -> Option<Row> {
    let p = paths.tmp_dir.join(format!("res.{}", id));
    let content = crate::util::read_text(&p);
    if content.trim().is_empty() {
        return None;
    }
    let line = content.lines().next().unwrap_or("");
    let row = Row::from_line(line);
    if row.id.is_empty() {
        None
    } else {
        Some(row)
    }
}

fn entry_from_disk(paths: &Paths, id: &str) -> Option<ModEntry> {
    let f = paths.modules_dir.join(id).join("module.prop");
    if !f.is_file() {
        return None;
    }
    let prop = parse_prop(&f);
    if prop.update_json.is_empty() {
        return None;
    }
    Some(ModEntry {
        id: id.to_string(),
        name: if prop.name.is_empty() {
            id.to_string()
        } else {
            prop.name
        },
        lver: prop.version,
        lcode: prop.version_code,
        uj: prop.update_json,
    })
}

enum Ev {
    Checked(Box<ModEntry>, Row, bool),
    Downloaded(String, bool),
    InstallStart(String),
    InstallLog(String),
    InstallDone(String, bool),
}

struct InstallJob {
    id: String,
    zpath: std::path::PathBuf,
}

fn spawn_check_worker(
    paths: Paths,
    entries: Vec<String>,
    m: ModEntry,
    tx: mpsc::Sender<Ev>,
    is_retry: bool,
) {
    crate::util::spawn_small(move || {
        let tmp = &paths.tmp_dir;
        let eff: Vec<String> = if mirrors::is_github(&m.uj) {
            entries.clone()
        } else {
            vec!["direct|{URL}|3".to_string()]
        };
        let pick = fetch::pick_fetch(&paths.curl, tmp, &m.id, &m.uj, &eff);
        let _ = fs::write(tmp.join(format!("pick.{}", m.id)), pick.as_bytes());
        scan::check_one(&paths, &m);
        scan::stream_emit(&paths, &m.id);
        if let Some(row) = read_res_row(&paths, &m.id) {
            let _ = tx.send(Ev::Checked(Box::new(m), row, is_retry));
        }
    });
}

fn spawn_download_worker(paths: Paths, entries: Vec<String>, row: Row, tx: mpsc::Sender<Ev>) {
    crate::util::spawn_small(move || {
        let tpl = mirrors::mirror_tpl(&entries, &row.mirror);
        fetch::download(
            &paths.curl,
            &paths.tmp_dir,
            &row.id,
            &row.zipurl,
            tpl,
            &entries,
        );
        let ok = scan::read_dl(&paths, &row.id) == "DL_OK";
        let _ = tx.send(Ev::Downloaded(row.id, ok));
    });
}

fn spawn_installer(
    paths: Paths,
    silent: bool,
    tx: mpsc::Sender<Ev>,
) -> (mpsc::Sender<InstallJob>, JoinHandle<()>) {
    let (jtx, jrx) = mpsc::channel::<InstallJob>();
    let h = crate::util::spawn_small(move || {
        let mut lock = crate::lock::Lock::new(paths.lock_dir.clone());
        while let Ok(job) = jrx.recv() {
            let _ = tx.send(Ev::InstallStart(job.id.clone()));
            if !lock.held && !lock.acquire(180) {
                let _ = tx.send(Ev::InstallLog(
                    "另一个更新链路正在安装，等待锁超时，本次跳过该模块".into(),
                ));
                let _ = tx.send(Ev::InstallDone(job.id, false));
                continue;
            }
            scan::repair_stale_staged(&paths, &job.id);
            let r = install::install_archive(&paths, &job.id, &job.zpath, silent, |l| {
                let _ = tx.send(Ev::InstallLog(l.to_string()));
            });
            let _ = tx.send(Ev::InstallDone(job.id, r.ok));
        }
        if lock.held {
            lock.release();
        }
    });
    (jtx, h)
}

/// 尝试复用最近一次 check 的完整结果（result 文件含 zipurl 第 9 列、mtime 在 TTL 内、state=done）。
fn load_reusable_rows(paths: &Paths) -> Option<Vec<Row>> {
    let ttl = env_ms("MU_REUSE_TTL_SECS", 30);
    let meta = fs::metadata(&paths.result_file).ok()?;
    let mtime = meta
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    let now = crate::util::now_secs();
    if now > 0 && mtime > 0 && now.saturating_sub(mtime as i64) > ttl as i64 {
        return None;
    }
    let state_text = crate::util::read_text(&paths.state_file);
    if !crate::util::split_lines(&state_text)
        .iter()
        .any(|l| l.trim() == "phase=done")
    {
        return None;
    }
    let content = crate::util::read_text(&paths.result_file);
    let mut rows = Vec::new();
    for l in crate::util::split_lines(&content) {
        let row = Row::from_line(l);
        if row.id.is_empty() {
            continue;
        }
        if row.zipurl.is_empty() || (row.status == "update" && row.zipurl == "-") {
            return None;
        }
        rows.push(row);
    }
    if rows.is_empty() {
        None
    } else {
        Some(rows)
    }
}

struct UpdateRun<'a> {
    ctx: &'a mut Ctx,
    paths: Paths,
    entries: Vec<String>,
    ev_tx: mpsc::Sender<Ev>,
    ev_rx: mpsc::Receiver<Ev>,
    install_tx: Option<mpsc::Sender<InstallJob>>,
    install_thread: Option<JoinHandle<()>>,
    rows: HashMap<String, Row>,
    order: Vec<String>,
    scan_total: i64,
    scan_done: i64,
    scan_complete: bool,
    last_scan: Option<(i64, i64, i64)>,
    active_checks: usize,
    retry_tasks: Vec<(Instant, ModEntry)>,
    check_retried: HashSet<String>,
    retry_delay: Duration,
    dl_retry_delay: Duration,
    concurrency: usize,
    dl_queue: VecDeque<(String, Instant)>,
    dl_enqueued: HashSet<String>,
    dl_attempts: HashMap<String, u32>,
    dl_final: HashMap<String, bool>,
    active_dl: usize,
    self_pending: Option<String>,
    active_installs: usize,
    installed: i64,
    failed_install: i64,
    new_stg: i64,
}

impl<'a> UpdateRun<'a> {
    fn counts(&self) -> (i64, i64, i64) {
        let mut upd = 0i64;
        let mut err = 0i64;
        let mut stg = 0i64;
        for r in self.rows.values() {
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

    fn sync_state(&self) {
        let (upd, err, stg) = self.counts();
        let done = if self.scan_complete {
            self.scan_total
        } else {
            self.scan_done
        };
        let phase = if !self.scan_complete {
            "checking"
        } else if upd > 0 || self.installed > 0 || self.active_dl > 0 || self.active_installs > 0 {
            "updating"
        } else {
            "checking"
        };
        state::write(
            &self.paths.state_file,
            phase,
            done,
            self.scan_total,
            upd,
            err,
            self.installed,
            self.failed_install,
            stg,
        );
    }

    fn maybe_emit_scan(&mut self) {
        if !self.scan_complete {
            return;
        }
        let (upd, err, stg) = self.counts();
        let cur = (self.scan_total, upd, err);
        if self.last_scan == Some(cur) {
            return;
        }
        self.last_scan = Some(cur);
        self.ctx.out(&format!(
            "SCAN\t{}\t{}\t{}\t{}",
            self.scan_total, upd, err, stg
        ));
    }

    fn emit_row(&self, row: &Row) {
        if row.id == crate::ctx::MODULE_ID {
            self.ctx.out(&format!("SELF\t{}", row.line8()));
        } else {
            self.ctx.out(&format!("MOD\t{}", row.line8()));
        }
    }

    fn set_desc_checking(&mut self, upd: i64) {
        let d = format!("检查中……当前至少有 {} 个模块需要更新", upd);
        desc::set(
            &mut self.ctx.desc,
            &mut self.ctx.lock,
            &d,
            &self.paths.tmp_dir,
        );
    }

    fn set_desc_updating(&mut self, upd: i64) {
        let d = format!("正在更新 {} 个模块……已安装 {}/{}", upd, self.installed, upd);
        desc::set(
            &mut self.ctx.desc,
            &mut self.ctx.lock,
            &d,
            &self.paths.tmp_dir,
        );
    }

    fn handle_row(&mut self, m_opt: Option<ModEntry>, row: Row, is_retry: bool, count_scan: bool) {
        let id = row.id.clone();
        if count_scan {
            self.scan_done += 1;
        }
        self.rows.insert(id.clone(), row.clone());
        if !self.order.contains(&id) {
            self.order.push(id.clone());
        }
        self.emit_row(&row);
        if self.scan_done >= self.scan_total && !self.scan_complete {
            self.scan_complete = true;
        }
        if is_retry {
            if row.status == "update" {
                self.ctx.out(&format!("LOG\t重试成功：{}", row_name(&row)));
            } else if is_err_status(&row.status) {
                self.ctx
                    .out(&format!("LOG\t重试仍失败：{}", row_name(&row)));
            }
        }
        if row.status == "update" {
            if self.dl_enqueued.insert(id.clone()) {
                self.dl_queue.push_back((id.clone(), Instant::now()));
            }
        } else if retryable_status(&row.status) && self.check_retried.insert(id.clone()) {
            if let Some(m) = m_opt {
                self.retry_tasks
                    .push((Instant::now() + self.retry_delay, m));
                self.ctx
                    .out(&format!("LOG\t探测失败，稍后重试：{}", row_name(&row)));
            }
        }
        self.maybe_emit_scan();
        self.sync_state();
        if !self.scan_complete || (self.installed == 0 && self.active_installs == 0) {
            let (upd, _, _) = self.counts();
            self.set_desc_checking(upd);
        }
    }

    fn handle_downloaded(&mut self, id: &str, raw_ok: bool) {
        self.active_dl = self.active_dl.saturating_sub(1);
        let Some(row) = self.rows.get(id).cloned() else {
            return;
        };
        let attempts = *self.dl_attempts.get(id).unwrap_or(&1);
        let zpath = self.paths.tmp_dir.join(format!("z.{}", id));
        let mut ok = raw_ok;
        let mut reason = String::new();
        if ok {
            if let Err(e) = crate::zip::validate_module_zip(&zpath, &row.id, &row.rcode) {
                ok = false;
                reason = e;
                let _ = fs::remove_file(&zpath);
                let _ = fs::remove_file(self.paths.tmp_dir.join(format!("dl.{}", id)));
            }
        }
        if ok {
            self.dl_final.insert(id.to_string(), true);
            self.ctx.out(&format!("DL\t{}\tOK", id));
            self.ctx.out(&format!("LOG\t下载完成：{}", row_name(&row)));
            if id == crate::ctx::MODULE_ID {
                self.self_pending = Some(id.to_string());
            } else {
                let job = InstallJob {
                    id: id.to_string(),
                    zpath,
                };
                if self
                    .install_tx
                    .as_ref()
                    .is_some_and(|tx| tx.send(job).is_ok())
                {
                    self.active_installs += 1;
                } else {
                    self.dl_final.insert(id.to_string(), false);
                    self.ctx
                        .out(&format!("LOG\t安装线程不可用：{}", row_name(&row)));
                }
            }
        } else {
            if !reason.is_empty() {
                self.ctx.out(&format!(
                    "LOG\t安装包校验失败（{}）：{}",
                    row_name(&row),
                    reason
                ));
            }
            if attempts < 2 {
                self.ctx
                    .out(&format!("LOG\t下载失败，稍后重试：{}", row_name(&row)));
                self.dl_retry_delay = self.dl_retry_delay.max(Duration::from_millis(10));
                self.dl_queue
                    .push_back((id.to_string(), Instant::now() + self.dl_retry_delay));
            } else {
                self.dl_final.insert(id.to_string(), false);
                self.ctx.out(&format!("DL\t{}\tFAIL", id));
                self.ctx.out(&format!("LOG\t下载失败：{}", row_name(&row)));
            }
        }
        self.sync_state();
        if self.installed > 0 || self.active_installs > 0 {
            let (upd, _, _) = self.counts();
            self.set_desc_updating(upd);
        }
    }

    fn run(mut self, reuse: bool) -> i32 {
        if reuse {
            if let Some(rs) = load_reusable_rows(&self.paths) {
                self.scan_total = rs.len() as i64;
                for row in rs {
                    let m = if retryable_status(&row.status) {
                        entry_from_disk(&self.paths, &row.id)
                    } else {
                        None
                    };
                    self.handle_row(m, row, false, true);
                }
                if self.scan_total == 0 {
                    self.scan_complete = true;
                    self.maybe_emit_scan();
                }
            } else {
                self.start_scan();
            }
        } else {
            self.start_scan();
        }

        loop {
            let now = Instant::now();
            let mut i = 0;
            while i < self.retry_tasks.len() {
                if self.retry_tasks[i].0 <= now {
                    let (_, m) = self.retry_tasks.remove(i);
                    self.active_checks += 1;
                    spawn_check_worker(
                        self.paths.clone(),
                        self.entries.clone(),
                        m,
                        self.ev_tx.clone(),
                        true,
                    );
                } else {
                    i += 1;
                }
            }

            while self.active_dl < self.concurrency {
                let now = Instant::now();
                let idx = self.dl_queue.iter().position(|(_, due)| *due <= now);
                let Some(idx) = idx else { break };
                let (id, _) = self.dl_queue.remove(idx).unwrap();
                let Some(row) = self.rows.get(&id).cloned() else {
                    continue;
                };
                let attempts = self.dl_attempts.entry(id.clone()).or_insert(0);
                *attempts += 1;
                self.active_dl += 1;
                self.ctx.out(&format!("LOG\t开始下载：{}", row_name(&row)));
                spawn_download_worker(
                    self.paths.clone(),
                    self.entries.clone(),
                    row,
                    self.ev_tx.clone(),
                );
            }

            if self.scan_complete
                && self.active_checks == 0
                && self.retry_tasks.is_empty()
                && self.dl_queue.is_empty()
                && self.active_dl == 0
                && self.active_installs == 0
            {
                if let Some(id) = self.self_pending.take() {
                    let zpath = self.paths.tmp_dir.join(format!("z.{}", id));
                    let job = InstallJob {
                        id: id.clone(),
                        zpath,
                    };
                    if self
                        .install_tx
                        .as_ref()
                        .is_some_and(|tx| tx.send(job).is_ok())
                    {
                        self.active_installs += 1;
                        continue;
                    }
                }
            }

            if self.scan_complete
                && self.active_checks == 0
                && self.retry_tasks.is_empty()
                && self.dl_queue.is_empty()
                && self.active_dl == 0
                && self.active_installs == 0
                && self.self_pending.is_none()
            {
                break;
            }

            match self.ev_rx.recv_timeout(Duration::from_millis(20)) {
                Ok(Ev::Checked(m, row, is_retry)) => {
                    self.active_checks = self.active_checks.saturating_sub(1);
                    self.handle_row(Some(*m), row, is_retry, !is_retry);
                }
                Ok(Ev::Downloaded(id, ok)) => self.handle_downloaded(&id, ok),
                Ok(Ev::InstallStart(id)) => {
                    self.ctx.out(&format!("INSTALL\t{}\tSTART", id));
                    let (upd, _, _) = self.counts();
                    self.set_desc_updating(upd);
                    self.sync_state();
                }
                Ok(Ev::InstallLog(line)) => self.ctx.out(&format!("LOG\t{}", line)),
                Ok(Ev::InstallDone(id, ok)) => {
                    self.active_installs = self.active_installs.saturating_sub(1);
                    self.ctx.out(&format!(
                        "INSTALL\t{}\t{}",
                        id,
                        if ok { "OK" } else { "FAIL" }
                    ));
                    if ok {
                        if id != crate::ctx::MODULE_ID {
                            crate::support::add(&self.paths, 1);
                        }
                        self.installed += 1;
                        if scan::is_staged(&self.paths, &id) {
                            self.new_stg += 1;
                        }
                    } else {
                        self.failed_install += 1;
                    }
                    let (upd, _, _) = self.counts();
                    self.set_desc_updating(upd);
                    self.sync_state();
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }

        self.install_tx.take();
        if let Some(h) = self.install_thread.take() {
            let _ = h.join();
        }

        let (upd_count, err_count, stg_base) = self.counts();
        let total = self.scan_total;
        if upd_count == 0 && self.installed == 0 {
            // 无更新：保留扫描缓存供页面读取
            let mut tsv = String::new();
            for id in &self.order {
                if let Some(r) = self.rows.get(id) {
                    tsv.push_str(&r.line());
                    tsv.push('\n');
                }
            }
            let _ = fs::write(self.paths.tmp_dir.join("result.tsv"), tsv.as_bytes());
            scan::result_cache(&self.paths);
            let d = desc::scan_result_text(total, 0, err_count, stg_base);
            self.ctx.desc.last = None;
            desc::set(
                &mut self.ctx.desc,
                &mut self.ctx.lock,
                &d,
                &self.paths.tmp_dir,
            );
            state::write(
                &self.paths.state_file,
                "done",
                total,
                total,
                0,
                err_count,
                0,
                0,
                stg_base,
            );
            self.ctx.out("LOG\t没有需要更新的模块。");
            self.ctx.out("BADGE\t0");
            self.ctx.out("DONE\t0\t0\t0\t0");
            if self.ctx.human {
                self.ctx.human_line(&format!(
                    "Module Updater：已检测 {} 个模块，没有需要更新的模块。",
                    total
                ));
            }
            self.ctx.cleanup();
            return 0;
        }

        let ok_count = self
            .rows
            .values()
            .filter(|r| r.status == "update" && self.dl_final.get(&r.id) == Some(&true))
            .count() as i64;
        let fail_count = self
            .rows
            .values()
            .filter(|r| r.status == "update" && self.dl_final.get(&r.id) == Some(&false))
            .count() as i64;
        let mut remain = upd_count - self.installed;
        if remain < 0 {
            remain = 0;
        }
        let stg_total = stg_base + self.new_stg;
        let mut desc_text = format!("已更新 {} 个模块", self.installed);
        if self.failed_install > 0 {
            desc_text.push_str(&format!(" · {} 个安装失败", self.failed_install));
        }
        if remain > 0 {
            desc_text.push_str(&format!(" · 仍有 {} 个待更新", remain));
        } else if self.failed_install > 0 {
            desc_text.push_str(" · 其余已是最新");
        } else if self.new_stg > 0 {
            desc_text.push_str(&format!(" · {} 个待重启生效", self.new_stg));
        } else {
            desc_text.push_str(" · 全部模块已是最新");
        }
        self.ctx.desc.last = None;
        desc::set(
            &mut self.ctx.desc,
            &mut self.ctx.lock,
            &desc_text,
            &self.paths.tmp_dir,
        );
        state::write(
            &self.paths.state_file,
            "done",
            total,
            total,
            remain,
            err_count,
            self.installed,
            self.failed_install,
            stg_total,
        );
        let _ = fs::remove_file(&self.paths.result_file);
        let _ = fs::remove_file(&self.paths.changelog_file);
        self.ctx.out(&format!("STG\t{}", stg_total));
        self.ctx.out(&format!("BADGE\t{}", remain));
        self.ctx.out(&format!(
            "DONE\t{}\t{}\t{}\t{}",
            ok_count, fail_count, self.installed, self.failed_install
        ));
        if self.ctx.human {
            self.ctx
                .human_line(&format!("Module Updater：{}。", desc_text));
        }
        self.ctx.cleanup();
        0
    }

    fn start_scan(&mut self) {
        let mods = scan::collect(&self.paths);
        self.scan_total = mods.len() as i64;
        if mods.is_empty() {
            self.scan_complete = true;
            self.maybe_emit_scan();
            self.sync_state();
            return;
        }
        self.sync_state();
        for m in mods {
            self.order.push(m.id.clone());
            self.active_checks += 1;
            spawn_check_worker(
                self.paths.clone(),
                self.entries.clone(),
                m,
                self.ev_tx.clone(),
                false,
            );
        }
    }
}

/// 对应 update.sh：扫描与下载并发流水线，首个下载并校验通过的模块立即进入串行安装队列；
/// 失败项延迟重试一次；本模块自更新排在最后安装。
/// silent=true 用于自动更新 / LSPosed Hook / 管理器 Action 等无界面静默链路；
/// WebUI 手动「更新全部」传 false，不受「无交互安装」开关影响。
pub fn cmd_update(ctx: &mut Ctx, silent: bool) -> i32 {
    cmd_update_with(ctx, silent, false)
}

pub fn cmd_update_with(ctx: &mut Ctx, silent: bool, reuse_scan: bool) -> i32 {
    if ctx.human {
        // 原实现把 fd1/fd2 重定向到 /dev/null，仅通过 fd3 回结论
        ctx.proto = false;
    }
    let paths = ctx.paths.clone();
    if !ctx.init_tmp() {
        ctx.out("LOG\t扫描初始化失败");
        if ctx.human {
            ctx.human_line("Module Updater：扫描初始化失败。");
        }
        return 1;
    }
    if !ctx.mirrors.loaded {
        ctx.mirrors = mirrors::load(&paths.conf_file, &paths.mode_file, &paths.ksud);
    }
    let entries = ctx.mirrors.entries.clone();

    // 初始描述同步写入，避免后台线程与后续进度/最终摘要竞态覆盖
    desc::set(
        &mut ctx.desc,
        &mut ctx.lock,
        "检查中……当前至少有 0 个模块需要更新",
        &paths.tmp_dir,
    );

    let retry_delay = Duration::from_millis(env_ms("MU_RETRY_DELAY_MS", 1500));
    let dl_retry_delay = Duration::from_millis(env_ms(
        "MU_DL_RETRY_DELAY_MS",
        env_ms("MU_RETRY_DELAY_MS", 1500),
    ));
    let concurrency = env_usize("MU_DL_CONCURRENCY", 3);
    let (ev_tx, ev_rx) = mpsc::channel::<Ev>();
    let (install_tx, install_thread) = spawn_installer(paths.clone(), silent, ev_tx.clone());
    let run = UpdateRun {
        ctx,
        paths: paths.clone(),
        entries,
        ev_tx,
        ev_rx,
        install_tx: Some(install_tx),
        install_thread: Some(install_thread),
        rows: HashMap::new(),
        order: Vec::new(),
        scan_total: 0,
        scan_done: 0,
        scan_complete: false,
        last_scan: None,
        active_checks: 0,
        retry_tasks: Vec::new(),
        check_retried: HashSet::new(),
        retry_delay,
        dl_retry_delay,
        concurrency,
        dl_queue: VecDeque::new(),
        dl_enqueued: HashSet::new(),
        dl_attempts: HashMap::new(),
        dl_final: HashMap::new(),
        active_dl: 0,
        self_pending: None,
        active_installs: 0,
        installed: 0,
        failed_install: 0,
        new_stg: 0,
    };
    run.run(reuse_scan)
}
