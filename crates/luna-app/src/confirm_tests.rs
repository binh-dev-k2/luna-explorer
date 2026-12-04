use super::*;

#[test]
fn confirm_card_layout_and_hits() {
    let l = layout(1000.0, 700.0, 1.0);
    assert!(in_rect(l.card, 500.0, 350.0));
    assert!(l.confirm_btn.right < l.cancel_btn.left);
    assert_eq!(
        hit_btn(
            &l,
            (l.confirm_btn.left + l.confirm_btn.right) * 0.5,
            (l.confirm_btn.top + l.confirm_btn.bottom) * 0.5
        ),
        Some(ConfirmBtn::Confirm)
    );
    assert_eq!(
        hit_btn(
            &l,
            (l.cancel_btn.left + l.cancel_btn.right) * 0.5,
            (l.cancel_btn.top + l.cancel_btn.bottom) * 0.5
        ),
        Some(ConfirmBtn::Cancel)
    );
    assert_eq!(hit_btn(&l, l.card.left + 10.0, l.card.top + 10.0), None);
}
