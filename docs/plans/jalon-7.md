# Plan du jalon 7 : IA intégrée

Objectif : des fonctions d'IA (silences, changements de plan, transcription, montage par le texte, recadrage
vertical, détourage, génération) qui produisent des commandes ordinaires : annulables, visibles dans l'historique,
modifiables à la main, et pilotables par les agents avec les mêmes outils MCP que l'interface.

Critères (ROADMAP) : tests avec un faux fournisseur ; aucune clé dans les fichiers ; chaque fonction marche hors
ligne quand un modèle local existe. Les modèles à licence restreinte passent par `A_DECIDER.md`.

## Crates vérifiées (2026-11-28, `cargo info`)

| Crate | Version | Licence | Rôle et décision |
|---|---|---|---|
| keyring | 4.2.0 | MIT OR Apache-2.0 | Clés des API dans le Gestionnaire d'identification de Windows (`windows-native-keyring-store`). Retenue (7.1). |
| ureq | 3.5.2 | MIT OR Apache-2.0 | Client HTTP bloquant, léger, `rustls` : appels aux API de génération (7.8), dans un fil. Retenue. |
| ort | 2.0.0-rc.15 | MIT OR Apache-2.0 | ONNX Runtime. **Pas retenue pour ce jalon** : version encore « rc », et `download-binaries` télécharge une bibliothèque native au moment de la compilation (réseau pendant la compilation, plus de 100 Mo, une source de plus à surveiller). |
| whisper-rs | 0.16.0 | Unlicense | Liaison de whisper.cpp. **Pas retenue** : compile du C++ avec CMake et `bindgen` (libclang) sur la machine d'Elix et sur la CI. |

**Décision : les modèles locaux tournent dans des programmes séparés**, comme FFmpeg : `whisper-cli` (whisper.cpp,
licence MIT) pour la transcription, un programme de segmentation pour le détourage. Kino les lance, lit leur sortie
(JSON, images), et ne compile aucun code natif de plus. Un fournisseur ONNX intégré (`ort`, derrière une option de
compilation) reste possible plus tard sans toucher aux fonctions : il suffit d'un fournisseur de plus. Noté dans
`DECISIONS.md` avec le retour arrière.

Les fonctions sans modèle (silences, changements de plan, recadrage par saillance) sont écrites en Rust dans
`kino-analysis` : elles marchent partout, hors ligne, sans rien installer.

## Architecture

- **Crate `kino-ai`** (dépend de `kino-core`, `kino-media`, `kino-analysis`) : les fournisseurs et les fonctions.
  Le cœur reste sans dépendance : il ne voit que des commandes et des données (transcription, plages de temps).
- **Fournisseurs** : un trait par capacité (`Transcriber`, `Segmenter`, `Generator`), trois sortes
  (`Local` = programme sur la machine, `Command` = ligne de commande choisie par l'utilisateur, `Http` = API
  externe). Chaque fournisseur dit s'il est prêt : `Availability::Ready` ou `Missing(explication)` (« whisper-cli
  introuvable : installez-le ou indiquez son chemin dans la fenêtre Intelligence artificielle (menu Affichage) »). Sans fournisseur prêt, la fonction est
  grisée dans l'interface avec cette explication, et l'outil MCP renvoie la même explication.
- **Faux fournisseurs** (`kino_ai::fake`) : réponses écrites d'avance, pour tous les tests ; aucun test ne demande
  un modèle ni le réseau.
- **Réglages** : `%APPDATA%\Kino\ai.json` (chemins des programmes, fournisseur choisi par capacité, modèles) ;
  **jamais de clé** dedans. Les clés passent par un trait `SecretStore` : trousseau du système (`keyring`) dans
  l'application, mémoire dans les tests. Un test vérifie qu'aucune clé n'est écrite dans les réglages ni dans un
  projet.
- **Travaux longs** : une tâche dans un fil (comme le suivi du jalon 6) avec progression et annulation ; à la fin,
  les commandes sont appliquées en **un seul lot** (`apply_batch`), donc un seul Ctrl+Z.
- **Transcription dans le projet** : `Media.transcript` (segments et mots, temps en ticks, langue, fournisseur),
  posé par une commande `SetTranscript` (annulable, enregistrée avec le projet). Changement du format : version 4,
  migration testée.
- **Plages de temps** : une commande `RemoveRanges { sequence_id, ranges, all_tracks }` coupe et retire des plages
  de la séquence en refermant les trous (ripple), alignées sur les images. Elle sert aux silences et au montage par
  le texte ; elle se décompose en `SplitClip` et `RippleDelete` existants dans sa validation, pour garder les mêmes
  règles (groupes image/son, transitions).

