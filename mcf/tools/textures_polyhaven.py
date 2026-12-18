"""Copie dans l'éditeur les textures Poly Haven (CC0) réellement utilisées, réduites et converties en PNG.

Source : bibliothèque locale (`manifest.json`, 2k JPG). Bevy n'est compilé qu'avec le PNG (pas le JPEG) : convertir
évite de rebâtir tout le moteur. Couleur en 1024 px, normales et ARM (AO / rugosité / métal) en 512 px.

Les revêtements de sol sans motif (`SANS_MOTIF`) sont égalisés : leurs taches plus grandes qu'environ un dixième de
l'image sont retirées de la couleur et des normales. Répétée tous les 2 ou 3 m, une texture tachée dessine sinon une
grille bien visible (bandes sombres) ; les détails fins restent intacts.

Usage : python -I tools/textures_polyhaven.py [dossier_bibliotheque] [rôle ...]
Avec des rôles (ex. `fondation`, `sol/beton`), seules leurs images sont refaites ; SOURCES.md est toujours complet.
"""

import json
import sys
from pathlib import Path

from PIL import Image, ImageFilter, ImageMath, ImageStat

BIBLIO = Path(sys.argv[1] if len(sys.argv) > 1 else "I:/game_dev/assets/MCF-Rp/materials/polyhaven")
SEULEMENT = set(sys.argv[2:])
CIBLE = Path(__file__).resolve().parent.parent / "crates" / "mcf_editor" / "assets" / "textures"

# Rôle dans l'éditeur → slug Poly Haven. Garder en accord avec `conception/textures.rs`.
CHOIX = {
    "herbe": "leafy_grass",
    "terre": "brown_mud_dry",
    "asphalte": "clean_asphalt",
    "trottoir": "concrete_pavement",
    "facade": "plastered_wall",
    "toit": "bitumen",
    "roche": "rock_face",
    # Béton coulé des fondations (jupe, talus, escaliers, rampes), F5 c : lisse, gris neutre proche des soubassements.
    "fondation": "concrete_wall_009",
}
# Peinture du sol (`mcf_carte::peinture::Surface::cle` → slug), dans `textures/sol/<clé>/`. Toutes les couches d'une
# carte ont la même taille : elles forment un tableau de textures. Garder en accord avec `conception/sol_peint.rs`.
SOL = {
    "bitume": "asphalt_02",
    "gravier": "gravel_floor",
    "dalles": "large_grey_tiles",
    "paves": "cobblestone_floor_03",
    "beton": "concrete_pavement_02",
    "terre": "dirt",
    "sable": "dense_sand",
    "quai": "seaworn_stone_tiles",
}
TAILLES = {"diff": 1024, "nor_gl": 512, "arm": 512}
# Revêtements sans motif, égalisés (pas les pavés, dalles, plaques ni pierres : leurs joints sont le motif).
# Garder en accord avec `reglage` dans `conception/sol_peint.rs`.
SANS_MOTIF = {"bitume", "gravier", "terre", "sable"}
# Part des taches retirée (1 = toutes).
PART_EGALISEE = 0.85


def flou_raccordable(image: Image.Image) -> Image.Image:
    """Flou gaussien large d'une texture raccordable : calculé sur l'image répétée 3 × 3 (bords sans couture)."""
    l, h = image.size
    grande = Image.new(image.mode, (3 * l, 3 * h))
    for i in range(3):
        for j in range(3):
            grande.paste(image, (i * l, j * h))
    return grande.filter(ImageFilter.GaussianBlur(l / 10)).crop((l, h, 2 * l, 2 * h))


def egaliser(image: Image.Image, normales: bool) -> Image.Image:
    """Retire les taches basse fréquence. Couleur : chaque canal est divisé par sa moyenne locale (rapportée à la
    moyenne de l'image). Normales : la pente moyenne locale (x, y) est soustraite, z est gardé."""
    flou = flou_raccordable(image)
    moyennes = ImageStat.Stat(image).mean
    canaux = []
    for k, (c, f) in enumerate(zip(image.split(), flou.split())):
        if normales and k == 2:
            canaux.append(c)
            continue
        if normales:
            sortie = ImageMath.lambda_eval(
                lambda a: a["convert"](a["c"] - (a["f"] - 128) * PART_EGALISEE, "L"), c=c, f=f
            )
        else:
            m = moyennes[k]
            sortie = ImageMath.lambda_eval(
                lambda a, m=m: a["convert"](
                    a["float"](a["c"]) * (m * PART_EGALISEE + a["float"](a["f"]) * (1 - PART_EGALISEE))
                    / a["max"](a["float"](a["f"]), 1.0),
                    "L",
                ),
                c=c,
                f=f,
            )
        canaux.append(sortie)
    return Image.merge("RGB", canaux)


def main() -> None:
    manifeste = json.loads((BIBLIO / "manifest.json").read_text(encoding="utf-8"))["materials"]
    par_slug = {m["slug"]: m for m in manifeste} if isinstance(manifeste, list) else manifeste
    credits = []
    roles = [(role, slug, CIBLE / role) for role, slug in CHOIX.items()]
    roles += [(f"sol/{cle}", slug, CIBLE / "sol" / cle) for cle, slug in SOL.items()]
    for role, slug, dossier in roles:
        m = par_slug[slug]
        credits.append(f"| {role} | {m.get('name', slug)} | {m['page']} |")
        if SEULEMENT and role not in SEULEMENT:
            continue
        dossier.mkdir(parents=True, exist_ok=True)
        for carte, taille in TAILLES.items():
            image = Image.open(BIBLIO / m["files"][carte]).convert("RGB")
            image = image.resize((taille, taille), Image.Resampling.LANCZOS)
            if role.removeprefix("sol/") in SANS_MOTIF and role.startswith("sol/") and carte != "arm":
                image = egaliser(image, normales=carte == "nor_gl")
            image.save(dossier / f"{carte}.png", optimize=True)
    (CIBLE / "SOURCES.md").write_text(
        "# Textures de l'éditeur\n\nPoly Haven, licence CC0 (domaine public). Générées par "
        "`tools/textures_polyhaven.py` : ne pas modifier à la main.\n\n| Rôle | Matériau | Page |\n|---|---|---|\n"
        + "\n".join(credits)
        + "\n",
        encoding="utf-8",
    )


if __name__ == "__main__":
    main()
