"""Écrit la palette des biomes de l'onglet Nature (`mcf_editor/assets/nature/biomes.json`).

Source unique des réglages : modifier ce script, le relancer, commiter les deux fichiers.
Modèles : packs `nature` et `nature_biomes` de la bibliothèque d'assets (voir mcf/docs/vegetation.md).
"""
import json
import sys
from pathlib import Path

SORTIE = Path(__file__).resolve().parents[2] / "crates/mcf_editor/assets/nature/biomes.json"


def plante(modele, sorte, poids, echelle, espacement, collision, distance, pente=0.9, alt=(0.0, 2500.0)):
    if isinstance(collision, float):
        collision = {"tronc": {"rayon_m": collision}}
    return {
        "modele": modele, "sorte": sorte, "poids": poids, "echelle": list(echelle),
        "pente_max": pente, "altitude_m": list(alt), "espacement_m": espacement,
        "collision": collision, "distance_m": distance,
    }


def strate(couche, densite, bosquets, plantes):
    echelle, clairieres, reste = bosquets
    return {"couche": couche, "densite_ha": densite,
            "bosquets": {"echelle_m": echelle, "clairieres": clairieres, "densite_clairiere": reste},
            "plantes": plantes}


ARBRE, ARBUSTE, HERBE = "arbre", "arbuste", "herbe"
LOIN, MOYEN, PRES, TRES_PRES = 1500.0, 400.0, 120.0, 70.0

herbes_vertes = [
    plante("rtl_graminees", HERBE, 4, (0.8, 1.2), 0.9, "aucune", TRES_PRES, 1.4),
    plante("rtl_herbe_verte", HERBE, 4, (0.8, 1.2), 0.8, "aucune", TRES_PRES, 1.4),
    plante("rtl_touffe", HERBE, 3, (0.8, 1.3), 0.6, "aucune", TRES_PRES, 1.4),
    plante("rtl_prairie_large", HERBE, 2, (0.9, 1.1), 1.4, "aucune", TRES_PRES, 1.2),
]
fleurs = [
    plante("rtl_marguerites", HERBE, 1, (0.8, 1.2), 1.2, "aucune", PRES, 1.0),
    plante("rtl_coquelicots", HERBE, 1, (0.8, 1.2), 1.2, "aucune", PRES, 1.0),
    plante("rtl_bleuets", HERBE, 1, (0.8, 1.2), 1.2, "aucune", PRES, 1.0),
    plante("rtl_boutons_or", HERBE, 1, (0.8, 1.2), 1.0, "aucune", PRES, 1.0),
    plante("rtl_mauves", HERBE, 0.6, (0.8, 1.2), 1.2, "aucune", PRES, 1.0),
]