## Étapes

| Étape | Contenu |
|---|---|
| 7.1 | Crate `kino-ai` : traits, disponibilité, faux fournisseurs, réglages `ai.json`, `SecretStore` (`keyring` sous Windows, mémoire en test) ; outil `list_ai_providers` ; fenêtre Intelligence artificielle (chemins, état de chaque fournisseur, clés saisies sans jamais être réaffichées). |
| 7.2 | Silences : niveau RMS par fenêtre sur le son décodé (`kino-media::audio`), seuil en dB, durée minimale, marge ; commande `RemoveRanges` ; outils `detect_silences` (plages, sans rien changer) et `remove_silences` ; action dans l'interface avec aperçu des plages sur la timeline. |
| 7.3 | Changements de plan : différence d'histogrammes sur des images réduites, seuil adaptatif ; outils `detect_scene_cuts` (temps) et `split_at_scene_cuts` (coupes, ou repères avec `as_markers`). Test sur une vidéo générée par FFmpeg avec des plans connus. |
| 7.4 | Transcription : son extrait à 16 kHz par FFmpeg, `whisper-cli` lancé avec sortie JSON (mots horodatés) ; `Media.transcript`, format v4, `SetTranscript` ; outils `transcribe_media`, `get_transcript` ; sous-titres automatiques (`AddSubtitles` depuis les segments, avec découpe en lignes). |
| 7.5 | Montage par le texte : correspondance mots ↔ temps de la séquence (à travers `source_in`, la vitesse et les coupes) ; supprimer des mots = `RemoveRanges` ; outil `delete_transcript_words` ; panneau Transcription (texte cliquable qui place la tête de lecture, sélection, suppression). |
| 7.6 | Recadrage vertical : `reframe_sequence` crée une séquence 9:16 (ou 1:1, 4:5) et anime la position de chaque clip pour garder le sujet ; sujet = centre de saillance (mouvement et contraste) lissé dans le temps, ou un point suivi (jalon 6) ; plans repérés en 7.3 pour ne pas lisser à travers une coupe. |
| 7.7 | Détourage : fournisseur `Segmenter` (programme de segmentation lancé image par image, masques en PNG) ; masque lissé dans le temps ; résultat importé comme un média (vidéo de cache en FFV1 avec alpha) et branché en cache (`matte`, jalon 6.4) sur le clip ; outil `remove_background`. Modèles et licences dans `A_DECIDER.md`. |
| 7.8 | Génération par API : fournisseur `Http` générique (adresse, en-tête de la clé, forme de la requête et de la réponse décrites dans `ai.json`) ; outil `generate_media` (image, voix, musique, vidéo) ; fichier enregistré à côté du projet puis `ImportMedia` ; tests contre un petit serveur HTTP local. Aucun appel payant dans les tests ni par défaut. |
| 7.9 | Interface : menu IA (fonctions grisées avec l'explication), fenêtre de progression et d'annulation, résultats visibles dans l'historique ; captures. |
| 7.10 | Mesures (silences et plans sur une minute de vidéo, transcription avec un petit modèle), relecture du jalon, `A_VERIFIER.md` (essais avec de vrais modèles sur la machine d'Elix), README, ROADMAP ; étiquette `jalon-7` à poser par Elix. |

## Risques

- **Programmes à installer** : sans `whisper-cli` ni programme de segmentation, la transcription et le détourage
  sont grisés. Les étapes d'installation vont dans le README et `A_VERIFIER.md` ; la distribution de ces
  programmes se décide au jalon 9.
- **Licences des modèles** : les modèles Whisper sont sous MIT ; beaucoup de modèles de détourage ne sont pas
  utilisables commercialement. Aucun modèle n'est distribué avec Kino ; le choix va dans `A_DECIDER.md`.
- **Temps source à travers la vitesse variable** : la correspondance mots ↔ séquence réutilise l'intégrale de la
  vitesse du jalon 6.7 ; testée avec un clip ralenti et un arrêt sur image.
- **Coupes au milieu d'un mot** : les plages sont alignées sur les images et élargies d'une marge réglable.
- **Session cloud** : pas de carte ni de modèle ; les tests passent par les faux fournisseurs ; un vrai
  `whisper-cli` n'est essayé ici que si sa compilation et son modèle tiennent dans la session, sinon c'est
  `A_VERIFIER.md`.
