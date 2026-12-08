"""Installe la banque originale sans remplacer les anciens modèles de banque."""
import json
import shutil
from pathlib import Path
from batiments import lire, mesurer

SOURCE=Path(__file__).resolve().parents[3]/"mcf/creation_assets/banque_centrale"
IDENTIFIANT="banque_centrale_tolosa"
RELATIF="buildings/MCF/banque_centrale_tolosa/banque_centrale_tolosa.glb"


def ajouter_banque(catalogue,dest,dry_run=False):
    modele=SOURCE/(IDENTIFIANT+".glb")
    if not modele.is_file(): return []
    objet={"id":IDENTIFIANT,"nom":"Banque centrale de Tolosa · 4 niveaux",
           "fichier":RELATIF,"mots":["banque","centrale","tolosa","mcf","sous-sol","tresorerie"]}
    for section in catalogue["sections"]:
        for famille in section["familles"]:
            famille["objets"]=[o for o in famille["objets"] if o["id"]!=IDENTIFIANT]
    section=next(s for s in catalogue["sections"] if s["id"]=="batiments")
    famille=next(f for f in section["familles"] if f["nom"]=="Banque")
    famille["objets"].append(objet)
    famille["objets"].sort(key=lambda o:o["nom"].lower())
    doc,_=lire(modele); bas,haut=mesurer(doc)
    fiche={"id":IDENTIFIANT,"nom":"Banque centrale de Tolosa","famille":"services","fichier":RELATIF,
           "largeur_m":round(haut[0]-bas[0],3),"profondeur_m":round(haut[2]-bas[2],3),
           "hauteur_m":round(haut[1],3),"centre_m":[round((haut[0]+bas[0])/2,3),round((haut[2]+bas[2])/2,3)]}
    if not dry_run:
        for racine in (dest,dest.parent/"batiments"):
            cible=racine/RELATIF
            if not cible.resolve().is_relative_to(racine.resolve()): raise ValueError("Destination de banque hors catalogue")
            cible.parent.mkdir(parents=True,exist_ok=True)
            shutil.copy2(modele,cible)
        chemin=dest.parent/"batiments/catalogue.json"
        bati=json.loads(chemin.read_text(encoding="utf-8"))
        bati["fiches"]=[f for f in bati["fiches"] if f["id"]!=IDENTIFIANT]+[fiche]
        chemin.write_text(json.dumps(bati,ensure_ascii=False,indent=2)+"\n",encoding="utf-8")
        vignette=SOURCE/"01_facade.png"
        if vignette.is_file():
            (dest/"_vignettes").mkdir(parents=True,exist_ok=True)
            shutil.copy2(vignette,dest/"_vignettes"/(IDENTIFIANT+".png"))
    return ["Création MCF : Banque centrale de Tolosa, quatre niveaux, origine au RDC"]
