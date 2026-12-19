//! Construction de la scène à partir du document. Chaque élément visible existe en deux exemplaires aux **positions
//! identiques** : un pour la couche Plan (aplats, sans éclairage, couleurs du plan stylisé) et un pour la couche 3D
//! (éclairé, couleurs « réalistes »). Le contrat d'exactitude 2D = 3D tient donc par construction.
//!
//! La scène n'est reconstruite que pour les familles de données qui ont changé (révisions de `mcf_carte`).

use std::collections::HashMap;
use std::time::Instant;

use bevy::{
    asset::RenderAssetUsages,
    camera::visibility::{RenderLayers, VisibilityRange},
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};
use mcf_carte::{
    Revisions,
    fondations::Assise,
    relief::{self, Relief},
};
use mcf_geo::{Maillage, P2};
// Maillage du terrain : celui de `mcf_monde` (la 3D du terrain est dessinée par `mcf_monde::rendu`, le Plan ici).
#[cfg(any(test, feature = "mesures"))]
pub use mcf_monde::rendu::maillage_morceau_3d;
pub use mcf_monde::rendu::recentrer;
#[cfg(any(test, feature = "mesures"))]
use mcf_monde::rendu::teinte_terrain;
use mcf_monde::rendu::{self as monde_rendu, lin_f, tangente_sol};

use super::{COUCHE_3D, COUCHE_PLAN, Edition, Projet, textures::Surfaces};

#[cfg(any(test, feature = "mesures"))]
#[path = "../../../../bench/reference_maillage_terrain.rs"]
pub(super) mod reference_maillage_terrain;

/// Parties de la scène reconstruites indépendamment.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Partie {
    /// Terrain final.
    Terrain,
    /// Bâti.
    Bati,
    /// Teintes des quartiers (Plan seulement).
    Quartiers,
    /// Fond du Plan hors carte (refait avec le manifeste). Le plan d'eau de la 3D est l'océan de `mcf_meteo`.
    Fond,
}

/// Données d'affichage dérivées, conservées entre deux reconstructions.
#[derive(Resource, Default)]
pub struct Affiche {
    /// Révisions déjà affichées.
    vu: Option<Revisions>,
    /// Dernière reconstruction du terrain.
    dernier_terrain: Option<Instant>,
    /// Matériaux partagés.
    materiaux: Option<Materiaux>,
    /// Version du terrain final affichée (`mcf_carte::MajTerrain`).
    terrain_vu: Option<u64>,
    /// Bâtiments affichés par case.
    bati: HashMap<Case, Vec<mcf_carte::Batiment>>,
}

#[derive(Clone)]
struct Materiaux {
    plan: Handle<StandardMaterial>,
    voile_plan: Handle<StandardMaterial>,
}

pub struct ScenePlugin;

impl Plugin for ScenePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Affiche>()
            .add_systems(Update, reconstruire.in_set(crate::moteur::CARTE));
    }
}

/// Tampon de maillage à couleurs par sommet.
#[derive(Default)]
struct Tampon {
    pos: Vec<[f32; 3]>,
    nor: Vec<[f32; 3]>,
    col: Vec<[f32; 4]>,
    /// Coordonnées de texture en mètres (voir `textures`).
    uv: Vec<[f32; 2]>,
    /// Tangentes (cartes de normales) ; `w` = sens de la bitangente.
    tan: Vec<[f32; 4]>,
    idx: Vec<u32>,
}

/// Côté des morceaux du bâti (m).
const MORCEAU_BATI_M: f64 = 512.0;
/// Distance au-delà de laquelle la 3D ne dessine plus le bâti en blocs (m) : la même que le jeu.
pub const PORTEE_BATI_M: f32 = monde_rendu::bati::PORTEE_BLOC_M;

/// Couleur sRGB 8 bits → couleur linéaire de sommet.
fn lin(c: [u8; 3], a: f32) -> [f32; 4] {
    let l = Color::srgb_u8(c[0], c[1], c[2]).to_linear();
    [l.red, l.green, l.blue, a]
}

