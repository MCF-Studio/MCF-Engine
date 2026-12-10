"""Assemble la planche des LOD (E-41 b) : une ligne par bâtiment, colonnes LOD0 / LOD1 / LOD2.

Usage : python -I assembler.py <dossier des captures> <planche.png> [largeur d'une vignette, défaut 640]
Entrée : les <nom>_lod<n>.png de planche.sh (ordre de batiments.txt, à côté de ce script).
"""

import sys
from pathlib import Path

from PIL import Image, ImageDraw


def noms(fichier: Path) -> list[str]:
    sortie = []
    for ligne in fichier.read_text(encoding="utf-8").splitlines():
        ligne = ligne.strip()
        if ligne and not ligne.startswith("#"):
            sortie.append(ligne.split()[0])
    return sortie


def main() -> int:
    if len(sys.argv) not in (3, 4):
        print(__doc__, file=sys.stderr)
        return 2
    captures, planche = Path(sys.argv[1]), Path(sys.argv[2])
    largeur = int(sys.argv[3]) if len(sys.argv) == 4 else 640
    lignes = noms(Path(__file__).with_name("batiments.txt"))
    vignettes = {}
    for nom in lignes:
        for n in range(3):
            chemin = captures / f"{nom}_lod{n}.png"
            if not chemin.is_file():
                print(f"capture absente : {chemin}", file=sys.stderr)
                return 1
            im = Image.open(chemin).convert("RGB")
            hauteur = round(im.height * largeur / im.width)
            vignettes[(nom, n)] = im.resize((largeur, hauteur), Image.Resampling.LANCZOS)
    h = max(v.height for v in vignettes.values())
    marge = 24
    sortie = Image.new("RGB", (3 * largeur, len(lignes) * (h + marge)), (24, 24, 24))
    dessin = ImageDraw.Draw(sortie)
    for i, nom in enumerate(lignes):
        y = i * (h + marge)
        for n in range(3):
            sortie.paste(vignettes[(nom, n)], (n * largeur, y + marge))
            dessin.text((n * largeur + 6, y + 6), f"{nom} - LOD{n}", fill=(255, 255, 255))
    sortie.save(planche)
    print(f"planche : {planche} ({sortie.width} x {sortie.height})")
    return 0


if __name__ == "__main__":
    sys.exit(main())
