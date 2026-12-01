"""Copie dans l'éditeur le pack de marqueurs MCF (icônes blanches, recolorées à l'affichage).

Source : `I:/Aa_MCF_Studio/assets/markers` (catalogue.json + atlas/marqueurs_64.png). Seuls l'atlas 64 px, un
catalogue compact et la licence Lucide sont copiés (la notice du pack demande de garder la licence avec les assets).

Usage : python -I tools/marqueurs_pack.py [dossier_du_pack]
"""

import json
import shutil
import sys
from pathlib import Path

PACK = Path(sys.argv[1] if len(sys.argv) > 1 else "I:/Aa_MCF_Studio/assets/markers")
CIBLE = Path(__file__).resolve().parent.parent / "crates" / "mcf_editor" / "assets" / "marqueurs"
TAILLE = 64


def main() -> None:
    catalogue = json.loads((PACK / "catalogue.json").read_text(encoding="utf-8"))
    atlas = json.loads((PACK / "atlas" / f"marqueurs_{TAILLE}.json").read_text(encoding="utf-8"))
    sprites = atlas["sprites"]
    icones = []
    for i in catalogue["icons"]:
        s = sprites[i["id"]]
        icones.append(
            {
                "id": i["id"],
                "nom": i["label"],
                "categorie": i["category"],
                "x": s["x"],
                "y": s["y"],
                "l": s["width"],
                "h": s["height"],
            }
        )
    sortie = {
        "format": "mcfmarqueurs",
        "version": 1,
        "atlas": [atlas["width"], atlas["height"]],
        "categories": [{"id": k, "nom": v} for k, v in catalogue["categories"].items()],
        "icones": icones,
    }
    CIBLE.mkdir(parents=True, exist_ok=True)
    (CIBLE / "catalogue.json").write_text(json.dumps(sortie, ensure_ascii=False, indent=1), encoding="utf-8")
    shutil.copyfile(PACK / "atlas" / f"marqueurs_{TAILLE}.png", CIBLE / "atlas.png")
    shutil.copyfile(PACK / "sources" / "LICENSE-LUCIDE.txt", CIBLE / "LICENSE-LUCIDE.txt")
    (CIBLE / "SOURCES.md").write_text(
        "# Marqueurs de l'éditeur\n\n"
        f"Pack « {catalogue['name']} » v{catalogue['version']} ({catalogue['count']} icônes blanches, recolorées à "
        "l'affichage), généré par MCF Studio. Base vectorielle Lucide (ISC) et éléments Feather (MIT) : garder "
        "`LICENSE-LUCIDE.txt` avec toute distribution. Copié par `tools/marqueurs_pack.py` : ne pas modifier à "
        "la main.\n",
        encoding="utf-8",
    )
    print(f"{len(icones)} icônes, {len(sortie['categories'])} catégories -> {CIBLE}")


if __name__ == "__main__":
    main()
