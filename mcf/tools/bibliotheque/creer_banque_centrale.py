"""Construit la banque centrale de Tolosa dans le Blender ouvert, sans effacer les autres scènes."""
import bpy
import json
import math
from pathlib import Path
from mathutils import Vector

RACINE=Path(__file__).resolve().parents[3]
SORTIE=RACINE/"mcf/creation_assets/banque_centrale"
SORTIE.mkdir(parents=True,exist_ok=True)
scene=bpy.data.scenes.new("Banque centrale de Tolosa")
bpy.context.window.scene=scene
scene.unit_settings.system="METRIC"
scene.unit_settings.scale_length=1
collections={}
for nom in ("BANK_EXT","BANK_L00","BANK_L01","BANK_B01","BANK_B02","BANK_PROPS","BANK_LIGHTS","BANK_COLLISION"):
    # Archive seulement le nom des collections d'une génération précédente, sans effacer leur contenu.
    if nom in bpy.data.collections:
        bpy.data.collections[nom].name="ARCHIVE_"+nom
    c=bpy.data.collections.new(nom); scene.collection.children.link(c); collections[nom]=c
groupe="BANK_EXT"
compteur=0
cache={}
collisions=[]


def mat(nom,couleur,rough=.6,metal=0,alpha=1,emission=0):
    m=bpy.data.materials.new("BANK_"+nom); m.use_nodes=True
    m.node_tree.nodes.clear()
    p=m.node_tree.nodes.new("ShaderNodeBsdfPrincipled")
    s=m.node_tree.nodes.new("ShaderNodeOutputMaterial")
    m.node_tree.links.new(p.outputs["BSDF"],s.inputs["Surface"])
    p.inputs["Base Color"].default_value=(*couleur,1)
    p.inputs["Roughness"].default_value=rough
    p.inputs["Metallic"].default_value=metal
    p.inputs["Alpha"].default_value=alpha
    if emission:
        p.inputs["Emission Color"].default_value=(*couleur,1)
        p.inputs["Emission Strength"].default_value=emission
    m.diffuse_color=(*couleur,alpha)
    if alpha<1: m.surface_render_method="DITHERED"
    return m


pierre=mat("Calcaire",(.66,.59,.46),.8)
clair=mat("Calcaire_clair",(.83,.78,.65),.74)
marbre=mat("Marbre",(.74,.76,.72),.24)
fonce=mat("Marbre_sombre",(.035,.06,.065),.22)
bois=mat("Noyer",(.15,.065,.028),.48)
parquet=mat("Parquet",(.31,.17,.07),.53)
laiton=mat("Laiton",(.63,.39,.13),.27,.8)
acier=mat("Acier",(.11,.14,.17),.38,.75)
verre=mat("Vitrage",(.22,.37,.4),.15,.12,.27)
tissu=mat("Tissu_vert",(.045,.15,.13),.92)
beton=mat("Beton",(.28,.29,.28),.92)
blanc=mat("Peinture",(.77,.78,.72),.8)
noir=mat("Ecran",(.012,.025,.033),.3)
ecran=mat("Affichage",(.12,.4,.45),.5,emission=.8)
lumineux=mat("Diffuseur",(1,.79,.48),.4,emission=3)
rouge=mat("Secours",(.7,.025,.01),.5,emission=2)


def objet(nom,mesh,p=(0,0,0),rotation=0):
    global compteur
    compteur+=1
    o=bpy.data.objects.new(f"BANK_{nom}_{compteur:04}",mesh)
    collections[groupe].objects.link(o); o.location=p; o.rotation_euler.z=rotation
    o["niveau_mcf"]=groupe
    return o


def boite(nom,p,taille,m,collision=False,biseau=0,rotation=0):
    cle=("boite",tuple(round(t,5) for t in taille),m.name,biseau)
    if cle not in cache:
        a,b,c=(t/2 for t in taille)
        pts=[(x*a,y*b,z*c) for x,y,z in [(-1,-1,-1),(1,-1,-1),(1,1,-1),(-1,1,-1),(-1,-1,1),(1,-1,1),(1,1,1),(-1,1,1)]]
        faces=[(0,3,2,1),(4,5,6,7),(0,1,5,4),(1,2,6,5),(2,3,7,6),(3,0,4,7)]
        mesh=bpy.data.meshes.new("BANK_Module_"+str(len(cache)))
        mesh.from_pydata(pts,[],faces); mesh.materials.append(m)
        uv=mesh.uv_layers.new(name="UV_metriques")
        for poly in mesh.polygons:
            axe=max(range(3),key=lambda j:abs(poly.normal[j]))
            axes=[j for j in range(3) if j!=axe]
            for li in poly.loop_indices:
                v=mesh.vertices[mesh.loops[li].vertex_index].co
                uv.data[li].uv=(v[axes[0]]/2,v[axes[1]]/2)
        if biseau:
            temp=objet("Gabarit",mesh)
            bpy.context.view_layer.objects.active=temp
            mod=temp.modifiers.new("Arêtes adoucies","BEVEL"); mod.width=biseau; mod.segments=2
            bpy.ops.object.modifier_apply(modifier=mod.name)
            mesh=temp.data
            bpy.data.objects.remove(temp,do_unlink=True)
        cache[cle]=mesh
    o=objet(nom,cache[cle],p,rotation)
    if collision: collisions.append(o)
    return o


