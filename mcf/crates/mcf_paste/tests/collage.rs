//! Les deux usages d'egui_dock, plus les modificateurs.
#![allow(non_snake_case)]
use paste::paste;

struct Rect;
impl Rect {
    fn everything_left_of(x: i32) -> i32 {
        x - 1
    }
}

#[derive(Debug, PartialEq)]
enum CursorIcon {
    ResizeHorizontal,
}

#[test]
fn colle_les_identifiants() {
    paste! {
        let gauche = Rect::[<everything_ left_of>](10);
    }
    assert_eq!(gauche, 9);
    assert_eq!(
        paste! { CursorIcon::[<Resize Horizontal>] },
        CursorIcon::ResizeHorizontal
    );
}

#[test]
fn modificateurs_et_litteraux() {
    paste! {
        let [<VALEUR:lower _ 2>] = 3;
        let [<b:upper "c">] = 4;
    }
    assert_eq!(valeur_2 + Bc, 7);
}
