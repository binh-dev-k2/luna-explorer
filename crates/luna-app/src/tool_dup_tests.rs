use super::*;
use luna_core::dup_finder::DupFile;

#[test]
fn dup_tool_selects_copies_and_hits() {
    let mut st = DupTool::new(vec![r"D:\root".into()]);
    st.groups.push(DupGroup {
        label: "a.png".into(),
        size: 2048,
        files: vec![
            DupFile {
                path: r"D:\a.png".into(),
                name: "a.png".into(),
                size: 2048,
                modified: 1,
                checked: false,
            },
            DupFile {
                path: r"D:\copy\a.png".into(),
                name: "a.png".into(),
                size: 2048,
                modified: 2,
                checked: false,
            },
        ],
    });
    let g = geom(1000.0, 700.0, 1.0);
    assert_eq!(
        hit_test(
            &st,
            1000.0,
            700.0,
            1.0,
            g.scan_btn.left + 10.0,
            g.scan_btn.top + 10.0
        ),
        Some(DupHit::ScanOrStop)
    );
    assert_eq!(
        hit_test(
            &st,
            1000.0,
            700.0,
            1.0,
            g.sel_btn.left + 10.0,
            g.sel_btn.top + 10.0
        ),
        Some(DupHit::SelectCopies)
    );
    st.select_all_copies();
    assert_eq!(st.selected_paths(), vec![r"D:\copy\a.png".to_string()]);
    assert_eq!(
        hit_test(
            &st,
            1000.0,
            700.0,
            1.0,
            g.del_btn.left + 10.0,
            g.del_btn.top + 10.0
        ),
        Some(DupHit::DeleteSelected)
    );
    assert_eq!(
        hit_test(
            &st,
            1000.0,
            700.0,
            1.0,
            g.list_box.left + 20.0,
            g.list_box.top + 6.0 + 60.0
        ),
        Some(DupHit::ToggleFile(0, 1))
    );
}
