use super::*;
use crate::display::{Density, StartupMode};
use luna_ui::palette::Mode;

#[test]
fn tabs_and_controls_hit_without_overflow() {
    let d = Display::default();
    let ctx = SettingsContext {
        launcher_hotkey: "Win+Alt+E".into(),
        index_excludes: vec![r"D:\tmp".into()],
        ..Default::default()
    };
    let (w, h) = (1280.0, 820.0);
    assert_eq!(
        hit(w, h, 1.0, SettingsTab::Appearance, &d, &ctx, (5.0, 5.0)),
        Some(Choice::Close)
    );
    for tab in TABS {
        let l = build_layout(w, h, 1.0, tab, &d, &ctx);
        for t in &l.hits {
            let mx = (t.rect.0 + t.rect.2) * 0.5;
            let my = (t.rect.1 + t.rect.3) * 0.5;
            assert_eq!(hit(w, h, 1.0, tab, &d, &ctx, (mx, my)), Some(t.choice));
            assert!(
                t.rect.3 <= l.card.3,
                "visible control fits inside card for {tab:?}"
            );
        }
    }
}

#[test]
fn selection_reflects_display() {
    let d = Display::default();
    assert!(selected(Choice::Theme(Mode::System), &d));
    assert!(selected(Choice::Density(Density::Normal), &d));
    assert!(selected(Choice::ConfirmRecycle(false), &d));
    assert!(selected(Choice::VisualEffects(true), &d));
    assert!(selected(Choice::SmoothScroll(true), &d));
    assert!(selected(Choice::StartupMode(StartupMode::Home), &d));
}
