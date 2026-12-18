"""Répare les GLB dont une scène n'a pas de champ `nodes` (refusés par le chargeur glTF de Bevy : « missing field
`nodes` »). Cas des créations MCF exportées de Blender avec plusieurs scènes vides (décision de Boss, 18/12).

- Garde seulement les scènes qui ont au moins un nœud ; recalcule l'index `scene` (scène par défaut).
- Ne touche pas au bloc binaire (BIN) : il est recopié octet pour octet. Seul le bloc JSON est réécrit.
- Garde l'original à côté (`<nom>.glb.avant-reparation`), sans jamais l'écraser s'il existe déjà.
- Contrôle après écriture : relecture, toutes les scènes ont des nœuds, index valide, BIN identique.
- Refuse un fichier qui n'est pas un GLB 2.0 bien formé, ou dont aucune scène n'a de nœud.

Usage : python reparer_scenes_vides.py <fichier.glb | dossier> ... [--ecrire]
Sans --ecrire : liste ce qui serait réparé, n'écrit rien.
"""

from __future__ import annotations

import argparse
import json
import shutil
import struct
import sys
from pathlib import Path

MAGIE = 0x46546C67  # « glTF »
JSON_ = 0x4E4F534A
BIN_ = 0x004E4942


def lire(octets: bytes) -> tuple[dict, bytes | None]:
    """Découpe un GLB 2.0 : (document JSON, bloc BIN ou None). Lève ValueError s'il est mal formé."""
    if len(octets) < 20:
        raise ValueError("trop court")
    magie, version, total = struct.unpack_from("<III", octets, 0)
    if magie != MAGIE or version != 2:
        raise ValueError("pas un GLB 2.0")
    if total != len(octets):
        raise ValueError(f"longueur annoncée {total}, réelle {len(octets)}")
    pos, doc, binaire = 12, None, None
    while pos < total:
        if pos + 8 > total:
            raise ValueError("en-tête de bloc tronqué")
        longueur, genre = struct.unpack_from("<II", octets, pos)
        debut, fin = pos + 8, pos + 8 + longueur
        if fin > total:
            raise ValueError("bloc tronqué")
        if genre == JSON_ and doc is None:
            doc = json.loads(octets[debut:fin].decode("utf-8"))
        elif genre == BIN_ and binaire is None:
            binaire = octets[debut:fin]
        pos = fin
    if not isinstance(doc, dict):
        raise ValueError("bloc JSON absent")
    return doc, binaire


def ecrire(doc: dict, binaire: bytes | None) -> bytes:
    texte = json.dumps(doc, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
    texte += b" " * (-len(texte) % 4)
    blocs = struct.pack("<II", len(texte), JSON_) + texte
    if binaire is not None:
        blocs += struct.pack("<II", len(binaire), BIN_) + binaire
    return struct.pack("<III", MAGIE, 2, 12 + len(blocs)) + blocs


def reparer(doc: dict) -> dict | None:
    """Document sans scènes vides, ou None s'il n'y a rien à changer. ValueError si aucune scène n'a de nœud."""
    scenes = doc.get("scenes")
    if not isinstance(scenes, list):
        return None
    pleines = [i for i, s in enumerate(scenes) if isinstance(s, dict) and s.get("nodes")]
    if len(pleines) == len(scenes):
        return None
    if not pleines:
        raise ValueError("aucune scène n'a de nœud")
    nouveau = dict(doc)
    nouveau["scenes"] = [scenes[i] for i in pleines]
    ancienne = doc.get("scene")
    nouveau["scene"] = pleines.index(ancienne) if ancienne in pleines else 0
    return nouveau


def traiter(chemin: Path, ecrire_fichier: bool) -> str:
    octets = chemin.read_bytes()
    doc, binaire = lire(octets)
    nouveau = reparer(doc)
    if nouveau is None:
        return f"déjà bon : {chemin}"
    retirees = len(doc["scenes"]) - len(nouveau["scenes"])
    if not ecrire_fichier:
        return f"à réparer : {chemin} ({retirees} scène(s) vide(s))"
    sortie = ecrire(nouveau, binaire)
    # Contrôle avant de remplacer quoi que ce soit.
    doc2, binaire2 = lire(sortie)
    if binaire2 != binaire or reparer(doc2) is not None or not (0 <= doc2["scene"] < len(doc2["scenes"])):
        raise ValueError("contrôle après réparation en échec")
    sauvegarde = chemin.with_name(chemin.name + ".avant-reparation")
    if not sauvegarde.exists():
        shutil.copy2(chemin, sauvegarde)
    temporaire = chemin.with_name(chemin.name + ".tmp")
    temporaire.write_bytes(sortie)
    temporaire.replace(chemin)
    return f"réparé : {chemin} ({retirees} scène(s) vide(s) retirée(s))"


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("chemins", nargs="+", type=Path)
    ap.add_argument("--ecrire", action="store_true")
    a = ap.parse_args()
    fichiers: list[Path] = []
    for c in a.chemins:
        fichiers += sorted(c.rglob("*.glb")) if c.is_dir() else [c]
    erreurs = 0
    for f in fichiers:
        if f.is_symlink():
            print(f"ignoré (lien) : {f}")
            continue
        try:
            print(traiter(f, a.ecrire))
        except (ValueError, OSError, json.JSONDecodeError, UnicodeDecodeError) as e:
            erreurs += 1
            print(f"refusé : {f} : {e}")
    return 1 if erreurs else 0


if __name__ == "__main__":
    sys.exit(main())
