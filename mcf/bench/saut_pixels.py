"""Compare les PNG de saut_pixels, sans sauter une image manquante (Pillow et NumPy)."""
import argparse
from pathlib import Path

import numpy as np
from PIL import Image


def lire(fichier):
    with Image.open(fichier) as image:
        rgb = np.asarray(image.convert("RGB"), dtype=np.int16)
        gris = np.asarray(image.convert("L"), dtype=np.int16)
    # Repère blanc ramené à ~196 par le rendu, fond et témoins colorés exclus.
    bas = rgb.min(axis=2)
    y, x = np.where((bas > 150) & (rgb.max(axis=2) - bas < 12))
    if not len(x):
        raise ValueError(f"{fichier} : repère absent")
    poids = rgb[y, x].mean(axis=1) - 150
    return np.average([x, y], axis=1, weights=poids), gris


def comparer(origine, loin, nombre):
    noms = [f"f{k:03}.png" for k in range(nombre)]
    for dossier in (origine, loin):
        if nombre < 2 or set(noms) != {p.name for p in dossier.glob("f*.png")}:
            raise ValueError(f"{dossier} : série incomplète ou images en trop")
    ecarts, differences = [], []
    for nom in noms:
        a, ga = lire(origine / nom)
        b, gb = lire(loin / nom)
        if ga.shape != gb.shape:
            raise ValueError(f"{nom} : tailles différentes")
        ecarts.append(b - a)
        differences.append((np.abs(ga - gb) > 24).mean())
    sauts = np.linalg.norm(np.diff(ecarts, axis=0), axis=1)
    print(f"{nombre} images, saut moyen {sauts.mean():.5f} px, maximum {sauts.max():.5f} px,"
          f" pixels d'écart > 24 en moyenne {100*np.mean(differences):.5f} %")
    return sauts.mean()


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("origine", type=Path)
    cli.add_argument("loin", type=Path)
    cli.add_argument("--images", type=int, default=60)
    cli.add_argument("--seuil", type=float, help="échoue si le saut moyen atteint ce seuil en pixels")
    args = cli.parse_args()
    saut = comparer(args.origine, args.loin, args.images)
    if args.seuil is not None and not saut < args.seuil:
        raise SystemExit(1)
