"""Ajoute au catalogue de l'éditeur les modèles nature utilisés par les palettes, et copie leurs GLB (3 LOD) et vignettes."""
# Usage : python importer.py <biomes.json> <bibliotheque.json> <dossier assets/bibliotheque hors git> <pack nature> <pack nature_biomes>
import json, shutil, sys
from pathlib import Path
palettes = json.loads(Path(sys.argv[1]).read_text(encoding="utf-8"))
catalogue_p = Path(sys.argv[2]); dest = Path(sys.argv[3]); packs = [Path(p) for p in sys.argv[4:]]
utilises = {pl["modele"] for b in palettes["biomes"].values() for s in b["strates"] for pl in s["plantes"]} | {b["vignette"] for b in palettes["biomes"].values()}
cat = json.loads(catalogue_p.read_text(encoding="utf-8"))
deja = {o["id"] for s in cat["sections"] for f in s["familles"] for o in f["objets"]}
section = next((s for s in cat["sections"] if s["id"] == "nature"), None)
if section is None:
    section = {"id": "nature", "nom": "Campagne et nature", "icone": "🌿", "familles": []}
    cat["sections"].append(section)
copies = octets = 0
trouves = set()
for pack in packs:
    biblio = json.loads((pack / "bibliotheque.json").read_text(encoding="utf-8"))
    manif = {o["id"]: o for o in json.loads((pack / "manifest.json").read_text(encoding="utf-8"))["objets"]}
    for sec in biblio["sections"]:
        for fam in sec["familles"]:
            objets = [o for o in fam["objets"] if o["id"] in utilises and o["id"] not in deja]
            if not objets:
                continue
            cible = next((f for f in section["familles"] if f["id"] == fam["id"]), None)
            if cible is None:
                cible = {"id": fam["id"], "nom": fam["nom"], "objets": []}
                section["familles"].append(cible)
            for o in objets:
                cible["objets"].append({"id": o["id"], "nom": o["nom"], "fichier": o["fichier"], "mots": o["mots"]})
                deja.add(o["id"]); trouves.add(o["id"])
                dossier = Path(o["fichier"]).parent
                for lod in manif[o["id"]]["lods"]:
                    s = pack / dossier / lod["fichier"]; d = dest / dossier / lod["fichier"]
                    if d.exists() and d.stat().st_size != s.stat().st_size:
                        raise SystemExit(f"conflit : {d} existe déjà, différent")
                    d.parent.mkdir(parents=True, exist_ok=True); shutil.copy2(s, d); copies += 1; octets += s.stat().st_size
                v = pack / "_vignettes" / (o["id"] + ".png")
                if v.exists():
                    (dest / "_vignettes").mkdir(exist_ok=True); shutil.copy2(v, dest / "_vignettes" / v.name); copies += 1; octets += v.stat().st_size
manque = utilises - deja
if manque:
    raise SystemExit(f"modèles introuvables : {sorted(manque)}")
catalogue_p.write_text(json.dumps(cat, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
print(f"{len(trouves)} modèles ajoutés, {copies} fichiers copiés, {octets/1e6:.1f} Mo")