impl Tampon {
    fn ajouter(&mut self, m: &Maillage, couleur: [f32; 4]) {
        let base = self.pos.len() as u32;
        self.pos.extend(m.positions.iter().map(|p| p.map(|c| c as f32)));
        if m.normales.len() == m.positions.len() {
            self.nor.extend(m.normales.iter().map(|n| n.map(|c| c as f32)));
        } else {
            self.nor
                .extend(std::iter::repeat_n([0.0, 1.0, 0.0], m.positions.len()));
        }
        // Plaquage vu du dessus : routes, toits, carrefours sont (presque) horizontaux.
        self.uv
            .extend(m.positions.iter().map(|p| [p[0] as f32, p[2] as f32]));
        let debut = self.nor.len() - m.positions.len();
        let tangentes: Vec<_> = self.nor[debut..]
            .iter()
            .map(|n| tangente_sol(Vec3::from_array(*n)))
            .collect();
        self.tan.extend(tangentes);
        self.col.extend(std::iter::repeat_n(couleur, m.positions.len()));
        self.idx.extend(m.indices.iter().map(|i| i + base));
    }

    /// Jupe, talus (entaillé), escaliers ou rampes d'une fondation (`mcf_monde::fondations::Jupe`) : triangles
    /// quelconques, une tangente par sommet tirée des coordonnées de texture (même règle que le jeu). Avant :
    /// une tangente par groupe de 4 sommets ; les escaliers, rampes et talus entaillés n'en ont pas un multiple,
    /// Bevy tronquait le maillage et tout le béton de la case disparaissait.
    fn jupe(&mut self, j: &mcf_monde::fondations::Jupe) {
        let base = self.pos.len() as u32;
        self.tan.extend(monde_rendu::tangentes_par_uv(
            &j.positions,
            &j.normales,
            &j.uv,
            &j.indices,
        ));
        self.pos.extend_from_slice(&j.positions);
        self.nor.extend_from_slice(&j.normales);
        self.uv.extend_from_slice(&j.uv);
        self.col.extend(std::iter::repeat_n([1.0; 4], j.positions.len()));
        self.idx.extend(j.indices.iter().map(|i| i + base));
    }

    /// Triangle orienté pour que sa face avant regarde vers `n`, coordonnées de texture `uv` (m) et tangente `tan`.
    fn triangle(&mut self, p: [Vec3; 3], uv: [Vec2; 3], n: Vec3, tan: [f32; 4], couleur: [f32; 4]) {
        let base = self.pos.len() as u32;
        let direct = (p[1] - p[0]).cross(p[2] - p[0]).dot(n) >= 0.0;
        for (q, t) in p.into_iter().zip(uv) {
            self.pos.push(q.to_array());
            self.nor.push(n.to_array());
            self.uv.push(t.to_array());
            self.tan.push(tan);
            self.col.push(couleur);
        }
        if direct {
            self.idx.extend([base, base + 1, base + 2]);
        } else {
            self.idx.extend([base, base + 2, base + 1]);
        }
    }

    fn vide(&self) -> bool {
        self.idx.is_empty()
    }

    fn maillage(self) -> Mesh {
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.pos)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.nor)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.col)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uv)
            .with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, self.tan)
            .with_inserted_indices(Indices::U32(self.idx))
    }
}

fn materiaux(materials: &mut Assets<StandardMaterial>) -> Materiaux {
    Materiaux {
        plan: materials.add(StandardMaterial {
            base_color: Color::WHITE,
            unlit: true,
            ..default()
        }),
        voile_plan: materials.add(StandardMaterial {
            base_color: Color::WHITE,
            unlit: true,
            alpha_mode: AlphaMode::Blend,
            ..default()
        }),
    }
}

/// Case du découpage du bâti (`MORCEAU_BATI_M`), pour ne refaire que ce qui a changé.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Case(i64, i64);

/// Morceau de terrain grossier : premier échantillon `(x0, z0)` (même découpage que les tuiles fines).
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Morceau(usize, usize);

fn case_de(p: P2) -> Case {
    Case(
        (p[0] / MORCEAU_BATI_M).floor() as i64,
        (p[1] / MORCEAU_BATI_M).floor() as i64,
    )
}

