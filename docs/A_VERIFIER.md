# À vérifier par Elix

Ce que seul un humain peut juger. Chaque point donne les étapes exactes.

## Son mono en stéréo (jalon 1)
Vérifié par mesure (même crête en mono et en stéréo), pas à l'oreille.
1. Importer une voix enregistrée en mono et une musique stéréo.
2. À faire quand la lecture existera (jalon 4) : écouter si la voix a le niveau attendu par rapport à la musique.

## Effets intégrés (jalon 2, 2b.5)
Vérifiés par le calcul ; reste à juger à l'œil si les réglages « tombent bien ».
1. Ouvrir les images de `crates/kino-render/tests/reference/` (`mire.png` est l'original, 128×64 : zoomer).
2. Regarder surtout `vignette.png` (forme et douceur), `sharpen.png` (liserés colorés sur les bords francs : normal
   pour un masque flou, mais à juger), `brightness_contrast.png` et `invert.png` (inversion faite en sRGB).
3. Dire ce qui paraît faux ou mal dosé ; les réglages par défaut de chaque effet sont dans son `effect.json`.

## Incrustation fond vert sur une vraie prise (jalon 2)
Vérifiée sur des couleurs pures seulement.
1. Importer une prise sur fond vert, poser `chroma_key` (réglages par défaut), puis `render_frame`.
2. Juger le bord des cheveux et le reflet vert sur la peau ; noter les réglages qui donnent le meilleur résultat.

## Import et reconnexion dans la bibliothèque (jalon 3, 3.4)
Le dépôt de fichiers et le panneau sont testés automatiquement ; les dialogues Windows et le glisser-déposer
depuis l'Explorateur ne le sont pas.
1. Lancer `target\release\kino.exe`, cliquer « Importer… », choisir plusieurs vidéos, photos et sons : ils
   apparaissent avec leur vignette, la fenêtre ne se fige pas pendant que le dialogue est ouvert.
2. Glisser un dossier de rushes depuis l'Explorateur sur la fenêtre : le cadre orange apparaît au survol, les
   médias arrivent ; Ctrl+Z les retire tous d'un coup.
3. Enregistrer, fermer, renommer le dossier de rushes, rouvrir : les médias sont en rouge « Fichier manquant ».
   « Relier… » sur l'un d'eux, choisir le fichier dans le dossier renommé : tous les autres se relient aussi.
4. Juger la taille des vignettes et la lisibilité de la ligne d'informations (petit texte gris).

## Timeline : lecture du montage et déplacements (jalon 3, 3.5)
Vérifié par tests et captures ; le confort ne se mesure pas.
1. Ouvrir un projet avec quelques clips (ou en monter un par le serveur MCP), regarder la timeline.
2. Molette : avancer et reculer dans le temps ; Ctrl+molette : zoomer sur un endroit précis ; Alt+molette : pistes.
   Dire si la vitesse de défilement et le pas du zoom conviennent, et si la molette devrait plutôt faire défiler
   les pistes.
3. Glisser sur la règle : l'image suit-elle assez vite ? Les couleurs des clips et les formes d'onde sont-elles
   lisibles ?

## Montage à la souris (jalon 3, 3.6)
Tous les gestes sont testés en simulant la souris ; la sensation ne l'est pas.
1. Monter trois clips : glisser deux vidéos et une musique de la bibliothèque sur la timeline.
2. Déplacer un clip, le rogner par ses bords, le passer sur une autre piste vidéo ; couper à la tête de lecture
   (Ctrl+B) ; supprimer (Suppr) et supprimer en refermant le trou (Maj+Suppr) ; annuler chaque geste (Ctrl+Z).
3. Juger : la prise des bords (6 px) est-elle facile ? L'aimantation (8 px, S pour la couper) gêne-t-elle ou
   aide-t-elle ? Le refus d'un chevauchement (message dans la barre d'état) est-il clair, ou faut-il écraser ?

