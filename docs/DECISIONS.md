# Décisions

Une entrée par choix : date, choix, raison, alternatives écartées, comment revenir en arrière.
Les plus récentes en bas.

## 2026-11-12 : dépôt git propre à Kino
- **Choix** : `git init` dans le dossier `kino` (branche `main`).
- **Raison** : le dépôt englobant est le dossier utilisateur d'Elix, où Kino est exclu. On n'y touche pas.
- **Écarté** : committer dans le dépôt du dossier utilisateur.
- **Retour arrière** : supprimer `kino/.git`.

## 2026-11-12 : fins de ligne LF (`.gitattributes`)
- **Choix** : `* text=auto eol=lf`.
- **Raison** : mêmes fichiers sous Windows et Linux, pas de diff parasite.
- **Retour arrière** : supprimer `.gitattributes`.

## 2026-11-12 : FFmpeg en sous-processus (jalon 1, validé par Elix)
- **Choix** : lancer `ffmpeg`/`ffprobe` et lire leur sortie par un tube ; appel écrit à la main.
- **Raison** : rien à lier sous Windows ; un fichier corrompu ne fait pas planter Kino ; ~200 lignes.
- **Écarté** : `ffmpeg-next` (liaison pénible sous Windows), `ffmpeg-sidecar` (dépendance pour peu de code ;
  son téléchargement automatique de ffmpeg reste une piste pour le jalon 9).
- **Retour arrière** : l'API de `kino-media` (`probe`, `frame_at`, `audio`) ne montre pas ffmpeg ;
  on peut changer l'implémentation sans toucher aux appelants.

## 2026-11-12 : `frame_at` prend un `Time` (demande d'Elix)
- **Choix** : la position est un `Time` ; le numéro d'image est interne.
- **Raison** : l'API survivra aux vidéos à cadence variable.
- **Détail** : ffmpeg rend la première image d'horodatage ≥ cible ; on vise une demi-image avant.

## 2026-11-12 : cache d'images borné en octets, crate `lru` 0.19
- **Choix** : `FrameCache` avec `lru` (MIT, pur Rust), limite en octets ; clé = chemin, date de
  modification, taille du fichier, numéro d'image, taille demandée.
- **Écarté** : limite en nombre d'images (une image 4K pèse 33 Mo, une vignette quelques Ko).
- **Retour arrière** : `lru` n'apparaît que dans `cache.rs`.

## 2026-11-12 : mono dupliqué à plein niveau en stéréo
- **Choix** : filtre `pan` au lieu de `-ac`, qui baisse le mono de 3 dB.
- **Raison** : comportement des logiciels de montage ; une voix mono ne doit pas paraître plus faible.
- **Retour arrière** : une branche `if` dans `kino-media/src/audio.rs`.

## 2026-11-12 : `has_audio` à trois états
- **Choix** : `Option<bool>` dans `Media` ; `None` = inconnu, et alors rien n'est refusé.
- **Raison** : les anciens projets et les imports sans analyse ne savent pas.

## 2026-11-12 : format du code
- **Choix** : `rustfmt.toml` avec `max_width = 120` et `use_small_heuristics = "Max"`.
- **Raison** : la barrière impose `cargo fmt` ; ces réglages reproduisent le style de la v0.1 presque sans diff.
- **Retour arrière** : supprimer `rustfmt.toml` et relancer `cargo fmt`.

## 2026-11-12 : format de projet versionné, séquences multiples (2a.1)
- **Choix** : `format_version` (2 aujourd'hui) ; à l'ouverture, les migrations `vN_to_vM` transforment le JSON
  avant la lecture. Les pistes d'un fichier v0.1 deviennent la première séquence. Les identifiants restent
  uniques dans tout le projet. Sans `sequence_id`, une commande vise la première séquence.
- **Raison** : un projet enregistré ne doit jamais devenir illisible ; les agents écrits pour la v0.1 marchent encore.
- **Limite assumée** : le format 2 continue d'évoluer pendant le jalon 2 (aucun fichier utilisateur n'existe
  dans un état intermédiaire) ; il sera figé à l'étiquette `jalon-2`.
- **Retour arrière** : `crates/kino-core/src/format.rs` et `tests/projets/`.
