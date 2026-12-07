use super::*;
use tempfile::tempdir;

#[test]
fn round_trips_session_and_falls_back_to_backup() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("session.dat");
    let first = SessionState {
        version: 1,
        window: Some(WindowRect {
            x: 100,
            y: 50,
            w: 1200,
            h: 800,
            maximized: true,
        }),
        last_folder: Some(r"D:\tmp\work".into()),
        active_tab: 1,
        tabs: vec![
            TabRecord {
                path: "::home".into(),
                view: "details".into(),
                scroll: 0.0,
                columns: Vec::new(),
            },
            TabRecord {
                path: r"D:\tmp\work".into(),
                view: "grid".into(),
                scroll: 124.5,
                columns: Vec::new(),
            },
            TabRecord {
                path: r"D:\tmp\work\sub".into(),
                view: "columns".into(),
                scroll: 12.0,
                columns: vec![
                    r"D:\tmp".into(),
                    r"D:\tmp\work".into(),
                    r"D:\tmp\work\sub".into(),
                ],
            },
        ],
    };
    first.save(&path).unwrap();
    assert_eq!(SessionState::load(&path), first);

    let second = SessionState {
        version: 1,
        last_folder: Some(r"D:\tmp\other".into()),
        ..first.clone()
    };
    second.save(&path).unwrap();
    assert_eq!(SessionState::load(&path), second);

    // Corrupt primary file -> must fall back to `.bak` (`first`).
    std::fs::write(&path, "garbled garbage without version\n").unwrap();
    assert_eq!(SessionState::load(&path), first);
}

#[test]
fn resolve_startup_honors_cli_and_skips_missing() {
    let session = SessionState {
        version: 1,
        window: None,
        last_folder: Some(r"D:\missing".into()),
        active_tab: 1,
        tabs: vec![
            TabRecord {
                path: r"D:\missing_tab".into(),
                view: "details".into(),
                scroll: 0.0,
                columns: Vec::new(),
            },
            TabRecord {
                path: r"D:\ok_one".into(),
                view: "grid".into(),
                scroll: 40.0,
                columns: Vec::new(),
            },
            TabRecord {
                path: "::home".into(),
                view: "details".into(),
                scroll: 0.0,
                columns: Vec::new(),
            },
        ],
    };
    let exists = |p: &str| p == r"D:\ok_one";

    // CLI override always wins over any startup mode.
    assert_eq!(
        resolve_startup(true, r"D:\cli", 2, &session, exists),
        StartupAction::Cli(r"D:\cli".into())
    );
    assert_eq!(
        resolve_startup(false, "", 0, &session, exists),
        StartupAction::Home
    );
    assert_eq!(
        resolve_startup(false, "", 1, &session, exists),
        StartupAction::MissingLastFolder
    );
    assert_eq!(
        resolve_startup(false, "", 2, &session, exists),
        StartupAction::Tabs {
            tabs: vec![session.tabs[1].clone(), session.tabs[2].clone()],
            active: 0,
            skipped: 1,
        }
    );
}

#[test]
fn clamps_disconnected_and_oversized_window_rects() {
    let monitors = [(0, 0, 1920, 1040), (1920, 0, 3840, 1040)];
    // Disconnected monitor to the far right gets brought back onto monitor 2.
    let clamped = clamp_rect(
        WindowRect {
            x: 5000,
            y: -200,
            w: 1200,
            h: 800,
            maximized: false,
        },
        &monitors,
        640,
        420,
    );
    assert_eq!(
        clamped,
        WindowRect {
            x: 2640,
            y: 0,
            w: 1200,
            h: 800,
            maximized: false,
        }
    );
    // Tiny size gets clamped up to minimum.
    let tiny = clamp_rect(
        WindowRect {
            x: 20,
            y: 20,
            w: 200,
            h: 100,
            maximized: true,
        },
        &[(0, 0, 1280, 720)],
        640,
        420,
    );
    assert_eq!(tiny.w, 640);
    assert_eq!(tiny.h, 420);
    assert!(tiny.maximized);
}
