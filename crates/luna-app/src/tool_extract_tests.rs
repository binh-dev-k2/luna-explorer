use super::*;

#[test]
fn extract_tool_parses_root_exts_and_hits() {
    let mut st = ExtractTool::new(vec![r"D:\pack.zip".into()]);
    st.fields[0].set_text(".exe, png, .fbx");
    st.sync_cfg();
    assert_eq!(st.cfg.root_exts, vec!["exe", "png", "fbx"]);
    let g = geom(1000.0, 700.0, 1.0);
    assert_eq!(
        hit_test(
            &st,
            1000.0,
            700.0,
            1.0,
            g.apply_btn.left + 10.0,
            g.apply_btn.top + 10.0
        ),
        Some(ExtractHit::Apply)
    );
}
