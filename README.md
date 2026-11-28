# Kino (nom de code)

Logiciel de montage vidéo pensé pour les agents IA, en Rust.

## État actuel : jalon 3, l'application de montage

| Crate | Rôle |
|---|---|
| `kino-core` | Document de projet (séquences, pistes, clips, effets, images clés), commandes validées, undo/redo, sauvegarde `.kino` (JSON versionné : les anciens fichiers s'ouvrent toujours) |
| `kino-media` | Lecture des médias via FFmpeg : infos d'un fichier, image à un instant donné (RGBA, couleurs converties selon l'espace BT.601/709/2020 du fichier, deviné s'il n'est pas indiqué), son (f32), cache d'images, décodeurs qui restent ouverts pour lire à la suite (`VideoStream`, `AudioStream`) |
| `kino-render` | Rendu sur la carte graphique (wgpu) : images de travail en lumière linéaire 16 bits, sortie PNG ; rendu logiciel de secours sans carte ; composition d'une séquence à un instant (pistes superposées, position, échelle, rotation, opacité, huit modes de fusion, couleur unie, séquences imbriquées, fondu enchaîné et passage par le noir ou le blanc, aperçu réduit) ; registre d'effets et de transitions (un dossier par effet : `effect.json` + `shader.wgsl`, vérifiés au chargement, voir `docs/EFFETS.md`), effets appliqués aux clips et aux calques d'effets ; quatorze effets intégrés (flou gaussien, flou directionnel, luminosité/contraste, saturation, teinte, courbes, exposition, incrustation fond vert, vignette, netteté, noir et blanc, inversion, recadrage, miroir) ; mixage du son d'une séquence (volume et panoramique animés, pistes muettes, vitesse et sens inverse, fondus des transitions, séquences imbriquées), le même pour la lecture et l'export |
| `kino-analysis` | Analyse des images sur le processeur : suivi d'un point (corrélation normalisée, précise sous le pixel), appliqué en images clés à un calque, un masque ou au clip lui-même (stabilisation) |
| `kino-export` | Export d'une séquence en fichier : préréglages (YouTube 1080p, vertical 9:16, H.265 compact, ProRes haute qualité, audio seul en WAV, suite d'images PNG), encodeurs matériels (NVENC, Quick Sync, AMF) essayés avant d'être choisis avec repli sur libx264/libx265, son mixé puis images envoyées à ffmpeg (synchronisation exacte), progression, annulation sans fichier laissé ni fichier existant abîmé |
| `kino-agent` | Le serveur MCP en bibliothèque : protocole, outils, vérification des effets, au-dessus d'un projet en fichier ou de celui ouvert dans l'application |
| `kino-mcp` | Ce serveur en entrée/sortie standard, pour n'importe quel agent |
| `kino-session` | Le propriétaire unique du projet : un fil qui applique les commandes reçues par canal, publie un instantané à chaque modification, enregistre, sauvegarde automatiquement et laisse un fichier de récupération en cas de plantage |
| `kino-app` | L'application (`kino.exe`, egui) : fenêtre sur la même carte graphique que le rendu, thème sombre, textes en français et en anglais, panneaux bibliothèque, visionneuse, inspecteur et timeline (redimensionnables) ; bibliothèque (import par le bouton, par dossier entier ou en glissant des fichiers sur la fenêtre, analyse en fond, vignettes gardées dans `%LOCALAPPDATA%\Kino\cache`, médias manquants signalés en rouge et reliables, les autres fichiers du même dossier suivant d'eux-mêmes) ; timeline (règle avec timecodes et repères, pistes vidéo puis audio, clips avec nom, vignette et forme d'onde, transitions, clips liés, pistes muettes ou verrouillées, médias manquants en rouge ; molette pour avancer dans le temps, Ctrl+molette pour zoomer autour de la souris, Alt+molette pour les pistes, clic sur la règle pour placer la tête de lecture, que la vue suit) ; montage à la souris (clic pour choisir un clip et ses clips liés, Ctrl+clic ou cadre pour en choisir plusieurs, glisser pour déplacer, y compris vers une autre piste du même type, glisser un bord pour rogner, aimantation sur les bords, la tête de lecture et les repères avec S, Ctrl+B pour couper à la tête de lecture, Suppr pour supprimer, Maj+Suppr pour supprimer en refermant le trou, médias glissés depuis la bibliothèque, boutons « + Vidéo », « + Audio », muet et verrou par piste ; chaque geste s'annule d'un seul Ctrl+Z) ; inspecteur (propriétés du clip choisi : position, échelle, rotation, ancrage, opacité, fusion, couleur, texte et son style, volume, panoramique, vitesse ; curseurs, champs et listes, clic droit sur un nom pour revenir à la valeur par défaut ; image clé à la tête de lecture avec le losange, précédente et suivante avec les flèches ; effets ajoutés depuis « Ajouter un effet… » avec des réglages tirés de leur manifeste, retirés d'un clic ; transition vers le clip suivant : type, durée en images, placement ; un réglage = un seul Ctrl+Z, envoyé au relâcher) ; visionneuse rendue dans son propre fil (l'interface ne se fige pas), affichée sans copie depuis la carte, aperçu en pleine résolution, moitié ou quart, avertissements du rendu visibles, image par image avec ← et →, Origine et Fin ; annuler / rétablir / enregistrer (Ctrl+Z, Ctrl+Maj+Z ou Ctrl+Y, Ctrl+S), confirmation avant de fermer un projet modifié, journal dans `%LOCALAPPDATA%\Kino\logs` ; palette de commandes (Ctrl+K : taper quelques lettres du nom d'une action, avec ou sans accents, en français ou en anglais, puis Entrée) ; raccourcis modifiables (Affichage → Raccourcis clavier…, « Modifier » puis la combinaison voulue), gardés dans `%APPDATA%\Kino\settings.json`, les menus et les bulles d'aide montrant toujours les raccourcis en vigueur ; menu Fichier (nouveau Ctrl+N, ouvrir Ctrl+O, enregistrer sous Ctrl+Maj+S, dix projets récents ; un projet modifié demande « Enregistrer / Ne pas enregistrer / Annuler » avant d'être fermé ; après un plantage, la copie de récupération est proposée à l'ouverture du projet, ou au lancement pour un projet sans titre)  ; lecture (Espace ou le bouton orange : les images sont composées d'avance dans un fil, avec des décodeurs qui restent ouverts, et celles qui arriveraient en retard sont sautées pour rester à l'heure ; images par seconde et images sautées affichées pendant la lecture ; le son mixé sort par la carte son par défaut et c'est lui qui donne l'heure à l'image ; J et L lisent en arrière et en avant, plus vite à chaque appui jusqu'à ×8, K arrête ; vumètres gauche et droite, rouges à pleine échelle) ; proxys (Affichage → Lire dans les proxys : chaque vidéo plus grande que 960 pixels reçoit en fond une copie légère, gardée dans `%LOCALAPPDATA%\Kino\cache\proxys`, que la visionneuse et la lecture prennent à sa place ; l'avancement est dans la barre d'état ; l'export utilise toujours les originaux) ; export (Fichier → Exporter…, Ctrl+M : préréglage, encodeur automatique ou choisi parmi ceux qui marchent sur la machine, fichier proposé à côté du projet ; l'export tourne dans son propre fil pendant qu'on continue à monter, avec sa barre de progression, un bouton pour l'annuler sans rien laisser derrière, et « Montrer dans l'Explorateur » à la fin) ; historique (Affichage → Historique…, Ctrl+H : chaque étape avec son auteur, vous ou le nom de l'agent, et ses commandes ; un clic ramène le projet à cette étape ; les agents lisent le même historique avec l'outil MCP `get_history`) ; terminal intégré (onglet Terminal à côté de la timeline, ou Ctrl+T : PowerShell, Claude Code, Codex ou Gemini CLI lancés dans le dossier du projet, couleurs, curseur, molette pour remonter ; quand il a la main, tout le clavier va au programme, Ctrl+C compris, sauf Ctrl+T qui ramène à la timeline ; le programme reçoit `KINO_AGENT`, le chemin d'`agent.json`, pour que `kino-mcp` se branche sur Kino ; liste des programmes modifiable dans `settings.json`, clé `terminal_programs`) ; skills (Affichage → Skills… : les guides `.md` des agents, du projet et globaux, lus, modifiés, créés depuis un modèle, voir plus bas) ; `kino projet.kino` ouvre un projet comme le menu |

Lecture mesurée sur une Quadro P1000 : 1080p fluide, 4K fluide avec les proxys (`docs/MESURES.md`).
Pas encore là : IA intégrée (jalon 7),
mode photo (jalon 8).
Vérifier la sortie son sans bruit : `cargo run -p kino-app --example sortie_son`. Mesurer la lecture 1080p et 4K (originaux et proxys) : `cargo run --release -p kino-app --example lecture`.
Mesurer un appel d'outil par le relais (1 à 2 ms) : `cargo build --release -p kino-mcp` puis
`cargo run --release -p kino-mcp --example relais`.
Mesures de performance (ouverture, commandes, interface, rendu 1080p) : `docs/MESURES.md`, refaites par
`cargo run --release -p kino-app --example mesures`.
Une image de la séquence se rend déjà (`render_frame`) : c'est ce que l'agent regarde pour vérifier son montage.

Ce que le modèle sait déjà faire :

- **Séquences multiples** : un projet contient plusieurs timelines indépendantes (`add_sequence`,
  `remove_sequence`, `set_sequence`), chacune avec sa taille d'image et sa cadence.
- **Sources de clip** : un clip montre un média, une autre séquence (précomposition, les boucles sont
  refusées) ou un générateur (`solid` couleur unie, `text`, `adjustment` calque d'effets).
- **Propriétés de clip animables** (`set_clip_prop`, `set_clip_keyframe`, `remove_clip_keyframe`) : position,
  échelle, rotation, point d'ancrage, opacité et mode de fusion en vidéo ; volume (dB) et panoramique en audio ;
  couleur, texte et taille du texte pour les générateurs.
- **Texte et titres** (générateur `text`) : rendu avec les polices installées (ligatures, accents, écritures de
  droite à gauche), net à toutes les échelles d'aperçu ; police (`font`), graisse (`weight`), italique (`style`),
  alignement des lignes (`align`), interligne (`line_height`), espacement des lettres (`letter_spacing`), contour
  (`outline_width`, `outline_color`) et machine à écrire (`reveal`, part des caractères affichés, à animer de 0 à
  1). Le titre est centré sur sa position et se transforme, s'anime et reçoit des effets comme une image. Une
  police absente est remplacée par celle du système, avec un avertissement.
- **Vitesse** (`set_clip_speed`) : ralenti, accéléré ou à l'envers (`0.5`, `2`, `-1`) ; le rognage et la coupe
  en tiennent compte.
- **Rampe de vitesse** (propriété `speed_ramp`, animée avec `set_clip_animation` ou l'éditeur de courbes) : elle
  multiplie la vitesse du clip à chaque instant, par exemple 1 → 0.2 → 1 en `smooth` pour un ralenti qui arrive et
  repart en douceur. L'image et le son suivent la courbe ; couper ou rogner ne fait jamais sauter une image.
- **Arrêt sur image** (`freeze_frame`, ou Maj+F à la tête de lecture) : l'image est tenue 2 s par défaut et la
  suite recule d'autant ; le son lié laisse un silence. Le segment arrêté se rogne et se coupe comme un clip.
- **Clips liés** (`link_clips`, `unlink_clips`, `audio_track_id` sur `add_clip`) : l'image et le son d'une prise
  se déplacent, se rognent, se coupent, changent de vitesse et se suppriment ensemble.
- **Transitions** (`add_transition`, `remove_transition`) sur la coupe entre deux clips bord à bord, à cheval
  ou d'un seul côté ; Kino vérifie que les sources ont assez de contenu au-delà de la coupe.
- **Repères** (`add_marker`, `remove_marker`) sur une séquence ou sur un clip, instant ou plage, avec nom,
  note et couleur ; ceux d'un clip suivent son contenu.
- **Montage en décalage** : `ripple_delete` referme le trou, `insert_clip` pousse la suite (sur la piste ou,
  avec `all_tracks`, sur toutes les pistes et les repères) ; un clip lié ne part jamais sans les siens.
- **Copier** : `duplicate_clip` copie un clip et ses clips liés dans la séquence ; `paste_clip` pose ailleurs
  (autre séquence comprise) un clip tel que `get_project` le donne, entièrement revérifié.
- **Projet portable** : les médias rangés sous le dossier du projet sont enregistrés en chemin relatif ;
  `relink_media` reconnecte un fichier déplacé, et `get_project` signale les médias introuvables.
- **Effets** (`list_effects`, `add_effect`) : quatorze effets intégrés et trois transitions, chacun décrit par son
  manifeste (paramètres, types, bornes) ; un nom inconnu ou une valeur hors bornes est refusé. D'autres effets
  se chargent depuis `%APPDATA%\Kino\effects` (lu par l'application et par `kino-mcp`) ou un dossier passé avec
  `--effects`, voir `docs/EFFETS.md`.
- **Effets écrits par un agent** (`create_effect`) : l'agent donne un nom, un manifeste et un shader WGSL ; Kino
  le vérifie comme au chargement (le shader est compilé), et s'il est refusé renvoie l'erreur du compilateur sans
  rien écrire. Accepté, il est écrit dans `%APPDATA%\Kino\effects\<nom>` et utilisable aussitôt, y compris dans
  l'application ouverte (visionneuse et inspecteur le prennent sans redémarrer). Rappeler avec le même nom remplace
  l'effet ; un effet intégré n'est jamais remplacé.
- **Rendu d'une image** (`render_frame`) : compose une séquence à un instant sur la carte graphique et l'écrit
  en PNG, pour que l'agent (ou l'humain) vérifie le résultat ; `scale` pour un aperçu réduit.
- **Voir le montage** : `contact_sheet` met plusieurs images d'une plage côte à côte sur un seul PNG (12 par
  défaut) ; `timeline_summary` résume une séquence en quelques lignes (pistes, clips dans l'ordre, trous,
  transitions, repères). Quand Kino est ouvert, l'agent lit et place la tête de lecture (`get_playhead`,
  `set_playhead`) et les clips choisis (`get_selection`, `select_clips`) : « ce clip », c'est celui que tu as
  choisi ; et il peut te montrer de quoi il parle.
- **Export** (`list_export_presets`, `export`) : écrit la séquence (ou une plage) en MP4, MOV, WAV ou suite de
  PNG selon un préréglage ; `list_export_presets` dit aussi quels encodeurs vidéo marchent sur la machine.
- **Paramètres typés** : un paramètre d'effet est un nombre, un booléen, un texte, un point
  `{"x": 960, "y": 540}` ou une couleur `{"r": 1, "g": 0.5, "b": 0, "a": 1}`.
- **Images clés** sur les nombres, les points et les couleurs, avec leurs transitions : `hold`, `linear`,
  `smooth`, `ease_in`, `ease_out`, `ease_in_out`, `back_out` (dépasse un peu puis revient), ou une courbe de
  Bézier `{"bezier": [x1, y1, x2, y2]}` (les mêmes quatre nombres que `cubic-bezier` en CSS).
- **Animation d'un coup** (`set_clip_animation`) : toutes les clés d'une propriété en un appel, un seul Ctrl+Z.
- **Préréglages d'animation** (`list_animation_presets`, `apply_animation_preset`, et la liste « Préréglage… » de
  l'inspecteur) : fondu entrant et sortant, glissé depuis la gauche, sortie par la droite, montée en apparaissant,
  apparition qui rebondit, machine à écrire, zoom lent. Ils partent de la valeur actuelle du clip et se cumulent
  (un fondu entrant puis un fondu sortant). D'autres se déposent en `.json` dans `%APPDATA%\Kino\presets` (format
  dans `crates/kino-agent/presets/`).
