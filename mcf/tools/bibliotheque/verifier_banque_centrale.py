"""Vérifie les exports, les axes, l'entrée et les 112 marches de la banque."""
import json
import math
import struct
from pathlib import Path
from batiments import lire, mesurer, mat_noeud, mul

SOURCE=Path(__file__).resolve().parents[3]/"mcf/creation_assets/banque_centrale"


def verifier():
    chemin=SOURCE/"banque_centrale_tolosa.glb"
    doc,buffer=lire(chemin)
    assert doc["asset"]["version"]=="2.0"
    assert set(doc.get("extensionsRequired",[]))<={"KHR_lights_punctual","KHR_materials_emissive_strength"}
    assert all("uri" not in b for b in doc["buffers"])
    assert all("uri" not in i for i in doc.get("images",[]))
    def valeurs(indice):
        acc=doc["accessors"][indice]; vue=doc["bufferViews"][acc["bufferView"]]
        fmt="<"+{5126:"f",5125:"I",5123:"H",5121:"B"}[acc["componentType"]]*{"SCALAR":1,"VEC2":2,"VEC3":3,"VEC4":4}[acc["type"]]
        debut=vue.get("byteOffset",0)+acc.get("byteOffset",0); taille=struct.calcsize(fmt); pas=vue.get("byteStride",taille)
        assert debut+(acc["count"]-1)*pas+taille<=vue.get("byteOffset",0)+vue["byteLength"]<=len(buffer)
        return [struct.unpack_from(fmt,buffer,debut+j*pas) for j in range(acc["count"])]
    triangles_uniques=0
    for mesh in doc["meshes"]:
        for p in mesh["primitives"]:
            positions=valeurs(p["attributes"]["POSITION"])
            assert all(math.isfinite(x) for v in positions for x in v)
            indices=[v[0] for v in valeurs(p["indices"])]
            assert len(indices)%3==0 and max(indices)<len(positions)
            triangles_uniques+=len(indices)//3
    ident=[[float(i==j) for j in range(4)] for i in range(4)]
    coques=[]; marches=[]; dalles=[]; triangles_instances=0; geometries={}; positions_lampes=[]
    def parcourir(indice,parent):
        nonlocal triangles_instances
        n=doc["nodes"][indice]; m=mul(parent,mat_noeud(n)); nom=n.get("name","")
        if "KHR_lights_punctual" in n.get("extensions",{}): positions_lampes.append((nom,[m[j][3] for j in range(3)]))
        if "mesh" in n:
            points=[]
            for primitive in doc["meshes"][n["mesh"]]["primitives"]:
                acc=doc["accessors"][primitive["attributes"]["POSITION"]]
                for x in (acc["min"][0],acc["max"][0]):
                    for y in (acc["min"][1],acc["max"][1]):
                        for z in (acc["min"][2],acc["max"][2]):
                            points.append([sum(m[r][k]*v for k,v in enumerate((x,y,z,1))) for r in range(3)])
                if "-col" not in nom: triangles_instances+=doc["accessors"][primitive["indices"]]["count"]//3
            bas=[min(p[j] for p in points) for j in range(3)]; haut=[max(p[j] for p in points) for j in range(3)]
            if "-col" in nom:
                coques.append((nom,bas,haut))
                triangles=[]
                for primitive in doc["meshes"][n["mesh"]]["primitives"]:
                    vertices=valeurs(primitive["attributes"]["POSITION"])
                    transformes=[[sum(m[r][k]*v for k,v in enumerate((*p,1))) for r in range(3)] for p in vertices]
                    indices=[v[0] for v in valeurs(primitive["indices"])]
                    triangles.extend(tuple(transformes[j] for j in indices[i:i+3]) for i in range(0,len(indices),3))
                geometries[nom]=triangles
                if "Marche" in nom: marches.append((nom,bas,haut))
                if "Dalle" in nom: dalles.append((nom,bas,haut))
        for enfant in n.get("children",[]): parcourir(enfant,m)
    for racine in doc["scenes"][doc.get("scene",0)]["nodes"]: parcourir(racine,ident)
    assert len(marches)==112, len(marches)
    assert len(coques)>700
    # Test d'axes avec le plan de sol : altitudes en Y, deux volées séparées en Z.
    for altitude in (-12,-6,0,7):
        assert any(abs(haut[1]-altitude)<.001 for _,bas,haut in dalles), altitude
    assert all(min(abs((b[2]+h[2])/2+y) for y in (19,20.7))<.001 for _,b,h in marches)
    # Contrôle des trémies : aucune dalle ne recouvre la volée.
    for _,bas,haut in dalles:
        if haut[1]>-11:
            assert not (bas[0]<-4<haut[0] and bas[2]<-20<haut[2]), (bas,haut)
    # L'entrée centrale doit rester libre à hauteur de corps, de la façade au portique.
    for x in (-1,0,1):
        for z in (21.5,21.75,22,23,24,25):
            for nom,bas,haut in coques:
                assert not (bas[0]-.25<x<haut[0]+.25 and bas[2]-.25<z<haut[2]+.25 and bas[1]<1.7 and haut[1]>.5), ("entree bloquee",nom,x,z)
    for _,bas,haut in marches:
        assert .28<haut[0]-bas[0]<.36
        assert 1.24<haut[2]-bas[2]<1.26
    def intersection_proj(point,triangle,axes,axe_sortie):
        a,b,c=triangle; j,k=axes
        u=(b[j]-a[j],b[k]-a[k]); v=(c[j]-a[j],c[k]-a[k]); p=(point[0]-a[j],point[1]-a[k])
        det=u[0]*v[1]-u[1]*v[0]
        if abs(det)<1e-10: return None
        s=(p[0]*v[1]-p[1]*v[0])/det; t=(u[0]*p[1]-u[1]*p[0])/det
        if s<-.00001 or t<-.00001 or s+t>1.00001: return None
        return a[axe_sortie]+s*(b[axe_sortie]-a[axe_sortie])+t*(c[axe_sortie]-a[axe_sortie])
    def hauteurs(x,z):
        valeurs=[]
        for nom,bas,haut in coques:
            if bas[0]-.001<=x<=haut[0]+.001 and bas[2]-.001<=z<=haut[2]+.001:
                valeurs.extend(h for tri in geometries[nom] if (h:=intersection_proj((x,z),tri,(0,2),1)) is not None)
        return valeurs
    echantillons=0
    for bas,haut in ((-12,-6),(-6,0),(0,7)):
        nombre=18 if haut-bas==6 else 20; milieu=(bas+haut)/2
        for z0,z1,y,sens in ((bas,milieu,19,1),(milieu,haut,20.7,-1)):
            for i in range(nombre):
                x=-6+(i+.5)*6/nombre if sens==1 else -(i+.5)*6/nombre
                pied=z0+(i+1)*(z1-z0)/nombre
                for ecart in (-.25,0,.25):
                    surfaces=hauteurs(x,-y+ecart)
                    assert any(abs(h-pied)<.025 for h in surfaces), ("marche sans appui",x,y,pied)
                    assert not any(pied+.1<h<pied+1.95 for h in surfaces), ("hauteur libre insuffisante",x,y,pied)
                    echantillons+=1
        for y in (19,19.85,20.7):
            surfaces=hauteurs(1,-y)
            assert any(abs(h-milieu)<.025 for h in surfaces)
            assert not any(milieu+.1<h<milieu+1.95 for h in surfaces)
    # Passage réel à travers la découpe circulaire, testé dans les triangles de collision exportés.
    for x in (-16.25,-16,-15.75):
        for y in (-11.8,-11,-10.2):
            for nom,bas,haut in coques:
                if bas[0]<=x<=haut[0] and bas[1]<=y<=haut[1] and bas[2]<1 and haut[2]>-1:
                    for tri in geometries[nom]:
                        z=intersection_proj((x,y),tri,(0,1),2)
                        assert z is None or not -1<z<1, ("passage tresorerie obstrue",nom,x,y,z)
    assert len(doc["extensions"]["KHR_lights_punctual"]["lights"])==40
    for nom_lampe,p in positions_lampes:
        for nom,bas,haut in coques:
            if any(mot in nom for mot in ("Cloison","Retour","Fond_","Coque","Linteau")):
                assert not all(bas[j]+.001<p[j]<haut[j]-.001 for j in range(3)), ("lampe dans une cloison",nom_lampe,nom)
    bornes=mesurer(doc)
    assert abs(bornes[0][1]+12.36)<.01
    assert 14<bornes[1][1]<16
    rapport={"triangles_uniques_avec_collisions":triangles_uniques,
             "triangles_visuels_instances":triangles_instances,"collisions":len(coques),
             "marches":len(marches),"echantillons_appui_et_hauteur_libre":echantillons,"lumieres_normales":40,"materiaux":len(doc["materials"]),
             "bornes_gltf_m":bornes,"fichier_octets":chemin.stat().st_size,
             "controles":"GLB autonome, données finies, indices, altitudes, axes, trémies, appuis et hauteur libre 1,95 m, entrée et trésorerie ouvertes"}
    (SOURCE/"validation.json").write_text(json.dumps(rapport,ensure_ascii=False,indent=2)+"\n",encoding="utf-8")
    print(json.dumps(rapport,ensure_ascii=False))


if __name__=="__main__": verifier()
