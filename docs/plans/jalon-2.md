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

À détailler au début de 2b, après vérification des crates (wgpu, bytemuck, pollster, png) et de la
carte graphique disponible. Grandes étapes prévues :

1. `kino-media` : espace de couleur lu par ffprobe, BT.709 par défaut en HD, test.
2. Socle wgpu hors écran : textures RGBA16F, lumière linéaire, alpha prémultiplié, sortie PNG, comparaison avec tolérance.
3. Composition d'une séquence : calques, propriétés de clip, modes de fusion, générateurs, séquences imbriquées, transitions, résolution d'aperçu.
4. Registre d'effets : manifeste JSON + shader WGSL, dossiers intégré et utilisateur, validation naga.
5. Les dix premiers effets, chacun avec son image de référence.
6. Outils MCP `list_effects` et `render_frame` ; validation des paramètres d'effet contre le manifeste.
7. Relecture du diff complet, README, étiquette `jalon-2`.
