# Plan du jalon 6 : animation et VFX

Objectif : des titres animés, des masques, l'étalonnage, la vitesse variable, le suivi et les effets audio, chacun
pilotable par l'interface et par les agents. Une animation de titre complète doit se faire par outils MCP seuls.

Critères (ROADMAP) : chaque fonction a ses tests de modèle et une image de référence ; une animation de titre
complète réalisable uniquement par outils MCP.

## Crates vérifiées (2026-11-18, `cargo info`)

| Crate | Version | Licence | Rôle |
|---|---|---|---|
| cosmic-text | 0.19.0 | MIT OR Apache-2.0 | Mise en forme du texte (polices système par `fontdb`, `harfrust` pour les ligatures et l'arabe, retour à la ligne, bidirectionnel) et rastérisation des glyphes (`swash`). Dépendances : fontdb 0.24 (MIT), harfrust (MIT), skrifa (MIT/Apache), swash 0.2 (MIT/Apache). |
| rustfft | 6.4.1 | MIT OR Apache-2.0 | Réduction de bruit (étape 6.8) : passage en fréquences par blocs. |

Les polices des tests : `Hack` (licence MIT et Bitstream Vera), lue depuis `epaint_default_fonts`, déjà dans
l'arbre par egui, en dépendance de test seulement. Les images de référence ne dépendent donc pas des polices
installées sur la machine.

## Architecture

- **Texte** (`kino-render/src/text.rs`) : un `FontSystem` par processus (charger les polices du système prend du
  temps), derrière un `Mutex`. Le générateur `Text` est mis en forme à la taille de rendu (`font_size` × échelle de
  l'aperçu, pour un texte net à toutes les échelles), rastérisé en RGBA sur le processeur, envoyé à la carte, puis
  posé comme une image (`Content::Picture`) de la taille de sa boîte : position, échelle, rotation, ancrage, opacité
  et effets s'appliquent comme à une vidéo. Cache des images de texte par (texte, style, taille) : un titre qui ne
  change pas n'est pas rastérisé à chaque image. Police absente : la police par défaut du système, avec un
  avertissement du rendu.
- **Propriétés du texte** (dans `props.rs`, donc `set_clip_prop`, `set_clip_keyframe` et l'inspecteur sans code de
  plus) : `font` (nom de famille), `weight` (100 à 900), `style` (normal, italic), `align` (left, center, right),
  `line_height`, `letter_spacing`, `reveal` (part des caractères visibles, de 0 à 1 : machine à écrire),
  `outline_width`, `outline_color`. Les nombres s'animent.
- **Animation** : interpolations nommées (`ease_in`, `ease_out`, `ease_in_out`) traduites en Bézier ; commande
  `PasteAnimation` (les clés d'une ou plusieurs propriétés d'un clip vers d'autres, recalées dans le temps) ;
  préréglages d'animation en fichiers JSON (comme les effets : un dossier intégré et `%APPDATA%\Kino\presets`).
- **Masques** : `Clip.masks` (forme rectangle, ellipse ou tracé de Bézier ; points, contour progressif, inversé,
  mode ajouter / soustraire / intersection, opacité ; tout s'anime). Rendu : une image de masque calculée par un
  shader (distance signée pour les formes simples, remplissage par enroulement pour les tracés), multipliée à
  l'alpha du calque avant la composition. Caches : propriété `matte` du clip (alpha, luma, inversés) qui prend le
  calque juste au-dessus comme cache. Changement du format : version 3, migration testée.
- **Flou de mouvement** : propriété `motion_blur` (angle d'obturateur, 0 = aucun) ; le calque est composé à N
  instants dans l'obturateur et moyenné. Seuls les calques qui bougent paient.
- **Étalonnage** : effets (un fichier chacun) : roues lift / gamma / gain, LUT `.cube` (nouveau type de paramètre
  « fichier », lu par le rendu et envoyé en texture 3D) ; oscilloscopes dans l'interface (forme d'onde,
  vecteurscope) calculés par la carte depuis l'image de la visionneuse.
- **Vitesse variable** : `speed` devient animable ; le temps source est l'intégrale de la vitesse (calcul exact sur
  les segments de la courbe, en ticks) ; arrêt sur image = vitesse 0 sur une plage, et une commande qui le pose.
- **Effets audio** : liste `audio_effects` du clip (gain, fondus, égaliseur 3 bandes, compresseur, réduction de
  bruit), appliqués dans le mixage ; décrits comme les effets vidéo (nom, paramètres, bornes) pour l'inspecteur et
  `list_effects`.
- **Suivi** : un point suivi par corrélation de blocs sur les images décodées, dans un fil avec annulation ; le
  résultat devient des images clés (position d'un calque ou point d'un masque) ; stabilisation = le suivi inversé
  sur le clip lui-même.
- **Sous-titres** : `import_srt` (une piste de clips de texte avec un style) et `export_srt` (les clips de texte
  d'une piste).
- **Préréglages enregistrables** : la pile d'effets d'un clip enregistrée sous un nom, réappliquée ailleurs.

## Étapes

| Étape | Contenu |
|---|---|
| 6.1 | Texte : `text.rs` (cosmic-text), propriétés de style, contour, `reveal`, cache, champ de texte sur plusieurs lignes dans l'inspecteur ; images de référence. |
| 6.2 | Animation : interpolations nommées, `PasteAnimation` (copier/coller d'animations dans l'interface), préréglages d'animation ; test de bout en bout : un titre animé complet par outils MCP seuls (critère). |
| 6.3 | Éditeur de courbes : panneau des courbes de la propriété choisie, clés déplaçables, poignées de Bézier. |
| 6.4 | Masques : modèle, format v3, commandes et outils, rendu, contour progressif ; caches alpha et luma. |
| 6.5 | Flou de mouvement. |
| 6.6 | Étalonnage : roues de couleur, LUT `.cube`, forme d'onde et vecteurscope. |
| 6.7 | Vitesse variable avec courbe, arrêt sur image. |
| 6.8 | Effets audio : gain, fondus, égaliseur, compresseur, réduction de bruit. |
| 6.9 | Suivi d'un point, stabilisation, suivi appliqué à un calque ou un masque. |
| 6.10 | Sous-titres SRT : import et export. |
| 6.11 | Préréglages d'effets enregistrables, bibliothèque des transitions dans l'interface. |
| 6.12 | Mesures (texte, flou de mouvement, masques dans le budget de 16 ms), relecture, `A_VERIFIER.md`, README, ROADMAP, étiquette `jalon-6`. |

## Risques

- **Polices différentes d'une machine à l'autre** : les images de référence utilisent une police chargée par le
  test ; un projet ouvert ailleurs sans sa police s'affiche avec la police par défaut et un avertissement.
- **Coût du texte** : la rastérisation est sur le processeur ; le cache par contenu évite de la refaire à chaque
  image. Un texte animé par `letter_spacing` ou `reveal` est refait à chaque image : mesuré en 6.12.
- **Masques à tracé** : le remplissage par la carte doit être exact sur les bords ; images de référence avec un
  contour progressif nul et non nul.
- **Vitesse animée** : la position source doit rester exacte à l'image près sur de longs clips (intégrale en
  ticks, pas de somme de flottants image par image).
