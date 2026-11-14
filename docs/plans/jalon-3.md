# Plan du jalon 3 : application (`kino-app`, egui/eframe)

Objectif : Elix monte trois clips avec un effet sans toucher au terminal. L'interface ne se fige
jamais, même pendant un import.

## Crates vérifiées (2026-11-14)

| Crate | Version | Licence | Rôle |
|---|---|---|---|
| eframe / egui | 0.37.0 | MIT/Apache-2.0 | Fenêtre et interface. Son moteur egui-wgpu utilise **wgpu 30**, comme `kino-render` : une seule carte ouverte, partagée (`WgpuSetup::Existing`), et les images rendues s'affichent sans repasser par la mémoire (`register_native_texture`). |
| egui_kittest | 0.37.0 | MIT/Apache-2.0 | Tests d'instantané des panneaux (image comparée à une référence). |
| rfd | 0.18.0 | MIT | Dialogues natifs ouvrir / enregistrer. |
| tracing, tracing-subscriber, tracing-appender | 0.1.44, 0.3.23, 0.2.5 | MIT | Journal dans un fichier. |

## Architecture

- **`kino-session`** (nouvelle crate, ne dépend que de `kino-core`) : un fil possède l'`Editor`
  (principe 4). L'interface, plus tard le serveur MCP et les tâches de fond, lui envoient des
  requêtes (commandes, annuler, rétablir, enregistrer) par un canal, sans attendre. Il répond par
  des événements : nouvel instantané du projet (`Arc<Project>` + numéro de révision), échec avec le
  message, enregistrement fait. Il tient aussi la sauvegarde automatique et le fichier de
  récupération. C'est cette porte qui permettra à un agent de modifier la timeline ouverte en direct.
- **`kino-app`** : l'interface. Elle lit l'instantané à chaque image et n'écrit jamais dans le projet.
  Fils de travail : rendu de la visionneuse (le décodage ffmpeg prend des dizaines de ms), analyse
  des imports, vignettes, formes d'onde. Chacun renvoie ses résultats par canal et demande un
  rafraîchissement ; une nouvelle demande annule la précédente devenue inutile.
- **Cache** (principe 5) : vignettes et formes d'onde dans `%LOCALAPPDATA%\Kino\cache`, supprimable.
  Réglages, projets récents et raccourcis dans `%APPDATA%\Kino\settings.json`.
- **Textes** : table de traductions (clé → français, anglais) dès le premier écran ; un test vérifie
  que chaque clé a ses deux langues.

## Étapes

| Étape | Contenu |
|---|---|
| 3.1 | `kino-session` : fil propriétaire de l'`Editor`, requêtes et événements, révision, enregistrer / enregistrer sous, sauvegarde automatique et fichier de récupération. Tests sans interface. |
| 3.2 | `kino-app` : fenêtre eframe sur la carte partagée, thème sombre, table de traductions, disposition (bibliothèque, visionneuse, inspecteur, timeline ; panneaux redimensionnables), journal dans un fichier. Premier test d'instantané. |
| 3.3 | Visionneuse : rendu de la tête de lecture dans un fil (dernière demande seulement), affichage sans copie, résolution d'aperçu (pleine, moitié, quart), avertissements du rendu visibles. |
| 3.4 | Bibliothèque : import par dialogue et par glisser-déposer, analyse en fond, vignettes en cache, médias manquants signalés et reliables. |
| 3.5 | Timeline, affichage : règle, pistes, clips (nom, vignette), transitions, repères, formes d'onde, zoom et défilement, tête de lecture. |
| 3.6 | Timeline, montage : déplacer, rogner, couper à la tête de lecture, aimantation, sélection multiple, supprimer (avec ou sans fermer le trou), glisser depuis la bibliothèque, pistes verrouillées et muettes, ajout de pistes. |
| 3.7 | Inspecteur : propriétés du clip (depuis `CLIP_PROPS`), effets avec contrôles générés depuis le manifeste (curseur, couleur, point, case, liste), ajout et retrait d'effets, image clé à la tête de lecture, transitions. |
| 3.8 | Palette de commandes (Ctrl+K) : toute action cherchable par son nom ; raccourcis modifiables (fichier de réglages). |
| 3.9 | Fichier : nouveau, ouvrir, enregistrer, enregistrer sous, projets récents, récupération après plantage proposée à l'ouverture. |
| 3.10 | Mesure de la mémoire de l'undo (critère du jalon), budgets de performance, textes anglais complets, relecture, `A_VERIFIER.md` (le montage de trois clips par Elix), README, étiquette `jalon-3`. |

## Risques

- **Tests d'instantané et carte** : egui_kittest rend avec wgpu ; en rendu logiciel les images
  peuvent différer de quelques niveaux. Parade : tolérance, et références produites en rendu logiciel
  si besoin.
- **Glisser-déposer et dialogues** ne se testent pas automatiquement : vérifiés par capture de la
  fenêtre et décrits dans `A_VERIFIER.md`.
- **Fluidité ressentie** : seul Elix peut la juger ; on mesure le temps par image de l'interface.