## Inspecteur (jalon 3, 3.7)
Testé en simulant la souris (curseur, image clé, effet, transition) ; le confort ne l'est pas.
1. Choisir un clip vidéo : régler l'opacité au curseur, la position et l'échelle en glissant sur les champs, la
   rotation en tapant une valeur. Chaque réglage s'annule d'un seul Ctrl+Z.
2. Placer la tête de lecture dans le clip, cliquer le losange de la position, avancer, changer la position :
   l'image bouge-t-elle entre les deux clés ? Les flèches ramènent-elles bien sur les clés ?
3. « Ajouter un effet… » puis Vignette : régler ses curseurs. Les noms des réglages sont en anglais (`amount`,
   `size`…) : dire s'il faut des noms traduits dans les manifestes.
4. Deux clips bord à bord : « Ajouter une transition… », changer sa durée et son placement, regarder la coupe.
5. Juger : la visionneuse ne suit pas pendant qu'on glisse un curseur (seulement au relâcher) : est-ce gênant ?

## Palette de commandes et raccourcis (jalon 3, 3.8)
Testé en simulant le clavier ; un vrai clavier AZERTY ne l'est pas.
1. Ctrl+K, taper « coup », Entrée : le clip sous la tête de lecture est coupé. Échap ferme la palette.
2. Ctrl++ et Ctrl+- zooment la timeline ; Maj+Z l'ajuste. Sur un clavier AZERTY, « + » demande Maj : dire si
   Ctrl++ marche, sinon le pavé numérique.
3. Affichage → Raccourcis clavier… : « Modifier » sur « Couper à la tête de lecture », appuyer sur Alt+C. Fermer
   Kino, le relancer : Alt+C coupe toujours, Ctrl+B ne fait plus rien. « Par défaut » remet Ctrl+B.
4. Juger : les noms des actions sont-ils ceux qu'on chercherait ? Manque-t-il une action dans la palette ?

## Menu Fichier et récupération (jalon 3, 3.9)
Testé sans les dialogues natifs (ils ne se pilotent pas) ; la récupération est testée par copie simulée.
1. Fichier → Enregistrer sous… : le dialogue Windows s'ouvre-t-il dans le bon dossier, avec le nom du projet ?
   Taper un nom sans « .kino » : le fichier doit quand même finir en `.kino`.
2. Fichier → Ouvrir un projet… (Ctrl+O) avec un projet modifié : la question doit venir avant le dialogue.
3. Fichier → Projets récents : la liste survit-elle à un redémarrage ? Un projet supprimé du disque disparaît-il
   de la liste avec un message quand on le choisit ?
4. Plantage : modifier un projet enregistré, attendre 30 s (sauvegarde automatique), tuer Kino dans le
   gestionnaire des tâches, le relancer sur ce projet : « Reprendre la copie » doit rendre les modifications.
   Refaire avec un projet jamais enregistré : la copie est proposée au lancement de Kino sans projet.

## Critère du jalon 3 : monter trois clips avec un effet sans terminal
Tout ce chemin est couvert par des tests en simulant souris et clavier ; seul Elix peut dire s'il est confortable.
1. Lancer `target\release\kino.exe` (sans argument). Fichier → Enregistrer sous… : choisir un dossier et un nom.
2. Glisser trois fichiers (deux vidéos, une musique) de l'Explorateur sur la fenêtre, puis de la bibliothèque sur
   la timeline (« + Vidéo » et « + Audio » s'il n'y a pas de piste).
3. Choisir un clip, « Ajouter un effet… » → Flou gaussien, régler le rayon : la visionneuse le montre.
4. Ctrl+Z, Ctrl+Maj+Z ; Ctrl+S ; fermer et rouvrir par Fichier → Projets récents : tout est là.
5. Pendant l'import d'un dossier de vidéos lourdes, l'interface doit rester fluide (critère du jalon) : le dire.

