"""Contrôle visuel : façade, hall et vues ouvertes des quatre niveaux de la banque."""
import bpy
import json
import math
from pathlib import Path
from mathutils import Vector

SORTIE=Path(__file__).resolve().parents[3]/"mcf/creation_assets/banque_centrale"
scene=bpy.context.scene
scene.render.engine="CYCLES"
scene.cycles.samples=24
scene.cycles.use_denoising=True
try:
    prefs=bpy.context.preferences.addons["cycles"].preferences
    prefs.compute_device_type="OPTIX"; prefs.get_devices()
    for appareil in prefs.devices: appareil.use=appareil.type!="CPU"
    scene.cycles.device="GPU"
except Exception:
    scene.cycles.device="CPU"
scene.render.resolution_x=1400; scene.render.resolution_y=900; scene.render.resolution_percentage=100
scene.render.image_settings.file_format="PNG"
scene.world=bpy.data.worlds.new("BANK_Ciel_apercu"); scene.world.use_nodes=True
scene.world.node_tree.nodes.clear()
fond=scene.world.node_tree.nodes.new("ShaderNodeBackground")
sortie=scene.world.node_tree.nodes.new("ShaderNodeOutputWorld")
scene.world.node_tree.links.new(fond.outputs[0],sortie.inputs[0]); fond.inputs[0].default_value=(.55,.65,.8,1); fond.inputs[1].default_value=.5
scene.view_settings.view_transform="AgX"
collection=bpy.data.collections.new("BANK_APERCUS"); scene.collection.children.link(collection)
def ajouter(nom,data,p):
    o=bpy.data.objects.new(nom,data); collection.objects.link(o); o.location=p; return o
soleil=ajouter("BANK_APERCU_Soleil",bpy.data.lights.new("Soleil","SUN"),(0,0,50))
soleil.data.energy=3; soleil.rotation_euler=(math.radians(30),math.radians(-25),math.radians(-25)); soleil.data.angle=.1
camera=ajouter("BANK_APERCU_Camera",bpy.data.cameras.new("Camera"),(0,0,0)); scene.camera=camera
camera.data.lens=46; camera.data.clip_end=500
# Plateau de présentation réservé aux rendus, absent des exports du bâtiment.
mesh=bpy.data.meshes.new("Parvis_apercu"); mesh.from_pydata([(-180,-180,-.4),(180,-180,-.4),(180,180,-.4),(-180,180,-.4)],[],[(0,1,2,3)])
sol=ajouter("BANK_APERCU_Sol",mesh,(0,0,0))
mat=bpy.data.materials.new("Parvis_apercu"); mat.diffuse_color=(.25,.28,.26,1); mesh.materials.append(mat)
colls=[c for c in scene.collection.children if c.name.startswith("BANK_") and c!=collection]
collisions=next(c for c in colls if c.name.startswith("BANK_COLLISION"))
for o in collisions.objects: o.hide_render=True
lumieres=next(c for c in colls if c.name.startswith("BANK_LIGHTS"))
for o in lumieres.objects:
    if "Secours" in o.name: o.hide_render=True

def vue(nom,p,cible,ortho=None):
    camera.location=p; camera.rotation_euler=(Vector(cible)-camera.location).to_track_quat("-Z","Y").to_euler()
    camera.data.type="ORTHO" if ortho else "PERSP"
    if ortho: camera.data.ortho_scale=ortho
    scene.render.filepath=str(SORTIE/(nom+".png")); bpy.ops.render.render(write_still=True)

vue("01_facade",(82,-98,47),(0,-2,5))
vue("02_hall",(-24,-17,3.2),(-7,1,2.4))
sol.hide_render=True
etats={o:o.hide_render for o in scene.objects}
for nom,prefixe,z in (("03_rdc","BANK_L00",0),("04_etage","BANK_L01",7),("05_personnel","BANK_B01",-6),("06_tresorerie","BANK_B02",-12)):
    for c in colls:
        for o in c.objects:
            o.hide_render=not c.name.startswith(prefixe)
            # Retire le plafond/coque arrière des vues de coupe.
            if o.type=="MESH" and "Coque_sous_sol" in o.name: o.hide_render=True
    for o in lumieres.objects:
        o.hide_render="Secours" in o.name or abs(o.location.z-(z+5.4))>1
    vue(nom,(68,-85,z+82),(0,0,z+1),90)
for o,etat in etats.items(): o.hide_render=etat
scene.render.resolution_x=1100; scene.render.resolution_y=740; scene.cycles.samples=16
sol.hide_render=True
for nom,p,cible in (
    ("07_escalier_ss2",(-8,16,-9.6),(-1,20,-7.8)),
    ("08_escalier_rdc",(-8.8,19.7,1.7),(-1,19.85,3.8)),
    ("09_entree_tresorerie",(-10,6,-9.7),(-16,0,-9.7)),
    ("10_interieur_tresorerie",(-13,-1.8,-10.2),(-18,-11,-10.5)),
    ("11_guichets",(18,-9.3,1.75),(18,-14,1.3)),
    ("14_direction",(4,-6,9),(0,-13,8.5)),
    ("15_cafeteria",(8,-9,-4.3),(4,-15,-5)),
    ("16_sanitaires",(28,5.5,1.7),(24,9,1)),
    ("17_vestiaires",(-7.5,-15,-4.3),(-13,-16,-5))):
    vue(nom,p,cible)
sol.hide_render=False
vue("12_facade_arriere",(70,80,30),(0,0,6))
vue("13_facade_gauche",(-80,-35,28),(0,0,5))
# Laisse la façade cadrée dans le Blender ouvert.
camera.location=(82,-98,47); camera.rotation_euler=(Vector((0,-2,5))-camera.location).to_track_quat("-Z","Y").to_euler(); camera.data.type="PERSP"
for area in bpy.context.screen.areas:
    if area.type=="VIEW_3D": area.spaces.active.region_3d.view_perspective="CAMERA"
bpy.data.libraries.write(str(SORTIE/"banque_centrale_tolosa.blend"),{scene},fake_user=True,compress=True)
print("Tour de la banque : 17 vues rendues et scène enregistrée.")
