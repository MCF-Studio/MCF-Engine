//! Rendu du paysage (`mcf_carte::paysage`) : eau des rivières et rideaux des cascades (Plan et 3D), parois des
//! grottes (3D), noms des marqueurs par-dessus les vues. Les repères (piquets des marqueurs, tracés en cours,
//! sélection) sont dessinés avec les autres gizmos dans `outils::dessiner`.
//!
//! Tout est refait quand les rivières, les grottes ou le niveau de la mer changent (copie comparée à la précédente) :
//! quelques milliers de sommets, bien en dessous d'une milliseconde.

use bevy::{
    asset::RenderAssetUsages,
    camera::visibility::RenderLayers,
    light::NotShadowCaster,
    math::ops,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};
use mcf_carte::{
    Id,
    paysage::{GeoGrotte, ProfilRiviere, Riviere},
};
use mcf_geo::P2;
use std::collections::BTreeMap;

use super::{
    COUCHE_3D, COUCHE_PLAN, Disposition, Edition, Projet, Selection, ZoneVues,
    camera::{Vue, rect_de},
    textures::Surfaces,
};

/// Couleur de l'eau douce dans le Plan (sRGB).
pub const COULEUR_PLAN_EAU: [u8; 3] = [92, 150, 214];

pub struct PaysagePlugin;

impl Plugin for PaysagePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Affiche>()
            .add_systems(Update, reconstruire.in_set(crate::moteur::CARTE));
    }
}

#[derive(Component)]
struct PartiePaysage;

#[derive(Clone)]
struct Materiaux {
    eau: Handle<StandardMaterial>,
    rideau: Handle<StandardMaterial>,
    ecume: Handle<StandardMaterial>,
    plan: Handle<StandardMaterial>,
    roche: Handle<StandardMaterial>,
    beton: Handle<StandardMaterial>,
    peinture: Handle<StandardMaterial>,
}

#[derive(Resource, Default)]
struct Affiche {
    rivieres: BTreeMap<Id, (Riviere, ProfilRiviere)>,
    grottes: BTreeMap<Id, GeoGrotte>,
    mer: Option<Option<f64>>,
    alt_max: f64,
    materiaux: Option<Materiaux>,
}

fn materiaux(materials: &mut Assets<StandardMaterial>, surfaces: &Surfaces) -> Materiaux {
    let mut roche = materials.get(&surfaces.roche).cloned().unwrap_or_default();
    // Parois vues de l'intérieur comme de l'extérieur (l'entrée dépasse du flanc).
    roche.double_sided = true;
    roche.cull_mode = None;
    roche.base_color = Color::srgb(0.78, 0.74, 0.70);
    let mut beton = materials.get(&surfaces.trottoir).cloned().unwrap_or_default();
    beton.double_sided = true;
    beton.cull_mode = None;
    beton.base_color = Color::srgb(0.72, 0.72, 0.70);
    Materiaux {
        peinture: materials.add(StandardMaterial {
            base_color: Color::srgb(0.86, 0.85, 0.77),
            perceptual_roughness: 0.64,
            ..default()
        }),
        eau: materials.add(StandardMaterial {
            base_color: Color::srgba(0.20, 0.42, 0.50, 0.72),
            alpha_mode: AlphaMode::Blend,
            perceptual_roughness: 0.06,
            reflectance: 0.6,
            double_sided: true,
            cull_mode: None,
            ..default()
        }),
        rideau: materials.add(StandardMaterial {
            base_color: Color::srgba(0.86, 0.92, 0.95, 0.86),
            alpha_mode: AlphaMode::Blend,
            perceptual_roughness: 0.35,
            double_sided: true,
            cull_mode: None,
            ..default()
        }),
        ecume: materials.add(StandardMaterial {
            base_color: Color::srgba(0.95, 0.97, 1.0, 0.7),
            alpha_mode: AlphaMode::Blend,
            perceptual_roughness: 0.9,
            ..default()
        }),
        // Le Plan regarde le ruban par-dessous ou par-dessus selon son sens de tracé : pas de face cachée.
        plan: materials.add(StandardMaterial {
            base_color: Color::WHITE,
            unlit: true,
            double_sided: true,
            cull_mode: None,
            ..default()
        }),
        roche: materials.add(roche),
        beton: materials.add(beton),
    }
}

