//! Background worker launchers for Batch Rename, Smart Extract, Image Converter, and Duplicate Finder.

use std::ffi::c_void;

use super::actions::OpResult;
use super::{ActiveTool, WM_DUP_DONE};
use crate::app::*;
use luna_core::ops::{OpKind, OpOutcome, OpRequest};
use luna_core::ops_track::Change;
use luna_core::task_ops::{TaskKind, TaskState};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

impl App {
    pub(super) fn run_batch_rename(&mut self) {
        let Some(ActiveTool::Rename(st)) = self.view2.active_tool.take() else {
            return;
        };
        let total = st.valid_change_count();
        if total == 0 || st.has_errors() {
            return;
        }
        let rows = st.rows;
        let dir = self.model.path.clone();
        let (ctrl, reporter) = self.start_managed_task(
            TaskKind::Rename,
            format!("Batch Rename ({total})"),
            dir.clone(),
            dir,
            0,
            total,
        );
        let ops_tx = self.ops_tx.clone();
        let hwnd = self.hwnd.0 as usize;
        std::thread::spawn(move || {
            // SAFETY: Single-threaded COM apartment for IFileOperation rename calls.
            let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            let owner = HWND(hwnd as *mut c_void);
            let res = luna_core::batch_rename::execute_batch_rename(
                &rows,
                Some(owner),
                &ctrl,
                |done, tot| reporter.progress(0, 0, done, tot),
            );
            let msg = match res {
                Ok((ch, cancelled)) => {
                    reporter.finish(
                        if cancelled {
                            TaskState::Cancelled
                        } else {
                            TaskState::Completed
                        },
                        None,
                        Some(ch.len()),
                    );
                    let stamps = luna_core::ops::capture_stamps(&ch);
                    OpResult::Normal {
                        label: Some("rename"),
                        result: Ok((
                            if cancelled {
                                OpOutcome::Aborted
                            } else {
                                OpOutcome::Done
                            },
                            ch,
                        )),
                        stamps,
                        select: None,
                        start_rename: None,
                    }
                }
                Err(e) => {
                    reporter.finish(TaskState::Failed(e.to_string()), None, None);
                    OpResult::Normal {
                        label: None,
                        result: Err(e),
                        stamps: Vec::new(),
                        select: None,
                        start_rename: None,
                    }
                }
            };
            let _ = ops_tx.send(msg);
            if com.is_ok() {
                // SAFETY: Balances CoInitializeEx on this worker thread.
                unsafe { CoUninitialize() };
            }
            // SAFETY: Wakes UI thread via WM_OPDONE so folder refreshes and Undo records.
            let _ = unsafe { PostMessageW(Some(owner), WM_OPDONE, WPARAM(0), LPARAM(0)) };
        });
        self.dirty_chrome = true;
        self.request_frame();
    }

    pub(super) fn run_smart_extract(&mut self) {
        let Some(ActiveTool::Extract(mut st)) = self.view2.active_tool.take() else {
            return;
        };
        st.sync_cfg();
        if st.archives.is_empty() {
            return;
        }
        let archives = st.archives;
        let cfg = st.cfg;
        self.run_smart_extract_with_password(archives, cfg, None);
    }

