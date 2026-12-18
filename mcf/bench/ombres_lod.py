"""Contrôle les trois séries de saut_pixels avec MCF_LOD=1, 2 et 3 (1280 × 720)."""
import argparse
from pathlib import Path

import numpy as np
from PIL import Image


def lire(fichier):
    with Image.open(fichier) as image:
        if image.size != (1280, 720):
            raise ValueError(f"{fichier} : résolution attendue 1280 × 720")
        return np.asarray(image.convert("RGB"), dtype=np.int16)


def verifier(dossier):
    for k in range(3):
        nom = f"f{k:03}.png"
        loin, proche, sans = (lire(dossier / str(cas) / nom) for cas in (1, 2, 3))
        ecart = np.any(loin != proche, axis=-1).sum()
        ombre = np.any(np.abs(loin - sans) > 24, axis=-1).sum()
        # Zone de recouvrement des deux panneaux, à gauche du carré blanc.
        plage = loin[300:332, 570:602]
        verts = (plage[:, :, 1] > 150).sum()
        bleus = (plage[:, :, 2] > 150).sum()
        print(f"{nom}, écart {ecart}, ombre {ombre}, vert {verts}, bleu {bleus}")
        if ecart or ombre == 0 or verts != 512 or bleus != 512:
            raise ValueError(f"{nom} : ombre ou fondu de profondeur incorrect")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("dossier", type=Path, help="répertoire parent des captures 1, 2 et 3")
    verifier(cli.parse_args().dossier)
