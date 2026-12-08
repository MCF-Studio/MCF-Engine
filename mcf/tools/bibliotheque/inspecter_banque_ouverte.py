"""Inventaire de la banque ouverte et sauvegarde locale avant corrections."""
import bpy
import json
from datetime import datetime
from pathlib import Path

scene=bpy.context.scene
racine=Path(__file__).resolve().parents[3]/"mcf/creation_assets/banque_centrale"
dossier=racine/"sauvegardes_locales"
dossier.mkdir(exist_ok=True)
chemin=dossier/("avant_corrections_"+datetime.now().strftime("%Y%m%d_%H%M%S")+".blend")
bpy.data.libraries.write(str(chemin),{scene},fake_user=True,compress=True)
print(json.dumps({"scene":scene.name,"fichier":bpy.data.filepath,"objets":len(scene.objects),
                  "collections":[(c.name,len(c.objects)) for c in scene.collection.children],
                  "selection":[{"nom":o.name,"position":list(o.location),"dimensions":list(o.dimensions)} for o in bpy.context.selected_objects],
                  "sauvegarde":str(chemin)},ensure_ascii=False))