/// Maillage en construction (triangles indexés).
#[derive(Default)]
struct Tampon {
    pos: Vec<[f32; 3]>,
    nor: Vec<[f32; 3]>,
    uv: Vec<[f32; 2]>,
    col: Vec<[f32; 4]>,
    idx: Vec<u32>,
}

impl Tampon {
    fn sommet(&mut self, p: Vec3, n: Vec3, uv: Vec2, col: [f32; 4]) -> u32 {
        self.pos.push(p.to_array());
        self.nor.push(n.to_array());
        self.uv.push(uv.to_array());
        self.col.push(col);
        (self.pos.len() - 1) as u32
    }

    fn quad(&mut self, a: u32, b: u32, c: u32, d: u32) {
        self.idx.extend([a, b, c, a, c, d]);
    }

    fn maillage(self) -> Option<Mesh> {
        if self.idx.is_empty() {
            return None;
        }
        let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.pos)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.nor)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uv)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.col)
            .with_inserted_indices(Indices::U32(self.idx));
        // Les textures de roche ont une carte de normales : il faut des tangentes.
        let _ = m.generate_tangents();
        Some(m)
    }
}

/// Gauche dans le sens de marche (même convention que `mcf_geo::decaler`).
fn gauche(axe: &[P2], i: usize) -> Vec2 {
    let (a, b) = (axe[i.saturating_sub(1)], axe[(i + 1).min(axe.len() - 1)]);
    let d = Vec2::new((b[0] - a[0]) as f32, (b[1] - a[1]) as f32).normalize_or_zero();
    Vec2::new(d.y, -d.x)
}

fn v3(p: P2, y: f64) -> Vec3 {
    Vec3::new(p[0] as f32, y as f32, p[1] as f32)
}

const BLANC: [f32; 4] = [1.0; 4];

