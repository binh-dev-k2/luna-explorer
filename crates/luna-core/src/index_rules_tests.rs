use super::*;
use crate::ntfs_store::{IndexEntry, VolumeIndex};

#[test]
fn excludes_only_root_system_and_cache_paths() {
    let custom = vec![normalize_exclude(r"D:\Tmp\Private\")];
    assert!(should_exclude_path(
        r"C:\Windows\System32\cmd.exe",
        true,
        &custom
    ));
    assert!(should_exclude_path(
        r"D:\ProgramData\Package Cache\pkg.msi",
        true,
        &custom
    ));
    assert!(should_exclude_path(
        r"C:\$Recycle.Bin\S-1-5-21\file.txt",
        true,
        &custom
    ));
    assert!(should_exclude_path(
        r"D:\System Volume Information\data",
        true,
        &custom
    ));
    assert!(should_exclude_path(
        r"C:\Users\Anyone\AppData\Local\Temp\x.tmp",
        true,
        &custom
    ));
    assert!(should_exclude_path(
        r"C:\Users\Anyone\AppData\Local\Microsoft\Windows\INetCache\a.dat",
        true,
        &custom
    ));
    assert!(!should_exclude_path(
        r"D:\projects\windows\a.txt",
        true,
        &custom
    ));
    assert!(!should_exclude_path(
        r"D:\repo\node_modules\pkg\a.js",
        true,
        &custom
    ));
    assert!(!should_exclude_path(
        r"D:\repo\.git\objects\aa\bb",
        true,
        &custom
    ));
    assert!(!should_exclude_path(
        r"D:\repo\target\debug\app.exe",
        true,
        &custom
    ));
    assert!(should_exclude_path(r"D:\Tmp\Private", false, &custom));
    assert!(should_exclude_path(
        r"d:\tmp\private\secret.txt",
        false,
        &custom
    ));
    assert!(!should_exclude_path(
        r"D:\Tmp\Private2\notes.txt",
        false,
        &custom
    ));
    assert!(!should_exclude_path(
        r"C:\Windows\System32\cmd.exe",
        false,
        &[]
    ));
}

#[test]
fn excludes_other_users_appdata_and_temp_env() {
    let rules = SystemRules {
        temps: vec![r"d:\custom_temp".to_owned()],
        current_profile: Some(r"c:\users\alice".to_owned()),
    };
    assert!(rules.matches(r"d:\custom_temp\build.log"));
    assert!(rules.matches(r"c:\users\bob\appdata\roaming\secret.cfg"));
    assert!(!rules.matches(r"c:\users\alice\appdata\roaming\app\cfg.json"));
    assert!(rules.matches(r"c:\users\alice\appdata\local\temp\t.tmp"));
}

#[test]
fn positive_index_system_folders_keeps_windows_files() {
    let vol = VolumeIndex::new(
        "C:",
        1,
        10,
        vec![
            IndexEntry {
                file_ref: 10,
                parent_ref: 5,
                is_dir: true,
                name: "Windows".into(),
            },
            IndexEntry {
                file_ref: 11,
                parent_ref: 10,
                is_dir: false,
                name: "notepad.exe".into(),
            },
        ],
    );
    let index_system_folders = true;
    let skip_sys = !index_system_folders;
    let mut idx = SearchIndex { volumes: vec![vol] };
    prune_index(&mut idx, skip_sys, &[]);
    assert_eq!(idx.search("notepad", 10).len(), 1);
}

#[test]
fn prune_index_drops_excluded_subtrees() {
    let vol = VolumeIndex::new(
        "D:",
        1,
        10,
        vec![
            IndexEntry {
                file_ref: 10,
                parent_ref: 5,
                is_dir: true,
                name: "Work".into(),
            },
            IndexEntry {
                file_ref: 11,
                parent_ref: 10,
                is_dir: false,
                name: "report.pdf".into(),
            },
            IndexEntry {
                file_ref: 12,
                parent_ref: 5,
                is_dir: true,
                name: "Windows".into(),
            },
            IndexEntry {
                file_ref: 13,
                parent_ref: 12,
                is_dir: false,
                name: "junk.dll".into(),
            },
        ],
    );
    let mut idx = SearchIndex { volumes: vec![vol] };
    prune_index(&mut idx, true, &[]);
    assert_eq!(idx.total_entries(), 2);
    assert_eq!(idx.search("report", 10).len(), 1);
    assert!(idx.search("junk", 10).is_empty());
}

#[test]
fn battery_saver_probe_succeeds() {
    let _ = is_battery_saver_on();
}
