"""Contrôle du banc réduit en foule dense à 80 et 100 bots, sans dépendance externe.

Accepte les dossiers de paliers.ps1 ou un journal de paliers.sh. Les lignes RESULTAT
et BOTS doivent former des paires. Pour chaque configuration, les deux charges
sont obligatoires à la fréquence demandée. Tous les passages sont vérifiés.
"""

import argparse
import math
from pathlib import Path


def champs(ligne):
    return dict(mot.split("=", 1) for mot in ligne.split()[1:] if "=" in mot)


def passages(lignes):
    serveur = None
    for ligne in lignes:
        if ligne.startswith("RESULTAT "):
            if serveur is not None or "ECHEC" in ligne:
                raise ValueError("connexion refusée ou bilan des bots manquant")
            serveur = champs(ligne)
        elif ligne.startswith("BOTS "):
            bots = champs(ligne)
            if serveur is None or any(serveur[k] != bots[k] for k in ("clients", "hz")):
                raise ValueError("bilans serveur et bots non appariés")
            yield serveur, bots
            serveur = None
    if serveur is not None:
        raise ValueError("bilan des bots manquant")


def lire(source):
    if source.is_file():
        yield from passages(source.read_text(encoding="utf-8-sig").splitlines())
        return
    fichiers = sorted(source.glob("*-serveur.log"))
    if not fichiers:
        raise ValueError(f"{source} ne contient aucun journal serveur")
    for fichier in fichiers:
        bots = fichier.with_name(fichier.name.removesuffix("-serveur.log") + "-bots.log")
        lignes = fichier.read_text(encoding="utf-8-sig").splitlines()
        lignes += bots.read_text(encoding="utf-8-sig").splitlines()
        (paire,) = passages(lignes)
        yield paire


def nombre(donnees, nom):
    valeur = float(donnees[nom])
    if not math.isfinite(valeur) or valeur < 0:
        raise ValueError(f"mesure invalide pour {nom}")
    return valeur


def verifier(serveur, bots):
    n, hz = int(serveur["clients"]), int(serveur["hz"])
    if n not in (80, 100) or hz not in (30, 60) or nombre(serveur, "etalement_m") != 0:
        raise ValueError("ce contrôle attend une foule dense à 80 ou 100 bots, à 30 ou 60 Hz")
    problemes = []
    for source, noms in (
        (serveur, ("connectes_min", "avatars")),
        (bots, ("crees", "connectes", "avatars_vus_min")),
    ):
        for nom in noms:
            if int(source[nom]) != n:
                problemes.append(nom)
    if nombre(serveur, "duree_s") < 30:
        problemes.append("moins de 30 s")
    if nombre(serveur, "entrees") == 0 or int(serveur["rejetees"]) != 0:
        problemes.append("entrées")
    ticks = int(serveur["ticks"])
    if ticks <= 0 or not 0 <= int(serveur["hors_budget"]) <= ticks:
        raise ValueError("compte de ticks invalide")
    if nombre(serveur, "ticks_par_s") < hz or ticks < 30 * hz:
        problemes.append("fréquence")
    p99 = nombre(serveur, "tick_p99_ms")
    debit = nombre(serveur, "desc_ko_s_moy")
    if not 0 < p99 < 500 / hz:
        problemes.append("p99")
    if not 0 < debit < 40:
        problemes.append("débit")
    return problemes


def bilan(paires, frequence):
    charges = {}
    ok = True
    for s, b in paires:
        hz = int(s["hz"])
        if hz != frequence:
            continue
        n = int(s["clients"])
        profil = (s["pertinence"], s["paliers"], s["quantification"])
        charges.setdefault(profil, set()).add(n)
        defauts = verifier(s, b)
        etat = ", ".join(defauts) if defauts else "OK"
        print(f"{n} bots à {hz} Hz, pertinence {profil[0]}, paliers {profil[1]}, "
              f"quantification {profil[2]}, p99 {s['tick_p99_ms']} ms, "
              f"{s['desc_ko_s_moy']} ko/s, hors budget {s['hors_budget']}/{s['ticks']} — {etat}")
        if defauts:
            ok = False
    if not charges or any(v != {80, 100} for v in charges.values()):
        raise ValueError(f"les deux charges à {frequence} Hz sont requises par configuration")
    return ok


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("sources", type=Path, nargs="+")
    cli.add_argument("--hz", type=int, choices=(30, 60), default=30)
    args = cli.parse_args()
    try:
        reussi = bilan((paire for source in args.sources for paire in lire(source)), args.hz)
    except (ValueError, KeyError, OSError) as erreur:
        cli.error(str(erreur))
    raise SystemExit(0 if reussi else 1)