/// Eau d'une rivière : plan d'eau (`eau`), rideaux des cascades (`rideau`), écume au pied (`ecume`), aplat du Plan.
fn riviere(
    p: &ProfilRiviere,
    mer: Option<f64>,
    eau: &mut Tampon,
    rideau: &mut Tampon,
    ecume: &mut Tampon,
    plan: &mut Tampon,
) {
    let n = p.axe.len();
    if n < 2 {
        return;
    }
    let hw = p.demi_largeur_eau as f32;
    let dans_cascade = |i: usize| p.cascades.iter().any(|&(a, b)| i >= a && i < b);
    let couleur_plan = {
        let c = Color::srgb_u8(COULEUR_PLAN_EAU[0], COULEUR_PLAN_EAU[1], COULEUR_PLAN_EAU[2]).to_linear();
        [c.red, c.green, c.blue, 1.0]
    };
    for i in 0..n - 1 {
        // Sous la mer : l'océan la recouvre.
        if mer.is_some_and(|m| p.eau[i] < m - 0.05 && p.eau[i + 1] < m - 0.05) {
            continue;
        }
        let (ga, gb) = (gauche(&p.axe, i), gauche(&p.axe, i + 1));
        let (a, b) = (
            v3(p.axe[i], p.eau[i] + 0.03),
            v3(p.axe[i + 1], p.eau[i + 1] + 0.03),
        );
        let (la, ra) = (a + ga.extend(0.0).xzy() * hw, a - ga.extend(0.0).xzy() * hw);
        let (lb, rb) = (b + gb.extend(0.0).xzy() * hw, b - gb.extend(0.0).xzy() * hw);
        let tangente = (b - a).normalize_or_zero();
        let mut normale = tangente.cross(ga.extend(0.0).xzy()).normalize_or_zero();
        if normale.y < 0.0 {
            normale = -normale;
        }
        let (va, vb) = (p.abscisses[i] as f32, p.abscisses[i + 1] as f32);
        let cible = if dans_cascade(i) { &mut *rideau } else { &mut *eau };
        let k = [
            cible.sommet(la, normale, Vec2::new(0.0, va), BLANC),
            cible.sommet(ra, normale, Vec2::new(2.0 * hw, va), BLANC),
            cible.sommet(rb, normale, Vec2::new(2.0 * hw, vb), BLANC),
            cible.sommet(lb, normale, Vec2::new(0.0, vb), BLANC),
        ];
        cible.quad(k[0], k[3], k[2], k[1]);
        let k = [la, ra, rb, lb].map(|q| plan.sommet(q.with_y(0.0), Vec3::Y, Vec2::ZERO, couleur_plan));
        plan.quad(k[0], k[3], k[2], k[1]);
    }
    // Écume au pied de chaque cascade : un disque un peu plus large que l'eau.
    for &(_, pied) in &p.cascades {
        let c = v3(p.axe[pied], p.eau[pied] + 0.08);
        let r = hw * 1.4 + 1.0;
        let centre = ecume.sommet(c, Vec3::Y, Vec2::ZERO, BLANC);
        let cotes = 20;
        let bord: Vec<u32> = (0..cotes)
            .map(|k| {
                let a = k as f32 / cotes as f32 * std::f32::consts::TAU;
                let q = c + Vec3::new(ops::cos(a), 0.0, ops::sin(a)) * r;
                ecume.sommet(q, Vec3::Y, Vec2::new(ops::cos(a), ops::sin(a)), BLANC)
            })
            .collect();
        for k in 0..cotes {
            ecume.idx.extend([centre, bord[(k + 1) % cotes], bord[k]]);
        }
    }
}

/// Bruit doux pour donner du relief aux parois (déterministe).
fn bosses(p: Vec3) -> f32 {
    0.18 * (ops::sin(p.x * 0.9 + p.z * 1.7)
        + ops::sin(p.y * 1.3 - p.x * 0.6)
        + ops::sin(p.z * 0.8 + p.y * 0.4) * 0.6)
}