biomes = {
    "campagne": {
        "nom": "Campagne / forêt", "vignette": "rtl_chene", "arret_neige": True,
        "strates": [
            strate("foret", 240.0, (120.0, 0.3, 0.12), [
                plante("rtl_chene", ARBRE, 5, (0.85, 1.15), 7.0, 0.45, LOIN),
                plante("rtl_chene_vieux", ARBRE, 1, (0.85, 1.1), 12.0, 0.7, LOIN),
                plante("rtl_chene_jeune", ARBRE, 3, (0.8, 1.2), 4.0, 0.2, LOIN),
                plante("rtl_chene_automne", ARBRE, 1.5, (0.85, 1.15), 7.0, 0.45, LOIN),
                plante("rtl_feuillu", ARBRE, 3, (0.85, 1.15), 6.0, 0.35, LOIN),
                plante("rtl_peuplier", ARBRE, 1, (0.85, 1.15), 5.0, 0.35, LOIN, 0.6, (0.0, 900.0)),
                plante("rtl_epicea", ARBRE, 1.5, (0.85, 1.15), 5.0, 0.35, LOIN, 1.0, (300.0, 2500.0)),
            ]),
            strate("maquis", 260.0, (60.0, 0.25, 0.3), [
                plante("rtl_troene", ARBUSTE, 2, (0.8, 1.2), 2.5, "ralentit", MOYEN, 1.0),
                plante("rtl_fourre", ARBUSTE, 1.5, (0.8, 1.2), 3.5, "ralentit", MOYEN, 1.0),
                plante("rtl_buisson_bas", ARBUSTE, 2, (0.8, 1.2), 1.8, "ralentit", MOYEN, 1.0),
                plante("rtl_fougere", HERBE, 3, (0.8, 1.2), 1.4, "aucune", PRES, 1.2),
                plante("rtl_fougere_basse", HERBE, 3, (0.8, 1.2), 1.0, "aucune", PRES, 1.2),
                plante("rtl_pierre", ARBUSTE, 0.5, (0.7, 1.4), 1.5, "aucune", MOYEN, 2.0),
            ]),
            strate("herbe", 900.0, (30.0, 0.2, 0.4), herbes_vertes),
        ],
    },
    "prairie": {
        "nom": "Prairie", "vignette": "rtl_prairie_large", "arret_neige": True,
        "strates": [
            strate("foret", 3.0, (200.0, 0.5, 0.0), [
                plante("rtl_chene_vieux", ARBRE, 2, (0.85, 1.1), 20.0, 0.7, LOIN),
                plante("rtl_feuillu", ARBRE, 1, (0.85, 1.15), 15.0, 0.35, LOIN),
            ]),
            strate("maquis", 25.0, (80.0, 0.5, 0.1), [
                plante("rtl_buisson_bas", ARBUSTE, 2, (0.8, 1.2), 3.0, "ralentit", MOYEN, 1.0),
                plante("rtl_troene", ARBUSTE, 1, (0.8, 1.2), 3.0, "ralentit", MOYEN, 1.0),
            ]),
            strate("herbe", 1400.0, (25.0, 0.15, 0.5), herbes_vertes + fleurs),
        ],
    },
    "bord_de_route": {
        "nom": "Bord de route", "vignette": "rtl_herbe_seche", "arret_neige": True,
        "strates": [
            strate("maquis", 40.0, (40.0, 0.4, 0.1), [
                plante("rtl_buisson_roux", ARBUSTE, 2, (0.7, 1.1), 2.5, "ralentit", MOYEN, 1.0),
                plante("rtl_buisson_bas", ARBUSTE, 2, (0.7, 1.1), 2.0, "ralentit", MOYEN, 1.0),
                plante("rtl_pierre", ARBUSTE, 1, (0.6, 1.2), 1.5, "aucune", MOYEN, 2.0),
            ]),
            strate("herbe", 1100.0, (20.0, 0.2, 0.4), [
                plante("rtl_herbe_seche", HERBE, 4, (0.8, 1.2), 0.8, "aucune", TRES_PRES, 1.4),
                plante("rtl_graminees", HERBE, 3, (0.8, 1.2), 0.9, "aucune", TRES_PRES, 1.4),
                plante("rtl_touffe", HERBE, 2, (0.8, 1.3), 0.6, "aucune", TRES_PRES, 1.4),
                plante("rtl_coquelicots", HERBE, 0.6, (0.8, 1.2), 1.2, "aucune", PRES, 1.0),
                plante("rtl_mauves", HERBE, 0.4, (0.8, 1.2), 1.2, "aucune", PRES, 1.0),
            ]),
        ],
    },
    "desert": {
        "nom": "Désert", "vignette": "rtl_saguaro", "arret_neige": True,
        "strates": [
            strate("foret", 12.0, (150.0, 0.4, 0.2), [
                plante("rtl_saguaro", ARBRE, 3, (0.8, 1.2), 9.0, 0.35, LOIN, 0.8),
                plante("rtl_cierge", ARBRE, 2, (0.8, 1.2), 4.0, 0.15, MOYEN, 0.8),
                plante("rtl_arbre_sec", ARBRE, 1.5, (0.8, 1.2), 10.0, 0.2, LOIN, 0.8),
                plante("rtl_palmier_bas", ARBRE, 0.4, (0.85, 1.15), 8.0, 0.25, LOIN, 0.4),
                plante("rtl_cheminee", ARBUSTE, 0.15, (0.8, 1.2), 25.0, 2.2, LOIN, 0.6),
            ]),
            strate("maquis", 80.0, (60.0, 0.35, 0.2), [
                plante("rtl_agave", ARBUSTE, 2, (0.8, 1.2), 2.5, "ralentit", MOYEN, 1.0),
                plante("rtl_agaves", ARBUSTE, 1, (0.8, 1.2), 3.0, "ralentit", MOYEN, 1.0),
                plante("rtl_opuntia", ARBUSTE, 1.5, (0.8, 1.2), 2.0, "ralentit", MOYEN, 1.0),
                plante("rtl_armoise", ARBUSTE, 3, (0.8, 1.2), 2.2, "ralentit", MOYEN, 1.0),
                plante("rtl_broussaille", ARBUSTE, 2, (0.8, 1.2), 1.6, "ralentit", MOYEN, 1.0),
                plante("rtl_gres", ARBUSTE, 0.6, (0.6, 1.3), 4.0, 1.0, MOYEN, 2.0),
                plante("rtl_cailloux", ARBUSTE, 1, (0.7, 1.3), 3.0, "aucune", MOYEN, 2.0),
            ]),
            strate("herbe", 250.0, (40.0, 0.35, 0.2), [
                plante("rtl_stipe", HERBE, 3, (0.8, 1.2), 1.0, "aucune", TRES_PRES, 1.4),
                plante("rtl_immortelles", HERBE, 1, (0.8, 1.2), 1.2, "aucune", PRES, 1.2),
                plante("rtl_herbe_seche", HERBE, 1, (0.6, 1.0), 1.0, "aucune", TRES_PRES, 1.4),
            ]),
        ],
    },
    "montagne": {
        # Sapins et genévrier du pack nature_biomes retirés : leur texture givre.png n'a pas d'origine documentée
        # (décision de Boss, 2026-12-15). Épicéas du pack nature à la place.
        "nom": "Neige / montagne", "vignette": "rtl_epicea", "arret_neige": False,
        "strates": [
            strate("foret", 200.0, (100.0, 0.35, 0.1), [
                plante("rtl_epicea", ARBRE, 4, (0.85, 1.15), 6.0, 0.4, LOIN, 1.1),
                plante("rtl_epicea_dense", ARBRE, 3, (0.85, 1.15), 6.0, 0.4, LOIN, 1.1),
                plante("rtl_epicea_jeune", ARBRE, 2, (0.8, 1.2), 3.0, 0.15, LOIN, 1.2),
                plante("rtl_meleze_sec", ARBRE, 1, (0.85, 1.15), 6.0, 0.3, LOIN, 1.0),
            ]),
            strate("maquis", 60.0, (60.0, 0.3, 0.2), [
                plante("rtl_saule_nain", ARBUSTE, 2, (0.8, 1.2), 2.0, "ralentit", MOYEN, 1.2),
                plante("rtl_granite_neige", ARBUSTE, 0.6, (0.6, 1.3), 6.0, 1.3, LOIN, 3.0),
                plante("rtl_pierres_neige", ARBUSTE, 1, (0.7, 1.3), 3.0, "aucune", MOYEN, 3.0),
                plante("rtl_congere", ARBUSTE, 0.4, (0.7, 1.3), 10.0, "aucune", MOYEN, 0.6),
            ]),
            strate("herbe", 400.0, (30.0, 0.3, 0.3), [
                plante("rtl_carex", HERBE, 3, (0.8, 1.2), 0.8, "aucune", TRES_PRES, 1.4),
                plante("rtl_saxifrages", HERBE, 1, (0.8, 1.2), 1.0, "aucune", PRES, 1.4),
            ]),
        ],
    },
}

texte = json.dumps({"format": "mcfbiomes", "version": 1, "biomes": biomes}, ensure_ascii=False, indent=1) + "\n"
SORTIE.write_text(texte, encoding="utf-8")
print(f"{SORTIE} : {len(biomes)} biomes, {sum(len(p['plantes']) for b in biomes.values() for p in b['strates'])} plantes")
