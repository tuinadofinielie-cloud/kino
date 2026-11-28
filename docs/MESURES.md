# Mesures

Budgets du principe 6 et mémoire de l'undo (principe 10). Pour mesurer :

```
cargo run --release -p kino-app --example mesures
```

Le programme construit un projet de 500 clips (40 prises, 200 clips vidéo dont la moitié avec un effet, leurs
200 sons liés, 100 couleurs unies à l'opacité animée), mesure, affiche le tableau et sort en erreur si un budget
est dépassé. Une régression de plus de 20 % par rapport à la dernière ligne ci-dessous se corrige avant d'avancer.

## 2026-11-15 : fin du jalon 3 (machine d'Elix : Quadro P1000 en Vulkan, build `--release`)

| Mesure | Résultat | Budget |
|---|---|---|
| Une étape d'undo (copie du projet de 500 clips) | 259 Ko | quelques Mo |
| Historique plein (200 étapes) | 50,7 Mo | < 400 Mo |
| Ouvrir le projet (500 clips, fichier de 272 Ko) | 5,0 à 6,7 ms | < 1000 ms |
| Enregistrer le projet | 4,7 à 6,1 ms | — |
| Appliquer une commande (`Editor`) | 0,30 ms | < 5 ms |
| Commande par la session, instantané reçu | 0,51 ms | < 5 ms |
| Image de l'interface, 500 clips visibles (calcul et mise en page) | 2,96 ms | < 16 ms |
| Image 1080p composée (4 calques, flou gaussien, luminosité) | 10,7 ms | < 16 ms |
| Même image en aperçu moitié | 2,6 ms | < 16 ms |

Conclusion pour l'undo : 259 Ko par étape, loin des « quelques Mo » qui imposeraient le partage de structure
(`Arc` par piste). La copie entière reste ; le plafond de 200 étapes borne l'historique à environ 50 Mo.

Non mesuré ici : le décodage des vidéos (ffmpeg en sous-processus, des dizaines de ms par image) ; la lecture
temps réel est mesurée à part (ci-dessous).

## 2026-11-15 : lecture en temps réel, fin du jalon 4 (même machine, `--release`)

```
cargo run --release -p kino-app --example lecture
```

Une mire animée H.264 (image clé toutes les 2 s), lue 8 s à l'heure de la montre comme dans la visionneuse
(pré-roulage, image gardée sur la carte, prise toutes les 16 ms), depuis l'original puis depuis son proxy :

| Source | Lu depuis | Aperçu | Images montrées | Sautées | Première image |
|---|---|---|---|---|---|
| 1080p 25 i/s | original | plein | 200 / 200 (100 %) | 0 | 967 ms |
| 1080p 25 i/s | original | moitié | 200 / 200 (100 %) | 0 | 593 ms |
| 1080p 25 i/s | proxy | plein | 200 / 200 (100 %) | 0 | 677 ms |
| 1080p 25 i/s | proxy | moitié | 200 / 200 (100 %) | 0 | 628 ms |
| 4K 30 i/s | original | plein | 8 / 240 (3 %) | 220 | 1 284 ms |
| 4K 30 i/s | original | moitié | 25 / 240 (10 %) | 205 | 1 220 ms |
| 4K 30 i/s | proxy | plein | 236 / 240 (98 %) | 4 | 443 ms |
| 4K 30 i/s | proxy | moitié | 240 / 240 (100 %) | 0 | 510 ms |

Proxy 960×540 fabriqué en 1,0 s pour 10 s de 1080p (10× le temps réel), en 5,0 s pour 10 s de 4K (2×).

Conclusions :
- **1080p fluide** sur la machine d'Elix, même sans proxy (critère du jalon 4, à confirmer à l'œil dans
  `A_VERIFIER.md`). Avant le pré-roulage, les 0,5 à 0,7 s d'attente de la première image faisaient sauter 12 à 28
  images au départ (88 à 97 % montrées) ; elles sont maintenant toutes là.
- **4K : proxys indispensables.** Décoder la 4K dans ffmpeg et faire passer 33 Mo par image dans un tuyau ne tient
  pas 30 i/s sur ce processeur ; le décodage par la carte (NVDEC) est noté dans `IDEES.md`.
- La première image met 0,4 à 1,3 s : lancement de ffprobe et de ffmpeg, saut jusqu'à l'image clé. Le son attend
  l'image (pré-roulage) ; à raccourcir plus tard (voir `IDEES.md`).
- Export (étape 4.3) : 60 s de 1080p à 30 i/s en environ 50 s avec `libx264`.

## 2026-11-18 : un appel d'outil par le relais, fin du jalon 5 (même machine, `--release`)

```
cargo build --release -p kino-mcp
cargo run --release -p kino-mcp --example relais
```

L'application ouverte sans fenêtre, avec son serveur local ; un vrai `kino-mcp` lancé comme par un agent, un client
MCP minimal sur son entrée/sortie standard. Temps vu par l'agent, aller et retour complet (stdin → `kino-mcp` →
TCP → application → session → réponse) ; médiane de 200 appels après 10 de chauffe. Projet de 100 clips.