/// Portails ouverts, parement minéral à soubassement sombre et chaussée en enrobé.
/// Les UV suivent les distances réelles le long de la voûte et de la pente.
fn tunnel(g: &GeoGrotte, mur: &mut Tampon, route: &mut Tampon, rives: &mut Tampon) {
    const ARC: usize = 14;
    let (w, h) = (g.demi_largeur as f32, g.hauteur as f32);
    let mut v = 0.;
    let mut precedent = None;
    for (i, &p) in g.axe.iter().enumerate() {
        let c = v3(p, g.sols[i]);
        let l = gauche(&g.axe, i).extend(0.).xzy();
        if i > 0 {
            v += c.distance(v3(g.axe[i - 1], g.sols[i - 1]));
        }
        let avant = v3(
            g.axe[(i + 1).min(g.axe.len() - 1)],
            g.sols[(i + 1).min(g.axe.len() - 1)],
        ) - v3(g.axe[i.saturating_sub(1)], g.sols[i.saturating_sub(1)]);
        let haut = avant.cross(l).normalize_or_zero();
        let mut u = 0.;
        let mut dernier = c - l * w;
        let arc = mur.pos.len() as u32;
        for k in 0..=ARC {
            let (s, cos) = ops::sin_cos(k as f32 * std::f32::consts::PI / ARC as f32);
            let q = c - l * (w * cos) + Vec3::Y * (h * s);
            u += dernier.distance(q);
            dernier = q;
            let n = (l * (cos / w) - haut * (s / h)).normalize_or_zero();
            let teinte = match k.min(ARC - k) {
                0 | 1 => [0.19, 0.22, 0.25, 1.],
                2 => [0.94, 0.87, 0.72, 1.],
                _ => [0.75, 0.79, 0.82, 1.],
            };
            let uv = Vec2::new(u, v);
            mur.sommet(q, n, uv, teinte);
            // Coque extérieure et épaisseur visible aux deux portails.
            mur.sommet(q - l * (0.32 * cos) + Vec3::Y * (0.32 * s), -n, uv, BLANC);
        }
        if i == 0 || i + 1 == g.axe.len() {
            let face = mur.pos.len() as u32;
            let normale = l.cross(Vec3::Y) * if i == 0 { -1. } else { 1. };
            for j in arc..face {
                let p = Vec3::from_array(mur.pos[j as usize]);
                mur.sommet(p, normale, Vec2::new((p - c).dot(l), p.y - c.y), BLANC);
            }
            for k in 0..ARC as u32 {
                let j = face + 2 * k;
                if i == 0 {
                    mur.quad(j, j + 1, j + 3, j + 2);
                } else {
                    mur.quad(j, j + 2, j + 3, j + 1);
                }
            }
        }
        let ligne = rives.pos.len() as u32;
        if w >= 3. {
            for x in [-w + 0.65, -w + 0.77, w - 0.77, w - 0.65] {
                rives.sommet(c + l * x + Vec3::Y * 0.02, haut, Vec2::new(x, v), BLANC);
            }
        }
        let sol = route.pos.len() as u32;
        for x in [-w, w] {
            route.sommet(c + l * x + Vec3::Y * 0.012, haut, Vec2::new(x + w, v), BLANC);
        }
        if let Some((a, b)) = precedent {
            for k in 0..ARC as u32 {
                let (p, q) = (a + 2 * k, arc + 2 * k);
                mur.quad(p, p + 2, q + 2, q);
                mur.quad(p + 1, q + 1, q + 3, p + 3);
            }
            if w >= 3. {
                for j in [ligne, ligne + 2] {
                    rives.quad(j - 4, j, j + 1, j - 3);
                }
            }
            route.quad(b, sol, sol + 1, b + 1);
        }
        precedent = Some((arc, sol));
    }
}

