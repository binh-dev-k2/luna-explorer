use crate::fs::ops_progress::{FileOpProgressReporter, ProgressEmitFn};
use crate::model::{CancelToken, FileOpKind};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tauri::Emitter;

pub(crate) type TokenMap = Mutex<HashMap<u64, (u64, CancelToken)>>;

pub(crate) fn make_progress_emitter(app: tauri::AppHandle) -> ProgressEmitFn {
    Arc::new(move |ev| {
        let _ = app.emit("file-op-progress", &ev);
    })
}

pub(crate) fn register_op_reporter<'a>(
    map: &'a TokenMap,
    next_gen: &AtomicU64,
    kind: FileOpKind,
    total: usize,
    op_id: Option<u64>,
    app: tauri::AppHandle,
) -> (Option<ActiveTokenGuard<'a>>, Option<FileOpProgressReporter>) {
    let Some(id) = op_id else {
        return (None, None);
    };
    let (gen, token) = register_token(map, next_gen, id);
    let supported = matches!(
        kind,
        FileOpKind::Copy | FileOpKind::Move | FileOpKind::Delete | FileOpKind::Recycle
    );
    let rep = supported
        .then(|| FileOpProgressReporter::new(id, kind, total, token, make_progress_emitter(app)));
    (Some(ActiveTokenGuard { map, gen }), rep)
}

pub(crate) fn register_paste_progress<'a>(
    map: &'a TokenMap,
    next_gen: &AtomicU64,
    op_id: Option<u64>,
    app: tauri::AppHandle,
) -> (
    Option<ActiveTokenGuard<'a>>,
    Option<(u64, CancelToken, ProgressEmitFn)>,
) {
    let Some(id) = op_id else {
        return (None, None);
    };
    let (gen, token) = register_token(map, next_gen, id);
    let emit = make_progress_emitter(app);
    (Some(ActiveTokenGuard { map, gen }), Some((id, token, emit)))
}

pub(crate) fn register_token(
    map: &TokenMap,
    next_gen: &AtomicU64,
    request_id: u64,
) -> (u64, CancelToken) {
    let token = CancelToken::new();
    let gen = next_gen.fetch_add(1, Ordering::Relaxed) + 1;
    let mut guard = map.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    for (_, existing) in guard.values() {
        existing.cancel();
    }
    guard.insert(gen, (request_id, token.clone()));
    (gen, token)
}

pub(crate) fn cancel_token(map: &TokenMap, request_id: u64) {
    let guard = map.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    for (req_id, token) in guard.values() {
        if *req_id == request_id {
            token.cancel();
        }
    }
}

fn remove_token(map: &TokenMap, gen: u64) {
    let _ = map.lock().unwrap_or_else(|p| p.into_inner()).remove(&gen);
}

pub(crate) struct ActiveTokenGuard<'a> {
    pub(crate) map: &'a TokenMap,
    pub(crate) gen: u64,
}

impl Drop for ActiveTokenGuard<'_> {
    fn drop(&mut self) {
        remove_token(self.map, self.gen);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_guard_drop_does_not_remove_reused_request_id_token() {
        let (map, next_gen) = (Mutex::new(HashMap::new()), AtomicU64::new(0));
        let (g1, t1) = register_token(&map, &next_gen, 1);
        let guard1 = ActiveTokenGuard { map: &map, gen: g1 };
        let (g2, t2) = register_token(&map, &next_gen, 1);
        let _guard2 = ActiveTokenGuard { map: &map, gen: g2 };
        assert!(t1.is_cancelled() && !t2.is_cancelled());
        drop(guard1);
        cancel_token(&map, 1);
        assert!(t2.is_cancelled());
    }
}