## Pilote NVIDIA (pour l'export matériel, jalon 4)
FFmpeg annonce NVENC mais il refuse de s'ouvrir avec le pilote 581.80 (« Required: 13.1 Found: 13.0 »). Un pilote
NVIDIA 610 ou plus récent le rendrait utilisable ; en attendant, l'export utilisera libx264 (plus lent, même
qualité). Rien à faire si la vitesse d'export convient.

## Le son de la lecture (jalon 4, étape 4.5)
Ce qui est vérifié par les tests : chaque son sort à l'échantillon près, l'horloge compte ce qui a été joué, un
changement d'endroit ne laisse rien de l'ancien son. Ce que seule ton oreille peut juger :
1. Ouvrir un projet avec une vidéo et son son (clip lié). Espace : le son démarre sans claquement, l'image et le son
   sont ensemble (une claque des mains filmée tombe pile).
2. Laisser lire une minute : aucun craquement ni trou. S'il y en a, survoler le compteur d'images par seconde et
   noter le nombre de « silences ».
3. L, L, L : ×2, ×4, ×8, le son monte dans les aigus et suit. J : à l'envers. K : arrêt net.
4. Cliquer sur la règle pendant la lecture : le son repart du nouvel endroit, sans bout de l'ancien.
5. Les vumètres bougent avec le son ; une musique forte les fait passer au jaune, jamais au rouge sauf écrêtage.
6. Si la carte son n'est pas celle qu'il faut : Kino prend la sortie par défaut de Windows (à changer dans les
   réglages du son de Windows).

## Les proxys (jalon 4, étape 4.6)
Vérifié par les tests : mêmes images aux mêmes instants que l'original, couleurs et rotation gardées, reprise au
démarrage, annulation. À regarder :
1. Ouvrir un projet avec une vidéo 1080p ou 4K. Affichage → Lire dans les proxys. La barre d'état montre
   « Proxys 0/1 · 35 % » puis « Proxys 1/1 ».
2. Espace : la lecture est au moins aussi fluide qu'avant (compteur d'images par seconde), l'image un peu plus
   douce en pleine résolution, identique en cadrage et en couleurs.
3. Couper l'option : l'image redevient nette à la prochaine image. Exporter (outil MCP `export`) : la vidéo exportée
   est nette, jamais celle du proxy.
4. Fermer et rouvrir Kino : l'option est toujours là, et les proxys déjà faits sont pris tout de suite.

## L'export depuis l'interface (jalon 4, étape 4.7)
1. Fichier → Exporter… (ou Ctrl+M) : le fichier proposé est à côté du projet, avec son nom. Changer de préréglage :
   l'extension suit.
2. Ouvrir la liste des encodeurs : après une seconde, seuls ceux qui marchent sur ta machine (libx264 aujourd'hui ;
   h264_nvenc si le pilote NVIDIA est mis à jour).
3. Exporter une minute de montage : la barre avance, Kino reste utilisable pendant ce temps (lecture, montage).
   À la fin : « Montrer dans l'Explorateur » sélectionne le fichier ; il se lit dans le lecteur de Windows, son et
   image ensemble.
4. Relancer, puis « Annuler l'export » au milieu : aucun fichier `.partiel` ne reste dans le dossier.

## La lecture 1080p (critère du jalon 4)
Mesuré : 100 % des images en 1080p, avec ou sans proxy (`docs/MESURES.md`). À regarder :
1. Une vraie vidéo 1080p de ton téléphone ou de ta caméra, Espace : la lecture démarre en moins d'une seconde, sur
   la première image (pas de saut au début), le son avec elle.
2. Le compteur d'images par seconde reste à la cadence de la vidéo ; « sautées » reste à 0 ou presque.
3. Une vidéo 4K : sans proxy, elle saccade (attendu) ; avec Affichage → Lire dans les proxys, elle est fluide une fois
   le proxy fait.