| Mode | Appel | Médiane | 95e centile |
|---|---|---|---|
| relais | démarrer `kino-mcp` jusqu'à la réponse à `initialize` | 50 à 260 ms | — |
| autonome | démarrer `kino-mcp` jusqu'à la réponse à `initialize` | 70 à 120 ms | — |
| relais | `ping` (aller et retour seul) | 0,4 à 1,3 ms | 1,7 ms |
| relais | `get_playhead` | 0,5 à 0,8 ms | 2,0 ms |
| relais | `timeline_summary` | 1,1 à 1,6 ms | 2,3 ms |
| relais | `add_track` puis `undo` (deux appels) | 1,5 à 1,8 ms | 5,4 ms |
| autonome | `ping` | 0,3 à 0,5 ms | 1,4 ms |
| autonome | `timeline_summary` | 0,7 à 1,4 ms | 2,2 ms |
| autonome | `add_track` puis `undo` | 6,4 à 10,2 ms | 47 ms |

Budget retenu : 50 ms par appel (médiane). Conclusions :
- **Le relais ne coûte presque rien** : un appel en 1 à 2 ms, invisible à côté des secondes de réflexion d'un
  agent. Une modification est même plus rapide qu'en mode autonome, qui enregistre le fichier à chaque changement.
- **Corrigé pendant la mesure** : les réponses partaient morceau par morceau sur la socket (le JSON écrit par
  `writeln!` en dizaines de petites écritures, retenues par l'algorithme de Nagle) ; `timeline_summary` mettait
  19 ms par le relais, 64 ms au 95e centile. Une seule écriture par message et `TCP_NODELAY` : 1,1 ms.
- Le premier lancement d'un `kino-mcp.exe` tout juste compilé prend 1 à 2 s (Windows l'examine) ; ensuite le
  branchement prend 50 à 260 ms, une seule fois par session de l'agent.

## 2026-11-27 : fin du jalon 6 (session cloud : 4 processeurs, rendu logiciel llvmpipe, `--release`)

Mesures **indicatives** (ROADMAP, section 7) : sans carte graphique, le rendu est fait par le processeur. Pour
juger le rendu, chaque image est ramenée à l'image de référence (4 calques et flou), qui prend 10,7 ms sur la Quadro
d'Elix (jalon 3) et 248 ms ici, soit environ 23 fois plus. Le son et le suivi tournent sur le processeur : leurs
chiffres valent tels quels, à la vitesse près des processeurs.

| Mesure | Ici | Estimé sur la Quadro | Budget |
|---|---|---|---|
| Une étape d'undo (500 clips) | 270 Ko | — | quelques Mo |
| Ouvrir le projet (500 clips) | 1,5 ms | — | < 1000 ms |
| Appliquer une commande (`Editor`) | 0,14 ms | — | < 5 ms |
| Commande par la session, instantané reçu | 0,32 ms | — | < 5 ms |
| Image de l'interface, 500 clips visibles | 1,39 ms | — | < 16 ms |
| Image 1080p de référence (4 calques, flou) | 248 ms | 10,7 ms (mesuré) | < 16 ms |
| Image 1080p : titre animé (`reveal`, contour), rastérisé à chaque image | 34 ms | ~1,5 ms | < 16 ms |
| Image 1080p : calque rapide, flou de mouvement 180° (32 poses) | 101 ms | ~4,4 ms | < 16 ms |
| Image 1080p : masque ellipse, contour progressif 60 px | 78 ms | ~3,4 ms | < 16 ms |
| Son : 1 s traitée (égaliseur, compresseur, réduction de bruit, fondus) | 13,5 ms | — | < 250 ms |
| Suivi : une image 1080p (motif 31 px, recherche ± 32 px) | 4,3 ms | — | < 33 ms |

- **Corrigé pendant la mesure** : le flou de mouvement composait chaque pose sur toute l'image puis l'ajoutait à
  la somme (deux passes 1080p par pose, jusqu'à 64) : 905 ms ici, environ 41 ms estimés sur la Quadro, hors
  budget. Une seule passe (`shaders/motion_blur.wgsl`) lit le calque aux 32 poses et écrit la moyenne : 101 ms
  ici, mêmes images (tests `motion_blur.rs` inchangés).
- Le son traité coûte 1,4 % du temps réel par clip : une piste avec toute la chaîne ne gêne pas la lecture.
- Le suivi d'une image 1080p prend 4 ms : un clip de 10 s se suit en 1 à 2 s, décodage compris.
- À refaire sur la machine d'Elix (`cargo run --release -p kino-app --example mesures`) : voir `A_VERIFIER.md`.

## 2026-11-28 : fin du jalon 7 (session cloud : 4 processeurs, rendu logiciel llvmpipe, `--release`)

Les lignes d'avant n'ont pas bougé (rendu logiciel : seule la Quadro dit si le budget de 16 ms tient). Nouvelles
lignes, sur le processeur, donc valables telles quelles à la vitesse des processeurs près :

| Mesure | Ici | Budget |
|---|---|---|
| Silences : une minute de son stéréo analysée (fenêtres de 10 ms) | 5 ms | < 1000 ms |
| Plans : 20 s de vidéo 1080p (600 images décodées à 64×36 par ffmpeg) | 3,5 s | < 20 s |
| Recadrage : sujet suivi sur 20 s de vidéo 1080p (une mesure toutes les 0,2 s) | 3,3 s | < 20 s |

- Les silences ne coûtent presque rien : le mixage de la séquence (mesuré plus haut, 16 ms par seconde avec toute
  la chaîne d'effets) domine ; une heure de séquence se parcourt en une minute environ.
- Plans et recadrage : le décodage par ffmpeg domine (environ 6 ms par image en MPEG-4 1080p) ; environ six fois
  plus vite que la lecture.
- Non mesurés ici : la transcription et le détourage (programmes externes, pas de modèle dans la session), la
  génération (API externe). À juger sur la machine d'Elix (`A_VERIFIER.md`).
