//! Modèles `.glb` d'essai, écrits par le code (`destruction.md` § 4, écart E17).
//!
//! Les lampadaires de la bibliothèque n'ont pas encore les pièces du contrat (`-col`, `MORCEAU_<n>`, `SOCLE`,
//! `SOCK_LUMIERE`). Le lot 1 travaille donc sur des modèles écrits ici : des boîtes, un arbre de nœuds, rien d'autre.
//! Ces modèles servent aux tests, aux bancs et à la démonstration. Ils ne remplacent pas un asset.
//!
//! L'écrivain ne vérifie pas le contrat : un test peut écrire un modèle faux (pièce en double, `-col` absent) pour
//! vérifier le refus du lecteur ([`crate::definition`]).

use serde_json::{Value, json};

/// Fiche du lampadaire d'essai ([`lampadaire`]) : celle de `objets-dynamiques.md` § 2, plus la lampe.
pub const FICHE_LAMPADAIRE: &str = r#"{
  "version": 1,
  "classe": "cassable",
  "masse_kg": 250,
  "seuil_rupture_ns": 6000,
  "materiau": "metal",
  "morceaux": ["MORCEAU_1"],
  "reapparition_s": 600,
  "degats_vehicule": 0.05,
  "lumiere": { "lumens": 9000, "portee_m": 30, "demi_angle_rad": 1.0 }
}"#;

/// Maillage d'un nœud : triangles indexés.
#[derive(Debug, Clone, PartialEq)]
pub struct MaillageFixture {
    /// Positions (m), repère du nœud.
    pub positions: Vec<[f32; 3]>,
    /// Normales, une par position. Vide : le maillage est écrit sans normales.
    pub normales: Vec<[f32; 3]>,
    /// Indices, trois par triangle.
    pub indices: Vec<u16>,
}

/// Nœud d'un modèle d'essai.
#[derive(Debug, Clone, PartialEq)]
pub struct NoeudFixture {
    /// Nom du nœud.
    pub nom: String,
    /// Indice du nœud parent dans [`ModeleFixture::noeuds`] (`None` : racine).
    pub parent: Option<usize>,
    /// Translation (m), repère du parent.
    pub translation: [f32; 3],
    /// Rotation (quaternion `[x, y, z, w]`).
    pub rotation: [f32; 4],
    /// Échelle.
    pub echelle: [f32; 3],
    /// Maillage du nœud, s'il en a un.
    pub maillage: Option<MaillageFixture>,
    /// `extras` glTF du nœud, s'il en a.
    pub extras: Option<Value>,
}

/// Modèle d'essai : une liste de nœuds, écrite en `.glb` par [`ModeleFixture::glb`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ModeleFixture {
    /// Nœuds, dans l'ordre du fichier.
    pub noeuds: Vec<NoeudFixture>,
}

/// Boîte alignée sur les axes du nœud : 24 sommets (4 par face, normales plates), 12 triangles, faces vers
/// l'extérieur.
pub fn boite(centre: [f32; 3], demi: [f32; 3]) -> MaillageFixture {
    let mut maillage = MaillageFixture {
        positions: Vec::with_capacity(24),
        normales: Vec::with_capacity(24),
        indices: Vec::with_capacity(36),
    };
    for axe in 0..3 {
        let (u, v) = ((axe + 1) % 3, (axe + 2) % 3);
        for signe in [-1.0f32, 1.0] {
            let base = maillage.positions.len() as u16;
            // (u, v, axe) est une permutation cyclique : le tour (−,−) (+,−) (+,+) (−,+) regarde vers +axe.
            for (su, sv) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                let mut p = centre;
                p[axe] += signe * demi[axe];
                p[u] += su * demi[u];
                p[v] += sv * demi[v];
                maillage.positions.push(p);
                let mut n = [0.0; 3];
                n[axe] = signe;
                maillage.normales.push(n);
            }
            let tour: [u16; 6] = if signe > 0.0 {
                [0, 1, 2, 0, 2, 3]
            } else {
                [0, 2, 1, 0, 3, 2]
            };
            maillage.indices.extend(tour.iter().map(|i| base + i));
        }
    }
    maillage
}

impl ModeleFixture {
    /// Ajoute un nœud sans rotation ni échelle. Rend son indice.
    pub fn ajouter(
        &mut self,
        nom: &str,
        parent: Option<usize>,
        translation: [f32; 3],
        maillage: Option<MaillageFixture>,
    ) -> usize {
        self.noeuds.push(NoeudFixture {
            nom: nom.to_owned(),
            parent,
            translation,
            rotation: [0.0, 0.0, 0.0, 1.0],
            echelle: [1.0; 3],
            maillage,
            extras: None,
        });
        self.noeuds.len() - 1
    }

    /// Indice du premier nœud de ce nom.
    pub fn indice(&self, nom: &str) -> Option<usize> {
        self.noeuds.iter().position(|n| n.nom == nom)
    }

