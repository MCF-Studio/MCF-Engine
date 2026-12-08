# Banque centrale de Tolosa — version modélisée 2

Création originale MCF du 6 décembre 2026 dans Blender 5.2, à partir du dossier
`G:/MCF-Remember-this-life/assets/bati_plan/banque_centrale_mcf` (avant-projet V0.1).
Le générateur et les rendus sont reproductibles et n'effacent pas les scènes déjà ouvertes.

## Livrables

- `banque_centrale_tolosa.blend` : scène éditable, maillages répétitifs partagés, collections par niveau,
  collisions séparées et vues de contrôle. La collection `BANK_APERCUS` contient le parvis et le soleil
  de présentation ; ces éléments sont absents des GLB.
- `banque_centrale_tolosa.glb` : bâtiment assemblé, quatre niveaux, collisions et éclairage normal.
- `bank_ext.glb`, `bank_l00.glb`, `bank_l01.glb`, `bank_b01.glb`, `bank_b02.glb` : groupes visuels séparés,
  tous avec la même origine au centre du RDC. Ils permettent un futur chargement par niveau.
- `bank_collision.glb` : collisions seules, nommées `*_Shell-col` et masquées par le moteur.
- `bank_eclairage_normal.glb`, `bank_eclairage_secours.glb` : variantes séparées ; ne pas superposer
  l'éclairage normal séparé à celui déjà inclus dans le bâtiment assemblé.
- `01_facade.png` à `06_tresorerie.png` : rendus de contrôle. Les vues des niveaux masquent
  volontairement les autres niveaux et la coque extérieure pour montrer les pièces.
- `manifest.json`, `validation.json` : caractéristiques et résultats bruts de validation.

## Construction et repères

Enveloppe nominale **64 × 44 m**, RDC à **0 m**, étage à **+7 m**, personnel à **−6 m**,
trésorerie à **−12 m**. La dalle de fond descend à −12,36 m. Le toit principal est à +14 m ;
acrotères et accessoires techniques culminent à +15,24 m. Corniches et portique dépassent l'enveloppe.
Le terrain reste à creuser par le poseur, comme convenu avec Joaquine.

Façade néoclassique claire, six colonnes, corniches, fenêtres réellement ouvertes dans la maçonnerie,
vitrages et entrée à battants ouverts. Hall dallé avec médaillon MCF, cinq guichets, banquettes,
bureaux et ordinateurs, conseil et réunion, repos, vestiaires, cafétéria, sanitaires, étagères,
lingots fictifs et grande porte circulaire décorative.

Les dimensions et le zonage des pièces suivent A01/A02 ; les modules souterrains de A03/A04 sont
implantés librement dans l'enveloppe. Les circulations complètent l'avant-projet et restent à valider
en promenade. Trois escaliers en U relient les quatre niveaux : 36 + 36 + 40 marches,
hauteur de marche 16,7 à 17,5 cm, deux volées de 1,25 m de large séparées latéralement,
palier intermédiaire et garde-corps. Les dalles comportent les trémies correspondantes.
Des ouvertures arrière donnent accès au palier gauche depuis le RDC et l'étage.

La porte ronde est intégrée à la cloison de trésorerie avec une découpe circulaire réelle et un
battant décoratif ouvert sur un pivot ; elle ne repose plus sur un panneau isolé au milieu du sous-sol.
La banquette du repos est rentrée dans sa pièce, les luminaires ont leurs suspentes, la cage d'escalier
a ses appliques, et les lampes enfouies dans les cloisons des vestiaires/sanitaires/réserve ont été déplacées.
Les plaques
de guichets et de pièces sont orientées du côté de l'accueil.

Blender : Z vertical, façade −Y conformément aux plans. glTF : Y vertical, façade **+Z** après
conversion standard ; c'est aussi la convention de façade du catalogue des bâtiments existants.
Une unité vaut un mètre. Ne pas recaler l'origine sur le bas du sous-sol : l'origine reste le RDC.
L'orientation est indiquée explicitement pour éviter une rotation implicite de 180°.