    pub(in crate::app) fn run_smart_extract_with_password(
        &mut self,
        archives: Vec<String>,
        cfg: luna_core::smart_extract::SmartExtractConfig,
        password: Option<String>,
    ) {
        let to_path = cfg
            .out_dir
            .clone()
            .unwrap_or_else(|| self.model.path.clone());
        let (ctrl, reporter) = self.start_managed_task(
            TaskKind::Extract,
            format!("Smart Extract ({})", archives.len()),
            archives.first().cloned().unwrap_or_default(),
            to_path,
            0,
            archives.len(),
        );
        let ops_tx = self.ops_tx.clone();
        let hwnd = self.hwnd.0 as usize;
        let archives_retry = archives.clone();
        let cfg_retry = cfg.clone();
        std::thread::spawn(move || {
            // SAFETY: Single-threaded COM apartment if recycle fallback runs IFileOperation.
            let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            let owner = HWND(hwnd as *mut c_void);
            let res = luna_core::smart_extract::execute_smart_extract_with_password(
                &archives,
                &cfg,
                Some(owner),
                &ctrl,
                password.as_deref(),
                |done, tot| reporter.progress(0, 0, done, tot),
            );
            let msg = match res {
                Ok((outs, cancelled)) => {
                    reporter.finish(
                        if cancelled {
                            TaskState::Cancelled
                        } else {
                            TaskState::Completed
                        },
                        None,
                        Some(outs.len()),
                    );
                    let changes: Vec<Change> = outs
                        .iter()
                        .map(|p| Change::Created { path: p.clone() })
                        .collect();
                    let stamps = luna_core::ops::capture_stamps(&changes);
                    let select = outs
                        .first()
                        .and_then(|p| p.rsplit('\\').next())
                        .map(str::to_owned);
                    OpResult::Normal {
                        label: Some("extract"),
                        result: Ok((
                            if cancelled {
                                OpOutcome::Aborted
                            } else {
                                OpOutcome::Done
                            },
                            changes,
                        )),
                        stamps,
                        select,
                        start_rename: None,
                    }
                }
                Err(e) => {
                    let err_str = e.to_string();
                    if luna_core::archive::is_password_error(&err_str) {
                        let reason = if password.is_some() {
                            crate::i18n::ts("Incorrect password")
                        } else {
                            crate::i18n::ts("Password required")
                        };
                        reporter.finish(TaskState::Failed(reason.to_owned()), None, None);
                        OpResult::NeedArchivePassword(
                            crate::app::text_prompt::ArchiveRetry::SmartExtract {
                                archives: archives_retry,
                                cfg: cfg_retry,
                            },
                        )
                    } else {
                        reporter.finish(TaskState::Failed(err_str), None, None);
                        OpResult::Normal {
                            label: None,
                            result: Err(e),
                            stamps: Vec::new(),
                            select: None,
                            start_rename: None,
                        }
                    }
                }
            };
            let _ = ops_tx.send(msg);
            if com.is_ok() {
                // SAFETY: Balances CoInitializeEx on this worker thread.
                unsafe { CoUninitialize() };
            }
            // SAFETY: Wakes UI thread via WM_OPDONE so folder refreshes.
            let _ = unsafe { PostMessageW(Some(owner), WM_OPDONE, WPARAM(0), LPARAM(0)) };
        });
        self.dirty_chrome = true;
        self.request_frame();
    }

    pub(super) fn run_img_convert(&mut self) {
        let Some(ActiveTool::ImgConv(mut st)) = self.view2.active_tool.take() else {
            return;
        };
        st.sync_opt();
        if st.files.is_empty() {
            return;
        }
        let files = st.files;
        let opt = st.opt;
        let to_path = opt
            .out_dir
            .clone()
            .unwrap_or_else(|| self.model.path.clone());
        let (ctrl, reporter) = self.start_managed_task(
            TaskKind::Convert,
            format!("Image Convert ({})", files.len()),
            files.first().cloned().unwrap_or_default(),
            to_path,
            0,
            files.len(),
        );
        let ops_tx = self.ops_tx.clone();
        let hwnd = self.hwnd.0 as usize;
        std::thread::spawn(move || {
            let res = luna_core::img_convert::execute_batch_convert(
                &files,
                &opt,
                &ctrl,
                |db, tb, di, ti| reporter.progress(db, tb, di, ti),
            );
            let msg = match res {
                Ok((outs, cancelled)) => {
                    reporter.finish(
                        if cancelled {
                            TaskState::Cancelled
                        } else {
                            TaskState::Completed
                        },
                        None,
                        Some(outs.len()),
                    );
                    let changes: Vec<Change> = outs
                        .iter()
                        .map(|p| Change::Created { path: p.clone() })
                        .collect();
                    let stamps = luna_core::ops::capture_stamps(&changes);
                    let select = outs
                        .first()
                        .and_then(|p| p.rsplit('\\').next())
                        .map(str::to_owned);
                    OpResult::Normal {
                        label: Some("convert"),
                        result: Ok((
                            if cancelled {
                                OpOutcome::Aborted
                            } else {
                                OpOutcome::Done
                            },
                            changes,
                        )),
                        stamps,
                        select,
                        start_rename: None,
                    }
                }
                Err(e) => {
                    reporter.finish(TaskState::Failed(e.to_string()), None, None);
                    OpResult::Normal {
                        label: None,
                        result: Err(e),
                        stamps: Vec::new(),
                        select: None,
                        start_rename: None,
                    }
                }
            };
            let _ = ops_tx.send(msg);
            let owner = HWND(hwnd as *mut c_void);
            // SAFETY: Wakes UI thread via WM_OPDONE so folder refreshes.
            let _ = unsafe { PostMessageW(Some(owner), WM_OPDONE, WPARAM(0), LPARAM(0)) };
        });
        self.dirty_chrome = true;
        self.request_frame();
    }