    /// Écrit le modèle en glTF binaire (`.glb`) : un tampon, un maillage par nœud qui en a un, une scène.
    pub fn glb(&self) -> Vec<u8> {
        let mut bin: Vec<u8> = Vec::new();
        let mut vues: Vec<Value> = Vec::new();
        let mut accesseurs: Vec<Value> = Vec::new();
        let mut maillages: Vec<Value> = Vec::new();
        let mut noeuds: Vec<Value> = Vec::new();
        let mut racines: Vec<usize> = Vec::new();

        // Vue sur des octets ajoutés au tampon, alignée sur 4 octets. Rend son indice.
        let mut vue = |bin: &mut Vec<u8>, octets: &[u8]| -> usize {
            while !bin.len().is_multiple_of(4) {
                bin.push(0);
            }
            vues.push(json!({ "buffer": 0, "byteOffset": bin.len(), "byteLength": octets.len() }));
            bin.extend_from_slice(octets);
            vues.len() - 1
        };
        let vecteurs =
            |v: &[[f32; 3]]| -> Vec<u8> { v.iter().flatten().flat_map(|x| x.to_le_bytes()).collect() };

        for (i, noeud) in self.noeuds.iter().enumerate() {
            let enfants: Vec<usize> = self
                .noeuds
                .iter()
                .enumerate()
                .filter(|(_, n)| n.parent == Some(i))
                .map(|(j, _)| j)
                .collect();
            if noeud.parent.is_none() {
                racines.push(i);
            }
            let mut objet = json!({
                "name": noeud.nom,
                "translation": noeud.translation,
                "rotation": noeud.rotation,
                "scale": noeud.echelle,
            });
            if !enfants.is_empty() {
                objet["children"] = json!(enfants);
            }
            if let Some(extras) = &noeud.extras {
                objet["extras"] = extras.clone();
            }
            if let Some(m) = &noeud.maillage {
                let mut attributs = serde_json::Map::new();
                let (mut min, mut max) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
                for p in &m.positions {
                    for ((bas, haut), x) in min.iter_mut().zip(&mut max).zip(p) {
                        *bas = bas.min(*x);
                        *haut = haut.max(*x);
                    }
                }
                let v = vue(&mut bin, &vecteurs(&m.positions));
                accesseurs.push(json!({
                    "bufferView": v, "componentType": 5126, "count": m.positions.len(), "type": "VEC3",
                    "min": min, "max": max,
                }));
                attributs.insert("POSITION".to_owned(), json!(accesseurs.len() - 1));
                if !m.normales.is_empty() {
                    let v = vue(&mut bin, &vecteurs(&m.normales));
                    accesseurs.push(json!({
                        "bufferView": v, "componentType": 5126, "count": m.normales.len(), "type": "VEC3",
                    }));
                    attributs.insert("NORMAL".to_owned(), json!(accesseurs.len() - 1));
                }
                let octets: Vec<u8> = m.indices.iter().flat_map(|x| x.to_le_bytes()).collect();
                let v = vue(&mut bin, &octets);
                accesseurs.push(json!({
                    "bufferView": v, "componentType": 5123, "count": m.indices.len(), "type": "SCALAR",
                }));
                maillages.push(json!({
                    "primitives": [{ "attributes": attributs, "indices": accesseurs.len() - 1, "mode": 4 }],
                }));
                objet["mesh"] = json!(maillages.len() - 1);
            }
            noeuds.push(objet);
        }
        while !bin.len().is_multiple_of(4) {
            bin.push(0);
        }

        let mut racine = json!({
            "asset": { "version": "2.0", "generator": "mcf_destruction::fixture" },
            "scene": 0,
            "scenes": [{ "nodes": racines }],
            "nodes": noeuds,
        });
        if !maillages.is_empty() {
            racine["meshes"] = json!(maillages);
            racine["accessors"] = json!(accesseurs);
            racine["bufferViews"] = json!(vues);
            racine["buffers"] = json!([{ "byteLength": bin.len() }]);
        }
        let mut texte = racine.to_string().into_bytes();
        while !texte.len().is_multiple_of(4) {
            texte.push(b' ');
        }

        let total = 12 + 8 + texte.len() + if bin.is_empty() { 0 } else { 8 + bin.len() };
        let mut sortie = Vec::with_capacity(total);
        // En-tête : « glTF », version 2, longueur totale. Puis le bloc JSON et le bloc binaire.
        for mot in [0x4654_6C67u32, 2, total as u32, texte.len() as u32, 0x4E4F_534A] {
            sortie.extend_from_slice(&mot.to_le_bytes());
        }
        sortie.extend_from_slice(&texte);
        if !bin.is_empty() {
            sortie.extend_from_slice(&(bin.len() as u32).to_le_bytes());
            sortie.extend_from_slice(&0x004E_4942u32.to_le_bytes());
            sortie.extend_from_slice(&bin);
        }
        sortie
    }
}

/// Seuil de rupture des vitrines de la façade d'essai ([`facade`]), en N·s.
pub const SEUIL_VITRINE_NS: f32 = 800.0;

