//! Construction automatique d'un navire depuis son modèle glTF ([`NavireAuto`]) : carène depuis le maillage de la
//! coque, voiles reconnues à leur nom (type, centre, surface, axe mesurés sur leur maillage), vergues associées,
//! masse déduite d'un tirant d'eau raisonnable. Le modèle reçoit aussi la météo (mouillé, neige, givre).

use bevy::math::Affine3A;
use bevy::prelude::*;
use mcf_meteo::MateriauMeteo;

use crate::carene::Carene;
use crate::physique::{EtatNavigation, Mouvement, Navire, RHO_EAU};
use crate::rendu::{Sillage, VoileRendu};
use crate::voile::{TypeVoile, Voile};

/// Pose sur la racine d'un modèle de navire (`WorldAssetRoot`) : il devient un [`Navire`] dès que son modèle est
/// chargé. Le modèle suit la convention du moteur : avant vers +X, Y en haut, origine sous la quille ou à la
/// flottaison.
#[derive(Component, Debug, Clone)]
#[require(mcf_meteo::ObjetMeteo, Transform, Visibility)]
pub struct NavireAuto {
    /// Masse (kg). `None` : celle qui enfonce la coque de 35 % de sa hauteur.
    pub masse_kg: Option<f32>,
    /// Nom (ou début de nom) du nœud de la coque.
    pub nom_coque: String,
    /// Mots qui désignent une voile dans le nom d'un nœud (minuscules).
    pub mots_voiles: Vec<String>,
    /// Mots qui désignent une vergue (elle tourne avec la voile carrée la plus proche en dessous).
    pub mots_vergues: Vec<String>,
    /// Mots qui désignent un mât (début d'un mot du nom) : axe de rotation des voiles auriques.
    pub mots_mats: Vec<String>,
    /// Mots qui désignent une bôme ou une corne : elles tournent avec la voile aurique de même nom.
    pub mots_espars: Vec<String>,
    /// Pas de la carène (m) : 0,5 m pour un voilier de 15 m.
    pub pas_carene_m: f32,
    /// Mots qui désignent un pavillon ou une flamme (début du premier mot du nom) : il flotte au vent apparent
    /// (voir [`crate::pavillon`]). Vide : pas d'animation (le jeu fournit son propre indicateur de vent).
    pub mots_pavillons: Vec<String>,
    /// Indicateur de vent ajouté au navire (voir [`crate::pavillon`]).
    pub indicateur_vent: crate::pavillon::IndicateurVent,
    /// Mots qui désignent le pont (début du premier mot du nom) : l'eau embarquée y court (voir
    /// [`crate::eau_pont`]). Vide : pas d'eau sur le pont.
    pub mots_pont: Vec<String>,
    /// Surfaces de marche (ponts, château arrière et escaliers), dans le repère du navire.
    pub mots_passages: Vec<String>,
}

impl Default for NavireAuto {
    fn default() -> Self {
        Self {
            masse_kg: None,
            nom_coque: "Coque".into(),
            mots_voiles: [
                "voile",
                "hunier",
                "foc",
                "misaine",
                "perroquet",
                "brigantine",
                "trinquette",
                "artimon",
                "fleche",
                "flèche",
                "sail",
                "jib",
            ]
            .map(String::from)
            .to_vec(),
            mots_vergues: ["vergue", "yard"].map(String::from).to_vec(),
            mots_mats: ["mat", "mât", "mast"].map(String::from).to_vec(),
            mots_espars: ["bome", "bôme", "corne", "boom", "gaff"]
                .map(String::from)
                .to_vec(),
            pas_carene_m: 0.5,
            mots_pavillons: ["pavillon", "drapeau", "flamme", "flag", "pennant"]
                .map(String::from)
                .to_vec(),
            indicateur_vent: crate::pavillon::IndicateurVent::default(),
            mots_pont: ["pont", "deck"].map(String::from).to_vec(),
            mots_passages: [
                "pont",
                "deck",
                "escalier",
                "stair",
                "chateau",
                "château",
                "gaillard",
                "dunette",
                "cabine_arriere",
            ]
            .map(String::from)
            .to_vec(),
        }
    }
}

/// Un maillage du modèle, dans le repère de la racine.
struct Piece {
    entite: Entity,
    sommets: Vec<Vec3>,
    triangles: Vec<[Vec3; 3]>,
    /// Sommets dans le repère du maillage (pour le shader des voiles).
    locaux: Vec<Vec3>,
}