/// Rectangle `(min, max)` d'une case.
fn rect_case(c: Case) -> [P2; 2] {
    let (x, z) = (c.0 as f64 * MORCEAU_BATI_M, c.1 as f64 * MORCEAU_BATI_M);
    [[x, z], [x + MORCEAU_BATI_M, z + MORCEAU_BATI_M]]
}

fn se_touchent(a: &[P2; 2], b: &[P2; 2]) -> bool {
    a[0][0] <= b[1][0] && b[0][0] <= a[1][0] && a[0][1] <= b[1][1] && b[0][1] <= a[1][1]
}

/// Ce qu'il faut refaire : tout, ou seulement ce qui touche ces rectangles.
enum ARefaire {
    Tout,
    Zones(Vec<[P2; 2]>),
}

impl ARefaire {
    fn touche(&self, r: &[P2; 2]) -> bool {
        match self {
            Self::Tout => true,
            Self::Zones(z) => z.iter().any(|z| se_touchent(z, r)),
        }
    }

    fn rien(&self) -> bool {
        matches!(self, Self::Zones(z) if z.is_empty())
    }
}

#[allow(clippy::too_many_arguments)]
fn reconstruire(
    mut commands: Commands,
    mut projet: ResMut<Projet>,
    mut affiche: ResMut<Affiche>,
    mut edition: ResMut<Edition>,
    boutons: Res<ButtonInput<MouseButton>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    surfaces: Res<Surfaces>,
    catalogue: Res<super::modeles::Catalogue>,
    parties: Query<(Entity, &Partie, Option<&Case>, Option<&Morceau>)>,
    mut couloirs_vus: Local<Option<(u64, u64, u64)>>,
) {
    let r = projet.carte.revisions;
    if affiche.vu == Some(r) {
        return;
    }
    let mats = affiche
        .materiaux
        .get_or_insert_with(|| materiaux(&mut materials))
        .clone();
    let avant = affiche.vu;
    let change = |f: fn(&Revisions) -> u64| avant.is_none_or(|a| f(&a) != f(&r));
    let geometrie = change(|x| x.reseau) || change(|x| x.manifeste);
    let terrain = geometrie || change(|x| x.relief);
    // Pendant un coup de pinceau sur une grande zone, le terrain est reconstruit au plus 12 fois par seconde.
    if terrain
        && !geometrie
        && boutons.pressed(MouseButton::Left)
        && affiche
            .dernier_terrain
            .is_some_and(|t| t.elapsed().as_millis() < 80)
    {
        return;
    }
    // Couloirs des rampes côté amont (F4 b) : recalculés quand le bâti, le relief source ou le manifeste change,
    // après la pause du pinceau, avant les dérivés de cette image (terrain creusé et rampes dessinées ensemble).
    let cle = (r.batiments, r.relief, r.manifeste);
    if *couloirs_vus != Some(cle) {
        super::fondations::fixer_couloirs(&mut projet.carte, &catalogue);
        *couloirs_vus = Some(cle);
    }
    let debut = Instant::now();
    let eau = projet.carte.manifeste.niveau_eau_m;
    let (coin, fin) = projet.carte.manifeste.bornes();
    let alt_max = projet.carte.manifeste.altitude_max_m as f32;
    let projet_alt_min = projet.carte.manifeste.altitude_min_m as f32;
    let manifeste_change = change(|x| x.manifeste);
    let quartiers = (geometrie || change(|x| x.quartiers)).then(|| projet.carte.quartiers.clone());
    // Terrain et bâti : seulement autour de ce que la carte a recalculé (blocs de terrain), sauf première
    // construction ou changement du manifeste.
    projet.carte.derive();
    let refaits = projet.carte.rectangles_terrain(affiche.terrain_vu);
    let d = projet.carte.derive();
    let sol = if !terrain {
        ARefaire::Zones(Vec::new())
    } else if manifeste_change {
        ARefaire::Tout
    } else {
        // Les normales du terrain lisent les échantillons voisins : marge d'un échantillon et demi.
        let m = d.terrain.resolution * 1.5;
        match refaits {
            Some(z) => ARefaire::Zones(
                z.into_iter()
                    .map(|[a, b]| [[a[0] - m, a[1] - m], [b[0] + m, b[1] + m]])
                    .collect(),
            ),
            None => ARefaire::Tout,
        }
    };
    // Bâti : cases dont le terrain ou les bâtiments ont changé (la liste affichée de chaque case est gardée).
    let mut cases_bati: HashMap<Case, Vec<mcf_carte::Batiment>> = HashMap::new();
    // Assise de chaque bâtiment de `cases_bati` (même ordre) : fondation posée au `y0` du relief source (F2 c).
    let mut assises_bati: HashMap<Case, Vec<Option<Assise>>> = HashMap::new();
    // Identifiant de chaque bâtiment de `cases_bati` (même ordre) : portes posées des escaliers (F3 b).
    let mut ids_bati: HashMap<Case, Vec<mcf_carte::Id>> = HashMap::new();
    let bati_change = change(|x| x.batiments);
    if bati_change || !sol.rien() {
        for (id, b) in &projet.carte.batiments {
            let c = case_de(b.centre());
            cases_bati.entry(c).or_default().push(b.clone());
            ids_bati.entry(c).or_default().push(*id);
            assises_bati
                .entry(c)
                .or_default()
                .push(Assise::de(b, &projet.carte.relief));
        }
    }
    let mut bati_a_refaire: std::collections::HashSet<Case> = std::collections::HashSet::new();
    if bati_change || !sol.rien() {
        let connues: std::collections::HashSet<Case> =
            cases_bati.keys().chain(affiche.bati.keys()).copied().collect();
        for c in connues {
            let nouveau = cases_bati.get(&c);
            let differe = bati_change && nouveau != affiche.bati.get(&c);
            if differe || sol.touche(&rect_case(c)) {
                bati_a_refaire.insert(c);
            }
        }
    }
    let d = projet.carte.derive();
    for (e, p, case, morceau) in &parties {
        let refaire = match p {
            Partie::Terrain => match (morceau, &sol) {
                (_, ARefaire::Tout) => true,
                (Some(m), z) => z.touche(&rect_morceau(&d.terrain, *m)),
                // Courbes de niveau sans morceau (n'arrive pas) : refaites avec le terrain.
                (None, z) => !z.rien(),
            },
            Partie::Fond => manifeste_change,
            Partie::Bati => case.is_none_or(|c| bati_a_refaire.contains(c)) && !bati_a_refaire.is_empty(),
            Partie::Quartiers => geometrie || change(|x| x.quartiers),
        };
        if refaire {
            commands.entity(e).despawn();
        }
    }
    let mut ajouter = |commands: &mut Commands,
                       partie: Partie,
                       mesh: Mesh,
                       mat: Handle<StandardMaterial>,
                       couche: usize|
     -> Entity {
        // Plan : le bâti passe au-dessus des calques de référence (altitude max + 10 à + 18 m) et du voile
        // des quartiers (+ 20 m), sinon un calque opaque les cache. En vue verticale l'altitude ne sert qu'à l'ordre
        // d'affichage : le relief est écrasé (× 0,001, quelques mètres) et posé au-dessus.
        let transform = match (couche, partie) {
            (COUCHE_PLAN, Partie::Bati) => plan_au_dessus(alt_max + 34.0),
            _ => Transform::IDENTITY,
        };
        let mut e = commands.spawn((
            partie,
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(mat),
            transform,
            RenderLayers::layer(couche),
        ));
        // Calques : le bâti et le voile des quartiers suivent l'œil de leur catégorie (terrain et fond : toujours).
        let categorie = match partie {
            Partie::Bati => Some(super::calques::Categorie::Bati),
            Partie::Quartiers => Some(super::calques::Categorie::Quartiers),
            Partie::Terrain | Partie::Fond => None,
        };
        if let Some(c) = categorie {
            e.insert(super::calques::Calque::new(c, couche));
        }
        e.id()
    };

    if !sol.rien() {
        // Courbes de niveau du Plan : un maillage de lignes par morceau, construit avec lui (elles étaient
        // redessinées une à une à chaque image, des centaines de milliers de segments sur une grande carte).
        let pas_courbes = d.terrain.nx.max(d.terrain.nz).div_ceil(400).max(1);
        // La 3D du terrain est dessinée par `mcf_monde::rendu` (module `terrain_fin`) ; ici, le Plan seul.
        for decoupe in monde_rendu::morceaux_terrain(&d.terrain) {
            let (m, xs, zs) = (Morceau(decoupe.x0, decoupe.z0), decoupe.xs, decoupe.zs);
            if !sol.touche(&rect_morceau(&d.terrain, m)) {
                continue;
            }
            let mut plan = monde_rendu::maillage_plan(&d.terrain, &xs, &zs, |h, n| {
                lin_f(relief::couleur_plan(h, n, eau))
            });
            // Le Plan est régénéré depuis le relief à chaque modification.
            // La sélection et les outils lisent le relief, jamais ce tampon après extraction.
            plan.asset_usage = RenderAssetUsages::RENDER_WORLD;
            let e = ajouter(
                &mut commands,
                Partie::Terrain,
                plan,
                mats.plan.clone(),
                COUCHE_PLAN,
            );
            commands
                .entity(e)
                .insert((m, super::sol_peint::EmpriseTerrain(m.0, m.1)));
            let zone = relief::Zone {
                x0: m.0,
                z0: m.1,
                x1: *xs.last().unwrap_or(&m.0),
                z1: *zs.last().unwrap_or(&m.1),
            };
            let (mut positions, mut couleurs) = (Vec::new(), Vec::new());
            for (a, b, h) in relief::courbes_de_niveau_zone(&d.terrain, 5.0, pas_courbes, zone) {
                let y = h as f32 + 0.3;
                let alpha = if (h / 25.0).fract().abs() < 1e-6 {
                    0.6
                } else {
                    0.28
                };
                let c = Color::srgba(0.45, 0.32, 0.2, alpha).to_linear().to_f32_array();
                positions.push([a[0] as f32, y, a[1] as f32]);
                positions.push([b[0] as f32, y, b[1] as f32]);
                couleurs.extend([c, c]);
            }
            if !positions.is_empty() {
                let mut lignes = Mesh::new(PrimitiveTopology::LineList, RenderAssetUsages::RENDER_WORLD);
                lignes.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
                lignes.insert_attribute(Mesh::ATTRIBUTE_COLOR, couleurs);
                let e = ajouter(
                    &mut commands,
                    Partie::Terrain,
                    lignes,
                    mats.voile_plan.clone(),
                    COUCHE_PLAN,
                );
                commands.entity(e).insert(m);
            }
        }
        affiche.dernier_terrain = Some(Instant::now());
    }

    if manifeste_change {
        // Fond du Plan (hors carte) : un aplat sous tout, pour que le Plan n'ait jamais à effacer l'image (mini-carte,
        // vue partagée).
        let (w, h) = ((fin[0] - coin[0]) as f32, (fin[1] - coin[1]) as f32);
        let c = Vec3::new(
            ((coin[0] + fin[0]) * 0.5) as f32,
            projet_alt_min - 20.0,
            ((coin[1] + fin[1]) * 0.5) as f32,
        );
        let fond = materials.add(StandardMaterial {
            base_color: Color::srgb(0.86, 0.87, 0.84),
            unlit: true,
            ..default()
        });
        ajouter(
            &mut commands,
            Partie::Fond,
            Plane3d::default()
                .mesh()
                .size(w * 30.0, h * 30.0)
                .build()
                .translated_by(c),
            fond,
            COUCHE_PLAN,
        );
    }
    // Plan d'eau de la 3D : l'océan de `mcf_meteo` (module `meteo`), qui suit `niveau_eau_m`.

    if !bati_a_refaire.is_empty() {
        // Bâti découpé en cases de `MORCEAU_BATI_M` : le moteur écarte celles hors du champ, la 3D ne dessine pas
        // celles au-delà de `PORTEE_BATI_M`, et seules les cases touchées sont refaites.
        // Bâtiment modélisé : de près le modèle (`modeles`), de loin son bloc (niveau de détail, fondu entre les deux).
        let portee = VisibilityRange {
            start_margin: 0.0..0.0,
            end_margin: (PORTEE_BATI_M - 400.0)..PORTEE_BATI_M,
            use_aabb: true,
        };
        let portee_lod = VisibilityRange {
            start_margin: (super::modeles::PORTEE_MODELE_M - 200.0)..super::modeles::PORTEE_MODELE_M,
            ..portee.clone()
        };
        for case in &bati_a_refaire {
            let Some(liste) = cases_bati.get(case) else {
                continue;
            };
            let mut lots: [(Tampon, Tampon, Tampon); 2] = Default::default();
            let mut jupes = Tampon::default();
            let assises = assises_bati.get(case);
            let ids = ids_bati.get(case);
            for (k, b) in liste.iter().enumerate() {
                let assise = assises.and_then(|a| a.get(k)).and_then(Option::as_ref);
                let modele = catalogue.modele_affiche(b);
                let (plan, toits, murs) = &mut lots[usize::from(modele)];
                bloc(plan, toits, murs, b, assise, &d.terrain, true);
                // Escaliers aux portes (F3 b) et rampes (F4) : même géométrie que le jeu et que la promenade (collisions).
                let (e, r) = match ids.and_then(|v| v.get(k)) {
                    Some(id) => {
                        // Rampes aux portes de garage (F4) : montantes et amont creusées (F4 b), comme le jeu.
                        let couloirs = d.couloirs.get(id).map_or(&[][..], Vec::as_slice);
                        (
                            super::fondations::escaliers(*id, b, assise, &d.terrain, &catalogue),
                            super::fondations::rampes(*id, b, assise, &d.terrain, couloirs, &catalogue),
                        )
                    }
                    None => (None, None),
                };
                // Bâtiment modélisé avec fondation : jupe ou talus du terrain final à la dalle (géométrie du jeu),
                // talus entaillé sous les escaliers et les rampes (F5 b).
                if modele && let Some(a) = assise {
                    let entailles = mcf_monde::fondations::passages(e.as_ref(), r.as_ref());
                    if let Some(j) = mcf_monde::fondations::socle(
                        &a.empreinte,
                        a.y0,
                        b.fondation.as_ref(),
                        |p| d.terrain.hauteur(p),
                        &entailles,
                    ) {
                        jupes.jupe(&j);
                    }
                }
                for maillage in e.iter().map(|e| &e.maillage).chain(r.iter().map(|r| &r.maillage)) {
                    jupes.jupe(maillage);
                }
            }
            if !jupes.vide() {
                let (mesh, transform) = recentrer(jupes.maillage());
                let e = ajouter(
                    &mut commands,
                    Partie::Bati,
                    mesh,
                    surfaces.beton.clone(),
                    COUCHE_3D,
                );
                let portee = VisibilityRange {
                    start_margin: 0.0..0.0,
                    end_margin: (super::modeles::PORTEE_MODELE_M - 200.0)..super::modeles::PORTEE_MODELE_M,
                    use_aabb: true,
                };
                commands.entity(e).insert((*case, transform, portee));
            }
            for (modele, (plan, toits, murs)) in lots.into_iter().enumerate() {
                if !plan.vide() {
                    let e = ajouter(
                        &mut commands,
                        Partie::Bati,
                        plan.maillage(),
                        mats.plan.clone(),
                        COUCHE_PLAN,
                    );
                    commands.entity(e).insert(*case);
                }
                for (lot, mat) in [(toits, &surfaces.toit), (murs, &surfaces.facade)] {
                    if !lot.vide() {
                        let (mesh, transform) = recentrer(lot.maillage());
                        let e = ajouter(&mut commands, Partie::Bati, mesh, mat.clone(), COUCHE_3D);
                        let portee = if modele == 1 {
                            portee_lod.clone()
                        } else {
                            portee.clone()
                        };
                        commands.entity(e).insert((*case, transform, portee));
                    }
                }
            }
        }
        for c in &bati_a_refaire {
            match cases_bati.remove(c) {
                Some(l) => {
                    affiche.bati.insert(*c, l);
                }
                None => {
                    affiche.bati.remove(c);
                }
            }
        }
    }

    if let Some(quartiers) = quartiers {
        let mut voile = Tampon::default();
        // Au-dessus de tout relief : en vue verticale, l'altitude ne déplace rien.
        let y = f64::from(alt_max) + 20.0;
        for a in quartiers.affectations.values() {
            if let Some(i) = mcf_carte::ilots::ilot_en(&d.ilots, a.repere) {
                let poly = i.interieur.as_ref().unwrap_or(&i.contour);
                voile.ajouter(
                    &mcf_geo::maillage_polygone(poly, |_| y),
                    lin(a.famille.couleur_plan(), 0.3),
                );
            }
        }
        for z in quartiers.zones.values() {
            voile.ajouter(
                &mcf_geo::maillage_polygone(&z.polygone, |_| y),
                lin(z.famille.couleur_plan(), 0.3),
            );
        }
        if !voile.vide() {
            ajouter(
                &mut commands,
                Partie::Quartiers,
                voile.maillage(),
                mats.voile_plan.clone(),
                COUCHE_PLAN,
            );
        }
    }

    let version_terrain = projet.carte.version_terrain();
    if geometrie || change(|x| x.batiments) {
        edition.conflits = projet.carte.conflits();
    }
    affiche.terrain_vu = Some(version_terrain);
    affiche.vu = Some(r);
    edition.duree_scene_ms = debut.elapsed().as_secs_f64() * 1000.0;
}