/// Parois d'une grotte : sol plat et voûte en demi-ellipse, faces vers l'intérieur, fond fermé. Le premier anneau
/// est avancé de 1,5 m hors de l'entrée pour cacher le bord du trou percé dans le terrain.
fn grotte(g: &GeoGrotte, t: &mut Tampon) {
    let n = g.axe.len();
    if n < 2 {
        return;
    }
    const ARC: usize = 14;
    let (w, h) = (g.demi_largeur as f32, g.hauteur as f32);
    // Anneaux : (centre au sol, gauche, abscisse).
    let mut anneaux: Vec<(Vec3, Vec3, f32)> = Vec::with_capacity(n + 1);
    let g0 = gauche(&g.axe, 0).extend(0.0).xzy();
    let d0 = Vec3::new(g0.z, 0.0, -g0.x) * -1.0; // direction de marche
    let entree = v3(g.axe[0], g.sols[0]);
    anneaux.push((entree - d0 * 1.5, g0, -1.5));
    let mut s = 0.0f32;
    for i in 0..n {
        if i > 0 {
            s += mcf_geo::distance(g.axe[i - 1], g.axe[i]) as f32;
        }
        anneaux.push((v3(g.axe[i], g.sols[i]), gauche(&g.axe, i).extend(0.0).xzy(), s));
    }
    let roche = [1.0; 4];
    let mut precedent: Option<(Vec<u32>, [u32; 2])> = None;
    for (c, l, v) in &anneaux {
        // Voûte : de la droite (θ = 0) à la gauche (θ = π), en passant par le haut.
        let arc: Vec<u32> = (0..=ARC)
            .map(|k| {
                let a = k as f32 / ARC as f32 * std::f32::consts::PI;
                let local = -*l * (w * ops::cos(a)) + Vec3::Y * (h * ops::sin(a));
                let q = *c + local;
                let ext = (-*l * (ops::cos(a) / w) + Vec3::Y * (ops::sin(a) / h)).normalize_or_zero();
                let relief = if g.genre.rocheux() {
                    bosses(q).max(-0.15)
                } else {
                    0.0
                };
                let q = q + ext * relief * (ops::sin(a) * 0.8 + 0.2);
                t.sommet(q, -ext, Vec2::new(a * (w + h) * 0.5, *v), roche)
            })
            .collect();
        let sol = [
            t.sommet(*c - *l * w, Vec3::Y, Vec2::new(0.0, *v), roche),
            t.sommet(*c + *l * w, Vec3::Y, Vec2::new(2.0 * w, *v), roche),
        ];
        if let Some((arc_p, sol_p)) = &precedent {
            for k in 0..ARC {
                t.quad(arc_p[k], arc_p[k + 1], arc[k + 1], arc[k]);
            }
            t.quad(sol_p[0], sol_p[1], sol[1], sol[0]);
        }
        precedent = Some((arc, sol));
    }
    // Fond : éventail depuis le milieu de la dernière section.
    if let (Some((arc, _)), Some((c, l, v))) = (&precedent, anneaux.last()) {
        let milieu = t.sommet(*c + Vec3::Y * h * 0.4, -l.cross(Vec3::Y), Vec2::new(w, *v), roche);
        for k in 0..ARC {
            t.idx.extend([milieu, arc[k], arc[k + 1]]);
        }
        let k = [
            t.sommet(*c - *l * w, Vec3::Y, Vec2::new(0.0, *v), roche),
            t.sommet(*c + *l * w, Vec3::Y, Vec2::new(2.0 * w, *v), roche),
        ];
        t.idx.extend([milieu, k[0], k[1]]);
    }
}

#[allow(clippy::too_many_arguments)]
fn reconstruire(
    mut commands: Commands,
    mut projet: ResMut<Projet>,
    mut affiche: ResMut<Affiche>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    surfaces: Option<Res<Surfaces>>,
    parties: Query<Entity, With<PartiePaysage>>,
) {
    let Some(surfaces) = surfaces else { return };
    let mer = projet.carte.manifeste.niveau_eau_m;
    let alt_max = projet.carte.manifeste.altitude_max_m;
    let d = projet.carte.derive();
    if affiche.mer == Some(mer)
        && affiche.alt_max == alt_max
        && affiche.rivieres == d.rivieres
        && affiche.grottes == d.grottes
    {
        return;
    }
    let mats = affiche
        .materiaux
        .get_or_insert_with(|| materiaux(&mut materials, &surfaces))
        .clone();
    for e in &parties {
        commands.entity(e).despawn();
    }
    let (mut eau, mut rideau, mut ecume, mut plan, mut roche, mut beton) = Default::default();
    for (_, p) in d.rivieres.values() {
        riviere(p, mer, &mut eau, &mut rideau, &mut ecume, &mut plan);
    }
    let (mut mur, mut route, mut rives) = Default::default();
    for g in d.grottes.values() {
        if g.genre == mcf_carte::paysage::GenreSouterrain::Tunnel {
            tunnel(g, &mut mur, &mut route, &mut rives);
            continue;
        }
        grotte(g, if g.genre.rocheux() { &mut roche } else { &mut beton });
    }
    let mut poser =
        |t: Tampon, mat: &Handle<StandardMaterial>, couche: usize, transform: Transform, ombre: bool| {
            let Some(m) = t.maillage() else { return };
            let mut e = commands.spawn((
                PartiePaysage,
                Mesh3d(meshes.add(m)),
                MeshMaterial3d(mat.clone()),
                transform,
                RenderLayers::layer(couche),
                super::calques::Calque::new(super::calques::Categorie::Rivieres, couche),
            ));
            if !ombre {
                e.insert(NotShadowCaster);
            }
        };
    poser(eau, &mats.eau, COUCHE_3D, Transform::IDENTITY, false);
    poser(rideau, &mats.rideau, COUCHE_3D, Transform::IDENTITY, false);
    poser(ecume, &mats.ecume, COUCHE_3D, Transform::IDENTITY, false);
    poser(roche, &mats.roche, COUCHE_3D, Transform::IDENTITY, true);
    poser(rives, &mats.peinture, COUCHE_3D, Transform::IDENTITY, false);
    poser(mur, &surfaces.beton, COUCHE_3D, Transform::IDENTITY, true);
    poser(route, &surfaces.asphalte, COUCHE_3D, Transform::IDENTITY, true);
    poser(beton, &mats.beton, COUCHE_3D, Transform::IDENTITY, true);
    // Plan : sous les routes (+30 m) et au-dessus du voile des quartiers (+20 m), écrasé comme le reste du Plan.
    poser(
        plan,
        &mats.plan,
        COUCHE_PLAN,
        Transform::from_translation(Vec3::Y * (alt_max as f32 + 26.0)).with_scale(Vec3::new(1.0, 0.001, 1.0)),
        false,
    );
    affiche.rivieres = d.rivieres.clone();
    affiche.grottes = d.grottes.clone();
    affiche.mer = Some(mer);
    affiche.alt_max = alt_max;
}