fn piece(entite: Entity, mesh: &Mesh, rel: Affine3A) -> Option<Piece> {
    let locaux: Vec<Vec3> = mesh
        .attribute(Mesh::ATTRIBUTE_POSITION)?
        .as_float3()?
        .iter()
        .map(|p| Vec3::from_array(*p))
        .collect();
    let sommets: Vec<Vec3> = locaux.iter().map(|p| rel.transform_point3(*p)).collect();
    let indices: Vec<usize> = match mesh.indices() {
        Some(i) => i.iter().collect(),
        None => (0..sommets.len()).collect(),
    };
    let triangles = indices
        .as_chunks::<3>()
        .0
        .iter()
        .filter_map(|t| Some([*sommets.get(t[0])?, *sommets.get(t[1])?, *sommets.get(t[2])?]))
        .collect();
    Some(Piece {
        entite,
        sommets,
        triangles,
        locaux,
    })
}

fn englobant(points: impl Iterator<Item = Vec3>) -> (Vec3, Vec3) {
    points.fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(a, b), p| {
        (a.min(p), b.max(p))
    })
}

/// Voile d'après ses morceaux de maillage : axe le plus mince = normale (X : voile carrée, Z : longitudinale),
/// surface = aire projetée sur son plan (divisée par deux si le maillage a les deux faces).
fn voile_de(nom: &str, pieces: &[&Piece]) -> Option<Voile> {
    let (min, max) = englobant(pieces.iter().flat_map(|p| p.sommets.iter().copied()));
    let e = max - min;
    if !e.is_finite() || e.max_element() <= 0.0 {
        return None;
    }
    let type_voile = if e.x <= e.z {
        TypeVoile::Carree
    } else {
        TypeVoile::Longitudinale
    };
    let axe = match type_voile {
        TypeVoile::Carree => Vec3::X,
        TypeVoile::Longitudinale => Vec3::Z,
    };
    let (mut absolue, mut signee, mut centre) = (0.0f32, 0.0f32, Vec3::ZERO);
    for t in pieces.iter().flat_map(|p| p.triangles.iter()) {
        let a = 0.5 * (t[1] - t[0]).cross(t[2] - t[0]).dot(axe);
        absolue += a.abs();
        signee += a;
        centre += (t[0] + t[1] + t[2]) / 3.0 * a.abs();
    }
    if absolue <= 1e-4 {
        return None;
    }
    let centre = centre / absolue;
    // Deux faces (ou voile épaissie) : les aires signées s'annulent.
    let surface = if signee.abs() < 0.3 * absolue {
        absolue * 0.5
    } else {
        absolue
    };
    Some(Voile {
        nom: nom.to_owned(),
        type_voile,
        centre,
        pivot: Vec3::new(centre.x, centre.y, 0.0),
        surface_m2: surface,
        reglage_deg: 0.0,
        gonflement: 0.0,
        faseyement: 0.0,
        cote: 1.0,
        force: Vec3::ZERO,
    })
}