## Le terminal intégré avec un vrai agent (jalon 5, étape 5.6)
Vérifié avec cmd (sortie, saisie, couleurs, Ctrl+Z envoyé au programme, Ctrl+T pour revenir) ; pas avec l'interface
plein écran d'un agent, que seul l'œil peut juger.
1. Lancer `kino.exe`, ouvrir un projet enregistré, Ctrl+T (ou l'onglet Terminal).
2. Choisir « Claude Code » (ou Codex, Gemini CLI s'ils sont installés) puis « Lancer ».
3. Juger : les couleurs, les cadres et les menus de l'agent s'affichent-ils bien ? Le curseur est-il au bon endroit ?
   Les flèches, Entrée, Échap, Ctrl+C et le collage (Ctrl+V) font-ils ce qu'on attend ?
4. Agrandir ou réduire le panneau : le texte se remet-il en place ?
5. Noter ce qui s'affiche mal (une capture aide) : `vt100` peut être remplacé par `alacritty_terminal` s'il ne suffit pas.

## Une vraie demande à un agent dans le terminal (critère du jalon 5)
Vérifié par les tests : un client MCP qui passe par le vrai `kino-mcp` modifie la timeline de l'application
ouverte, l'historique porte son nom, Ctrl+Z l'annule ; un effet créé par un agent s'affiche aussitôt. Ce qui reste,
c'est un vrai agent avec une vraie demande :
1. `cargo build --release`, puis lancer `target\release\kino.exe` et ouvrir (ou enregistrer) un projet avec deux
   ou trois vidéos dans la bibliothèque.
2. Affichage → Brancher un agent…, choisir Claude Code, « Écrire » : un `.mcp.json` apparaît à côté du projet.
3. Ctrl+T, choisir « Claude Code », « Lancer ». Au premier lancement, Claude Code demande d'approuver le serveur
   `kino` du projet : accepter.
4. Taper par exemple : « Mets les vidéos de la bibliothèque bout à bout sur une piste, coupe les deux premières
   secondes de chacune, et ajoute un fondu entre elles. »
5. Juger : la timeline change sous tes yeux pendant que l'agent travaille ; Affichage → Historique montre ses
   étapes avec « claude-code » comme auteur ; Ctrl+T pour revenir à la timeline, puis Ctrl+Z annule sa dernière
   étape (et l'agent le voit s'il relit le projet).
6. Demander ensuite : « Crée un effet qui passe l'image en noir et blanc avec un réglage d'intensité, et mets-le
   sur le premier clip. » L'effet apparaît dans l'inspecteur, avec son réglage, sans redémarrer Kino ; il est
   dans `%APPDATA%\Kino\effects`.
7. Noter ce qui a coincé (une demande mal comprise, un outil qui manque, une erreur) : ça guide le jalon suivant.

## L'éditeur de courbes (jalon 6, étape 6.3)
1. Ouvrir un projet, poser une couleur unie, choisir « Fondu entrant » dans la liste « Préréglage… » de
   l'inspecteur.
2. Affichage → Courbes… (Ctrl+G). La courbe de l'opacité monte de 0 à 1.
3. Glisser la seconde clé : la courbe suit la souris sans à-coup, la clé saute d'image en image. L'aperçu
   change au lâcher.
4. Cliquer la première clé, tirer ses poignées : la forme se règle à la main, comme dans After Effects ou
   Resolve ? Dire si le sens des poignées paraît naturel.
5. Double-cliquer sur le fond : une clé apparaît sur la courbe, sans saut. « Retirer la clé » l'enlève.
6. Ctrl+Z après chaque geste : un seul Ctrl+Z défait le geste entier.

## Les masques et les caches (jalon 6, étape 6.4)
1. Poser une vidéo, choisir « Ajouter un masque… → Ellipse » dans l'inspecteur. Seul un ovale reste visible.
2. Monter le « Contour progressif » à 60 : le bord devient doux, sans marches ni bande visible.
3. Cocher « Inversé », puis essayer « Soustraire » avec un second masque rectangle : le résultat est-il celui
   attendu d'un logiciel de montage ?
4. Déplacer et agrandir le clip (Position, Échelle) : le masque suit l'image.
5. Demander à un agent : « Mets un masque en forme d'étoile sur le premier clip, avec un bord adouci de 20 px. »
6. Cache : mettre un titre sur V2 au-dessus d'une vidéo sur V1, choisir « Cache : Alpha (piste au-dessus) » sur la
   vidéo. La vidéo n'apparaît plus qu'à travers les lettres ; le titre lui-même n'est plus dessiné.

## Le flou de mouvement (jalon 6, étape 6.5)
1. Animer la position d'un titre ou d'une image qui traverse l'écran en une demi-seconde.
2. Mettre « Flou de mouvement » à 180 dans l'inspecteur. En lecture, le mouvement paraît-il filmé (traînée douce),
   sans images fantômes ni saccades ? Essayer 360 pour un flou plus long.
3. Un clip immobile avec le flou à 180 doit rester parfaitement net.

## L'étalonnage et les oscilloscopes (jalon 6, étape 6.6)
1. Sur une vidéo, ajouter l'effet « Roues de couleur ». Baisser `lift` à −0,1, monter `gain` à 1,2, puis tirer
   `gamma_color` vers le bleu (x = 0,3) : les réglages répondent-ils comme dans un logiciel d'étalonnage, sans
   cassure ni bande dans les dégradés ?
2. Ajouter l'effet « Table de couleurs (LUT) », « Choisir… » un fichier `.cube` connu (un look de Resolve, une
   conversion LOG → Rec. 709) : le rendu ressemble-t-il à celui du logiciel d'origine ? Essayer `amount` à 0,5.
3. Ouvrir Affichage → Oscilloscopes… (Ctrl+Maj+G) et lire la vidéo : la forme d'onde et le vecteurscope suivent-ils
   l'image sans ralentir la lecture ? Une mire de barres de couleur doit tomber dans les carrés des cibles (75 %).

## Les effets audio (jalon 6, étape 6.8)
1. Sur une voix enregistrée, ajouter dans l'inspecteur « Réduction de bruit » : le souffle baisse-t-il sans que la
   voix sonne « sous l'eau » (gargouillis) ? Essayer `threshold` à −45 puis −60, `reduction` à 12 puis 30.
2. « Compresseur » à −20 dB, taux 4, puis `makeup` à 6 : la voix est-elle plus régulière, sans pompage audible ?
   Essayer `attack` à 1 ms et `release` à 50 ms pour l'entendre pomper exprès.
3. « Égaliseur » : `low_gain` à −12 enlève-t-il le grondement ? `mid_gain` à +6 autour de 3 000 Hz rend-il la voix
   plus présente ?
4. « Fondus » : 1 s d'entrée et 2 s de sortie, en `smooth` puis en `equal_power` : laquelle sonne le plus naturel ?
5. Lire le passage, puis l'exporter en WAV : le son est-il le même ? (Il l'est à l'échantillon près par mesure.)

## Le suivi d'un point (jalon 6, étape 6.9)
1. Une vidéo où un objet contrasté traverse l'image (une voiture, un visage). Ajouter un titre au-dessus.
2. Choisir la vidéo, placer la tête de lecture au début, Affichage → Suivre un point… ; régler le point sur l'objet
   (regarder la position dans la visionneuse), « Poser sur » le titre, « Suivre ». Le titre colle-t-il à l'objet en
   lecture, sans tremblement ? Ctrl+Z l'annule-t-il d'un coup ?
3. Sur une vidéo tournée à la main, « Stabiliser ce clip » sur un détail du décor : l'image est-elle plus calme ?
   (Les bords noirs qui apparaissent sont attendus : agrandir un peu le clip avec Échelle.)
4. Un masque ellipse avec un contour progressif et un flou sur un visage, « Poser sur » ce masque : le visage
   reste-t-il caché ?
5. Demander à un agent : « Fais suivre le titre sur la voiture. » (outil `track_point`).

## Les sous-titres (jalon 6, étape 6.10)
1. Fichier → Importer des sous-titres (.srt)… avec un vrai fichier (téléchargé ou exporté d'un autre logiciel),
   y compris un vieux fichier en Latin-1 avec des accents : les accents sont-ils justes ?
2. En lecture, les sous-titres tombent-ils au bon moment, lisibles sur une image claire comme sombre ?
3. Modifier un texte et un timing dans la timeline, puis Fichier → Exporter les sous-titres (.srt)… et ouvrir le
   fichier dans VLC avec la vidéo exportée : le résultat est-il celui de Kino ?

## Préréglages d'effets et bibliothèque (jalon 6, étape 6.11)
1. Sur un clip, poser deux ou trois effets (un étalonnage, une vignette), animer un réglage, puis « Enregistrer
   les effets… » dans l'inspecteur avec un nom.
2. Choisir d'autres clips et Affichage → Effets et transitions… : le préréglage apparaît-il en bas, et « Poser »
   donne-t-il le même rendu ? Un seul Ctrl+Z l'enlève-t-il ?
3. La bibliothèque est-elle pratique pour trouver un effet (recherche « flou », « noir ») ? Préférerais-tu un
   onglet fixe à côté de la bibliothèque de médias, ou le glisser-déposer d'un effet sur un clip ?

## Les budgets du jalon 6 sur ta machine (jalon 6, étape 6.12)
1. `cargo run --release -p kino-app --example mesures` dans le dossier du projet.
2. Les lignes « titre animé », « flou de mouvement » et « masque » doivent rester sous 16 ms sur la Quadro
   (estimées à 1,5, 4,4 et 3,4 ms depuis la session cloud). Copier le tableau dans `docs/MESURES.md` ou me le donner.

## La fenêtre Intelligence artificielle et le trousseau (jalon 7, étape 7.1)
1. Affichage → Intelligence artificielle… : chaque fonction dit-elle clairement ce qui manque ?
2. Ajouter à la main une API dans `%APPDATA%\Kino\ai.json` (section `http`, par exemple
   `{"name": "essai", "capabilities": ["generate_image"], "url": "https://exemple.invalid/v1"}`), rouvrir Kino,
   saisir une clé factice dans la fenêtre, « Enregistrer la clé ».
3. Ouvrir le Gestionnaire d'identification de Windows (Informations d'identification Windows) : une entrée
   `ai.essai` du service Kino y est-elle ? `ai.json` ne contient-il aucune clé ? « Retirer la clé » l'efface-t-elle ?

## La suppression des silences (jalon 7, étape 7.2)
1. Une vraie prise de parole (un vlog, une interview) avec des blancs. Édition → Supprimer les silences…,
   « Repérer » avec les réglages par défaut.
2. Les plages trouvées sont-elles de vrais blancs ? « Retirer » : la parole reste-t-elle naturelle (pas de mot
   mangé, pas de souffle coupé net) ? Essayer une marge de 0,05 s et 0,2 s : laquelle préfères-tu par défaut ?
3. Dans une pièce bruyante, faut-il monter le seuil (−30 dB) ? Le dire si −40 dB par défaut ne convient pas.

## Le repérage des plans (jalon 7, étape 7.3)
1. Une vidéo déjà montée (une bande-annonce, un clip musical) posée en un seul clip. Édition → Repérer les plans…,
   « Repérer ».
2. Les coupes franches sont-elles toutes trouvées, à la bonne image ? Y a-t-il de fausses coupes (flash,
   mouvement rapide, explosion) ? Les fondus enchaînés sont probablement manqués : est-ce gênant ?
3. « Couper aux plans » puis « Poser des repères » (après Ctrl+Z) : lequel sert le plus ?

## La transcription avec whisper.cpp (jalon 7, étape 7.4)
La session cloud n'a pas pu télécharger de modèle (huggingface.co bloqué) : seul un faux whisper-cli y a tourné.
1. Télécharger whisper.cpp pour Windows (https://github.com/ggml-org/whisper.cpp/releases, archive `whisper-bin-x64`)
   et un modèle (`ggml-base.bin` ou `ggml-small.bin`, https://huggingface.co/ggerganov/whisper.cpp).
2. Affichage → Intelligence artificielle… : chemin de `whisper-cli.exe`, du modèle, langue `fr` ; « Enregistrer ».
   La transcription doit passer à « Prête ».
3. Demander à un agent : « Transcris la vidéo, puis ajoute des sous-titres automatiques » (outils
   `transcribe_media`, `subtitles_from_transcript`). Le texte est-il juste, les sous-titres au bon moment, et
   combien de temps a pris la transcription pour une minute de vidéo ?
4. Si whisper-cli échoue, me copier le message d'erreur de Kino (il reprend les dernières lignes de whisper-cli).

## Le montage par le texte (jalon 7, étape 7.5)
1. Avec whisper.cpp installé (étape 7.4), choisir un clip d'interview, Affichage → Transcription…, « Transcrire ».
2. Cliquer des mots : la tête de lecture va-t-elle au bon endroit ? Maj+clic pour choisir une phrase ratée ou des
   « euh », « Supprimer les mots choisis » : la coupe s'entend-elle (mot coupé, souffle) ? La marge de 0,05 s
   convient-elle ?
3. « Sous-titres automatiques » : les répliques sont-elles lisibles et au bon moment ?

## Le recadrage vertical (jalon 7, étape 7.6)
1. Une vidéo 16:9 avec une personne qui bouge (une interview filmée large, un sportif). Édition → Recadrer en
   vertical…, 9:16, « Créer la séquence recadrée ».
2. Ouvrir la nouvelle séquence (« … 9:16 ») et la lire : le sujet reste-t-il dans le cadre ? Le cadre est-il calme
   ou trop nerveux ? Saute-t-il bien aux coupes ?
3. Sur une vidéo où le décor est plus contrasté que le sujet, le cadre se trompe-t-il ? (Ce serait le signe qu'il
   faut un modèle de détection de personnes.)

## La suppression de l'arrière-plan (jalon 7, étape 7.7)
1. Installer un programme de détourage, par exemple rembg (`pip install "rembg[cli]"`, licence MIT ; son modèle
   par défaut, u2net, est sous Apache-2.0).
2. Dans `%APPDATA%\Kino\ai.json`, ajouter :
   `"segmenter": { "program": "rembg", "args": ["i", "-om", "{input}", "{output}"] }` (`-om` : masque seul).
   Affichage → Intelligence artificielle… : « Détourage » doit être prêt.
3. Une courte vidéo d'une personne (5 s), une image ou une couleur sur la piste du dessous. Choisir le clip,
   Édition → Supprimer l'arrière-plan…, « Détourer ». Combien de temps pour 5 s ? Le contour scintille-t-il ?
4. Le dire si le détourage est trop lent : un programme qui traite un dossier entier en une fois serait la suite.

## La génération par API (jalon 7, étapes 7.8 et 7.9)
Seulement si tu veux payer une API : rien n'est appelé sans ton clic.
1. Décrire l'API dans `%APPDATA%\Kino\ai.json`, par exemple pour une API d'images au format OpenAI :
   `{"name": "images", "capabilities": ["generate_image"], "url": "https://api.openai.com/v1/images/generations",
   "request": {"model": "gpt-image-1", "prompt": "{prompt}", "size": "1024x1024"},
   "response": {"base64": "data.0.b64_json"}, "extension": "png"}` dans la liste `http`.
2. Affichage → Intelligence artificielle… : saisir la clé (elle va dans le Gestionnaire d'identification).
3. Fichier → Générer un média…, « Image », une demande, « Générer » : l'image arrive-t-elle dans la bibliothèque, et
   dans `genere/` à côté du projet ? Le message d'erreur est-il clair avec une mauvaise clé ?

## Les budgets du jalon 7 sur ta machine (jalon 7, étape 7.10)
1. `cargo run --release -p kino-app --example mesures` : les lignes « Silences », « Plans » et « Recadrage »
   (5 ms, 3,5 s et 3,3 s dans la session cloud) ; me donner le tableau.