## Matériaux et coût géométrique

Matériaux PBR partagés : pierre claire, marbre, noyer, parquet, laiton, acier, verre, tissu, béton,
peinture, écrans et diffuseurs. UV métriques sur les modules de maçonnerie et le mobilier.
Cette version utilise des valeurs PBR et la géométrie des joints ; aucun atlas photographique,
normal map, trim sheet ou texture externe n'est livré à ce stade.

Export assemblé : environ **3,47 Mo**, **83 658 triangles visuels avec les répétitions**,
**42 878 triangles uniques en incluant les collisions**, 16 matériaux et 40 points lumineux.
Les maillages répétitifs restent partagés. Ces nombres ne sont pas une mesure de FPS, de streaming
ou d'appels de dessin. Les maillages de collision sont simples ; pas de collision détaillée des chaises,
vitrages ou petits accessoires. LOD, occlusion par volume et streaming indépendant restent à brancher.

## Installation et reproduction

Depuis `mcf/`, Blender ouvert avec son extension MCP locale sur `127.0.0.1:9876` :

```powershell
python -X utf8 tools/bibliotheque/blender_local.py tools/bibliotheque/creer_banque_centrale.py
python -X utf8 tools/bibliotheque/verifier_banque_centrale.py
python -X utf8 tools/bibliotheque/blender_local.py tools/bibliotheque/apercus_banque_centrale.py
python -X utf8 tools/bibliotheque/importer.py --contributions
```

Le catalogue reçoit une nouvelle fiche **Banque centrale de Tolosa**, dans la famille Banque,
identifiant `banque_centrale_tolosa`. Les anciens modèles de banque sont conservés.
Le fichier est copié dans les bibliothèques de décor et de bâtiments. Recharger la bibliothèque ou
relancer une session du moteur déjà ouverte.

**Binaires hors git** (règle du dépôt, pas de LFS) : `.blend`, `.glb` et rendus `.png` ne sont pas
versionnés. Copie de référence : `I:/game_dev/assets/batiments/banque_centrale_tolosa/` (28 fichiers,
SHA-256 du bâtiment assemblé `2C075E11B06D06B0DA445F9879D11C34678F44841ED502673053477944DBDCF5`).
Pour reproduire ou installer, copier ces fichiers dans ce dossier, puis lancer les commandes ci-dessus.

## Contrôles effectués et limites

GLB autonome, buffers et indices bornés, coordonnées finies, axes, quatre altitudes, origine RDC,
796 maillages de collision, 112 marches, absence de dalle dans les trémies et entrée centrale libre
contrôlés par `verifier_banque_centrale.py`. Les triangles exportés sont interrogés sur **336 points**
répartis sur les marches : appui et hauteur libre de 1,95 m, plus les trois paliers intermédiaires.
Le passage de la porte ronde est également testé contre les triangles de la cloison et du battant.
Ce contrôle corrige une lacune de la première recette : compter les marches et tester les trémies
ne détectait pas le croisement des volées dans une même largeur.
Les tests de catalogue existants ont été exécutés contre les données mises à jour.

Le tour visuel comprend les six vues générales et onze vues supplémentaires (`07` à `17`) : escaliers,
entrée et intérieur de trésorerie, guichets, arrière et côté gauche, direction, cafétéria, sanitaires,
vestiaires. Une sauvegarde de la scène ouverte avant correction est conservée localement dans
`sauvegardes_locales/` (ignoré par Git).

Pas d'essai de promenade dans le moteur ni de profilage multijoueur effectué. Le raccord réel
au trou du terrain reste à vérifier lors de la pose. Les variantes d'éclairage sont des exports
distincts ; leur commutation par événements du jeu n'est pas implémentée ici.
Les portes sont décoratives et ouvertes ; pas d'animation ou d'interaction, ni d'ascenseur.
La porte circulaire et les lingots sont des décors fictifs, sans dispositif fonctionnel.