def cylindre(nom,p,r,h,m,n=24,r2=None):
    r2=r if r2 is None else r2
    cle=("cyl",r,r2,h,m.name,n)
    if cle not in cache:
        pts=[(rayon*math.cos(i*math.tau/n),rayon*math.sin(i*math.tau/n),z) for rayon,z in ((r,-h/2),(r2,h/2)) for i in range(n)]
        faces=[tuple(reversed(range(n))),tuple(range(n,2*n))]+[(i,(i+1)%n,(i+1)%n+n,i+n) for i in range(n)]
        mesh=bpy.data.meshes.new("BANK_Tournage_"+str(len(cache))); mesh.from_pydata(pts,[],faces); mesh.materials.append(m)
        uv=mesh.uv_layers.new(name="UV_cylindre")
        for poly in mesh.polygons:
            for li in poly.loop_indices:
                vi=mesh.loops[li].vertex_index
                uv.data[li].uv=((vi%n)/n,vi//n)
        cache[cle]=mesh
    return objet(nom,cache[cle],p)


def barre(nom,a,b,r,m):
    a,b=Vector(a),Vector(b)
    o=cylindre(nom,(a+b)/2,r,(b-a).length,m,n=10)
    o.rotation_euler=(b-a).to_track_quat("Z","Y").to_euler()
    return o


def texte(nom,contenu,p,taille=.45,m=laiton,rotation=(math.pi/2,0,0)):
    courbe=bpy.data.curves.new("BANK_Texte","FONT"); courbe.body=contenu; courbe.align_x="CENTER"; courbe.size=taille
    courbe.extrude=.006; courbe.bevel_depth=0; courbe.resolution_u=3
    courbe.materials.append(m)
    o=objet(nom,courbe,p); o.rotation_euler=rotation
    return o


def mur_porte(nom,x,y,z,longueur,hauteur=5.8,axe="X",ouverture=1.6):
    def morceau(dx,dz,w,h):
        if axe=="X": return boite(nom,(x+dx,y,z+dz),(w,.18,h),blanc,True)
        return boite(nom,(x,y+dx,z+dz),(.18,w,h),blanc,True)
    cote=(longueur-ouverture)/2
    for signe in (-1,1): morceau(signe*(ouverture/2+cote/2),hauteur/2,cote,hauteur)
    morceau(0,(hauteur+2.6)/2,ouverture,hauteur-2.6)
    for signe in (-1,1):
        p=(x+signe*(ouverture/2+.03),y-.03,z+1.3) if axe=="X" else (x-.03,y+signe*(ouverture/2+.03),z+1.3)
        boite("Huisserie",p,(.08,.24,2.6) if axe=="X" else (.24,.08,2.6),bois)


def salle(nom,x,y,w,d,z,niveau,sol):
    global groupe
    groupe=niveau
    boite("Sol_"+nom,(x+w/2,y+d/2,z+.015),(w-.16,d-.16,.03),sol)
    # Les passages sont orientés vers les bandes de circulation centrales.
    porte_y=y+d if y<0 else y
    hauteur=5.64 if z<0 else 6.64
    mur_porte("Cloison_"+nom,x+w/2,porte_y,z,w,hauteur=hauteur)
    autre=y if y<0 else y+d
    if abs(autre)<18.1:
        if nom in ("Conseil B","Bureaux A"):
            # Accès au palier gauche, sans obliger à contourner la trémie par une bande étroite.
            centre=-8; ouverture=1.8
            for a,b in ((x,centre-ouverture/2),(centre+ouverture/2,x+w)):
                boite("Fond_"+nom,((a+b)/2,autre,z+hauteur/2),(b-a,.18,hauteur),blanc,True)
            mur_porte("Acces_escalier",centre,autre,z,ouverture+.16,hauteur=hauteur,ouverture=ouverture)
            texte("Acces_escalier","ESCALIER",(centre,autre-.12,z+2.85),.25,acier)
        else:
            boite("Fond_"+nom,(x+w/2,autre,z+hauteur/2),(w,.18,hauteur),blanc,True)
    for xx in (x,x+w):
        if -31<xx<31:
            mur_porte("Retour_"+nom,xx,y+d/2,z,d,hauteur=hauteur,axe="Y")
    dehors=1 if y<0 else -1
    texte("Plaque_"+nom,nom.upper(),(x+w/2,porte_y+dehors*.11,z+2.85),.27,acier,
          rotation=(math.pi/2,0,math.pi if dehors==1 else 0))
    return (x+w/2,y+d/2)


def chaise(x,y,z,rotation=0):
    pieces=[((0,0,.46),(.48,.48,.12),tissu),((0,.21,.86),(.48,.09,.7),tissu)]
    pieces += [((a,b,.23),(.045,.045,.46),acier) for a in (-.18,.18) for b in (-.18,.18)]
    for p,d,m in pieces:
        px,py,pz=p
        boite("Chaise",(x+px*math.cos(rotation)-py*math.sin(rotation),y+px*math.sin(rotation)+py*math.cos(rotation),z+pz),d,m,rotation=rotation)


def table(x,y,z,w=2,d=1,m=bois):
    boite("Plateau",(x,y,z+.77),(w,d,.09),m,collision=True,biseau=.025)
    for a in (-w/2+.12,w/2-.12):
        for b in (-d/2+.12,d/2-.12): boite("Pied_table",(x+a,y+b,z+.37),(.08,.08,.74),acier)


def bureau(x,y,z):
    table(x,y,z)
    boite("Ecran_pied",(x,y+.16,z+.9),(.08,.08,.2),acier)
    boite("Moniteur",(x,y+.17,z+1.14),(.61,.055,.38),noir,biseau=.015)
    boite("Affichage",(x,y+.138,z+1.14),(.54,.006,.31),ecran)
    boite("Clavier",(x,y-.22,z+.83),(.43,.16,.025),noir)
    chaise(x,y-.8,z,math.pi)


def banquette(x,y,z,w=3):
    boite("Banquette_socle",(x,y,z+.23),(w,.7,.46),bois,collision=True,biseau=.04)
    boite("Banquette_assise",(x,y,z+.5),(w,.72,.16),tissu,biseau=.05)
    boite("Banquette_dossier",(x,y+.3,z+.86),(w,.16,.7),tissu,biseau=.05)


def lumiere(x,y,z,energie=1100,couleur=(1,.82,.62),nom="Normal"):
    global groupe
    ancien=groupe; groupe="BANK_LIGHTS"
    boite("Luminaire_"+nom,(x,y,z+.08),(1.2,.35,.08),laiton)
    boite("Diffuseur_"+nom,(x,y,z), (1.1,.28,.05),lumineux if nom=="Normal" else rouge)
    base=z-5.4
    plafond=base+(5.64 if base<0 else 6.64)
    for dx in (-.4,.4): barre("Suspente_"+nom,(x+dx,y,z+.12),(x+dx,y,plafond),.015,acier)
    data=bpy.data.lights.new("BANK_"+nom,"POINT"); data.energy=energie; data.color=couleur; data.shadow_soft_size=1
    o=objet("Lumiere_"+nom,data,(x,y,z-.18)); o["etat_eclairage"]=nom
    groupe=ancien


# Dalles avec trémie ouverte : aucun plan invisible ne ferme l'escalier.
for z,niveau,sol in [(-12,"BANK_B02",beton),(-6,"BANK_B01",marbre),(0,"BANK_L00",marbre),(7,"BANK_L01",parquet)]:
    groupe=niveau
    rectangles=[(-32,32,-22,22)] if z==-12 else [(-32,32,-22,18.3),(-32,-6,18.3,22),(2,32,18.3,22),(-6,2,21.4,22)]
    for x1,x2,y1,y2 in rectangles:
        boite("Dalle",((x1+x2)/2,(y1+y2)/2,z-.18),(x2-x1,y2-y1,.36),beton,True)
        boite("Revetement",((x1+x2)/2,(y1+y2)/2,z+.006),(x2-x1,y2-y1,.012),sol)
    if z<0:
        for y in (-21.75,21.75): boite("Coque_sous_sol",(0,y,z+3),(64,.5,6),beton,True)
        for x in (-31.75,31.75): boite("Coque_sous_sol",(x,0,z+3),(.5,43,6),beton,True)
    for x in (-22,-6,10,26):
        for y in (-12,10):
            lx,ly=x,y
            # Ces points de la grille initiale tombaient dans une cloison, laissant la pièce sombre.
            if z==-6 and (x,y)==(-6,-12): lx,ly=-11,-16
            if z==-6 and (x,y)==(26,10): lx,ly=22,7
            if z==-12 and (x,y)==(26,-12): lx,ly=22,-14
            if z==7 and (x,y)==(10,-12): lx,ly=1,-12
            lumiere(lx,ly,z+5.4,1600)
    lumiere(3,3,z+5.4,60,(1,.03,.01),"Secours")
    # Appliques de la cage d'escalier, ancrées dans le bandeau opaque de façade.
    groupe="BANK_LIGHTS"
    hauteur=z+(5.25 if z<0 else 6.1)
    for x in (-8,-1):
        boite("Applique_Normal",(x,21.45,hauteur),(.45,.06,.32),acier)
        boite("Diffuseur_applique_Normal",(x,21.38,hauteur),(.35,.08,.23),lumineux)
        data=bpy.data.lights.new("BANK_Normal_escalier","POINT"); data.energy=700; data.color=(1,.86,.68); data.shadow_soft_size=.4
        o=objet("Lumiere_Normal_escalier",data,(x,21.12,hauteur)); o["etat_eclairage"]="Normal"

# Façades : vraies baies ouvertes dans la maçonnerie, vitrage séparé.
groupe="BANK_EXT"
def facade(longueur,fixe,lat=False):
    bays=10 if not lat else 7
    pas=longueur/bays
    def bloc(nom,u,z,w,h,m,ep=.52,decal=0):
        p=(fixe+decal,u,z) if lat else (u,fixe+decal,z)
        return boite(nom,p,(ep,w,h) if lat else (w,ep,h),m,m not in (verre,laiton))
    for base in (0,7):
        for i in range(bays):
            u=-longueur/2+(i+.5)*pas
            if not lat and fixe<0 and base==0 and abs(u)<4: continue
            bloc("Allege",u,base+.6,pas,1.2,pierre)
            bloc("Linteau",u,base+6.05,pas,1.9,pierre)
            for signe in (-1,1): bloc("Trumeau",u+signe*(pas/2-.42),base+3.15,.84,3.9,pierre)
            largeur=pas-1.68
            bloc("Vitrage",u,base+3.15,largeur,3.9,verre,.045)
            for signe in (-1,1): bloc("Cadre_baie",u+signe*(largeur/2-.045),base+3.15,.09,3.9,laiton,.09,-.04 if fixe<0 else .04)
            for zz in (base+1.22,base+3.15,base+5.08): bloc("Traverse",u,zz,largeur,.09,laiton,.09)
            bloc("Appui",u,base+1.12,largeur+.2,.16,clair,.8)
    for z,h,ep in ((.22,.44,.8),(6.75,.28,.75),(13.65,.3,1),(14,.35,1.35)):
        if not lat and fixe<0 and z==.22:
            for signe in (-1,1): bloc("Soubassement",signe*17.6,z,29.3,h,clair,ep)
        else:
            bloc("Corniche",0,z,longueur+.5,h,clair,ep)
    # Joints horizontaux discrets du parement.
    for z in (.9,5.8,8,12.8):
        if not lat and fixe<0 and z==.9:
            for signe in (-1,1): bloc("Joint_pierre",signe*17.6,z,29.3,.025,pierre,.54)
        else: bloc("Joint_pierre",0,z,longueur,.025,pierre,.54)
facade(64,-21.74); facade(64,21.74)
facade(44,-31.74,True); facade(44,31.74,True)
for x in (-4.65,4.65): boite("Piedroit_entree",(x,-21.74,2.55),(3.5,.52,5.1),pierre,True)
boite("Linteau_entree",(0,-21.74,5.9),(12.8,.52,2.2),pierre,True)
boite("Imposte_entree",(0,-21.74,4.15),(5.8,.04,1.3),verre)
for x in (-2.95,2.95): boite("Cadre_entree",(x,-21.76,1.75),(.12,.16,3.5),laiton)
# Battants ouverts pour la visite ; origine au gond, aucune mécanique de sécurité.
for signe in (-1,1):
    pivot=bpy.data.objects.new("BANK_PIVOT_Porte_entree_"+str(signe),None); collections[groupe].objects.link(pivot)
    pivot.location=(signe*2.85,-21.7,0); pivot.rotation_euler.z=signe*math.radians(78)
    porte=boite("Porte_entree",(-signe*1.35,0,1.7),(2.7,.07,3.4),verre)
    porte.parent=pivot
    porte["role_mcf"]="porte_decorative_ouverte"
    for z in (.1,1.6,3.3):
        cadre=boite("Cadre_porte",(-signe*1.35,-.04,z),(2.7,.1,.09),laiton); cadre.parent=pivot
for x in (-12,-7.2,-2.4,2.4,7.2,12):
    boite("Socle_colonne",(x,-23.5,.2),(1.35,1.35,.4),clair,True)
    cylindre("Base_colonne",(x,-23.5,.52),.61,.24,clair)
    cylindre("Fut_colonne",(x,-23.5,6.05),.47,10.8,clair,n=32,r2=.39)
    for z,r,h in ((.83,.5,.18),(11.5,.5,.22),(11.8,.62,.35)):
        cylindre("Chapiteau",(x,-23.5,z),r,h,clair)
    boite("Tailloir",(x,-23.5,12.1),(1.35,1.35,.28),clair)
boite("Entablement",(0,-23.45,12.8),(28.8,3.5,1.2),clair,True)
boite("Frise",(0,-25.23,12.8),(27.5,.08,.7),pierre)
texte("Enseigne","BANQUE CENTRALE",(0,-25.31,12.56),.87,laiton)
texte("Devise","TOLOSA  ·  MCF STUDIO",(0,-21.99,5.65),.28,acier)
boite("Toiture",(0,0,14.05),(64,44,.3),beton,True)
for y in (-21.6,21.6): boite("Acrotere",(0,y,14.5),(64,.6,.7),pierre)
for x in (-31.6,31.6): boite("Acrotere",(x,0,14.5),(.6,43.2,.7),pierre)
for x in (-18,18):
    boite("Technique_toiture",(x,7,14.65),(5,3,1),acier)
    for y in (6,6.5,7,7.5,8): boite("Lamelle_toiture",(x,y,15.2),(4.5,.1,.08),noir)

# RDC : proportions et implantation de la planche A01.
programme=[("Grand hall",-30,-20,34,22),("Guichets",6,-20,24,12),("Attente",6,-6,24,8),
           ("Conseil A",-30,4,16,14),("Conseil B",-12,4,16,14),("Services",6,4,12,14),("Sanitaires",20,4,10,14)]
for nom,x,y,w,d in programme:
    if nom!="Grand hall": salle(nom,x,y,w,d,0,"BANK_L00",marbre)
groupe="BANK_L00"
for x in (-29.2,3.2): boite("Filet_marbre",(x,-9,.035),(.12,20.5,.015),fonce)
for y in (-19.2,1.2): boite("Filet_marbre",(-13,y,.035),(32.5,.12,.015),fonce)
for x in range(-28,3,4):
    for y in range(-18,1,4): boite("Dallage_hall",(x,y,.026),(3.92,3.92,.025),marbre if (x+y)%8 else clair)
cylindre("Medaille_hall",(-13,-9,.055),3,.035,fonce,n=64)
cylindre("Medaille_laiton",(-13,-9,.078),2.65,.012,laiton,n=64)
cylindre("Medaille_marbre",(-13,-9,.09),2.5,.012,marbre,n=64)
texte("Monogramme","MCF",(-13,-9,.102),1.1,laiton,rotation=(0,0,0))
for x in (-25,-13,-1):
    banquette(x,-2,0,3.5)
    table(x,-4,0,1.4,.75)
for x in (9,13,17,21,25):
    boite("Comptoir_guichet",(x,-13,.55),(3.2,1.15,1.1),bois,biseau=.035,collision=True)
    boite("Dessus_guichet",(x,-13,1.13),(3.35,1.3,.12),marbre,biseau=.025)
    boite("Habillage_guichet",(x,-12.41,.55),(2.9,.04,.65),laiton)
    bureau(x,-15.5,0)
    boite("Support_numero_guichet",(x,-12.6,1.35),(.035,.035,.3),laiton)
    boite("Plaque_numero_guichet",(x,-12.6,1.57),(.46,.045,.32),fonce,biseau=.015)
    texte("Numero_guichet",str(int((x-9)/4)+1),(x,-12.57,1.47),.24,laiton,rotation=(math.pi/2,0,math.pi))
for x in (10,16,22,28): banquette(x,-2,0,2.5)
for x in (-26,-20,-8,-2,10): bureau(x,10,0)

# R+1 : plan A02, bureaux, salle du conseil et réunion.
etage=[("Salle du conseil",-30,-20,20,16),("Direction",-8,-20,18,16),("Reunion",12,-20,18,16),
       ("Bureaux A",-30,-2,28,20),("Bureaux B",0,-2,30,20)]
for nom,x,y,w,d in etage: salle(nom,x,y,w,d,7,"BANK_L01",parquet)
groupe="BANK_L01"
for x,w in ((-20,11),(21,9)):
    table(x,-12,7,w,2.6)
    for dx in range(-4,5,2):
        chaise(x+dx,-14,7,math.pi); chaise(x+dx,-10,7)
for x in (-25,-17,-9,5,13,21,27):
    for y in (3,11): bureau(x,y,7)
bureau(0,-13,7); banquette(1,-6,7,4)

# SS-1 : disposition fictive des modules de personnel dans l'enveloppe.
ss1=[("Repos",-30,-20,12,10),("Vestiaires",-16,-20,10,8),("Cafeteria",-4,-20,18,12),
     ("Bureaux",-30,4,16,12),("Stock",-12,4,12,8),("Sanitaires",18,4,8,6)]
for nom,x,y,w,d in ss1: salle(nom,x,y,w,d,-6,"BANK_B01",marbre)
groupe="BANK_B01"
for x in (-27,-23,-20): banquette(x,-15,-6,2.7)
for x in (-15,-12,-9):
    for y in (-18.7,-13):
        boite("Casier",(x,y,-4.95),(2.3,.55,2.1),acier,collision=True,biseau=.025)
        for dx in (-.75,0,.75):
            boite("Porte_casier",(x+dx,y-.3,-4.95),(.7,.04,2),blanc)
            boite("Poignee_casier",(x+dx+.2,y-.34,-4.9),(.035,.035,.15),acier)
for x in (0,6,12):
    table(x,-14,-6,2.5,1.2,blanc)
    chaise(x,-15,-6,math.pi); chaise(x,-13,-6)
for x in (-26,-20): bureau(x,9,-6)

# Sanitaires stylisés, séparations et vasques (RDC et personnel).
for z,x0,y0,niveau in ((0,23,9,"BANK_L00"),(-6,20,7,"BANK_B01")):
    groupe=niveau
    for dx in (0,2):
        boite("Cabine_WC",(x0+dx,y0,z+1.1),(.12,2,2.2),blanc,True)
        cylindre("Cuvette",(x0+dx+.7,y0+.3,z+.24),.32,.48,blanc,n=20)
        boite("Reservoir",(x0+dx+.7,y0+.7,z+.65),(.6,.25,.7),blanc,biseau=.06)
    boite("Lavabo",(x0+1,y0-2,z+.9),(2.4,.6,.13),marbre,biseau=.05)
    for dx in (.4,1.6):
        cylindre("Vasque",(x0+dx,y0-2,z+.99),.24,.14,blanc)
        barre("Robinet",(x0+dx,y0-1.8,z+.98),(x0+dx,y0-1.8,z+1.2),.025,acier)
    boite("Miroir",(x0+1,y0-1.65,z+1.6),(2.3,.025,1),acier)

# SS-2 : décor de trésorerie fictif, sans mécanisme réaliste.
salle("Tresorerie",-28,-18,24,18,-12,"BANK_B02",beton)
salle("Exposition",2,-18,12,8,-12,"BANK_B02",beton)
salle("Reserve decorative",16,-18,10,8,-12,"BANK_B02",beton)
groupe="BANK_B02"
for x in (-24,-17,-10):
    for y in (-14,-7):
        for dx in (-1.6,1.6):
            for dy in (-.6,.6): boite("Montant_etagere",(x+dx,y+dy,-10.65),(.08,.08,2.7),acier)
        for zz in (-11.55,-10.75,-9.95):
            boite("Etagere",(x,y,zz),(3.4,1.35,.08),acier,True)
            for dx in (-1.1,0,1.1):
                for dy in (-.35,.35): boite("Lingot_fictif",(x+dx,y+dy,zz+.16),(.75,.35,.24),laiton,biseau=.04)
for x in (5,10):
    boite("Piedestal",(x,-14,-11.4),(1.6,1.6,1.2),fonce)
    boite("Vitrine",(x,-14,-10.2),(1.5,1.5,1.2),verre)
    boite("Objet_expose",(x,-14,-10.65),(.7,.35,.25),laiton,biseau=.04)
# Porte de décor intégrée à la cloison : ouverture réelle, battant maintenu ouvert.
# Retire uniquement les morceaux de notre ancienne porte rectangulaire dans cette cloison.
for o in list(collections[groupe].objects):
    if "Cloison_Tresorerie" in o.name or "Plaque_Tresorerie" in o.name or ("Huisserie" in o.name and abs(o.location.y)<.2 and -18<o.location.x<-14):
        if o in collisions: collisions.remove(o)
        bpy.data.objects.remove(o,do_unlink=True)
paroi=boite("Paroi_tresorerie",(-16,0,-9.18),(24,.28,5.64),beton,True)
decoupe=cylindre("Gabarit_ouverture",(-16,0,-9.7),2.4,1.2,beton,n=96)
decoupe.rotation_euler.x=math.pi/2
bpy.context.view_layer.objects.active=paroi
mod=paroi.modifiers.new("Passage circulaire","BOOLEAN"); mod.operation="DIFFERENCE"; mod.solver="EXACT"; mod.object=decoupe
bpy.ops.object.modifier_apply(modifier=mod.name)
bpy.data.objects.remove(decoupe,do_unlink=True)
pts=[]
for y in (-.24,.24):
    for r in (2.4,2.65):
        pts.extend([(-16+r*math.cos(i*math.tau/96),y,-9.7+r*math.sin(i*math.tau/96)) for i in range(96)])
faces=[]
for i in range(96):
    j=(i+1)%96
    faces.extend([(i,j,j+96,i+96),(i+192,i+288,j+288,j+192),
                  (i,i+192,j+192,j),(i+96,j+96,j+288,i+288)])
mesh=bpy.data.meshes.new("BANK_Encadrement_circulaire"); mesh.from_pydata(pts,[],faces); mesh.materials.append(acier)
objet("Encadrement_tresorerie",mesh)
pivot=bpy.data.objects.new("BANK_PIVOT_Porte_tresorerie",None); collections[groupe].objects.link(pivot)
pivot.location=(-18.45,-.22,-9.7); pivot.rotation_euler.z=math.radians(-78)
porte=cylindre("Porte_ronde_fictive",(2.45,0,0),2.27,.32,acier,n=64); porte.rotation_euler.x=math.pi/2; porte.parent=pivot
porte["role_mcf"]="porte_decorative_ouverte"; collisions.append(porte)
medaille=cylindre("Medaille_porte_fictive",(2.45,-.18,0),1.95,.04,fonce,n=64); medaille.rotation_euler.x=math.pi/2; medaille.parent=pivot
medaille=cylindre("Medaille_porte_fictive_verso",(2.45,.18,0),1.95,.04,fonce,n=64); medaille.rotation_euler.x=math.pi/2; medaille.parent=pivot
for contenu,alt,taille in (("MCF / TOLOSA",.45,.35),("TRESORERIE",-.3,.26)):
    inscription=texte("Porte_fictive",contenu,(2.45,-.21,alt),taille,laiton); inscription.parent=pivot
    inscription=texte("Porte_fictive_verso",contenu,(2.45,.21,alt),taille,laiton,rotation=(math.pi/2,0,math.pi)); inscription.parent=pivot
for z in (-10.9,-8.5): cylindre("Gond_decoratif",(-18.45,-.22,z),.13,.45,acier,n=16)
texte("Plaque_tresorerie","TRESORERIE",(-16,.16,-7.05),.3,acier,rotation=(math.pi/2,0,math.pi))

# Escalier en U : deux volées latéralement distinctes et un palier intermédiaire par étage.
# Les arrivées et les départs restent du côté X=-6 ; aucun croisement entre étages.
for bas,haut,niveau in ((-12,-6,"BANK_B02"),(-6,0,"BANK_B01"),(0,7,"BANK_L00")):
    groupe=niveau
    nombre=18 if haut-bas==6 else 20
    milieu=(bas+haut)/2
    boite("Palier_intermediaire",(1,19.85,milieu-.1),(2,3.1,.2),marbre,True)
    for partie,(z0,z1,y,sens) in enumerate(((bas,milieu,19,1),(milieu,haut,20.7,-1))):
        for i in range(nombre):
            x=-6+(i+.5)*6/nombre if sens==1 else -(i+.5)*6/nombre
            z=z0+(i+1)*(z1-z0)/nombre
            boite("Marche",(x,y,z-.09),(6/nombre+.01,1.25,.18),marbre,True)
        for cote in (-.68,.68):
            for i in range(0,nombre+1,3):
                x=-6+i*6/nombre if sens==1 else -i*6/nombre
                z=z0+i*(z1-z0)/nombre
                barre("Balustre",(x,y+cote,z),(x,y+cote,z+1.05),.027,laiton)
            barre("Main_courante",(-6 if sens==1 else 0,y+cote,z0+1.05),(0 if sens==1 else -6,y+cote,z1+1.05),.045,bois)
    for yy in (18.38,21.32):
        barre("Garde_corps_palier",(.1,yy,milieu+1.05),(1.85,yy,milieu+1.05),.045,bois)
        for xx in (.1,1,1.85): barre("Balustre_palier",(xx,yy,milieu),(xx,yy,milieu+1.05),.027,laiton)
    barre("Garde_corps_fond_palier",(1.85,18.38,milieu+1.05),(1.85,21.32,milieu+1.05),.045,bois)
    for yy in (18.38,19.85,21.32): barre("Balustre_palier",(1.85,yy,milieu),(1.85,yy,milieu+1.05),.027,laiton)
    texte("Niveau",{-12:"SS-2",-6:"SS-1",0:"RDC"}[bas],(-9,21.4,bas+2),.55,acier)
for z,niveau in ((-6,"BANK_B01"),(0,"BANK_L00"),(7,"BANK_L01")):
    groupe=niveau
    # Protection des bords de trémie, accès maintenu depuis le palier gauche.
    for y in (18.25,21.42):
        barre("Garde_tremie",(-5.9,y,z+1.05),(1.9,y,z+1.05),.045,bois)
        for x in (-5.9,-4,-2,0,1.9): barre("Montant_tremie",(x,y,z),(x,y,z+1.05),.027,laiton)

# Maillages de collision séparés, sans vitrage ni mobilier fin.
for modele in collisions:
    copie=modele.copy(); copie.data=modele.data.copy()
    copie.name=modele.name+"_Shell-col"
    collections["BANK_COLLISION"].objects.link(copie)
    copie.hide_render=True; copie.hide_set(True)
    copie.display_type="WIRE"
groupe="BANK_COLLISION"
for x in (-12,-7.2,-2.4,2.4,7.2,12):
    o=boite("Colonne_Shell-col",(x,-23.5,6.05),(.94,.94,10.8),beton)
    o.hide_render=True; o.hide_set(True); o.display_type="WIRE"

# Exports glTF : conversion Blender Z-up → glTF Y-up, origine RDC conservée.
def exporter(nom,groupes,collision=False):
    bpy.ops.object.select_all(action="DESELECT")
    objets=[]
    for cle in groupes:
        for o in collections[cle].objects:
            if cle=="BANK_LIGHTS" and "Secours" in o.name:
                continue
            if o.type=="FONT":
                bpy.context.view_layer.objects.active=o
                o.select_set(True); bpy.ops.object.convert(target="MESH"); o=bpy.context.view_layer.objects.active
            o.hide_set(False); o.select_set(True); objets.append(o)
    bpy.ops.export_scene.gltf(filepath=str(SORTIE/(nom+".glb")),export_format="GLB",use_selection=True,
                              export_yup=True,export_animations=False,export_extras=True,
                              export_lights="BANK_LIGHTS" in groupes,export_cameras=False)
    for o in collections["BANK_COLLISION"].objects: o.hide_set(True)
    return len(objets)

groupes_visuels=[g for g in collections if g not in ("BANK_COLLISION","BANK_LIGHTS") and len(collections[g].objects)]
exporter("banque_centrale_tolosa",groupes_visuels+["BANK_LIGHTS","BANK_COLLISION"])
for cle in groupes_visuels: exporter(cle.lower(),[cle])
exporter("bank_collision",["BANK_COLLISION"])
# Deux variantes de points lumineux séparées, à commuter par le jeu.
for etat in ("Normal","Secours"):
    bpy.ops.object.select_all(action="DESELECT")
    for o in collections["BANK_LIGHTS"].objects:
        if (o.type=="LIGHT" and o.get("etat_eclairage")==etat) or (o.type=="MESH" and etat in o.name): o.select_set(True)
    bpy.ops.export_scene.gltf(filepath=str(SORTIE/("bank_eclairage_"+etat.lower()+".glb")),export_format="GLB",use_selection=True,export_lights=True)

rapport={"nom":"Banque centrale de Tolosa","emprise_m":[64,44],"altitudes_m":[-12,-6,0,7],
         "toiture_m":14,"avant_blender":"-Y","avant_gltf":"+Z",
         "objets":{g:len(c.objects) for g,c in collections.items()},
         "marches":{"SS2_SS1":36,"SS1_RDC":36,"RDC_R1":40},
         "source_plans":"G:/MCF-Remember-this-life/assets/bati_plan/banque_centrale_mcf",
         "limites":["Circulations ajoutées à l'avant-projet, à valider en jeu", "Pas de gameplay ni d'ascenseur fonctionnel", "Pas de streaming ou LOD automatique ajouté"]}
(SORTIE/"manifest.json").write_text(json.dumps(rapport,ensure_ascii=False,indent=2)+"\n",encoding="utf-8")
# Vues de travail : matériaux visibles, caméra extérieure cadrée, collisions masquées.
for o in scene.objects: o.select_set(False)
for espace in bpy.context.screen.areas:
    if espace.type=="VIEW_3D":
        espace.spaces.active.region_3d.view_distance=95
        espace.spaces.active.region_3d.view_location=(0,0,2)
        espace.spaces.active.shading.type="MATERIAL"
bpy.data.libraries.write(str(SORTIE/"banque_centrale_tolosa.blend"),{scene},fake_user=True,compress=True)
print(json.dumps(rapport,ensure_ascii=False))