/// Rectangle `(min, max)` (m) d'un morceau de terrain (Plan).
fn rect_morceau(t: &Relief, m: Morceau) -> [P2; 2] {
    monde_rendu::rect_morceau(t, m.0, m.1)
}

/// Maillages (Plan, 3D) d'un morceau de terrain en une passe (mesures et tests d'équivalence).
#[cfg(any(test, feature = "mesures"))]
pub fn maillage_morceau(
    t: &Relief,
    xs: &[usize],
    zs: &[usize],
    eau: Option<f64>,
    grottes: &[&mcf_carte::paysage::GeoGrotte],
) -> (Mesh, Mesh) {
    monde_rendu::maillage_morceau(t, xs, zs, eau, grottes, |h, n| {
        lin_f(relief::couleur_plan(h, n, eau))
    })
}

/// Écrase un maillage du Plan à quelques mètres d'épaisseur et le pose à `y` (l'ordre relatif est gardé).
fn plan_au_dessus(y: f32) -> Transform {
    Transform::from_translation(Vec3::Y * y).with_scale(Vec3::new(1.0, 0.001, 1.0))
}

/// Un bloc : toit à plat + murs, posé sur le terrain (pieds enterrés jusqu'au point le plus bas). Géométrie partagée
/// avec le jeu : `mcf_monde::rendu::bati::geometrie_bloc`.
fn bloc(
    plan: &mut Tampon,
    toits: &mut Tampon,
    murs: &mut Tampon,
    b: &mcf_carte::Batiment,
    assise: Option<&Assise>,
    terrain: &Relief,
    en_3d: bool,
) {
    let Some(g) = monde_rendu::bati::geometrie_bloc_assise(b, assise, terrain) else {
        return;
    };
    plan.ajouter(&g.toit, lin([150, 140, 132], 1.0));
    if !en_3d {
        return;
    }
    toits.ajouter(&g.toit, lin([200, 198, 194], 1.0));
    let teinte = monde_rendu::bati::teinte_facade(b.famille);
    for mur in &g.murs {
        for k in [[0, 1, 2], [0, 2, 3]] {
            // Murs : 3D seulement (vus de dessus, ils n'ont pas d'épaisseur).
            murs.triangle(
                k.map(|i| mur.coins[i]),
                k.map(|i| mur.uv[i]),
                mur.normale,
                mur.tangente,
                teinte,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Chemin réel de la vue 3D (défaut vu à l'écran le 2026-12-13 : aucune jupe, aucun talus, aucun escalier) :
    /// `Tampon::jupe` reçoit un talus entaillé sous un escalier, puis le maillage de l'escalier lui-même. Le
    /// maillage du lot garde autant de tangentes, couleurs et UV que de sommets : Bevy ne le tronque plus.
    #[test]
    fn lot_des_fondations_complet_talus_entaille_et_escalier() {
        let r = vec![[0.0, 0.0], [20.0, 0.0], [20.0, 12.0], [0.0, 12.0]];
        let passage = mcf_monde::fondations::Passage {
            depart: [20.0, 6.0],
            n: [1.0, 0.0],
            t: [0.0, 1.0],
            demi_largeur: 0.7,
            dessus: vec![[0.0, 1.2, 97.7, 97.7], [1.2, 3.0, 97.4, 96.5]],
        };
        let socle = mcf_monde::fondations::socle(
            &r,
            98.5,
            Some(&mcf_carte::batiments::Fondation {
                genre: mcf_carte::batiments::GenreFondation::Talus,
                pente_deg: None,
                escaliers: true,
                rampes: true,
            }),
            |_| 96.5,
            std::slice::from_ref(&passage),
        )
        .expect("talus");
        let triangle = mcf_monde::fondations::Jupe {
            positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            normales: vec![[0.0, 0.0, 1.0]; 3],
            uv: vec![[0.0, 0.0], [1.0, 0.0], [0.0, -1.0]],
            indices: vec![0, 1, 2],
            coupee: false,
            dessus_incomplet: false,
        };
        let mut jupes = Tampon::default();
        jupes.jupe(&socle);
        jupes.jupe(&triangle);
        let n = socle.positions.len() + 3;
        assert_ne!(n % 4, 0);
        let m = jupes.maillage();
        for a in [
            Mesh::ATTRIBUTE_POSITION,
            Mesh::ATTRIBUTE_NORMAL,
            Mesh::ATTRIBUTE_COLOR,
            Mesh::ATTRIBUTE_UV_0,
            Mesh::ATTRIBUTE_TANGENT,
        ] {
            assert_eq!(m.attribute(a).map_or(0, |v| v.len()), n, "{}", a.name);
        }
        let Some(Indices::U32(idx)) = m.indices() else {
            panic!("indices");
        };
        assert!(idx.iter().all(|&i| (i as usize) < n));
    }

    #[test]
    fn terrain_optimise_identique_a_la_reference_avec_eau_bords_et_grotte() {
        let t = Relief {
            nx: 7,
            nz: 6,
            resolution: 4.0,
            origine: [1000.0, -1000.0],
            h: (0..42)
                .map(|i| (i % 7) as f32 * 0.4 + (i / 7) as f32 * 0.2)
                .collect(),
        };
        let grotte = mcf_carte::paysage::GeoGrotte {
            axe: vec![[1000.0, -992.0], [1024.0, -992.0]],
            sols: vec![0.0, 0.0],
            demi_largeur: 3.0,
            hauteur: 10.0,
            ..default()
        };
        for (xs, zs) in [
            (vec![0, 1, 2, 3, 4, 5, 6], vec![0, 1, 2, 3, 4, 5]),
            (vec![0, 2, 6], vec![0, 3, 5]),
        ] {
            for eau in [None, Some(1.0)] {
                for grottes in [vec![], vec![&grotte]] {
                    let reference = reference_maillage_terrain::maillage_morceau(&t, &xs, &zs, eau, &grottes);
                    let double = maillage_morceau(&t, &xs, &zs, eau, &grottes);
                    let seul = maillage_morceau_3d(&t, &xs, &zs, eau, &grottes);
                    let plan = monde_rendu::maillage_plan(&t, &xs, &zs, |h, n| {
                        lin_f(relief::couleur_plan(h, n, eau))
                    });
                    assert!(reference.0 == double.0, "Plan différent");
                    assert!(reference.1 == double.1, "3D double différente");
                    assert!(reference.1 == seul, "3D seule différente");
                    assert!(reference.0 == plan, "Plan seul différent");
                    if !grottes.is_empty() {
                        assert!(
                            seul.indices().expect("triangles").len()
                                < reference.0.indices().expect("Plan").len(),
                            "le percement est conservé"
                        );
                    }
                }
            }
        }
    }
}