    pub(super) fn start_or_stop_dup_scan(&mut self) {
        let Some(ActiveTool::Dup(st)) = self.view2.active_tool.as_mut() else {
            return;
        };
        if st.scanning {
            if let Some(c) = st.cancel.take() {
                c.cancel();
            }
            st.scanning = false;
            return;
        }
        st.sync_min_kb();
        st.groups.clear();
        st.scroll = 0.0;
        st.scanning = true;
        let roots = st.roots.clone();
        let crit = st.crit.clone();
        let (ctrl, reporter) = self.start_managed_task(
            TaskKind::DuplicateScan,
            "Duplicate Scan".to_owned(),
            roots.first().cloned().unwrap_or_default(),
            String::new(),
            0,
            0,
        );
        if let Some(ActiveTool::Dup(s2)) = self.view2.active_tool.as_mut() {
            s2.cancel = Some(std::sync::Arc::clone(&ctrl));
        }
        let tx = self.view2.dup_tx.clone();
        let hwnd = self.hwnd.0 as usize;
        std::thread::spawn(move || {
            let (groups, cancelled) =
                luna_core::dup_finder::scan_duplicates(&roots, &crit, &ctrl, |done, tot| {
                    reporter.progress(0, 0, done, tot);
                });
            reporter.finish(
                if cancelled {
                    TaskState::Cancelled
                } else {
                    TaskState::Completed
                },
                None,
                Some(groups.len()),
            );
            let _ = tx.send((groups, cancelled));
            let owner = HWND(hwnd as *mut c_void);
            // SAFETY: Posts custom message from scan thread to deliver duplicate groups.
            let _ = unsafe { PostMessageW(Some(owner), WM_DUP_DONE, WPARAM(0), LPARAM(0)) };
        });
    }

    pub(in crate::app) fn on_dup_scan_done(&mut self) -> Result<()> {
        while let Ok((groups, _cancelled)) = self.view2.dup_rx.try_recv() {
            if let Some(ActiveTool::Dup(st)) = self.view2.active_tool.as_mut() {
                st.scanning = false;
                st.cancel = None;
                st.groups = groups;
                self.dirty_chrome = true;
                self.request_frame();
            }
        }
        Ok(())
    }

    pub(super) fn delete_dup_selected(&mut self) {
        let paths = match self.view2.active_tool.as_ref() {
            Some(ActiveTool::Dup(st)) => st.selected_paths(),
            _ => return,
        };
        if paths.is_empty() {
            return;
        }
        self.view2.active_tool = None;
        self.run_op_mode(
            OpRequest {
                kind: OpKind::Recycle,
                sources: paths,
                dest: None,
            },
            false,
        );
    }
}
