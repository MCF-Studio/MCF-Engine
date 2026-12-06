//! Icônes de l'interface : police Lucide (ISC, `assets/polices/lucide-ISC.txt`), même jeu de dessins que les
//! icônes du prototype 2D (`mcf-2d-rp-/resources/icons`). Chaque constante est un caractère de la zone privée
//! servi par la police `lucide` (secours des familles de texte) : `RichText::new(icones::ENREGISTRER)`.
//!
//! Codes : `lucide-static` 1.88.0, `font/codepoints.json`. Ajouter une icône : reprendre son code dans ce fichier.

/// Lucide `undo-2`.
pub const ANNULER: &str = "\u{e2a1}";
/// Lucide `redo-2`.
pub const REFAIRE: &str = "\u{e2a0}";
/// Lucide `save`.
pub const ENREGISTRER: &str = "\u{e14d}";
/// Lucide `map`.
pub const CARTE: &str = "\u{e110}";
/// Lucide `mountain-snow`.
pub const RELIEF: &str = "\u{e232}";
/// Lucide `waves`.
pub const EAU: &str = "\u{e283}";
/// Lucide `route`.
pub const RESEAU: &str = "\u{e53e}";
/// Lucide `paint-roller`.
pub const SOL: &str = "\u{e59e}";
/// Lucide `land-plot`.
pub const QUARTIERS: &str = "\u{e528}";
/// Lucide `building-2`.
pub const BATI: &str = "\u{e290}";
/// Lucide `file-output`.
pub const EXPORTER: &str = "\u{e0c8}";
/// Lucide `map-pin`.
pub const MARQUEUR: &str = "\u{e111}";
/// Lucide `locate-fixed`.
pub const RECENTRER: &str = "\u{e1db}";
/// Lucide `eye`.
pub const AFFICHAGE: &str = "\u{e0ba}";
/// Lucide `layers`.
pub const CALQUES: &str = "\u{e529}";
/// Lucide `magnet`.
pub const AIMANT: &str = "\u{e2b5}";
/// Lucide `grid-3x3`.
pub const GRILLE: &str = "\u{e0e9}";
/// Lucide `footprints`.
pub const PROMENADE: &str = "\u{e3b9}";
/// Lucide `sailboat`.
pub const NAVIGUER: &str = "\u{e37e}";
/// Lucide `car`.
pub const CONDUIRE: &str = "\u{e1d5}";
/// Lucide `helicopter`.
pub const PILOTER: &str = "\u{e69d}";
/// Lucide `sun`.
pub const SOLEIL: &str = "\u{e178}";
/// Lucide `cloud-sun`.
pub const NUAGEUX: &str = "\u{e216}";
/// Lucide `cloud-rain`.
pub const PLUIE: &str = "\u{e08e}";
/// Lucide `cloud-lightning`.
pub const TEMPETE: &str = "\u{e08c}";
/// Lucide `snowflake`.
pub const NEIGE: &str = "\u{e165}";
/// Lucide `library`.
pub const BIBLIOTHEQUE: &str = "\u{e100}";
/// Lucide `keyboard`.
pub const CLAVIER: &str = "\u{e284}";
/// Lucide `clock`.
pub const HORLOGE: &str = "\u{e087}";
/// Lucide `mouse-pointer-2`.
pub const SELECTION: &str = "\u{e1c3}";
/// Lucide `move`.
pub const DEPLACER: &str = "\u{e121}";
/// Lucide `rotate-cw`.
pub const TOURNER: &str = "\u{e149}";
/// Lucide `trash-2`.
pub const SUPPRIMER: &str = "\u{e18e}";
/// Lucide `copy`.
pub const COPIER: &str = "\u{e09e}";
/// Lucide `plus`.
pub const AJOUTER: &str = "\u{e13d}";
/// Lucide `minus`.
pub const RETIRER: &str = "\u{e11c}";
/// Lucide `settings`.
pub const REGLAGES: &str = "\u{e154}";
/// Lucide `sliders-horizontal`.
pub const CURSEURS: &str = "\u{e29a}";
/// Lucide `circle-help`.
pub const AIDE: &str = "\u{e082}";
/// Lucide `info`.
pub const INFO: &str = "\u{e0f9}";
/// Lucide `triangle-alert`.
pub const ATTENTION: &str = "\u{e193}";
/// Lucide `circle-check`.
pub const SUCCES: &str = "\u{e226}";
/// Lucide `circle-x`.
pub const ERREUR: &str = "\u{e084}";
/// Lucide `x`.
pub const FERMER: &str = "\u{e1b2}";
/// Lucide `check`.
pub const COCHE: &str = "\u{e06c}";
/// Lucide `chevron-down`.
pub const CHEVRON_BAS: &str = "\u{e06d}";
/// Lucide `chevron-right`.
pub const CHEVRON_DROITE: &str = "\u{e06f}";
/// Lucide `search`.
pub const CHERCHER: &str = "\u{e151}";
/// Lucide `folder-open`.
pub const DOSSIER_OUVERT: &str = "\u{e247}";
/// Lucide `folder`.
pub const DOSSIER: &str = "\u{e0d7}";
/// Lucide `file`.
pub const FICHIER: &str = "\u{e0c0}";
/// Lucide `image`.
pub const IMAGE: &str = "\u{e0f6}";
/// Lucide `square`.
pub const PANNEAU: &str = "\u{e167}";
/// Lucide `type`.
pub const TEXTE: &str = "\u{e198}";
/// Lucide `text-cursor-input`.
pub const SAISIE: &str = "\u{e265}";
/// Lucide `square-check`.
pub const CASE: &str = "\u{e559}";
/// Lucide `toggle-left`.
pub const BASCULE: &str = "\u{e18b}";
/// Lucide `list`.
pub const LISTE: &str = "\u{e106}";
/// Lucide `panels-top-left`.
pub const ONGLETS: &str = "\u{e12c}";
/// Lucide `play`.
pub const LECTURE: &str = "\u{e13c}";
/// Lucide `pause`.
pub const PAUSE: &str = "\u{e12e}";
/// Lucide `square-dashed`.
pub const ZONE: &str = "\u{e1cb}";
/// Lucide `box`.
pub const OBJET: &str = "\u{e061}";
/// Lucide `boxes`.
pub const OBJETS: &str = "\u{e2d0}";
/// Lucide `lightbulb`.
pub const LUMIERE: &str = "\u{e1c2}";
/// Lucide `camera`.
pub const CAMERA: &str = "\u{e064}";
/// Lucide `video`.
pub const VIDEO: &str = "\u{e1a5}";
/// Lucide `shield-check`.
pub const COLLISION: &str = "\u{e1ff}";
/// Lucide `flag`.
pub const APPARITION: &str = "\u{e0d1}";
/// Lucide `package`.
pub const PAQUET: &str = "\u{e129}";
/// Lucide `component`.
pub const COMPOSANT: &str = "\u{e2ad}";
/// Lucide `zap`.
pub const ELECTRIQUE: &str = "\u{e1b4}";
/// Lucide `trees`.
pub const ARBRES: &str = "\u{e2f5}";
/// Lucide `pickaxe`.
pub const GROTTE: &str = "\u{e5c6}";
/// Lucide `eraser`.
pub const GOMME: &str = "\u{e28f}";
/// Lucide `paintbrush`.
pub const PINCEAU: &str = "\u{e2e7}";
/// Lucide `spline`.
pub const TRACE: &str = "\u{e38b}";
/// Lucide `signpost`.
pub const REPERE: &str = "\u{e540}";
/// Lucide `brick-wall`.
pub const MUR: &str = "\u{e581}";
/// Lucide `warehouse`.
pub const ENTREPOT: &str = "\u{e3e6}";
/// Lucide `store`.
pub const MAGASIN: &str = "\u{e3e4}";
/// Lucide `landmark`.
pub const MONUMENT: &str = "\u{e23a}";
/// Lucide `ruler`.
pub const REGLE: &str = "\u{e14b}";
/// Lucide `maximize`.
pub const AJUSTER: &str = "\u{e112}";
/// Lucide `refresh-cw`.
pub const ACTUALISER: &str = "\u{e145}";
/// Lucide `hand`.
pub const MAIN: &str = "\u{e1d7}";
/// Lucide `vector-square`.
pub const POIGNEES: &str = "\u{e67c}";
/// Lucide `bring-to-front`.
pub const PREMIER_PLAN: &str = "\u{e4ef}";
/// Lucide `droplets`.
pub const CASCADE: &str = "\u{e0b5}";
/// Lucide `house`.
pub const MAISON: &str = "\u{e0f5}";
/// Lucide `chart-bar`.
pub const BARRE: &str = "\u{e2a2}";
/// Lucide `list-collapse`.
pub const CHOIX: &str = "\u{e59b}";
/// Lucide `scroll-text`.
pub const DEFILER: &str = "\u{e45f}";
/// Lucide `monitor`.
pub const ECRAN: &str = "\u{e11d}";
/// Lucide `anchor`.
pub const ANCRE: &str = "\u{e03f}";
/// Lucide `arrow-up`.
pub const FLECHE_HAUT: &str = "\u{e04a}";
/// Lucide `arrow-down`.
pub const FLECHE_BAS: &str = "\u{e042}";
/// Lucide `eye-off`.
pub const OEIL_BARRE: &str = "\u{e0bb}";
/// Lucide `lock`.
pub const CADENAS: &str = "\u{e10b}";
/// Lucide `link`.
pub const LIEN: &str = "\u{e102}";
/// Lucide `clapperboard`.
pub const SCENE: &str = "\u{e29b}";
/// Lucide `layout-dashboard`.
pub const INTERFACE: &str = "\u{e1c1}";
/// Lucide `crosshair`.
pub const CIBLE: &str = "\u{e0ac}";
/// Lucide `minus`.
pub const LIGNE: &str = "\u{e11c}";
/// Lucide `waves`.
pub const RIVIERE: &str = "\u{e283}";
/// Lucide `zap`.
pub const ECLAIR: &str = "\u{e1b4}";
/// Lucide `map`.
pub const PLAN: &str = "\u{e110}";
/// Lucide `box`.
pub const VUE_3D: &str = "\u{e061}";
/// Lucide `columns-2`.
pub const DIVISE: &str = "\u{e098}";

#[cfg(test)]
mod tests {
    /// Chaque icône est un seul caractère de la zone privée (U+E000 à U+F8FF).
    #[test]
    fn icones_dans_la_zone_privee() {
        for i in [super::ENREGISTRER, super::CARTE, super::PILOTER, super::CIBLE] {
            let c: Vec<char> = i.chars().collect();
            assert_eq!(c.len(), 1);
            assert!(('\u{e000}'..='\u{f8ff}').contains(&c[0]));
        }
    }
}
