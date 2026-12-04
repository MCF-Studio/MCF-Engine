# Passage d'une crête sans poussée parasite

Le freinage vertical était calculé dans les axes inclinés de la coque. En tangage, sa forte composante
verticale devenait aussi une force horizontale. La résistance et le gouvernail utilisent maintenant un
repère horizontal lié au cap, avec une verticale monde distincte. L'amortissement du pilonnement passe
de 2 700 à 6 000 N·s/m par m³ immergé. Aucune vitesse n'est forcée, aucune position n'est corrigée.

Cas déterministe : coque de 14 m et 40 t, vitesse initiale 4 m/s, voiles serrées, aucun vent, crête isolée
de 3 m se déplaçant en sens contraire. Simulation de 12 s à 120 Hz, puis même passage sous un autre cap.

| Mesure | Avant | Après |
| --- | ---: | ---: |
| Vitesse finale horizontale | 4,416 m/s | 3,166 m/s |
| Vitesse verticale maximale en valeur absolue | 4,325 m/s | 1,498 m/s |

À plat, la vitesse finale est de 3,276 m/s. La crête ralentit donc le navire au lieu de créer une propulsion.
Le test contrôle l'élan conservé, l'absence de recul et de bond excessif, et l'indépendance vis-à-vis du cap.
Les 33 tests navire passent, dont flottaison, gîte, dérive et gouvernail ; une mesure de coût reste ignorée.

Reproduction depuis `mcf/` :

```powershell
cargo test -p mcf_navire --lib traverse_une_crete_sans_effet_de_recul -- --nocapture
```

Ces valeurs caractérisent une régression synthétique. Elles ne constituent ni un modèle hydrodynamique
complet ni une validation de toutes les mers et de toutes les charges embarquées.