- **Copier/coller d'animations** (`paste_animation`, boutons « Copier l'animation » et « Coller l'animation » de
  l'inspecteur) : les propriétés animées d'un clip sur d'autres, aux mêmes instants.
- **Masques** (`add_mask`, `remove_mask`, `set_mask`, `set_mask_prop`, `set_mask_animation`, section « Masques »
  de l'inspecteur) : rectangle (coins arrondis), ellipse ou tracé de Bézier fermé sur un clip vidéo ; contour
  progressif, expansion, opacité, inversion ; plusieurs masques s'ajoutent, se soustraient ou se croisent ; tout
  s'anime, un tracé sommet par sommet. Les masques suivent le calque quand il bouge.
- **Caches de piste** (propriété `matte`, « Cache » dans l'inspecteur) : alpha, luma, ou inversés ; le calque de la
  piste juste au-dessus sert de cache et n'est plus dessiné.
- **Flou de mouvement** (propriété `motion_blur`, « Flou de mouvement » dans l'inspecteur) : angle d'obturateur
  de 0 à 720° (180 = le flou d'une caméra) ; le mouvement du calque (position, échelle, rotation) laisse une
  traînée. Un calque immobile ne coûte rien de plus.
- **Étalonnage** : effet « Roues de couleur » (`color_wheels` : lift, gamma, gain, chacun avec sa teinte) et effet
  « Table de couleurs (LUT) » (`lut` : un fichier `.cube` 3D, choisi dans l'inspecteur ou donné par un agent, avec
  sa force). Les effets écrits par un agent peuvent aussi déclarer un paramètre de type `lut`.
- **Effets audio** (`add_effect` sur un clip d'une piste audio, `list_effects` les donne avec `kind: audio`, et
  « Ajouter un effet… » dans l'inspecteur) : gain en décibels (`gain`, s'anime), fondus d'entrée et de sortie
  depuis les bords du clip (`fade` : linéaire, doux ou à puissance constante), égaliseur trois bandes
  (`equalizer` : graves et aigus en plateau, médiums en cloche), compresseur (`compressor` : seuil, taux, attaque,
  relâchement, gain de rattrapage) et réduction de bruit (`denoise` : atténue, bande par bande, ce qui reste sous
  un seuil). Ils s'enchaînent dans l'ordre, avant le volume et le panoramique ; la lecture et l'export entendent
  exactement le même son.
- **Suivi d'un point** (`track_point`, ou Affichage → Suivre un point… sur le clip vidéo choisi) : un point contrasté
  est suivi d'image en image sur la vidéo du clip, depuis la tête de lecture jusqu'à la fin du clip (ou à rebours),
  précis sous le pixel ; le suivi s'arrête si le point est perdu. Le résultat devient des images clés, en un seul
  Ctrl+Z : un autre clip (un titre, une image) suit le point, un masque le suit (pour flouter un visage, par
  exemple), ou le clip suivi est stabilisé (le point reste immobile à l'écran). Le suivi tourne dans son propre
  fil, avec sa progression et un bouton pour l'arrêter.
- **Sous-titres** (`import_srt`, `export_srt`, `add_subtitles`, ou Fichier → Importer / Exporter des sous-titres) :
  un fichier `.srt` devient une piste « Sous-titres » de clips de texte (blanc cerné de noir, en bas de l'image, un
  seul Ctrl+Z), qu'on retouche comme n'importe quel titre ; les clips de texte d'une piste s'exportent en `.srt`.
  Un agent peut aussi poser lui-même ses répliques (`add_subtitles`), avec un style et un décalage.
- **Préréglages d'effets** (`save_effect_preset`, `apply_effect_preset`, `list_effect_presets`, et dans
  l'inspecteur « Enregistrer les effets… » et « Préréglage d'effets… ») : la pile d'effets d'un clip (réglages et
  images clés) enregistrée sous un nom dans `%APPDATA%\Kino\effect_presets`, puis posée sur d'autres clips du
  même type de piste, à la suite de leurs effets ou à leur place, en un seul Ctrl+Z.
- **Bibliothèque des effets et transitions** (Affichage → Effets et transitions…) : effets vidéo, transitions,
  effets audio et préréglages, avec leur description et une recherche sans accents ; « Poser » met l'élément sur
  les clips choisis (une transition va vers le clip suivant).
- **Suppression des silences** (Édition → Supprimer les silences…, `detect_silences`, `remove_silences`) : les
  silences de ce qu'on entend sur la séquence (le mixage, volumes et effets compris) sont repérés sous un seuil en
  dB, s'ils durent assez longtemps, avec une marge gardée de chaque côté ; on les voit, puis on les retire de toutes
  les pistes en un seul Ctrl+Z, image et son ensemble. Hors ligne, sans modèle. `remove_ranges` retire n'importe
  quelles plages de temps de la même façon.
- **Changements de plan** (Édition → Repérer les plans…, `detect_scene_cuts`, `split_at_scene_cuts`) : les coupes
  à l'intérieur des vidéos de la séquence (les couleurs de l'image changent d'un coup, seuil adaptatif qui ignore un
  plan qui bouge) ; on coupe les clips à chacune (le son lié avec) ou on y pose un repère, en un seul Ctrl+Z. La
  vitesse et les rampes des clips sont prises en compte. Hors ligne, sans modèle.
- **Transcription** (`transcribe_media`, `get_transcript`, `set_transcript`, `subtitles_from_transcript`) : ce
  qui est dit dans un média, transcrit hors ligne par whisper.cpp (`whisper-cli` et un modèle, à indiquer dans la
  fenêtre Intelligence artificielle), rangé dans le projet avec le temps de chaque mot ; un agent le lit en temps
  du média ou de la séquence, le corrige, et en tire des sous-titres automatiques (deux lignes de 42 caractères au
  plus) en un seul Ctrl+Z.
- **Montage par le texte** (Affichage → Transcription…, `delete_transcript_words`) : le texte du clip choisi, mot
  par mot ; un clic va au mot, Maj+clic en choisit plusieurs, « Supprimer les mots choisis » les retire du montage
  (image et son, toutes les pistes, une petite marge sans toucher aux mots voisins) en un seul Ctrl+Z.
  « Transcrire » et « Sous-titres automatiques » sont dans la même fenêtre. Un agent retire un mot par son texte
  (« euh ») ou par sa place.
- **Recadrage vertical** (Édition → Recadrer en vertical…, `reframe_sequence`) : une nouvelle séquence 9:16, 4:5
  ou 1:1 de même hauteur montre la séquence principale (image et son) et suit son sujet de gauche à droite (là où
  l'image bouge et contraste), lissé dans chaque plan et qui saute aux coupes. Le résultat est une animation de
  position ordinaire, à retoucher à la main si besoin. Hors ligne, sans modèle.
- **Suppression de l'arrière-plan** (Édition → Supprimer l'arrière-plan…, `remove_background`) : chaque image du
  clip vidéo choisi passe par le programme de détourage indiqué dans `ai.json` (section `segmenter` : programme et
  arguments avec `{input}` et `{output}`) ; les masques, lissés dans le temps, deviennent une vidéo de cache rangée à
  côté du média, posée au-dessus du clip, et le clip passe en cache luma : seul le sujet reste, les pistes du dessous
  apparaissent derrière. Un seul Ctrl+Z. `move_track` change la place d'une piste.
- **Génération par API** (Fichier → Générer un média…, `generate_media`) : une image, une voix, une musique ou une vidéo demandée en texte à
  une API décrite dans `ai.json` (adresse, forme de la requête avec `{prompt}`, où lire le résultat : base64, adresse
  ou fichier brut), avec sa clé lue dans le trousseau ; le fichier est rangé dans `genere` à côté du projet et
  importé comme un média ordinaire. Aucune API n'est écrite en dur ni appelée sans demande.
- **Documents photo** (Fichier → Nouvelle image…, `add_photo_document`) : une image fixe à la taille choisie (HD,
  carré, vertical, A4 à 300 ppp…) dont les pistes vidéo sont les calques, avec un fond de couleur ; tout calque
  commence à 0 et dure une image, et les effets, masques, textes, modes de fusion et calques de réglage servent comme
  en vidéo.
- **Intelligence artificielle** (Affichage → Intelligence artificielle…, `list_ai_providers`) : l'état de chaque
  fonction d'IA (transcription, détourage, génération), prête ou grisée avec ce qu'il faut faire (installer
  whisper.cpp, enregistrer une clé). Les chemins et les API vont dans `%APPDATA%\Kino\ai.json` ; les clés, dans
  le trousseau de Windows, jamais dans un fichier ni dans un projet, et aucun outil MCP n'y touche.
- **Oscilloscopes** (Affichage → Oscilloscopes…, Ctrl+Maj+G) : forme d'onde (luma) et vecteurscope de l'image de la
  visionneuse, calculés sur la carte, avec les repères 0–100 % et les cibles des couleurs à 75 %.
- **Éditeur de courbes** (Affichage → Courbes…, Ctrl+G) : l'animation d'une propriété du clip choisi en courbe ;
  on glisse une clé dans le temps et en valeur, on tire les poignées de Bézier, on choisit la transition, on ajoute
  une clé d'un double-clic et on en retire une. Chaque geste s'annule d'un seul Ctrl+Z ; un agent fait la même
  chose avec `set_clip_animation`.

## Principe

On ne modifie jamais un `Project` directement : tout passe par `Editor::apply(Command)`.
L'interface, le terminal et les agents utiliseront la même porte, donc tout ce que
l'humain peut faire, l'IA peut le faire, et l'undo marche pour tout le monde.

## Compiler et tester (Windows)

1. Installer Rust : https://rustup.rs
2. Installer FFmpeg et l'ajouter au PATH (sert à lire les médias ; les tests en ont besoin) : `winget install Gyan.FFmpeg`.
   Sans PATH, indiquer le chemin de `ffmpeg.exe` dans la variable `KINO_FFMPEG` (`ffprobe.exe` doit être à côté).
3. Dans ce dossier :

```
cargo test
cargo build --release
```

Le serveur est dans `target\release\kino-mcp.exe`, l'application dans `target\release\kino.exe`
(`kino.exe projet.kino` ouvre un projet ; `KINO_LANG=en` passe l'interface en anglais).

## Brancher un agent

Le plus simple : dans Kino, Affichage → Brancher un agent… (ou « Brancher Kino… » dans le terminal). Kino montre le
fichier de configuration MCP qu'il écrirait pour Claude Code (`.mcp.json` du projet), Gemini CLI
(`.gemini/settings.json` du projet) ou Codex (`config.toml` de Codex, pour tous ses projets), avec son contenu
complet, et ne l'écrit qu'après « Écrire » ; ce que le fichier contenait déjà est gardé. Relance ensuite l'agent.

À la main, Claude Code, depuis le dossier où se trouvent tes vidéos :

```
claude mcp add kino -- C:\chemin\vers\kino-mcp.exe --project demo.kino
```

Puis demande par exemple : « importe intro.mp4, pose-le sur une piste vidéo et coupe-le à 3 secondes ».
À l'import, Kino lit lui-même la durée, les dimensions, la cadence et la présence de son : l'agent n'a qu'à
donner le chemin. Une vidéo sans son est refusée sur une piste audio.

Tout autre client MCP fonctionne pareil : la commande à lancer est `kino-mcp.exe --project ...`
(`--skills dossier` remplace le dossier `skills` du projet).
`--effects dossier` (répétable) ajoute des effets écrits à la main ; ceux qui sont invalides sont signalés au
lancement et dans `list_effects`.

Quand `kino.exe` est ouvert, il écoute aussi les agents sur la machine même (`127.0.0.1`, jamais le réseau) :
le port et un jeton tiré au hasard sont écrits dans `%LOCALAPPDATA%\Kino\agent.json` le temps que l'application
reste ouverte. Un agent qui s'y branche travaille sur le projet affiché : chaque modification apparaît aussitôt,
s'annule avec Ctrl+Z et porte son nom dans l'historique. `kino-mcp` s'y relie tout seul : lancé sans
`--project`, ou avec le projet ouvert dans l'application, il travaille dans l'application ; sinon (application
fermée, autre projet demandé, ou `--standalone`), il travaille seul sur le fichier. La réponse à
l'initialisation dit à l'agent dans quel mode il est. `--agent-file` (ou la variable `KINO_AGENT`) donne un autre
chemin pour `agent.json`.

## Skills

Un skill est un fichier `.md` : un guide que les agents lisent avant de monter (`list_skills`, `read_skill`) :
style de montage, rythme, effets permis, règles de la chaîne, etc. Deux dossiers : `skills` à côté du fichier
du projet, et `%APPDATA%\Kino\skills` pour tous les projets ; à nom égal, celui du projet gagne. La première
ligne du fichier est le résumé que voit l'agent.

Dans Kino, Affichage → Skills… les montre tous, avec leur origine (projet ou global) : un clic en ouvre un, on le
modifie et on l'enregistre ; « Créer depuis le modèle » en écrit un nouveau, dans le projet (une fois enregistré)
ou dans le dossier global, à partir d'un plan prêt à remplir (quand l'utiliser, règles, à éviter).
