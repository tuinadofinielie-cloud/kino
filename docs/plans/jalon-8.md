# Plan du jalon 8 : mode photo

Objectif : retoucher et composer une image fixe avec les mêmes outils que la vidéo (calques, effets, masques, texte,
modes de fusion, détourage), à la main comme par les agents.

Critère (ROADMAP) : un montage photo simple (détourage, fond remplacé, texte) fait à la main, puis refait par un
agent.

## Ce qui existe déjà et sert tel quel

- Calques = pistes vidéo d'une séquence ; ordre (`MoveTrack`, jalon 7), visibilité et verrou (`SetTrackFlags`),
  opacité, position, échelle, rotation, ancre, mode de fusion (`blend` : normal, add, multiply, screen, overlay,
  darken, lighten, difference).
- Calques de réglage (`Generator::Adjustment`) : leurs effets s'appliquent à tout ce qui est dessous.
- Effets (un fichier WGSL chacun), étalonnage, LUT ; masques rectangle, ellipse et tracé, contour progressif, mode
  et inversion ; caches alpha et luma ; texte complet (jalon 6).
- Objets liés : une image importée est un lien vers son fichier ; une séquence posée comme clip est une
  précomposition (un « objet dynamique »).
- Détourage d'un sujet par un programme local (jalon 7.7).

## Crates vérifiées (2026-11-28, `cargo info`)

| Crate | Version | Licence | Rôle |
|---|---|---|---|
| image | 0.25.10 | MIT OR Apache-2.0 | Lecture et écriture PNG, JPEG, WebP (sans perte), TIFF ; sans les fonctions par défaut (ni AVIF, ni EXR, ni rayon). |
| psd | 0.3.5 | MIT OR Apache-2.0 | Lecture des calques d'un PSD (pixels, nom, opacité, visibilité, mode). Lecture seulement. |

## Architecture

- **Document photo** : une séquence marquée `still` (format v5) : durée d'une image, réglages largeur × hauteur ;
  l'interface montre alors un panneau **Calques** à la place de la timeline (liste des pistes du haut vers le bas :
  vignette, nom, œil, verrou, opacité, mode de fusion ; glisser pour réordonner). Les commandes restent les mêmes.
  Commande `AddPhotoDocument` (séquence `still`, une piste, un fond) ; « Fichier → Nouvelle image… ».
- **Pixels peints** : un calque « Peinture » est un générateur `Paint` qui garde une liste de **traits** (points,
  rayon, dureté, couleur, opacité, outil : pinceau, gomme, tampon avec décalage et calque source). Rendu sur la carte
  (un shader de traits, un fichier) ; une commande `AddStroke` par geste, donc un Ctrl+Z par trait, et un agent peut
  peindre. Le correcteur = tampon suivi d'un fondu de la couleur moyenne autour (même shader, un paramètre).
- **Sélections** : rectangle, ellipse, lasso (tracé) = les masques existants. Baguette magique : remplissage par
  tolérance sur l'image composée, rendu en masque **bitmap** (nouvelle forme `MaskShape::Bitmap` qui pointe vers un
  média image en niveaux de gris, rangé à côté du projet). Sujet par IA : le détoureur de 7.7 sur l'image composée,
  même masque bitmap. Une sélection s'applique à un calque (masque), ou sert à remplir, effacer, copier dans un
  nouveau calque (commandes ordinaires).
- **Import et export** : importer PNG, JPEG, WebP, TIFF comme aujourd'hui (FFmpeg) ; exporter le document en PNG,
  JPEG (qualité), WebP sans perte, TIFF avec `image`. PSD : chaque calque écrit en PNG à côté du projet, importé,
  posé sur sa piste avec son opacité, sa visibilité et son mode de fusion quand il a un équivalent.
- **Agents** : les mêmes outils (calques = pistes, masques, effets, texte), plus `new_photo`, `add_stroke`,
  `select_color_range` (baguette), `select_subject`, `export_image`, `import_psd`. Un skill « retouche photo ».

## Étapes

| Étape | Contenu |
|---|---|
| 8.1 | Document photo : `Sequence.still`, format v5 et migration testée, `AddPhotoDocument`, outil `new_photo`, Fichier → Nouvelle image… ; la visionneuse montre l'image entière, sans tête de lecture. |
| 8.2 | Panneau Calques (à la place de la timeline pour un document photo) : ordre, œil, verrou, opacité, mode de fusion, renommer, ajouter (image, couleur, texte, réglage, peinture), supprimer ; capture. |
| 8.3 | Export image : `export_image` (PNG, JPEG avec qualité, WebP sans perte, TIFF) avec `image` ; Fichier → Exporter l'image… ; tests de relecture des fichiers. |
| 8.4 | Peinture : générateur `Paint`, commande `AddStroke` (pinceau, gomme), shader des traits, outil pinceau dans la visionneuse (taille, dureté, couleur, opacité) ; outil `add_stroke` ; images de référence. |
| 8.5 | Tampon et correcteur : traits qui copient un calque source avec un décalage ; correction de teinte ; images de référence. |
| 8.6 | Masques bitmap : `MaskShape::Bitmap` (média en gris), rendu ; baguette magique (`select_color_range`, tolérance, contiguë ou non) ; sujet par IA (`select_subject`, détoureur de 7.7). |
| 8.7 | Actions de sélection : remplir, effacer, copier dans un nouveau calque, inverser ; outils de sélection dans la visionneuse (rectangle, ellipse, lasso, baguette). |
| 8.8 | Import PSD (`psd`) : calques en PNG, posés avec opacité, visibilité, mode ; `import_psd` ; test avec un PSD fabriqué. |
| 8.9 | Skill « retouche photo » ; critère : un montage photo (détourage, fond remplacé, texte) fait par l'interface dans un test, puis par un agent avec les seuls outils MCP. |
| 8.10 | Mesures (peinture : un trait en moins de 16 ms ; image 4000 × 3000 composée), relecture du jalon, README, ROADMAP, `A_VERIFIER.md` ; étiquette `jalon-8` à poser par Elix. |

## Risques

- **Grandes images** : 4000 × 3000 = 12 Mpx par calque sur la carte ; l'aperçu travaille à l'échelle de la
  visionneuse, l'export à pleine taille. Mesuré en 8.10.
- **Peinture fluide** : un trait se dessine pendant le geste sans commande (aperçu local), puis devient une seule
  commande au relâchement.
- **Modes de fusion d'un PSD** sans équivalent (couleur, luminosité…) : le calque garde « normal » et un
  avertissement le dit.
- **Session cloud** : pas de tablette graphique ni de souris réelle ; la peinture se teste par commandes et par
  gestes simulés dans les tests de l'interface ; le ressenti va dans `A_VERIFIER.md`.
