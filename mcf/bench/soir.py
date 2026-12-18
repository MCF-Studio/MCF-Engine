"""Compare les PNG de demo_ambiance ville, jour 172, un fichier par quart d'heure."""
import argparse
from pathlib import Path

import numpy as np
from PIL import Image


def lire(dossier, quart):
    chemin = dossier / f"{quart}.png"
    with Image.open(chemin) as image:
        if image.size != (960, 540):
            raise ValueError(f"{chemin} doit mesurer 960 × 540")
        return np.asarray(image.convert("RGB"), dtype=np.float32)


def mesurer(rgb):
    # Luma des pixels sRGB après affichage, sur 255. Bandes fixes de la vue ville.
    y = rgb @ np.array([0.2126, 0.7152, 0.0722], dtype=np.float32)
    return y[:130].mean(), y[215:310].mean(), y[420:].mean(), 100 * (y[:130] > 245).mean()


def comparer(avant, apres):
    print("heure,ciel_avant,ciel_apres,ville_avant,ville_apres,sol_avant,sol_apres,"
          "ciel_clair_pct_avant,ciel_clair_pct_apres,ecart_rvb_moyen")
    reference = {}
    resultat = {}
    for q in [0, *range(72, 85)]:
        a, b = lire(avant, q), lire(apres, q)
        reference[q], resultat[q] = mesurer(a), mesurer(b)
        champs = [v for paire in zip(reference[q], resultat[q]) for v in paire]
        champs.append(np.abs(a - b).mean())
        print(f"{q // 4:02d}:{q % 4 * 15:02d}," + ",".join(f"{v:.4f}" for v in champs))
    if not resultat[0][1] < resultat[80][1] < resultat[72][1]:
        raise ValueError("À 20 h, la ville doit être plus claire qu’à minuit et plus sombre qu’à 18 h")
    if resultat[80][3] > reference[80][3]:
        raise ValueError("La part de ciel presque blanc augmente à 20 h")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("avant", type=Path)
    cli.add_argument("apres", type=Path)
    args = cli.parse_args()
    comparer(args.avant, args.apres)