/// Façade d'essai d'un bâtiment, dans le plan z = 0, origine au pied et au milieu : 5 m de large, 3 m de haut, un
/// cadre fixe et deux vitrines cassables (`objets-dynamiques.md` § 2, « Panneau cassable d'un bâtiment »).
///
/// ```text
/// facade_fixture
/// ├── pilier_gauche-col   x de −2,5 à −1,8 m
/// ├── pilier_milieu-col   x de −0,2 à 0,2 m
/// ├── pilier_droit-col    x de 1,8 à 2,5 m
/// ├── linteau-col         y de 2,2 à 3 m, toute la largeur
/// ├── VITRE_G             extra mcf_cassable ; 1,6 × 2,2 m, centre en x = −1
/// │   └── VITRE_G-col
/// └── VITRE_D             extra mcf_cassable ; 1,6 × 2,2 m, centre en x = 1
///     └── VITRE_D-col
/// ```
///
/// Le cadre a 0,2 m d'épaisseur, une vitrine 0,04 m. Seuil des vitrines : [`SEUIL_VITRINE_NS`].
pub fn facade() -> ModeleFixture {
    let mut m = ModeleFixture::default();
    let racine = m.ajouter("facade_fixture", None, [0.0; 3], None);
    let cadre = [
        ("pilier_gauche-col", [-2.15, 1.5, 0.0], [0.35, 1.5, 0.1]),
        ("pilier_milieu-col", [0.0, 1.5, 0.0], [0.2, 1.5, 0.1]),
        ("pilier_droit-col", [2.15, 1.5, 0.0], [0.35, 1.5, 0.1]),
        ("linteau-col", [0.0, 2.6, 0.0], [2.5, 0.4, 0.1]),
    ];
    for (nom, centre, demi) in cadre {
        m.ajouter(nom, Some(racine), [0.0; 3], Some(boite(centre, demi)));
    }
    for (nom, x) in [("VITRE_G", -1.0), ("VITRE_D", 1.0)] {
        let verre = boite([0.0; 3], [0.8, 1.1, 0.02]);
        let vitre = m.ajouter(nom, Some(racine), [x, 1.1, 0.0], Some(verre.clone()));
        m.noeuds[vitre].extras = Some(json!({
            "mcf_cassable": { "materiau": "verre", "seuil_rupture_ns": SEUIL_VITRINE_NS },
        }));
        m.ajouter(&format!("{nom}-col"), Some(vitre), [0.0; 3], Some(verre));
    }
    m
}

/// Lampadaire d'essai, origine au pied, 8 m de haut, conforme au contrat (`objets-dynamiques.md` § 2) :
///
/// ```text
/// lampadaire_fixture
/// ├── lampadaire_fixture-col   boîte de l'objet entier (mât), obstacle au repos
/// ├── SOCLE                    reste au sol après la rupture
/// │   └── SOCLE-col
/// └── MORCEAU_1                mât, origine en haut du socle
///     ├── tete                 bras et lanterne
///     │   └── SOCK_LUMIERE     −Z du socket vers le sol
///     └── MORCEAU_1-col        boîte du mât et de la tête
/// ```
///
/// Sa fiche : [`FICHE_LAMPADAIRE`].
pub fn lampadaire() -> ModeleFixture {
    let mut m = ModeleFixture::default();
    let racine = m.ajouter("lampadaire_fixture", None, [0.0; 3], None);
    m.ajouter(
        "lampadaire_fixture-col",
        Some(racine),
        [0.0; 3],
        Some(boite([0.0, 4.0, 0.0], [0.2, 4.0, 0.2])),
    );
    let socle = m.ajouter(
        "SOCLE",
        Some(racine),
        [0.0; 3],
        Some(boite([0.0, 0.15, 0.0], [0.2, 0.15, 0.2])),
    );
    m.ajouter(
        "SOCLE-col",
        Some(socle),
        [0.0; 3],
        Some(boite([0.0, 0.15, 0.0], [0.2, 0.15, 0.2])),
    );
    let mat = m.ajouter(
        "MORCEAU_1",
        Some(racine),
        [0.0, 0.3, 0.0],
        Some(boite([0.0, 3.85, 0.0], [0.08, 3.85, 0.08])),
    );
    let tete = m.ajouter(
        "tete",
        Some(mat),
        [0.0, 7.6, 0.0],
        Some(boite([0.6, 0.0, 0.0], [0.7, 0.06, 0.15])),
    );
    m.ajouter(
        "MORCEAU_1-col",
        Some(mat),
        [0.0; 3],
        Some(boite([0.6, 3.85, 0.0], [0.7, 3.85, 0.15])),
    );
    let socket = m.ajouter("SOCK_LUMIERE", Some(tete), [1.0, -0.06, 0.0], None);
    // Quart de tour autour de X : −Z du socket pointe vers −Y (le sol).
    m.noeuds[socket].rotation = [
        -std::f32::consts::FRAC_1_SQRT_2,
        0.0,
        0.0,
        std::f32::consts::FRAC_1_SQRT_2,
    ];
    m
}