/// Construit les navires dont le modèle est prêt (maillages chargés, transformations propagées, matériaux météo
/// posés).
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(crate) fn construire(
    mut commandes: Commands,
    racines: Query<(Entity, &NavireAuto, &GlobalTransform), Without<Navire>>,
    enfants: Query<&Children>,
    noeuds: Query<(Option<&Name>, &GlobalTransform, &Transform, Option<&ChildOf>)>,
    maillages_q: Query<&Mesh3d>,
    standards: Query<&MeshMaterial3d<StandardMaterial>>,
    materiaux_meteo: Query<&MeshMaterial3d<MateriauMeteo>>,
    meteo_mats: Option<Res<Assets<MateriauMeteo>>>,
    mut maillages: ResMut<Assets<Mesh>>,
    mut materiaux_girouette: ResMut<Assets<StandardMaterial>>,
    mut attente: Local<std::collections::HashMap<Entity, u8>>,
) {
    for (racine, auto, gt_racine) in &racines {
        let descendants: Vec<Entity> = enfants.iter_descendants(racine).collect();
        let avec_maillage: Vec<Entity> = descendants
            .iter()
            .copied()
            .filter(|e| maillages_q.contains(*e))
            .collect();
        if avec_maillage.is_empty()
            || avec_maillage
                .iter()
                .any(|e| maillages_q.get(*e).is_ok_and(|m| maillages.get(&m.0).is_none()))
            // Matériaux météo pas encore posés sur le modèle (`ObjetMeteo`) : on attend, sinon ils remplaceraient
            // ceux des voiles après coup.
            || (meteo_mats.is_some() && avec_maillage.iter().any(|e| standards.contains(*e)))
        {
            continue;
        }
        // Deux images de suite prêtes : les transformations du modèle sont propagées.
        let n = attente.entry(racine).or_insert(0);
        *n += 1;
        if *n < 2 {
            continue;
        }
        attente.remove(&racine);

        let inverse = gt_racine.affine().inverse();
        // Nom d'un maillage : celui de son nœud glTF (le parent du maillage) ou le sien.
        let nom_de = |e: Entity| -> String {
            let (nom, _, _, parent) = noeuds.get(e).ok().unzip4();
            let propre = nom.flatten().map(|n| n.as_str().to_owned()).unwrap_or_default();
            let du_parent = parent
                .flatten()
                .and_then(|p| noeuds.get(p.parent()).ok())
                .and_then(|(n, ..)| n.map(|n| n.as_str().to_owned()))
                .unwrap_or_default();
            format!("{du_parent} {propre}")
        };
        let mut pieces: Vec<(String, Piece)> = Vec::new();
        for e in &avec_maillage {
            let (Ok(m), Ok((_, gt, _, _))) = (maillages_q.get(*e), noeuds.get(*e)) else {
                continue;
            };
            let Some(mesh) = maillages.get(&m.0) else { continue };
            let rel = inverse * gt.affine();
            if let Some(p) = piece(*e, mesh, rel) {
                pieces.push((nom_de(*e).to_lowercase(), p));
            }
        }
        let coque = auto.nom_coque.to_lowercase();
        let est_coque = |n: &str| n.split_whitespace().any(|m| m.starts_with(&coque));
        let sommets_coque: Vec<Vec3> = pieces
            .iter()
            .filter(|(n, _)| est_coque(n))
            .flat_map(|(_, p)| p.sommets.iter().copied())
            .collect();
        // Volume d'où l'eau de l'océan est chassée : la vague ne traverse jamais la coque.
        let triangles_coque: Vec<[Vec3; 3]> = pieces
            .iter()
            .filter(|(n, _)| est_coque(n))
            .flat_map(|(_, p)| p.triangles.iter().copied())
            .collect();
        let etanche = mcf_meteo::ProfilCoque::depuis_triangles(&triangles_coque)
            .map(|p| mcf_meteo::CoqueEtanche(std::sync::Arc::new(p)));
        let Some(carene) = Carene::depuis_sommets(&sommets_coque, auto.pas_carene_m) else {
            warn!(
                "Navire : coque « {} » introuvable ou trop petite dans le modèle.",
                auto.nom_coque
            );
            commandes.entity(racine).remove::<NavireAuto>();
            continue;
        };
        // Mots du nom du nœud (avant l'espace : le nom du maillage suit).
        let mots = |n: &str| -> Vec<String> {
            n.split_whitespace()
                .next()
                .unwrap_or(n)
                .split(['_', '-', '.'])
                .filter(|m| !m.is_empty())
                .map(str::to_owned)
                .collect()
        };
        let commence = |n: &str, liste: &[String]| {
            mots(n)
                .iter()
                .any(|m| liste.iter().any(|l| m.starts_with(l.as_str())))
        };
        // Le rôle d'un nœud se lit à son premier mot (« Mat_Misaine » est un mât, « Voile_Misaine » une voile :
        // misaine, artimon… nomment aussi bien le mât que sa voile).
        let premier = |n: &str| mots(n).into_iter().next().unwrap_or_default();
        let debute = |n: &str, liste: &[String]| {
            let p = premier(n);
            liste.iter().any(|l| p.starts_with(l.as_str()))
        };
        let est_espar = |n: &str| debute(n, &auto.mots_espars) || commence(n, &auto.mots_vergues);
        let est_mat = |n: &str| debute(n, &auto.mots_mats);
        let est_voile =
            |n: &str| auto.mots_voiles.iter().any(|m| n.contains(m.as_str())) && !est_espar(n) && !est_mat(n);
        // Mâts : centre en x de chaque nœud de mât.
        let mut mats: Vec<(String, f32)> = Vec::new();
        for (n, p) in pieces.iter().filter(|(n, _)| est_mat(n)) {
            let (a, b) = englobant(p.sommets.iter().copied());
            let cle = n.split_whitespace().next().unwrap_or(n).to_owned();
            if !mats.iter().any(|(c, _)| *c == cle) {
                mats.push((cle, (a.x + b.x) * 0.5));
            }
        }
        // Espars (bômes, cornes) : nœud, mots, centre.
        let espars: Vec<(Entity, Vec<String>, Vec3)> = pieces
            .iter()
            .filter(|(n, _)| debute(n, &auto.mots_espars))
            .filter_map(|(n, p)| {
                let (a, b) = englobant(p.sommets.iter().copied());
                let noeud = noeuds
                    .get(p.entite)
                    .ok()
                    .and_then(|(.., c)| c.map(ChildOf::parent))?;
                Some((noeud, mots(n), (a + b) * 0.5))
            })
            .collect();
        // Voiles : regroupées par nœud (un maillage à plusieurs matériaux a plusieurs morceaux).
        let mut groupes: Vec<(String, Vec<&Piece>)> = Vec::new();
        for (n, p) in pieces.iter().filter(|(n, _)| est_voile(n)) {
            let cle = n.split_whitespace().next().unwrap_or(n).to_owned();
            match groupes.iter_mut().find(|(c, _)| *c == cle) {
                Some((_, v)) => v.push(p),
                None => groupes.push((cle, vec![p])),
            }
        }
        let mut voiles = Vec::new();
        let mut rendus = Vec::new();
        // Coins qui portent une écoute ou un bras : voile, maillage, sommet, rôle, position au repos.
        let mut coins: Vec<(usize, Entity, u32, crate::ecoutes::GenreCordage, Vec3)> = Vec::new();
        for (cle, morceaux) in &groupes {
            let Some(v) = voile_de(cle, morceaux) else {
                continue;
            };
            let index = voiles.len();
            // Toile mesurée sur la voile entière (tous ses morceaux), puis répartie par maillage ; chaque maillage
            // est copié (deux navires du même modèle ont chacun leur toile au vent).
            let points: Vec<Vec3> = morceaux.iter().flat_map(|p| p.sommets.iter().copied()).collect();
            let analyse = crate::toile::analyser(v.type_voile, &points);
            let coins_voile = analyse
                .as_ref()
                .map(|(_, s)| crate::ecoutes::coins(v.type_voile, s))
                .unwrap_or_default();
            let mut debut = 0;
            for p in morceaux {
                let (lmin, lmax) = englobant(p.locaux.iter().copied());
                let fin = debut + p.sommets.len();
                for (i, genre, _) in &coins_voile {
                    if (debut..fin).contains(i)
                        && let Some(c) = points.get(*i)
                        && !coins
                            .iter()
                            .any(|k| k.0 == index && k.3 == *genre && k.4.distance(*c) < 1e-3)
                    {
                        coins.push((index, p.entite, (i - debut) as u32, *genre, *c));
                    }
                }
                let toile = analyse.as_ref().and_then(|(params, sommets)| {
                    let mesh = maillages.get(&maillages_q.get(p.entite).ok()?.0)?;
                    let (_, gt, _, _) = noeuds.get(p.entite).ok()?;
                    let n = p.locaux.len();
                    let indices: Vec<u32> = match mesh.indices() {
                        Some(i) => i.iter().map(|k| k as u32).collect(),
                        None => (0..n as u32).collect(),
                    };
                    let triangles = indices.as_chunks::<3>().0.to_vec();
                    let sommets = sommets.get(debut..fin)?.to_vec();
                    (sommets.len() == n).then(|| {
                        (
                            *params,
                            sommets,
                            (inverse * gt.affine()).inverse(),
                            mesh.clone(),
                            triangles,
                        )
                    })
                });
                debut = fin;
                rendus.push((p.entite, index, lmin, lmax, v.type_voile, toile));
            }
            voiles.push(v);
        }
        let masse = auto.masse_kg.unwrap_or_else(|| {
            RHO_EAU * carene.volume_sous(carene.min.y + 0.35 * (carene.max.y - carene.min.y))
        });
        info!(
            "Navire construit : carène {:.1} m³ en {} colonnes, {:.1} t, {} voile(s) ({:.0} m²).",
            carene.volume(),
            carene.colonnes.len(),
            masse / 1000.0,
            voiles.len(),
            voiles.iter().map(|v| v.surface_m2).sum::<f32>()
        );
        // Pavillons : regroupés par nœud, guindant du côté du mât le plus proche à leur hauteur.
        let mut pavillons: Vec<(String, Vec<&Piece>)> = Vec::new();
        for (n, p) in pieces.iter().filter(|(n, _)| debute(n, &auto.mots_pavillons)) {
            let cle = n.split_whitespace().next().unwrap_or(n).to_owned();
            match pavillons.iter_mut().find(|(c, _)| *c == cle) {
                Some((_, v)) => v.push(p),
                None => pavillons.push((cle, vec![p])),
            }
        }
        let sommets_mats: Vec<Vec3> = pieces
            .iter()
            .filter(|(n, _)| est_mat(n))
            .flat_map(|(_, p)| p.sommets.iter().copied())
            .collect();
        let mut a_animer = Vec::new();
        for (k, (_, morceaux)) in pavillons.iter().enumerate() {
            let (a, b) = englobant(morceaux.iter().flat_map(|p| p.sommets.iter().copied()));
            let milieu_y = (a.y + b.y) * 0.5;
            let pres: Vec<f32> = sommets_mats
                .iter()
                .filter(|s| (s.y - milieu_y).abs() < 3.0)
                .map(|s| s.x)
                .collect();
            let mat_x = if pres.is_empty() {
                (a.x + b.x) * 0.5
            } else {
                pres.iter().sum::<f32>() / pres.len() as f32
            };
            // Le guindant est le bout le plus proche du mât ; le bout libre part de l'autre côté.
            let (guindant_x, sens) = if (a.x - mat_x).abs() <= (b.x - mat_x).abs() {
                (a.x, 1.0)
            } else {
                (b.x, -1.0)
            };
            for p in morceaux {
                let (Ok(m), Ok((_, gt, _, _))) = (maillages_q.get(p.entite), noeuds.get(p.entite)) else {
                    continue;
                };
                let Some(copie) = maillages.get(&m.0).cloned() else {
                    continue;
                };
                let rel = inverse * gt.affine();
                a_animer.push((
                    p.entite,
                    crate::pavillon::Pavillon {
                        navire: racine,
                        maillage: Handle::default(),
                        repos: p.sommets.clone(),
                        vers_maillage: rel.inverse(),
                        guindant_x,
                        sens,
                        bas_y: a.y,
                        plan_z: (a.z + b.z) * 0.5,
                        longueur: (b.x - a.x).max(0.1),
                        phase: k as f32 * 2.1 + racine.index_u32() as f32 * 0.37,
                    },
                    copie,
                ));
            }
        }
        let a_un_pavillon = !a_animer.is_empty();
        for (e, mut pavillon, copie) in a_animer {
            let h = maillages.add(copie);
            pavillon.maillage = h.clone();
            commandes.entity(e).insert((Mesh3d(h), pavillon));
        }
        // Girouette en tête du plus haut mât : toujours, ou seulement sans pavillon (réglage du navire).
        let girouette = match auto.indicateur_vent {
            crate::pavillon::IndicateurVent::Aucun => false,
            crate::pavillon::IndicateurVent::Girouette => true,
            crate::pavillon::IndicateurVent::Auto => !a_un_pavillon,
        };
        if girouette {
            let tete = sommets_mats
                .iter()
                .copied()
                .max_by(|a, b| a.y.total_cmp(&b.y))
                .unwrap_or(Vec3::new(0.0, carene.max.y + 6.0, 0.0));
            let longueur = (carene.max.x - carene.min.x).max(1.0);
            crate::pavillon::poser_girouette(
                &mut commandes,
                &mut maillages,
                &mut materiaux_girouette,
                racine,
                Vec3::new(tete.x, tete.y + 0.15, 0.0),
                (longueur * 0.07).clamp(0.5, 2.5),
            );
        }
        let navire = Navire::nouveau(carene, masse, None, voiles.clone());
        // Vergues : chacune suit la voile carrée dont le haut est le plus proche sous elle.
        let vergues: Vec<(Entity, Vec3)> = descendants
            .iter()
            .filter_map(|e| {
                let (Some(nom), gt, _, _) = noeuds.get(*e).ok()? else {
                    return None;
                };
                let n = nom.as_str().to_lowercase();
                auto.mots_vergues
                    .iter()
                    .any(|m| n.contains(m.as_str()))
                    .then(|| (*e, (inverse * gt.affine()).translation.into()))
            })
            .collect();
        // Voiles longitudinales qui pivotent autour d'un mât (les autres sont des focs, bordés sous le vent).
        let mut pivote = vec![false; voiles.len()];
        for (e, index, lmin, lmax, type_voile, toile) in rendus {
            if let Some((params, sommets, vers_maillage, copie, triangles)) = toile {
                let h = maillages.add(copie);
                commandes.entity(e).insert((
                    Mesh3d(h.clone()),
                    crate::toile::ToileVoile::nouvelle(params, sommets, vers_maillage, h, triangles),
                    crate::toile::EtatToile::default(),
                ));
            }
            let v = &voiles[index];
            // Le nœud qui tourne : le parent du maillage (nœud glTF) ; son parent donne le repère.
            let noeud = noeuds
                .get(e)
                .ok()
                .and_then(|(.., p)| p.map(ChildOf::parent))
                .unwrap_or(e);
            let mut tournants = vec![noeud];
            // Voile aurique : elle pivote autour du mât le plus proche de son guindant (son bord avant), avec sa
            // bôme et sa corne. Un foc (guindant loin de tout mât, sur l'étai) ne pivote pas.
            let mut corde0 = None;
            let mut pivot = Vec3::new(v.pivot.x, 0.0, 0.0);
            if type_voile == TypeVoile::Longitudinale {
                let morceaux = groupes
                    .iter()
                    .find(|(c, _)| *c == v.nom)
                    .map(|(_, m)| m.as_slice())
                    .unwrap_or(&[]);
                let (smin, smax) = englobant(morceaux.iter().flat_map(|p| p.sommets.iter().copied()));
                if let Some((_, x)) = mats
                    .iter()
                    .filter(|(_, x)| (smax.x - x).abs() < 1.5)
                    .min_by(|a, b| (smax.x - a.1).abs().total_cmp(&(smax.x - b.1).abs()))
                {
                    pivot = Vec3::new(*x, 0.0, 0.0);
                    let c = Vec2::new(v.centre.x - x, v.centre.z);
                    corde0 = (c.length() > 0.1).then(|| c.normalize());
                    let _ = smin;
                    // Espars de la voile : le plus de mots communs (hors mots de type), puis le plus proche.
                    let propres: Vec<String> = mots(&v.nom)
                        .into_iter()
                        .filter(|m| !auto.mots_voiles.iter().any(|l| m.starts_with(l.as_str())))
                        .collect();
                    let est_fleche = mots(&v.nom).iter().any(|m| m.starts_with("fl"));
                    if !est_fleche {
                        for (noeud_espar, mots_espar, centre) in &espars {
                            let communs = mots_espar.iter().filter(|m| propres.contains(m)).count();
                            let pres = (*centre - v.centre).length() < 12.0;
                            if communs > 0 && pres {
                                tournants.push(*noeud_espar);
                            }
                        }
                    }
                }
            }
            if type_voile == TypeVoile::Carree {
                let haut = lmax.y.max(v.centre.y);
                if let Some((vergue, _)) = vergues
                    .iter()
                    .filter(|(_, p)| p.y >= v.centre.y)
                    .min_by(|a, b| (a.1.y - haut).abs().total_cmp(&(b.1.y - haut).abs()))
                {
                    tournants.push(*vergue);
                }
            }
            let tournants = tournants
                .into_iter()
                .filter_map(|t| {
                    let (_, gt, local, parent) = noeuds.get(t).ok()?;
                    let parent_rel = parent
                        .and_then(|p| noeuds.get(p.parent()).ok())
                        .map_or(Affine3A::IDENTITY, |(_, pgt, _, _)| inverse * pgt.affine());
                    let _ = gt;
                    Some((t, *local, parent_rel))
                })
                .collect();
            if corde0.is_some()
                && let Some(p) = pivote.get_mut(index)
            {
                *p = true;
            }
            commandes.entity(e).insert(VoileRendu {
                navire: racine,
                index,
                min: lmin,
                max: lmax,
                type_voile,
                tournants,
                pivot,
                corde0,
                pret: false,
            });
        }
        let triangles_pont: Vec<[Vec3; 3]> = pieces
            .iter()
            .filter(|(n, _)| debute(n, &auto.mots_pont))
            .flat_map(|(_, p)| p.triangles.iter().copied())
            .collect();
        // Écoutes et bras générés, avec le matériau des cordages du modèle (météo comprise) s'il en a.
        let cordages_modele = pieces
            .iter()
            .find(|(n, _)| n.contains("cord"))
            .map(|(_, p)| p.entite);
        let materiau_std = cordages_modele
            .and_then(|e| standards.get(e).ok())
            .map(|m| m.0.clone());
        let materiau_meteo = cordages_modele
            .and_then(|e| materiaux_meteo.get(e).ok())
            .map(|m| m.0.clone());
        let materiau_std = match (materiau_std, &materiau_meteo) {
            (Some(m), _) => Some(m),
            (None, Some(_)) => None,
            (None, None) => Some(materiaux_girouette.add(StandardMaterial {
                base_color: Color::srgb(0.42, 0.33, 0.22),
                perceptual_roughness: 0.9,
                ..default()
            })),
        };
        for c in crate::ecoutes::attaches(
            &coins,
            &voiles,
            &pivote,
            &navire.carene,
            &triangles_pont,
            &sommets_coque,
        ) {
            let h = maillages.add(crate::ecoutes::maillage_tube());
            let mut e = commandes.spawn((
                crate::ecoutes::rendu_cordage(h.clone()),
                crate::ecoutes::Cordage::nouveau(c.genre, racine, c.voile, c.sommet, c.attache, c.sol, h),
                ChildOf(racine),
                Name::new(match c.genre {
                    crate::ecoutes::GenreCordage::Ecoute => "Écoute générée",
                    crate::ecoutes::GenreCordage::Bras => "Bras généré",
                }),
            ));
            if let Some(m) = &materiau_std {
                e.insert(MeshMaterial3d(m.clone()));
            } else if let Some(m) = &materiau_meteo {
                e.insert(MeshMaterial3d(m.clone()));
            }
        }
        commandes.entity(racine).insert((
            navire,
            Mouvement::default(),
            EtatNavigation::default(),
            Sillage::default(),
        ));
        commandes.entity(racine).insert_if_new(crate::Barre::default());
        if let Some(c) = etanche {
            commandes.entity(racine).insert(c);
        }
        let marche: Vec<_> = pieces
            .iter()
            .filter(|(n, _)| debute(n, &auto.mots_passages))
            .flat_map(|(_, p)| p.triangles.iter().copied())
            .collect();
        let obstacles: Vec<_> = pieces
            .iter()
            .filter(|(n, _)| {
                !debute(n, &auto.mots_voiles)
                    && !debute(n, &auto.mots_pavillons)
                    && !n.contains("cord")
                    && !n.contains("hauban")
                    && !n.contains("vergue")
                    && !n.contains("bome")
                    && !n.contains("corne")
            })
            .flat_map(|(_, p)| p.triangles.iter().copied())
            .collect();
        if let Some(pont) = crate::pont::PontPraticable::depuis_triangles(&marche, &obstacles) {
            info!("Pont praticable : poste arrière {:?}", pont.poste_arriere());
            commandes.entity(racine).insert(pont);
        }
        if let Some(g) = crate::eau_pont::GrillePont::depuis_triangles(&triangles_pont, &triangles_coque) {
            let entites = pieces
                .iter()
                .filter(|(n, _)| debute(n, &auto.mots_pont))
                .map(|(_, p)| p.entite)
                .collect();
            commandes.entity(racine).insert((
                crate::eau_pont::EauPont::nouvelle(std::sync::Arc::new(g)),
                crate::eau_pont::PiecesPont(entites),
            ));
        }
    }
}

/// `Option<(A, B, C, D)>` → `(Option<A>, …)`.
trait Unzip4<A, B, C, D> {
    fn unzip4(self) -> (Option<A>, Option<B>, Option<C>, Option<D>);
}

impl<A, B, C, D> Unzip4<A, B, C, D> for Option<(A, B, C, D)> {
    fn unzip4(self) -> (Option<A>, Option<B>, Option<C>, Option<D>) {
        match self {
            Some((a, b, c, d)) => (Some(a), Some(b), Some(c), Some(d)),
            None => (None, None, None, None),
        }
    }
}
