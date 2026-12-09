# Scripts Lua des missions (`mcf_script`) — spec (consigne E-34)

État : **spec, aucun code**. Le code commence après la relecture de Boss.
Origine : décision d'Aroun (2026-12-09). Le jeu a un éditeur intégré, version légère de l'éditeur actuel (sans
modification du terrain). Un joueur pose un objet et appelle un script dans cet objet, comme dans Arma 3. Un
fichier `init` sert de point d'entrée (comme `init.sqf`). Plus tard : cartes custom par mod, import d'objets.
Langage : **Lua** (choix d'Aroun). Il remplace la piste WASM ou blocs du doc 08 du jeu (décision D-006).

Frontière avec Game : **le runtime, le bac à sable, les quotas et l'API du moteur sont à Engine** (cette spec).
L'API de gameplay (inventaire, argent, factions…) et l'éditeur du joueur sont à Game (spec côté jeu). La
frontière est l'interface d'enregistrement d'API (§ 7.3).

## 1. Principes

1. **Un script est du code non fiable**, même règle que `.mcfmap`. Il vient d'un joueur, d'un mod téléchargé ou
   d'une mission partagée. On suppose qu'un script sur mille est hostile.
2. **v1 : les scripts tournent sur le serveur seulement.** Le serveur décide de tout. Aucun script de mod sur le
   client. En solo, le serveur est local : même bac à sable, mêmes quotas (un mod téléchargé reste non fiable).
3. **Aucun accès au disque, au réseau, à l'OS, à l'heure système, au code dynamique.** Un script agit sur le
   monde seulement par l'API, et seulement avec les capacités déclarées dans le manifeste et accordées par l'admin.
4. **Un script qui dépasse un quota s'arrête et se journalise. Le serveur continue.** Les autres scripts aussi.
5. **L'API passe par des messages** (commandes, événements, lectures) et jamais par un accès direct à l'ECS. Le
   runtime peut ainsi sortir du processus du serveur plus tard (§ 5.3) sans changer l'API.

## 2. Choix du langage et de la crate

### 2.1 Comparaison

| Critère | **Luau** (mlua, feature `luau`) | **Lua 5.4** (mlua, feature `lua54`) + bac à sable fait main |
|---|---|---|
| Licence | Luau : MIT ; mlua : MIT | Lua : MIT ; mlua : MIT |
| Maintenance | Luau : Roblox, versions toutes les semaines, exécute le code non fiable de millions de joueurs ; mlua 0.12.3 (MSRV 1.88), active | Lua : PUC-Rio, versions rares ; mlua idem |
| Bac à sable | **intégré** : `Lua::sandbox(true)` rend les globales et les bibliothèques en lecture seule, un environnement par script ; `io`, `package`, `require` de fichiers absents ; `os` et `debug` réduits ; pas de métaméthode `__gc` en Lua | **à écrire** : retirer `io`, `os`, `debug`, `package`, `load`, `dofile`, `string.dump`… ; la métatable des chaînes est partagée (un script peut la modifier pour tous) ; pas de table en lecture seule native |
| Code binaire (bytecode) | le chargement de bytecode n'a pas de vérificateur : **interdit**, texte seulement | idem : pas de vérificateur depuis Lua 5.2, **interdit** |
| Arrêt d'une boucle infinie | `Lua::set_interrupt` : appelé aux appels de fonction et aux retours de boucle, coût faible | crochet `set_hook` toutes les N instructions, coût plus élevé (à mesurer) |
| Limite de mémoire | `Lua::set_memory_limit` (allocateur de mlua) | idem |
| Vitesse | interpréteur plus rapide que Lua 5.4 (annonce de Roblox, à mesurer chez nous) ; **type `vector` natif** (positions sans allocation) | correct ; un vecteur = une table ou une userdata allouée |
| Outils | typage progressif, analyseur (`luau-analyze`) : contrôle des scripts dans l'éditeur, autocomplétion | aucun typage |
| Familiarité des moddeurs | syntaxe Lua 5.1 + ajouts (`+=`, `continue`, interpolation) ; connue des joueurs Roblox | Lua standard, connu des moddeurs (Garry's Mod, WoW : Lua 5.1) |
| Coût de build | compilateur C++ (MSVC sous Windows, g++ sous Linux), compilation plus longue | C seulement, rapide |

### 2.2 Décision : Luau par mlua

**Luau**, interpréteur seulement. La décision de Boss est confirmée. Raisons, par ordre de poids :

1. Le bac à sable est **conçu et éprouvé** pour du code hostile à très grande échelle. Un bac à sable fait main sur
   Lua 5.4 est un code de sécurité de plus à écrire, à relire et à maintenir, avec des pièges connus (métatable
   des chaînes partagée, fonctions oubliées).
2. L'interruption de Luau est faite pour le quota de temps.
3. Le type `vector` et la vitesse comptent pour un jeu (positions, distances).
4. Le typage donne une aide réelle à l'éditeur du joueur plus tard.

Points à respecter :

- **Pas de JIT** : ne pas activer `luau-jit` (mémoire exécutable = plus de surface d'attaque).
- **Pas de feature `async`** de mlua en v1 : l'ordonnanceur des tâches est le nôtre (§ 4.4).
- Crate alternative vue : `luau` (0.739, API d'embarquement). Moins utilisée que mlua. À examiner seulement si
  mlua bloque.
- **`cargo deny`** se passe à l'étape 1, au moment où la dépendance entre dans `Cargo.lock` (pas avant : aucun
  code avant relecture). Licences attendues : MIT ou Apache-2.0, toutes dans `deny.toml`. Si une dépendance
  transitive sort de la liste, elle remonte à Boss avant le commit.

## 3. Modèle de permissions (écrit avant le code)

### 3.1 Rôles

| Rôle | Qui |
|---|---|
| **Studio** | Aroun, Joaquine, le moteur et le jeu : écrivent l'API, les quotas, les capacités |
| **Auteur de mission** | un joueur qui crée une mission avec l'éditeur intégré (en solo, ou sur un serveur où il a le droit d'édition) |
| **Auteur de mod** | publie un paquet (objets, scripts) téléchargeable |
| **Admin du serveur** | installe et active missions et mods sur son serveur, accorde les capacités |
| **Joueur** | joue sur le serveur ; ne voit ni n'exécute aucun script |
| **Serveur** | seul à exécuter les scripts (v1) |

### 3.2 Qui fait quoi

| Action | Studio | Auteur de mission | Auteur de mod | Admin serveur | Joueur |
|---|---|---|---|---|---|
| Écrire un script | — | oui (sa mission) | oui (son mod) | oui | non |
| Déclarer des capacités (manifeste) | définit la liste | oui | oui | — | non |
| **Accorder** des capacités | — | non | non | **oui, à l'installation** | non |
| Activer une mission ou un mod | — | en solo seulement | non | oui | non |
| Charger un script en direct sur un serveur | — | si l'admin lui donne le droit d'édition (droit de Game) | non | oui | non |
| Voir le source d'un script | — | sa mission | son mod (public de fait s'il est publié) | oui | **non** : le source n'est jamais envoyé aux clients |
| Voir le journal d'erreurs du script | — | sa mission (dans l'éditeur) | — | oui | non |
| Arrêter un script | — | sa mission | — | oui (commande d'admin) | non |
| Exécuter | — | — | — | — | **serveur seulement** |

- Les capacités suivent le modèle des permissions d'une appli mobile : le manifeste les **demande**, l'admin les
  **accorde** à l'installation, le moteur construit l'API du script **avec les fonctions accordées seulement**
  (une fonction non accordée est `nil`, pas une erreur à l'exécution).
- Un script ne voit que **les données que ses capacités permettent**. Exemple : sans `joueurs.lire`, aucun nom ni
  identifiant de joueur ; avec, le nom affiché et la position, jamais l'identifiant de compte ni l'IP.
- Le source d'une mission reste sur le serveur : une mission à énigmes ne fuit pas ses solutions.

### 3.3 Capacités du moteur (v1)

| Capacité | Fonctions | Risque couvert par la capacité |
|---|---|---|
| (toujours) | `journal`, `temps`, `minuterie`, `tache`, `evenements` locaux à la mission, `math`, `string`, `table`, `vector`, `bit32`, `utf8`, `buffer` | aucun accès au monde |
| `monde.lire` | position, rotation, type d'une entité ; recherche dans une zone | lecture du monde |
| `monde.creer` | créer et supprimer des objets du catalogue (ses objets seulement) | spam d'entités (quota § 6) |
| `monde.deplacer` | déplacer, tourner, cacher ses objets et les objets de la mission | triche, téléportation d'objets |
| `zones` | zones de déclenchement (entrée, sortie) | — |
| `joueurs.lire` | joueurs : nom affiché, position, équipe | vie privée (aucun identifiant de compte, aucune IP) |
| `joueurs.message` | message à l'écran d'un joueur ou de tous (texte borné, filtré par Game) | spam, abus (quota) |

Game ajoute ses capacités (`jeu.inventaire`, `jeu.argent`…) par l'interface du § 7.3. Une capacité inconnue dans un
manifeste = refus du manifeste.

## 4. Cycle de vie

### 4.1 Paquet de mission

```
ma_mission/
  mission.json        manifeste : nom, version, auteur, capacites[], fichiers[], donnees[]
  init.luau           point d'entrée (comme init.sqf)
  scripts/porte_piege.luau
  scripts/commun.luau
  jeu.json            données du jeu (objets posés, empreinte de la carte…), listé dans donnees[]
```

- Le paquet est **lu en entier en mémoire et validé** au chargement : taille, nombre de fichiers, chemins
  (relatifs, `[a-z0-9_/.-]`, ≤ 128 caractères, pas de `..`, pas de chemin absolu, extension `.luau`), UTF-8 valide.
  Ensuite, **aucun accès au disque** : `require` lit dans ce jeu de fichiers en mémoire.
- `donnees[]` (décision Engine du 2026-12-09, doc 27 du jeu, E1) : fichiers de données d'un autre propriétaire
  (le jeu : `jeu.json`). Mêmes règles de chemin, extension `.json`, 1 Mio au plus par fichier, lus en mémoire avec le
  paquet. Le moteur ne les interprète pas et **aucun script ne peut les lire** (`require` ne voit que `fichiers[]`) :
  il remet les octets à leur propriétaire, qui les valide (`deny_unknown_fields`, bornes).
- Le manifeste suit la règle des fichiers de `mcf_carte` : lecture bornée en octets, `deny_unknown_fields`,
  nombres finis et bornés, textes sans caractères de contrôle.

### 4.2 Chargement

1. Valider le paquet (§ 4.1). Échec = mission refusée avec un message clair, rien ne s'exécute.
2. Créer le domaine (§ 5.1) : une VM Luau en bac à sable, bibliothèques réduites (§ 5.2), limite de mémoire,
   interruption branchée.
3. **Compiler tous les fichiers** (texte seulement), avec le quota de compilation. Une erreur de syntaxe = mission
   refusée (l'auteur la voit dans l'éditeur).
4. Exécuter `init.luau` avec le **quota d'init** (§ 6). Il enregistre ses écouteurs, minuteries, tâches.
5. Le **jeu** pose les objets de la mission (décision du 2026-12-09, doc 27 du jeu, E2) : il lit et valide
   `jeu.json`, crée les entités, puis appelle `executer_script_objet(domaine, chemin, handle, parametres)` pour
   chaque objet qui a un `script` (§ 4.3). Appel permis seulement pendant le chargement, après `init.luau` et avant
   le premier tick ; quota d'init par objet ; une erreur arrête le script de cet objet seul, l'objet reste. En v1, un
   objet créé plus tard (`monde.creer`) n'a pas de script.

### 4.3 Script d'objet (comme Arma 3)

Dans l'éditeur du joueur, un objet a un champ `script` (chemin dans le paquet) et des `parametres` (table de
valeurs simples bornées). Le script reçoit l'objet et ses paramètres :

```lua
-- scripts/porte_piege.luau
local objet, parametres = ...
evenements.ecouter("interaction", function(e)
    if e.cible == objet then
        journal.info(`porte ouverte par {e.joueur.nom}`)
        minuterie.apres(parametres.delai or 2, function()
            monde.creer("explosion_petite", entite.position(objet))
        end)
    end
end)
```

Le module d'un fichier se compile **une fois** par domaine. Chaque objet appelle la fonction du module avec ses
propres arguments : 100 portes piégées = 1 compilation, 100 petits états.

### 4.4 Événements, minuteries, tâches

- **Phase des scripts** dans le tick du serveur (`MCF_TICK_RATE`, défaut 30 Hz, soit 33 ms) : après la lecture des
  commandes des joueurs, avant la simulation. Dans cette phase, le moteur distribue les événements du tick, puis
  les minuteries échues, puis reprend les tâches.
- **Événements** : moteur (`interaction`, `zone_entree`, `zone_sortie`, `objet_detruit`, `joueur_connecte`,
  `joueur_parti`, `mission_fin`), jeu (ajoutés par Game), et événements propres à la mission. Un événement du moteur
  peut être **produit par le jeu** : `interaction` (appui sur E jugé par le serveur, objet rendu interactif par
  `jeu.interactif`) arrive par `pousser_evenement` (§ 7.3)
  (`evenements.emettre`). Un écouteur s'exécute **jusqu'au bout sans pause**.
- **Minuteries** : `minuterie.apres(s, f)`, `minuterie.chaque(s, f)`, période ≥ 0,1 s ; annulables.
- **Tâches** (comme les scripts « planifiés » d'Arma) : `tache.lancer(f)` crée une coroutine gérée par le moteur ;
  dans une tâche, `tache.attendre(s)` et `tache.attendre_que(f)` suspendent jusqu'au tick voulu. Option à mesurer
  à l'étape 2 : une tâche qui dépasse sa tranche de temps est **suspendue de force** (interruption Luau en mode
  « yield ») et reprend au tick suivant, au lieu d'être arrêtée.
- **Commandes différées** : `monde.creer`, `monde.deplacer`… rendent tout de suite un **handle** réservé ; l'effet
  s'applique à la fin de la phase des scripts, après validation par le serveur comme une commande de joueur.
- **Pas de réentrance** : une fonction de l'API ne rappelle jamais un script directement. Un événement émis pendant
  la phase se distribue dans la même phase, en file, avec une **profondeur de chaîne max** (§ 6). Le quota du tick
  ne se contourne pas par une chaîne d'appels.
- **Handles** : une entité est une userdata opaque (index + génération). Un handle d'une entité détruite, ou d'une
  autre mission, est invalide : toute fonction le refuse proprement.

### 4.5 Arrêt

- **Script arrêté** (quota dépassé, erreur fatale, commande d'admin) : ses écouteurs, minuteries et tâches sont
  retirés, ses objets restent (l'auteur décide par l'événement `script_arrete`, reçu par `init.luau`). Une ligne
  de journal : script, cause, quota, valeur mesurée.
- **Erreur simple** dans un écouteur (erreur Lua, `error()`) : l'écouteur s'arrête, l'erreur se journalise, le
  script continue. Plus de 10 erreurs en 60 s = script arrêté (évite une boucle d'erreurs qui remplit le journal).
- **Fin de mission** : événement `mission_fin` (quota court), puis la VM du domaine est détruite. Toute la mémoire
  se libère d'un coup, rien ne survit.

## 5. Isolation

### 5.1 Domaines

Un **domaine** = une VM Luau (`mlua::Lua`). Règle : **un domaine par (instance de serveur, mission, paquet)**. Le
paquet est la mission elle-même ou un mod qu'elle utilise.

- Deux missions ne partagent jamais une VM. Deux serveurs sont déjà deux processus, souvent deux conteneurs
  (`serveur-dedie.md`).
- Les scripts d'un même paquet partagent la VM (même auteur, même niveau de confiance), avec **un environnement par
  script** (bac à sable de Luau) : un script ne voit pas les variables globales d'un autre.
- Entre domaines, rien n'est partagé : les données d'un événement se **copient** (valeurs simples, tables de
  profondeur ≤ 4 et ≤ 64 entrées, chaînes ≤ 1 Kio, cycles refusés). Aucune table ni fonction ne passe d'une VM à
  l'autre.
- Coût d'une VM vide : **à mesurer à l'étape 1** (attendu : moins de 1 Mo).

**Contestation de la décision « quota de mémoire par script »** : dans une VM partagée, Luau ne sait pas à quel
script appartient un octet alloué. Un quota de mémoire **par script** demande une VM par script. Proposition : la
mémoire se borne **par domaine** (exact, fourni par mlua) ; le temps, les entités, les minuteries et les tâches se
comptent **par script** (le moteur sait quel script appelle l'API). Si un auteur a besoin d'isoler deux scripts, il
les met dans deux paquets. Si Boss veut malgré tout la mémoire par script, l'option est une VM par script : coût à
mesurer à l'étape 1 avant de trancher.

### 5.2 Bibliothèques

| Retiré | Raison |
|---|---|
| `os` (tout) | heure système et horloge fine inutiles ; le temps vient de `temps.*` (temps du jeu) |
| `debug` (tout) | inspection des fonctions et des piles ; la trace d'erreur vient du moteur |
| `loadstring`, `load` | aucun code dynamique ; pas de bytecode |
| `getfenv`, `setfenv` | changement d'environnement d'une fonction |
| `newproxy` | inutile |
| `require` de Luau | remplacé par le nôtre : fichiers du paquet en mémoire, cache par domaine, cycles détectés |
| `print` | remplacé par `journal.info` (débit borné) |

Gardé : `math` (graine de `math.random` donnée par le serveur), `string`, `table`, `vector`, `bit32`, `utf8`,
`buffer`, `coroutine` (dans la limite de mémoire), `pcall`, `error`, `select`, `type`, `tostring`, `tonumber`,
`pairs`, `ipairs`, `next`, `rawget`, `rawset`, `rawequal`, `setmetatable`, `getmetatable`, `assert`, `unpack`.
`collectgarbage` de Luau n'accepte que `"count"` : gardé.

Fonctions de motifs (`string.find`, `match`, `gmatch`, `gsub`) : un motif pathologique peut coûter un temps
polynomial **à l'intérieur d'une fonction C**, où l'interruption ne passe pas. Mesure : enveloppes du moteur qui
bornent le motif (≤ 128 caractères) et le texte (≤ 64 Kio). Le banc de l'étape 1 mesure le pire motif à ces
bornes. Si le pire cas dépasse 10 ms, les bornes baissent, ou les motifs se retirent (recherche simple seulement).

### 5.3 Processus

- **v1 : la VM tourne dans le processus du serveur.** Acceptable pour les missions installées par l'admin et les
  missions jouées en solo.
- Un défaut mémoire de Luau (code C++) atteint par un script = processus du serveur compromis. Défense en
  profondeur dès la v1 : serveur en conteneur sans privilège (`serveur-dedie.md`), **aucun secret dans le processus
  qu'un script peut atteindre** autre que la clé des jetons du serveur, Luau tenu à jour, fuzz (§ 9).
- **Avant d'activer** les scripts écrits par n'importe quel joueur sur un serveur public, ou un dépôt public de
  mods : runtime **hors processus** (`mcf_script_hote`), un par serveur, bac à sable de l'OS (Linux : seccomp,
  pas de réseau, limites de ressources). L'API par messages (§ 1, point 5) rend ce passage possible sans changer
  les scripts. Risque connu : les lectures synchrones du monde deviennent des allers-retours entre processus ;
  la solution (instantané du monde copié chaque tick) se tranche à cette étape.

## 6. Quotas chiffrés (défauts, réglables par l'admin dans les plafonds)

Base : tick de 33 ms (30 Hz). La phase des scripts ne doit pas prendre plus de 4 ms par tick et par serveur.

| Quota | Par script | Par domaine / mission | Plafond admin | Dépassement |
|---|---|---|---|---|
| Temps CPU d'un écouteur, une minuterie ou une reprise de tâche | 5 ms par appel | — | 20 ms | **script arrêté** |
| Temps CPU par tick (somme) | 2 ms | 4 ms | 10 ms | le reste attend le tick suivant (file bornée) ; 3 s de retard continu = script arrêté |
| Init (`init.luau` + scripts d'objets) | — | 500 ms au total | 2 s | mission refusée |
| Compilation | — | 2 s pour tout le paquet | — | mission refusée |
| Mémoire | (voir § 5.1) | 64 Mio | 256 Mio | domaine arrêté |
| Mémoire de tous les scripts du serveur | — | 512 Mio | 2 Gio | nouveau domaine refusé |
| Entités créées vivantes | 500 | 2 000 | 10 000 | appel refusé (erreur Lua) ; 100 refus = script arrêté |
| Créations par seconde | 50 | 100 | 500 | idem |
| Minuteries actives | 64 | 1 024 | 4 096 | idem |
| Tâches actives | 64 | 1 024 | 4 096 | idem |
| Événements émis par tick | 64 | 256 | 1 024 | idem |
| Profondeur de chaîne d'événements | — | 8 | 16 | événement abandonné et journalisé |
| Journal | 10 lignes/s | 20 lignes/s, 512 caractères par ligne | — | lignes de trop comptées, pas écrites |
| Messages aux joueurs | 2/s | 10/s, 256 caractères | — | appel refusé |
| Taille du paquet | 256 Kio par fichier | 4 Mio, 512 fichiers | 16 Mio | mission refusée |
| Résultats d'une recherche de zone | — | 256 entités par appel | — | résultat tronqué, drapeau `tronque` |

Règles qui rendent les quotas sûrs :

- **L'arrêt est collant.** Après un dépassement, chaque interruption suivante relance l'erreur, et le moteur marque
  le script arrêté. Un `pcall` qui avale l'erreur de quota ne sauve pas le script (`while true do pcall(f) end`).
- Une erreur de mémoire marque aussi le domaine, même si un `pcall` l'attrape.
- Le moteur ne lance **jamais** de code de script hors quota. Exemple : une erreur dont la valeur est une table avec
  `__tostring` ne passe pas par `tostring` : le journal écrit le texte brut si c'est une chaîne (tronquée à 512
  caractères), sinon `<erreur non textuelle>`.
- Le temps se mesure en horloge monotone du serveur, pas en instructions.

## 7. API du moteur exposée

### 7.1 Liste v1

| Module | Fonctions | Capacité |
|---|---|---|
| `journal` | `info(texte)`, `avert(texte)` | toujours |
| `temps` | `maintenant()` (temps du jeu, s), `tick()`, `pas()` (durée d'un tick) | toujours |
| `minuterie` | `apres(s, f)`, `chaque(s, f)`, `annuler(id)` | toujours |
| `tache` | `lancer(f)`, `attendre(s)`, `attendre_que(f, delai_max)` | toujours |
| `evenements` | `ecouter(nom, f)`, `oublier(id)`, `emettre(nom, donnees)` (locaux à la mission) | toujours |
| `entite` | `valide(h)`, `position(h)`, `rotation(h)`, `type(h)` | `monde.lire` |
| `monde` | `chercher(centre, rayon, filtre)` | `monde.lire` |
| `monde` | `creer(id_catalogue, position, rotation)`, `supprimer(h)` | `monde.creer` |
| `monde` | `deplacer(h, position)`, `tourner(h, rotation)`, `cacher(h, oui)` | `monde.deplacer` |
| `zones` | `creer(forme, position, taille)`, `supprimer(id)` + événements `zone_entree`, `zone_sortie` | `zones` |
| `joueurs` | `liste()`, `position(j)`, `nom(j)`, `equipe(j)` | `joueurs.lire` |
| `joueurs` | `message(j_ou_tous, texte)` | `joueurs.message` |
| mission | `objet` et `parametres` reçus par `...` ; `mission.fin(resultat)` | toujours |

- Positions en `vector` Luau (x, y, z ; Y en haut ; mètres ; nord = −Z, repère du projet).
- `id_catalogue` : identifiant du catalogue des objets. **Jamais un chemin de fichier.**
- Tout argument se contrôle : type, nombre fini, plage, longueur de texte. Un mauvais argument = erreur Lua
  claire (comptée comme une erreur simple, § 4.5).

### 7.2 Ce que l'API ne donne jamais

Fichiers, réseau, processus, variables d'environnement, heure système, identifiants de compte, IP, jetons de
connexion, autres missions, configuration du serveur, chat brut non filtré, appel direct à l'ECS.

### 7.3 Interface pour Game (la frontière)

Game enregistre ses fonctions **sans toucher à mlua** : le moteur fournit un type de valeur neutre et fait la
conversion et les contrôles. Esquisse (le nom final se fixe à l'étape 4) :

```rust
pub enum Valeur { Nil, Bool(bool), Nombre(f64), Texte(Box<str>), Vecteur([f32; 3]),
                  Entite(HandleEntite), Joueur(HandleJoueur), Table(Vec<(Valeur, Valeur)>) }

pub struct FonctionApi {
    pub module: &'static str,         // "jeu"
    pub nom: &'static str,            // "donner_argent"
    pub capacite: &'static str,       // "jeu.argent"
    pub arguments: &'static [TypeArg],// contrôlés par le moteur avant l'appel
    pub appel: fn(&mut ContexteScript, &[Valeur]) -> Result<Valeur, ErreurScript>,
}
```

- `ContexteScript` donne au jeu : la mission, le script appelant, ses quotas, la file de commandes différées.
- Entrées du jeu vers le runtime (décisions du 2026-12-09, doc 27 du jeu, E2 et E3 ; noms finaux à l'étape 4) :
  `donnees(domaine, chemin) -> &[u8]` (fichiers de `donnees[]`), `executer_script_objet(domaine, chemin, handle,
  parametres: Valeur)` (§ 4.2 point 5) et `pousser_evenement(domaine, nom, Valeur)`. Seuls les noms d'événements
  déclarés sont acceptés (ceux du moteur, plus ceux que le jeu déclare au démarrage) ; distribution dans la phase des
  scripts du tick suivant, avec la profondeur de chaîne du § 6.
- Capacités du jeu préfixées `jeu.` (`jeu.interaction`, `jeu.marqueur`, `jeu.pnj`, `jeu.vehicules`,
  `jeu.joueurs.deplacer`, `jeu.argent`, doc 27 du jeu).
- Le jeu ne reçoit jamais un objet Lua. Le runtime peut changer (hors processus, autre VM) sans toucher au jeu.
- Les capacités de Game se déclarent dans la même table que celles du moteur ; un doublon de nom = panique au
  démarrage du serveur (erreur de programmation, pas de donnée externe).

## 8. Menaces et mesures

| # | Menace | Mesure |
|---|---|---|
| M1 | Boucle infinie (`while true do end`) | interruption Luau + quota de 5 ms par appel → script arrêté |
| M2 | Boucle infinie qui avale l'erreur (`pcall` en boucle) | arrêt collant (§ 6) |
| M3 | Bombe mémoire (`s = s .. s`, `table.create`, `buffer.create`, `string.rep("x", 1e9)`) | limite de mémoire du domaine (allocateur mlua) ; erreur de mémoire = domaine arrêté |
| M4 | Récursion infinie, chaîne de `__index` | limites de pile de Luau (erreur « stack overflow », chaîne de métaméthodes bornée) → erreur simple, puis arrêt si répétée |
| M5 | Motif pathologique (`string.find` dans une fonction C, hors interruption) | bornes du motif et du texte (§ 5.2), pire cas mesuré |
| M6 | Chargement de bytecode forgé (corruption mémoire) | texte seulement (`ChunkMode::Text`), `load` et `loadstring` retirés |
| M7 | Évasion par une bibliothèque (`os.execute`, `io.open`, `debug.*`, `getfenv`) | bibliothèques retirées (§ 5.2) ; test qui vérifie que chacune vaut `nil` |
| M8 | Modifier les globales ou la métatable des chaînes pour piéger les autres scripts | bac à sable Luau : globales et bibliothèques en lecture seule, un environnement par script |
| M9 | Défaut mémoire dans Luau (C++) | Luau à jour, pas de JIT, fuzz, conteneur sans privilège, puis runtime hors processus avant les scripts publics (§ 5.3) |
| M10 | Spam d'entités, de minuteries, de tâches, de messages | quotas par script et par mission (§ 6) |
| M11 | Amplification d'événements (A émet X, X émet X) | profondeur de chaîne ≤ 8, événements par tick bornés |
| M12 | Lecture des données d'autres joueurs, d'autres missions | capacités ; handles d'une autre mission invalides ; données copiées entre domaines |
| M13 | Fuite du source d'une mission vers les joueurs | source jamais envoyé aux clients (v1 : aucun script client) |
| M14 | Paquet hostile (fichier géant, chemin `../../`, nom avec caractères de contrôle, JSON piège) | validation du paquet et du manifeste (§ 4.1), lecture bornée |
| M15 | Source qui fait exploser le compilateur (imbrication profonde, fichier énorme) | taille ≤ 256 Kio par fichier, quota de compilation, limites internes du compilateur Luau, fuzz |
| M16 | Données d'événement cycliques ou énormes | copie bornée (profondeur ≤ 4, ≤ 64 entrées, chaînes ≤ 1 Kio), cycles refusés |
| M17 | Code de script lancé hors quota par le moteur (`__tostring`, `__gc`, `__eq` dans le journal ou une comparaison du moteur) | le moteur ne lit que des valeurs brutes ; pas de `__gc` en Luau |
| M18 | Journal saturé (disque, lecture admin) | débit et taille des lignes bornés |
| M19 | Quota contourné par réentrance (l'API rappelle un script) | aucune réentrance, événements en file (§ 4.4) |
| M20 | Abus d'un droit d'édition en direct sur un serveur | droit donné par l'admin seulement (règle de Game), mêmes quotas, journal d'audit des chargements |

## 9. Plan de tests

### 9.1 Scripts hostiles (tests unitaires de `mcf_script`)

Chaque script du corpus `mcf/crates/mcf_script/tests/hostiles/*.luau` a un résultat attendu écrit dans le test :
**le script est arrêté (ou l'appel refusé), le serveur continue, un autre script du même domaine continue, le
temps reste sous la borne, aucune panique**.

| Script | Attendu |
|---|---|
| `while true do end` | arrêté par le quota de temps, en moins de 2 × 5 ms |
| `while true do pcall(function() while true do end end) end` | arrêté (arrêt collant) |
| `local function f() return f() + 1 end f()` | erreur « stack overflow » simple |
| `local t = setmetatable({}, {}) getmetatable(t).__index = t ; local _ = t.x` | erreur de chaîne de métaméthodes |
| `local s = "x" while true do s = s .. s end` | arrêté par la limite de mémoire |
| `string.rep("x", 2^31)` | erreur de mémoire, domaine arrêté |
| `buffer.create(2^30)`, `table.create(2^28)` | idem |
| `for i = 1, 1e6 do coroutine.create(function() end) end` | limite de mémoire ou de temps |
| motif pathologique au pire cas des bornes | temps mesuré ≤ 10 ms, sinon test en échec |
| `error(setmetatable({}, {__tostring = function() while true do end end}))` | journal `<erreur non textuelle>`, aucun gel |
| `os`, `io`, `debug`, `load`, `loadstring`, `getfenv`, `setfenv`, `newproxy`, `require("/etc/passwd")` | `nil` ou erreur claire |
| `string.upper = nil`, `_G.journal = nil` (bac à sable) | erreur, l'autre script garde ses fonctions |
| 10 000 `monde.creer` | refus à 500, arrêt à 100 refus |
| 10 000 `minuterie.chaque(0.1, …)` | refus à 64 |
| écouteur qui émet son propre événement | chaîne coupée à 8 |
| handle d'une entité d'une autre mission | refus propre |
| bytecode Luau dans un fichier `.luau` | refus au chargement (texte seulement) |

### 9.2 Fuzz

Dans `mcf/fuzz` (cargo-fuzz, déjà en place pour les lecteurs) :

- `script_paquet` : paquet de mission au hasard (manifeste, chemins, fichiers) → validation sans panique.
- `script_source` : source Luau au hasard (graines : corpus hostile + exemples) → compile et exécute sous quotas ;
  contrôle : pas de panique, temps total borné, mémoire bornée.

### 9.3 Mesures (brutes, même mauvaises)

À l'étape 1 : mémoire d'une VM vide, coût de l'interruption (boucle de calcul avec et sans), coût d'un appel
d'API, coût d'une compilation de 256 Kio, pire motif. À l'étape 4 : 50 objets scriptés sur le serveur à 30 Hz,
temps de la phase des scripts par tick (moyenne, p99).

## 10. Étapes (après relecture de Boss)

| Étape | Contenu | Critère de fin |
|---|---|---|
| 1. Socle | crate `mcf_script` **sans Bevy** ; dépendance mlua (`luau`) ; `cargo deny` ; VM en bac à sable, bibliothèques retirées, mémoire, interruption, arrêt collant ; tests M1 – M8 | tests verts en profil dev (`cargo test -p mcf_script --lib -j 6`) + mesures de l'étape 1 |
| 2. Ordonnanceur | événements, minuteries, tâches, quotas par script et par domaine, commandes différées, journal | corpus hostile complet vert |
| 3. Paquet | manifeste, capacités, `require` limité au paquet, validation ; cibles de fuzz | fuzz sans plantage sur une durée fixée par Boss |
| 4. Serveur | plugin Bevy (feature) dans `mcf_server` : phase des scripts, handles d'entités, API du moteur, interface pour Game (§ 7.3) | mission d'exemple (porte piégée) jouée sur le serveur local ; mesure 50 objets |
| 5. Game | API du jeu, éditeur du joueur (champ `script` d'un objet) | côté Game |
| 6. Hors processus | `mcf_script_hote` + bac à sable de l'OS | **avant** les scripts de n'importe quel joueur sur un serveur public |

Build : Luau se compile en C++. Le premier build de l'étape 1 est un **build lourd** : il attend un créneau donné
par Boss (mémoire du PC). Les tests se lancent en profil dev, crate ciblée, jamais `--release`.

## 11. Questions ouvertes

1. Mémoire par domaine (proposé) ou par script (VM par script, coût à mesurer) : § 5.1, décision de Boss.
2. Tâches suspendues de force (interruption en mode « yield ») ou arrêtées au dépassement : à trancher à
   l'étape 2 après essai.
3. Persistance des données d'une mission entre deux parties (sauvegarde) : hors v1 ; si Game la veut, une
   capacité `donnees` avec quota de taille.
4. Scripts côté client (interface, effets) : hors v1 ; demande une nouvelle spec (même bac à sable, et aucun
   effet sur l'état du jeu).
