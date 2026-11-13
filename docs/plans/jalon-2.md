# Plan du jalon 2 : fondations du modèle (2a) et rendu GPU (2b)

## 2a. Modèle (`kino-core`)

Format de projet version 2. Chaque étape = un commit, avec la règle des 4 choses
(commande validée, tests, outil MCP, ligne de README).

| Étape | Contenu |
|---|---|
| 2a.1 | `format_version`, migration v1 → v2, dossier `tests/projets/` de vieux fichiers ; `Project.sequences` ; commandes `add_sequence`, `remove_sequence`, `set_sequence` ; `sequence_id` facultatif sur `add_track` (première séquence par défaut). |
| 2a.2 | Valeurs typées (`Value` : nombre, booléen, point, couleur, texte) ; `Param` typé ; images clés sur nombre, point, couleur ; interpolation de Bézier. |
| 2a.3 | Source d'un clip : média, séquence (cycles refusés) ou générateur (couleur unie, texte, calque d'effets). |
| 2a.4 | Propriétés de clip animables : position, échelle, rotation, ancrage, opacité, mode de fusion ; volume, panoramique ; paramètres des générateurs. Commandes `set_clip_prop`, `set_clip_keyframe`, `remove_clip_keyframe`. |
| 2a.5 | Vitesse (`set_clip_speed`) : ralenti, accéléré, inversé ; rognage et coupe en tiennent compte. |
| 2a.6 | Liaison vidéo/audio : `link_clips`, `unlink_clips`, `audio_track_id` sur `add_clip` ; déplacer, rogner, couper, supprimer agissent sur le groupe. |
| 2a.7 | Transitions au point de coupe : `add_transition`, `remove_transition` ; retirées d'office si les clips ne se touchent plus. |
| 2a.8 | Marqueurs de séquence et de clip : `add_marker`, `remove_marker`. |
| 2a.9 | Montage courant : `ripple_delete`, `insert_clip`, `paste_clip`, `duplicate_clip`. |
| 2a.10 | Chemins de médias relatifs au projet, `relink_media` ; mesures de performance (500 clips). |

Choix structurants (détail dans `DECISIONS.md`) :
- Identifiants uniques dans tout le projet : un `track_id` ou un `clip_id` suffit à trouver sa séquence.
- Un « choix dans une liste » est stocké comme un texte ; c'est le manifeste de l'effet qui dit que c'est un choix.
- Bézier : quatre nombres par segment, comme `cubic-bezier` en CSS (temps et valeur normalisés).
- Vitesse stockée en millionièmes (entier) : pas de flottant dans le calcul des temps.
- Les propriétés d'un clip et les paramètres d'un générateur partagent la même table `props`.
- Le texte est dans le modèle dès maintenant ; son dessin attend le jalon 6 (`cosmic-text`).

Risque principal : la réécriture de `command.rs`. Parade : les 17 tests existants restent verts à chaque étape.

## 2b. Rendu (`kino-render`)

Vérifié le 2026-11-13 : carte NVIDIA Quadro P1000 (4 Go, DX12 et Vulkan) ; FFmpeg 9.0.2 (Gyan « full ») ;
crates wgpu 30.0.2, naga 30.0.2, bytemuck 1.25, pollster 1.0, png 0.18 (licences MIT/Apache/Zlib).
Chaque étape = un commit, barrière verte.

| Étape | Contenu |
|---|---|
| 2b.1 | `kino-media` : espace de couleur lu par ffprobe (`MediaInfo.color` : matrice BT.601/709/2020, plage limitée ou pleine). Fichier non étiqueté : BT.709 en HD (largeur ≥ 1280 ou hauteur > 576), BT.601 sinon et pour les photos. Le décodage l'impose à ffmpeg au lieu de son défaut BT.601. Test : vidéo HD non étiquetée codée en BT.709, couleur retrouvée à ±4. |
| 2b.2 | Crate `kino-render`, socle wgpu hors écran : appareil sans fenêtre (adaptateur logiciel en secours), envoi d'une `Frame` en texture RGBA16F linéaire prémultipliée, relecture en RGBA8 sRGB, écriture PNG. Tests : aller-retour à ±1, conversion sRGB ↔ linéaire. |
| 2b.3 | Composition d'une séquence à un instant : pistes vidéo de bas en haut, propriétés de clip (position, échelle, rotation, ancrage, opacité), huit modes de fusion, générateur couleur unie, calque d'effets, séquences imbriquées, transitions (fondu enchaîné, passage par le noir ou le blanc), résolution d'aperçu. Tests sur images de synthèse, valeurs de pixels calculées à la main. |
| 2b.4 | Registre d'effets : un dossier par effet (`effect.json` + `shader.wgsl`), dossier intégré et dossier utilisateur, validation naga au chargement, paramètres typés (type, défaut, bornes) ; un effet invalide est signalé, pas fatal. |
| 2b.5 | Dix premiers effets (flou gaussien, luminosité/contraste, saturation, teinte, exposition, vignette, netteté, noir et blanc, inversion, recadrage), chacun avec son image de référence et son test. |
| 2b.6 | Outils MCP `list_effects` et `render_frame` (écrit un PNG, renvoie son chemin) ; `add_effect` et `set_param` vérifiés contre le manifeste de l'effet ; noms de transition vérifiés. |
| 2b.7 | Relecture du diff complet du jalon, README, format 2 figé, étiquette `jalon-2`. |

Choix structurants prévus (détail dans `DECISIONS.md` à chaque étape) :
- Calcul en lumière linéaire, alpha prémultiplié, textures RGBA16F ; conversion sRGB à l'entrée et à la sortie.
- Gamut : BT.709 = sRGB ; une source BT.2020 est décodée sans conversion de gamut (couleurs ternes, signalé), la
  vraie gestion HDR est hors jalon.
- Pas de texte dessiné avant le jalon 6 : un générateur texte rend une image transparente.