/// Noms des marqueurs (et des rivières, grottes) par-dessus les vues, à leur place projetée.
pub fn noms(
    mut contexts: bevy_egui::EguiContexts,
    mut projet: ResMut<Projet>,
    edition: Res<Edition>,
    zone: Res<ZoneVues>,
    cameras: Query<(&Vue, &Camera, &GlobalTransform)>,
    pack: Res<super::marqueurs::CatalogueMarqueurs>,
    calques: Res<super::calques::Calques>,
) -> Result {
    use super::calques::Categorie;
    use bevy_egui::egui;
    let ctx = contexts.ctx_mut()?;
    if projet.carte.paysage.marqueurs.is_empty() && projet.carte.paysage.grottes.is_empty() {
        return Ok(());
    }
    let peintre = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Background,
        egui::Id::new("noms_paysage"),
    ));
    let disposition: Disposition = edition.disposition;
    let selection = edition.selection.clone();
    let marqueurs: Vec<(Id, mcf_carte::paysage::Marqueur)> = projet
        .carte
        .paysage
        .marqueurs
        .iter()
        .map(|(i, m)| (*i, m.clone()))
        .collect();
    let grottes: Vec<(Id, String, P2)> = projet
        .carte
        .paysage
        .grottes
        .iter()
        .filter(|(_, g)| !g.nom.is_empty())
        .map(|(i, g)| (*i, g.nom.clone(), g.points[0]))
        .collect();
    let terrain = &projet.carte.derive().terrain;
    for (vue, cam, gt) in &cameras {
        if !cam.is_active {
            continue;
        }
        let Some(rect) = rect_de(*vue, zone.rect, disposition) else {
            continue;
        };
        let hauteur_nom = if *vue == Vue::Plan { 0.0 } else { 7.0 };
        let ecrire = |p: P2, icone: Option<&str>, texte: &str, couleur: [u8; 3], choisi: bool| {
            let y = terrain.hauteur(p) + hauteur_nom;
            let Ok(e) = cam.world_to_viewport(gt, Vec3::new(p[0] as f32, y as f32, p[1] as f32)) else {
                return;
            };
            if !rect.contains(e) {
                return;
            }
            let c = egui::Color32::from_rgb(couleur[0], couleur[1], couleur[2]);
            // Icône : pastille sombre cerclée de la couleur du genre, pictogramme dans sa couleur.
            let mut pos = egui::pos2(e.x, e.y - 10.0);
            if let Some(icone) = icone {
                let rayon = if choisi { 14.0 } else { 11.0 };
                let centre = egui::pos2(e.x, e.y - rayon - 4.0);
                peintre.circle(
                    centre,
                    rayon,
                    egui::Color32::from_rgba_unmultiplied(20, 22, 28, 225),
                    egui::Stroke::new(
                        if choisi { 3.0 } else { 2.0 },
                        if choisi {
                            egui::Color32::from_rgb(255, 210, 40)
                        } else {
                            c
                        },
                    ),
                );
                super::marqueurs::peindre(
                    &peintre,
                    &pack,
                    icone,
                    egui::Rect::from_center_size(centre, egui::vec2(rayon * 1.45, rayon * 1.45)),
                    couleur,
                );
                peintre.line_segment(
                    [egui::pos2(e.x, e.y - 4.0), egui::pos2(e.x, e.y)],
                    egui::Stroke::new(2.0, c),
                );
                pos = egui::pos2(e.x, centre.y - rayon - 2.0);
            }
            let police = egui::FontId::proportional(if choisi { 15.0 } else { 13.0 });
            // Contour sombre pour rester lisible sur le terrain comme sur le ciel.
            for (dx, dy) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
                peintre.text(
                    pos + egui::vec2(dx, dy),
                    egui::Align2::CENTER_BOTTOM,
                    texte,
                    police.clone(),
                    egui::Color32::from_black_alpha(200),
                );
            }
            peintre.text(pos, egui::Align2::CENTER_BOTTOM, texte, police, c);
        };
        // Calques : noms des marqueurs et des grottes seulement dans les vues où leur catégorie est visible.
        let (noms_marqueurs, noms_grottes) = (
            calques.visible(Categorie::Marqueurs, *vue),
            calques.visible(Categorie::Rivieres, *vue),
        );
        for (id, m) in marqueurs.iter().filter(|_| noms_marqueurs) {
            let choisi = selection == Selection::Marqueur(*id);
            ecrire(m.position, Some(m.icone.as_str()), &m.nom, m.couleur, choisi);
        }
        for (id, nom, p) in grottes.iter().filter(|_| noms_grottes) {
            ecrire(
                *p,
                None,
                nom,
                [205, 170, 125],
                selection == Selection::Grotte(*id),
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests_tunnel {
    use super::*;

    #[test]
    fn portails_ouverts_et_normales_orientees_sur_une_pente() {
        let g = GeoGrotte {
            genre: mcf_carte::paysage::GenreSouterrain::Tunnel,
            axe: vec![[0., 0.], [8., 0.], [16., 0.]],
            sols: vec![0., 0.5, 1.],
            demi_largeur: 5.,
            hauteur: 6.,
        };
        let (mut mur, mut route, mut rives) = Default::default();
        tunnel(&g, &mut mur, &mut route, &mut rives);
        for tampon in [&mur, &route, &rives] {
            for triangle in tampon.idx.as_chunks::<3>().0 {
                let [a, b, c] = triangle.map(|i| Vec3::from_array(tampon.pos[i as usize]));
                let n = Vec3::from_array(tampon.nor[triangle[0] as usize]);
                assert!((b - a).cross(c - a).dot(n) > 0., "face retournée {triangle:?}");
                if a.x == b.x && b.x == c.x {
                    let p = (a + b + c) / 3.;
                    let hauteur = p.y - p.x / 16.;
                    assert!(
                        (p.z / 5.) * (p.z / 5.) + (hauteur / 6.) * (hauteur / 6.) > 0.96,
                        "portail fermé à {p:?}"
                    );
                }
            }
        }
        for tampon in [mur, route, rives] {
            let mesh = tampon.maillage().expect("maillage");
            assert!(mesh.contains_attribute(Mesh::ATTRIBUTE_TANGENT));
        }
    }
}
