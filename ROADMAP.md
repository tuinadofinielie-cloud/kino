# Kino : feuille de route et mode autonome

Ce fichier remplace les sections « Façon de travailler » et « Feuille de route » de `CLAUDE.md`.
En cas de contradiction avec `CLAUDE.md`, c'est ce fichier qui gagne. Les règles d'architecture
de `CLAUDE.md` restent valables.

Objectif : un logiciel de montage vidéo et photo en Rust (egui, Windows d'abord), pilotable
autant par des agents IA que par un humain, avec effets, animation, VFX, skills `.md` et terminal intégré.

---

## 1. Mode autonome

Elix veut que le code avance en continu, sans attendre son accord. Tu ne t'arrêtes donc plus
pour faire valider un plan.

### Décider seul, par écrit

- À chaque choix (crate, format, algorithme, compromis) : prends l'option que tu recommanderais
  et note-la dans `docs/DECISIONS.md` : date, choix, raison en deux lignes, alternatives écartées,
  et ce qu'il faudrait changer pour revenir en arrière.
- Entre deux options proches, prends la plus simple à remplacer plus tard.
- Une idée hors du jalon en cours va dans `docs/IDEES.md`, pas dans le code.

### Les seuls cas où tu t'arrêtes

1. Une action destructrice ou irréversible hors du dépôt (supprimer des fichiers d'Elix, réécrire
   un historique poussé, toucher au dépôt git de son dossier utilisateur).
2. Une dépense, un compte à créer, une clé d'API ou un secret à fournir.
3. Une installation système qui demande des droits administrateur.
4. Une des questions de la section 6, quand le travail ne peut vraiment plus avancer sans elle.

Dans tous les autres cas, tu continues. Si une tâche bloque après trois tentatives sérieuses :
note-la dans `docs/BLOCAGES.md` (ce qui a été essayé, ce qui manque), puis passe à la tâche
suivante qui n'en dépend pas. Ne reste jamais en boucle sur le même échec.

### Barrière avant chaque commit

```
cargo fmt --all && cargo test && cargo clippy --all-targets -- -D warnings && git commit ...
```

Toujours enchaînés avec `&&`. Jamais de commit rouge, jamais de test désactivé pour faire passer
la barrière (un test faux se corrige ou se supprime avec une raison écrite). Un commit par étape cohérente.

### Vérifier soi-même, y compris le visuel

- **Rendu** : produis un PNG hors écran et regarde-le toi-même (lis le fichier image). Compare aux
  images de référence avec une tolérance.
- **Interface** : capture la fenêtre ou utilise des tests d'instantané egui, puis regarde le résultat.
- **Son** : vérifie par mesure (niveau, fréquence, nombre d'échantillons, synchronisation).
- Ce que seul un humain peut juger (fluidité ressentie, confort de l'interface, qualité d'un son)
  va dans `docs/A_VERIFIER.md` avec les étapes exactes à suivre, et tu continues sans attendre.
- Ne jamais écrire qu'une chose fonctionne sans l'avoir exécutée. Si ce n'est pas vérifié, écris-le.

### Reprendre après une coupure

Une session peut s'arrêter à tout moment (limite d'usage, contexte résumé, redémarrage).

- Tiens `docs/ETAT.md` à jour après chaque commit : jalon et étape en cours, ce qui est fait,
  la prochaine action, les points ouverts.
- Au début de chaque session : lis `CLAUDE.md`, `ROADMAP.md`, `docs/ETAT.md`, `docs/DECISIONS.md`
  et `docs/BLOCAGES.md`, lance la barrière pour connaître l'état réel, puis reprends à la prochaine action.
- À la fin d'un jalon : coche-le ici, mets à jour le README, crée une étiquette git `jalon-N`,
  et enchaîne directement sur le suivant.

### Dépendances

- Avant d'adopter une crate : vérifie sa dernière version, sa maintenance, sa licence et son
  support de Windows. Les noms cités dans ce fichier sont des pistes, pas des décisions.
- Licences acceptées sans question : MIT, Apache-2.0, BSD, Zlib, MPL-2.0. Tout le reste (GPL, LGPL,
  licences propriétaires, modèles d'IA à usage restreint) : note-le dans `docs/A_DECIDER.md` et
  choisis une alternative en attendant.
- `Cargo.lock` reste versionné.

---

## 2. Principes à tenir dès maintenant

Ces points coûtent peu aujourd'hui et très cher s'ils arrivent tard.

1. **Format de projet versionné.** Champ `format_version` dans le `.kino`, fonction de migration
   pour chaque changement, et un dossier de vieux fichiers `.kino` ouverts par les tests.
   Un projet d'Elix ne doit jamais devenir illisible.
2. **Chemins de médias relatifs au projet** quand c'est possible, et un état « média manquant »
   avec reliaison, au lieu d'une erreur à l'ouverture.
3. **Rien de lent sur le fil de l'interface.** Décodage, rendu d'export, analyse et IA tournent
   dans des fils de travail, avec annulation. L'interface ne se fige jamais.
4. **Un seul propriétaire de l'`Editor`.** L'interface, le serveur MCP et les tâches de fond lui
   envoient des commandes par un canal et reçoivent un événement « projet modifié ». C'est ce qui
   permettra à un agent de modifier la timeline ouverte en direct.
5. **Le cache n'est pas le projet.** Vignettes, formes d'onde, proxys et images décodées vont dans
   un dossier de cache qu'on peut supprimer sans rien perdre.
6. **Budgets de performance mesurés** (`cargo bench` ou tests chronométrés) : ouverture d'un projet
   de 500 clips en moins d'une seconde, commande appliquée en moins de 5 ms, image d'aperçu 1080p
   composée en moins de 16 ms sur la machine d'Elix. Une régression de plus de 20 % se corrige avant d'avancer.
7. **Textes de l'interface dans une table de traductions** (français et anglais) dès le premier écran.
8. **Journal et récupération.** Journal dans un fichier (piste : `tracing`), sauvegarde automatique,
   et en cas de plantage une copie de récupération proposée au redémarrage.
9. **Intégration continue.** Un workflow GitHub Actions (Windows et Linux) qui lance la barrière.
   Le dépôt n'a pas encore de distant : prépare le fichier, il servira quand Elix poussera.
10. **Mémoire de l'undo bornée.** L'undo par copie est correct tant que le projet est petit. Mesure-le
    au jalon 3 ; si un projet de 500 clips dépasse quelques Mo par étape, passe au partage de structure
    (`Arc` par piste) et plafonne l'historique.

---

## 3. Jalons

Chaque jalon liste ses critères de réussite. Un jalon est fini quand tous ses critères sont vérifiés
et la barrière verte. Jalon 1 (`kino-media`) : fait. Jalon 2 (modèle et rendu GPU) : fait, étiquette `jalon-2`.
Jalon 3 (application) : fait, étiquette `jalon-3` (le montage de trois clips par Elix reste à confirmer dans
`docs/A_VERIFIER.md`). Jalon 4 (lecture et export) : fait, étiquette `jalon-4` (la fluidité et le son restent à
confirmer à l'œil et à l'oreille dans `docs/A_VERIFIER.md`). Jalon 5 (agents dans l'application) : fait, étiquette
`jalon-5` (une vraie demande à un agent dans le terminal intégré reste à essayer dans `docs/A_VERIFIER.md`).
Jalon 6 (animation et VFX) : fait, étiquette `jalon-6` (le rendu, le son et le suivi restent à juger à l'œil et à
l'oreille, et les budgets à mesurer sur la machine d'Elix, dans `docs/A_VERIFIER.md`).
Jalon 7 (IA intégrée) : fait, étiquette `jalon-7` à poser par Elix (whisper.cpp, un programme de détourage et une
vraie API restent à essayer sur sa machine, dans `docs/A_VERIFIER.md`).

### Jalon 2 : fondations du modèle et rendu GPU (fait)

Le modèle actuel est trop étroit pour la suite. On l'élargit maintenant, avant que l'interface
n'en dépende.

**2a. Modèle (dans `kino-core`, règle des 4 choses pour chaque ajout)**

- `format_version` et migration depuis les fichiers v0.1.
- Plusieurs séquences par projet (`Project.sequences`), une séquence pouvant servir de source à un
  clip d'une autre. C'est l'équivalent des précompositions d'After Effects ; refuser les cycles.
- Source d'un clip : média, séquence, ou générateur (couleur unie, texte, calque d'effets).
- Paramètres typés : nombre, booléen, point 2D, couleur, texte, choix dans une liste. Aujourd'hui
  seul `f64` existe, ce qui interdit une couleur ou une position. Images clés sur les types numériques.
- Interpolation : ajouter les courbes de Bézier (tangentes) à côté de hold, linear, smooth.
- Propriétés de clip animables : position, échelle, rotation, point d'ancrage, opacité, mode de
  fusion ; volume et panoramique pour l'audio ; vitesse (ralenti, accéléré, inversé).
- Transitions entre deux clips voisins (fondu enchaîné, etc.) : un objet attaché au point de coupe,
  avec une durée, sans autoriser le chevauchement libre.
- Liaison entre le clip vidéo et son clip audio (déplacés et coupés ensemble, déliables).
- Marqueurs sur la séquence et sur les clips, avec un texte : les agents s'en servent pour se repérer.
- Commandes de montage courantes : suppression avec fermeture du trou (ripple), insertion qui pousse
  la suite, copier/coller, dupliquer.

**2b. Rendu (`kino-render`, wgpu)**

- Correction des couleurs d'abord : `kino-media` lit l'espace de couleur du fichier, BT.709 par
  défaut en HD, avec un test.
- Composition en lumière linéaire, alpha prémultiplié, textures intermédiaires en flottants 16 bits.
  Conversion vers sRGB seulement à l'affichage et à l'export.
- Rendu d'une séquence à l'instant t : calques dans l'ordre des pistes, propriétés de clip,
  séquences imbriquées, générateurs, transitions.
- Résolution d'aperçu réglable (pleine, moitié, quart) sans changer le résultat à l'export.
- Registre d'effets : un effet = un fichier manifeste (nom, paramètres typés, valeurs par défaut,
  bornes) et un shader WGSL. Chargement depuis le dossier intégré et depuis un dossier utilisateur.
  Shader validé (naga) avant chargement : un effet invalide est refusé avec un message, sans planter.
- Premiers effets : flou gaussien, flou directionnel, luminosité/contraste/saturation, teinte,
  courbes, incrustation fond vert, vignette, netteté, recadrage, miroir.
- Outils MCP : `list_effects` (avec leurs paramètres) et `render_frame` qui renvoie l'image composée,
  pour que l'agent voie ce qu'il monte.

Critères : images de référence avec tolérance ; un fondu entre blanc et noir donne le gris attendu
en lumière linéaire ; un effet ajouté dans le dossier utilisateur apparaît sans recompiler ; un
fichier v0.1 s'ouvre toujours.

### Jalon 3 : application (`kino-app`, egui/eframe) (fait)

- Disposition : bibliothèque de médias, visionneuse, timeline, inspecteur, panneaux redimensionnables.
- Import par glisser-déposer et par dialogue ; vignettes et formes d'onde calculées en fond.
- Timeline : glisser, rogner, couper, aimantation, zoom, sélection multiple, pistes verrouillées ou muettes.
- Inspecteur généré depuis le manifeste des effets (un curseur, une couleur, un point selon le type).
- Palette de commandes (Ctrl+K) : toute commande est cherchable par son nom. Raccourcis modifiables.
- Annuler/rétablir, sauvegarde automatique, récupération, projets récents, médias manquants.
- Thème sombre soigné, textes français et anglais.

Critères : Elix monte trois clips avec un effet sans toucher au terminal ; l'interface reste fluide
pendant un import ; tests d'instantané des panneaux ; mesure de la mémoire de l'undo faite.

### Jalon 4 : lecture et export (fait)

- Lecture temps réel : décodeur qui reste ouvert et envoie les images à la suite, tampon d'avance,
  images sautées plutôt que son haché quand la machine ne suit pas.
- Moteur audio (piste : `cpal`) : mixage des pistes, volume et panoramique animés, l'horloge audio
  sert de référence pour la synchronisation, vumètres.
- Proxys : versions légères générées en fond pour les médias lourds, utilisées à l'aperçu seulement.
- Export en tâche de fond avec progression et annulation : préréglages (YouTube 1080p, vertical
  9:16, haute qualité, audio seul, suite d'images), choix du codec, encodeur matériel détecté
  (NVENC, Quick Sync, AMF) avec repli logiciel.
- Arrêt propre des processus ffmpeg dans tous les cas.

Critères : une séquence de 60 s exportée a la bonne durée, le bon nombre d'images et un son
synchronisé à moins d'une image près (vérifié par mesure sur un clap généré) ; lecture 1080p fluide
sur la machine d'Elix (à faire confirmer dans `A_VERIFIER.md`).

### Jalon 5 : agents dans l'application (fait)

- L'application héberge le serveur MCP (transport local, protégé par un jeton). `kino-mcp` en
  entrée/sortie standard devient un relais vers l'application ouverte, et garde son mode autonome
  quand elle ne l'est pas.
- Terminal intégré (pseudo-terminal Windows ConPTY + émulation) : on y lance Claude Code, Codex,
  Gemini CLI, Kimi, Mistral ou n'importe quel programme. Configuration MCP proposée automatiquement.
- Chaque action d'un agent apparaît dans l'historique avec son auteur, et s'annule comme les autres.
  Un lot d'un agent = une seule étape d'annulation.
- Outils pour voir et comprendre : `render_frame`, planche-contact d'une plage, résumé de la
  timeline, position de la tête de lecture, sélection courante, transcription (jalon 8).
- Skills : dossier global et dossier du projet, panneau pour les lire et les modifier, modèle de skill.
- Un agent peut écrire un nouvel effet (manifeste + WGSL) dans le dossier utilisateur, et il devient
  utilisable aussitôt, après validation du shader.

Critères : une demande tapée dans le terminal intégré modifie la timeline sous les yeux d'Elix et
Ctrl+Z l'annule ; test de bout en bout avec un faux client MCP ; un effet créé par un agent se charge.

### Jalon 6 : animation et VFX (fait)

- Éditeur de courbes d'images clés, copier/coller d'animations, préréglages d'accélération.
- Masques (rectangle, ellipse, tracé de Bézier) animables, avec contour progressif ; caches par
  luminance et par alpha.
- Flou de mouvement calculé sur les propriétés animées.
- Texte et titres (piste : `cosmic-text`) : polices système, styles, animation par propriété,
  sous-titres importés et exportés en SRT.
- Stabilisation et suivi de mouvement d'un point ; suivi appliqué à un calque ou un masque.
- Étalonnage : roues de couleur, courbes, LUT `.cube`, oscilloscopes (forme d'onde, vecteurscope).
- Vitesse variable avec courbe, arrêt sur image.
- Bibliothèque de transitions et de préréglages d'effets enregistrables.
- Effets audio : gain, fondus, égaliseur, compresseur, réduction de bruit simple.

Critères : chaque fonction a ses tests de modèle et une image de référence ; une animation de titre
complète réalisable uniquement par outils MCP.

### Jalon 7 : IA intégrée (fait)

- Abstraction de fournisseurs : modèles locaux (piste : ONNX Runtime via `ort`), programmes en ligne
  de commande, API HTTP externes. Clés stockées dans le trousseau de Windows, jamais dans le projet
  ni dans le dépôt. Sans clé ni modèle, la fonction est grisée avec une explication.
- Transcription (piste : Whisper local), sous-titres automatiques, montage par le texte (supprimer
  une phrase supprime le passage).
- Suppression des silences, détection des changements de plan, recadrage automatique vers le vertical.
- Détourage d'un sujet et suppression de l'arrière-plan par segmentation, propagée dans le temps.
- Génération (image, voix, musique, vidéo) par API externe, résultat importé comme un média normal.
- Toute fonction d'IA produit des commandes ordinaires : annulables, visibles, modifiables à la main.

Critères : tests avec un faux fournisseur ; aucune clé dans les fichiers ; chaque fonction marche hors
ligne quand un modèle local existe. Les modèles à licence restreinte passent par `A_DECIDER.md`.

### Jalon 8 : mode photo

- Document à calques réutilisant le moteur de rendu, les effets, les masques et le texte.
- Sélections (rectangle, lasso, baguette, sujet par IA), pinceau, gomme, tampon, correcteur.
- Calques de réglage non destructifs, modes de fusion, objets liés à un fichier.
- Import et export PNG, JPEG, WebP, TIFF ; import PSD en lecture si une crate fiable existe.
- Les mêmes outils MCP et skills que pour la vidéo.

Critères : un montage photo simple (détourage, fond remplacé, texte) fait à la main, puis refait par un agent.

### Jalon 9 : distribution

- Installateur Windows, icône, association des fichiers `.kino`.
- FFmpeg : téléchargé au premier lancement ou fourni avec l'application. La licence dépend de la
  version de FFmpeg choisie : question dans `A_DECIDER.md` avant de l'inclure.
- Mise à jour, page de réglages, rapport de plantage local, documentation utilisateur, exemples de skills.
- Builds Linux et macOS vérifiés par l'intégration continue.

---

## 4. Ordre de travail à l'intérieur d'un jalon

1. Écris le plan du jalon dans `docs/plans/jalon-N.md` (étapes, crates vérifiées, risques).
2. Pour chaque étape : test d'abord quand c'est possible, code, barrière, commit, mise à jour de `ETAT.md`.
3. À la fin : relis le diff complet du jalon comme le ferait un relecteur extérieur, corrige, puis étiquette.

## 5. Ce qu'il ne faut pas faire

- Commencer un jalon avant la fin du précédent, sauf pour contourner un blocage noté.
- Modifier un `Project` hors d'une commande, ou ajouter une fonction d'édition sans son outil MCP.
- Réécrire un module qui marche pour une raison de goût.
- Ajouter une dépendance lourde pour économiser cinquante lignes.
- Pousser vers un dépôt distant, publier ou installer quoi que ce soit sans demande d'Elix.

## 6. Questions pour Elix (`docs/A_DECIDER.md`)

Note-les avec ta recommandation, continue sur cette recommandation, et ne t'arrête que si le
travail ne peut plus avancer :

- Nom définitif du logiciel (Kino est un nom de code).
- Licence du projet (libre ou non).
- Quelle version de FFmpeg distribuer, et sous quelle licence.
- Quels fournisseurs d'IA externes brancher en premier, et qui paie les appels.
- Dépôt distant : où, public ou privé.
## 7. Travail en session cloud

Depuis le 2026-11-27, le travail se fait dans une session cloud (Linux, sans carte graphique ni écran) sur le dépôt
GitHub privé, pour ne plus charger le PC d'Elix.

1. **Préparer la machine** au début de chaque session :
   `sudo apt-get install -y ffmpeg mesa-vulkan-drivers libasound2-dev libudev-dev pkg-config`, puis
   `KINO_RENDER_SOFTWARE=1` et `CARGO_INCREMENTAL=0` pour toutes les commandes cargo.
2. **Pousser après chaque commit**, pour ne rien perdre si la session s'arrête. Une seule branche de travail ;
   Elix fusionne lui-même dans `main` (ou laisse la session pousser sur `main` s'il l'a demandé).
3. **Windows est vérifié par l'intégration continue** (`.github/workflows/ci.yml`). Après chaque envoi, regarder
   son résultat ; un échec sous Windows se corrige avant d'avancer.
4. **Rendu** : lavapipe pour les tests et les PNG de vérification, regardés avant d'être gardés.
5. **Captures de l'interface** : les mêmes partout, avec une tolérance (`common::snapshot_options`). Une capture
   refaite ici (`UPDATE_SNAPSHOTS=1`) doit être regardée, puis vérifiée par l'intégration continue sous Windows ;
   si Windows s'en écarte, le noter dans `A_VERIFIER.md` pour qu'Elix la refasse chez lui.
6. **Ce qui ne se vérifie que sous Windows ou sur une vraie carte** (ConPTY, encodeurs matériels, fluidité,
   budgets de performance) va dans `A_VERIFIER.md` avec les étapes exactes, et on continue.
7. **Les mesures de performance prises ici sont indicatives** (2 processeurs, rendu logiciel) : les noter comme
   telles ; les budgets se jugent sur la machine d'Elix.
