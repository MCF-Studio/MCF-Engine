//! Client du jeu RP MCF (phase 1 : squelette).

use bevy::prelude::*;
use mcf_core::McfCorePlugin;

fn main() -> AppExit {
    if std::env::args().any(|a| a == "--temps") {
        return match mcf_core::utilisation::afficher_totaux() {
            Ok(()) => AppExit::Success,
            Err(e) => {
                eprintln!("Compteur indisponible : {e}");
                AppExit::error()
            }
        };
    }
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "MCF RP".into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins(McfCorePlugin)
        .add_plugins(mcf_core::utilisation::TempsUtilisationPlugin(
            mcf_core::utilisation::Usage::Jeu,
        ))
        .add_systems(Startup, setup)
        .add_systems(Update, afficher_temps)
        .run()
}

fn setup(mut commands: Commands) {
    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(0.0, 2.0, 6.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        Text::new("MCF RP — phase 1 (squelette)"),
        Node {
            position_type: PositionType::Absolute,
            top: px(12),
            left: px(12),
            ..default()
        },
    ));
    commands.spawn((
        TexteTemps,
        Text::new(""),
        Node {
            position_type: PositionType::Absolute,
            bottom: px(12),
            left: px(12),
            ..default()
        },
    ));
}

#[derive(Component)]
struct TexteTemps;

fn afficher_temps(
    temps: Res<mcf_core::utilisation::TempsUtilisation>,
    mut texte: Single<&mut Text, With<TexteTemps>>,
    mut derniere_seconde: Local<Option<u64>>,
) {
    let seconde = temps.session().as_secs();
    if *derniere_seconde == Some(seconde) {
        return;
    }
    *derniere_seconde = Some(seconde);
    let total = temps.totaux();
    let message = format!(
        "Temps de jeu : {}",
        mcf_core::utilisation::duree_lisible(total.jeu_secondes)
    );
    if texte.0 != message {
        texte.0 = message;
    }
}
