# Patchs de Bevy dans le fork (`[bevy-patch]`)

Liste des écarts entre `crates/bevy_*` du fork et Bevy 0.20.1. À relire à chaque synchronisation avec Bevy :
retirer un patch dès que Bevy amont contient la même correction. Règle : `ROADMAP.md`, principe 1.

| Commit | Date | Fichiers | Patch | Statut amont |
|---|---|---|---|---|
| `ac3fab131` | 2026-12-01 | `Cargo.toml` (racine) | Workspace Bevy : `mcf/` exclu (workspace séparé) | propre au fork, à garder |
| `ac2bff9de` | 2026-12-11 | `bevy_pbr/src/volumetric_fog/` | Brume volumétrique : marche des lampes ponctuelles sautée, transmittance du soleil interpolée | optimisation, non proposée |
| `355742ac5` | 2026-12-11 | `bevy_light/src/volumetric.rs`, `bevy_pbr/src/volumetric_fog/` | Brume volumétrique en demi-résolution (`VolumetricFogHalfResolution`) | optimisation, non proposée |
| `1e3e4f52e` | 2026-12-11 | `bevy_pbr/src/volumetric_fog/` | Brume volumétrique : viewport de la caméra respecté | défaut amont, non signalé |
| `113189c28` | 2026-12-11 | `bevy_pbr/src/render/light.rs` | Lumières directionnelles : les volumétriques d'abord (tri inversé) | défaut amont, non signalé |
| (C-2026-12-15-E7) | 2026-12-15 | `bevy_render/src/view/mod.rs` | Vues d'ombre directionnelles : la caméra est trouvée par sa `MainEntity` (table construite avant la boucle de `prepare_view_uniforms`). Sans ce patch, les modèles à `VisibilityRange` ne projettent aucune ombre quand une 2e caméra de fenêtre a un plus petit numéro d'entité. Le contournement `ShadowLodOrigin` reste sur la caméra 3D de l'éditeur. | **RETIRÉ le 2026-12-16** (décision de Boss, règle « patch seulement mesuré ») : défaut non reproduit sur l'exe 74d2626fe, ombres présentes avec `ShadowLodOrigin` sur la caméra 3D (planches `I:\cargo-cibles\essai-e3\captures\planche-e7-2026-12-16.png` et `planche-e7-partagee-2026-12-16.png`). Issue non publiée. À rouvrir avec une capture d'Aroun si une ombre manque. |
| `7caa48666` | 2026-12-17 | `bevy_pbr` maillage et profondeur | Translation relative avant ajout du sommet local. À 3 m, saut moyen de 0,28621 à 0,00000 px. | propre au fork |
| `770a3d455` | 2026-12-17 | `bevy_render/src/view/mod.rs` | Reprise d'E7 avec témoin GPU. Une caméra du plan distante de 5 km ne change aucun pixel de l'ombre. | rapport non publié |
| `add0cce1a` | 2026-12-17 | `bevy_pbr` profondeur | Tramage dans la prépasse. À mi-fondu, 512 pixels sur 1 024 laissent voir le fond. | [Bevy #26875](https://github.com/bevyengine/bevy/pull/26875) |
| `51c9ccf85` | 2026-12-17 | `bevy_pbr/src/cluster/gpu.rs` | Une référence de tampon retenue en moins par lecture GPU. | [Bevy #26588](https://github.com/bevyengine/bevy/pull/26588) |
| `f981da9d2` | 2026-12-17 | `bevy_pbr/src/render/light.rs` | Suppression des vues d'ombre de la lampe masquée. | [Bevy #26480](https://github.com/bevyengine/bevy/pull/26480) |

[Protocole des mesures et limites](../correctifs-2026-12-17.md).
