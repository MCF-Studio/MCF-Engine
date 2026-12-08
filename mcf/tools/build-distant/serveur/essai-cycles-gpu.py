# Essai : Cycles voit-il la 4090 (CUDA) ? Rendu d'une scène simple, temps mesuré.
# blender -b --factory-startup --python essai-cycles-gpu.py
import time
import bpy

prefs = bpy.context.preferences.addons["cycles"].preferences
# La liste des types est dynamique (vide dans bl_rna) : essayer chaque type, TypeError si absent.
for t in ("OPTIX", "CUDA"):
    if True:
        try:
            prefs.compute_device_type = t
            prefs.get_devices()
            gpus = [d for d in prefs.devices if d.type == t]
            if gpus:
                for d in prefs.devices:
                    d.use = d.type == t
                print("APPAREIL", t, [d.name for d in gpus])
                break
        except TypeError:
            pass

scene = bpy.context.scene
try:
    scene.render.engine = "CYCLES"
except TypeError as e:
    print("MOTEUR", e)
scene.cycles.device = "GPU"
scene.cycles.samples = 256
scene.render.resolution_x = 1920
scene.render.resolution_y = 1080
scene.render.filepath = "/tmp/essai_cycles.png"
t0 = time.time()
bpy.ops.render.render(write_still=True)
print("RENDU_SECONDES", round(time.time() - t0, 2))
