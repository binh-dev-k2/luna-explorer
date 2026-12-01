use super::{delete_permanently, list, restore};
use crate::ops::{perform, OpKind, OpOutcome, OpRequest};
use std::fs;
use std::path::Path;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};

struct TestCom(bool);

impl Drop for TestCom {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: Balances CoInitializeEx on this test thread.
            unsafe { CoUninitialize() };
        }
    }
}

fn temp_dir() -> tempfile::TempDir {
    let base = Path::new(r"D:\tmp");
    if base.is_dir() {
        if let Ok(d) = tempfile::Builder::new().prefix("luna_rb_").tempdir_in(base) {
            return d;
        }
    }
    tempfile::tempdir().unwrap()
}

#[test]
fn recycle_list_restore_and_permanent_delete() {
    // SAFETY: Copy-engine operations require COM STA on the calling thread.
    let _com = TestCom(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok());
    let dir = temp_dir();
    let dir_str = dir.path().to_string_lossy().into_owned();
    let name = "a.txt";
    let file = dir.path().join(name);
    let payload = b"hello recycle bin";
    fs::write(&file, payload).unwrap();
    let file_str = file.to_string_lossy().into_owned();

    let res = perform(
        &OpRequest {
            kind: OpKind::Recycle,
            sources: vec![file_str.clone()],
            dest: None,
        },
        None,
        false,
    )
    .unwrap();
    assert_eq!(res, OpOutcome::Done);
    assert!(!file.exists(), "file should move to Recycle Bin");

    let found = list()
        .unwrap()
        .into_iter()
        .find(|it| it.name == name && it.original_dir.eq_ignore_ascii_case(&dir_str))
        .expect("recycled file 'a.txt' should appear with extension preserved");

    assert_eq!(found.name, "a.txt");
    assert!(found.original_dir.eq_ignore_ascii_case(&dir_str));
    assert!(found.original_path.eq_ignore_ascii_case(&file_str));
    assert!(found.deleted > 0, "deleted timestamp must be set");
    assert_eq!(found.size, payload.len() as u64);
    assert!(!found.is_dir);
    assert!(!found.parsing_name.is_empty());

    assert_eq!(restore(&[found], None, false).unwrap(), OpOutcome::Done);
    assert!(
        file.exists(),
        "restored file should return to original location"
    );
    assert_eq!(fs::read(&file).unwrap(), payload);

    assert_eq!(
        perform(
            &OpRequest {
                kind: OpKind::Recycle,
                sources: vec![file_str],
                dest: None,
            },
            None,
            false,
        )
        .unwrap(),
        OpOutcome::Done
    );
    let again = list()
        .unwrap()
        .into_iter()
        .find(|it| it.name == name && it.original_dir.eq_ignore_ascii_case(&dir_str))
        .expect("re-recycled file should appear");
    assert_eq!(
        delete_permanently(std::slice::from_ref(&again), None, false).unwrap(),
        OpOutcome::Done
    );
    assert!(
        !list()
            .unwrap()
            .into_iter()
            .any(|it| it.parsing_name.eq_ignore_ascii_case(&again.parsing_name)),
        "permanently deleted item must disappear from Recycle Bin"
    );
}
