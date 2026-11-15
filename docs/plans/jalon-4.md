# Plan du jalon 4 : lecture et export

Objectif : lire la timeline en temps réel avec le son, et exporter un fichier juste (durée, nombre d'images,
son synchronisé à moins d'une image), en tâche de fond, avec progression et annulation.

## Crates et outils vérifiés (2026-11-15)

| Crate / outil | Version | Licence | Rôle |
|---|---|---|---|
| cpal | 0.18.2 | Apache-2.0 | Sortie audio (WASAPI sous Windows). Le rappel audio tourne dans un fil du système : il ne doit ni attendre ni allouer. |
| rtrb | 0.4.1 | MIT/Apache-2.0 | Tampon circulaire sans verrou, un producteur (fil de mixage) et un consommateur (rappel audio). |
| FFmpeg (installé) | 9.0.2 Gyan « full » | GPL | Décodage en flux, encodage. Encodeurs annoncés : libx264, libx265, NVENC, Quick Sync, AMF, ProRes, AAC, FLAC. |

**Encodeurs matériels** : annoncés ne veut pas dire utilisables. Sur la machine d'Elix, NVENC refuse de s'ouvrir
(« Driver does not support the required nvenc API version. Required: 13.1 Found: 13.0 », pilote 581.80, il en
faut 610 ou plus). La détection essaie donc d'encoder quelques images avec chaque encodeur au premier export, garde
ceux qui marchent, et retombe sur libx264.

## Architecture

- **`kino-media`** : décodeurs qui restent ouverts. `VideoStream` : un ffmpeg qui sort les images à la suite
  (même conversion de couleur que `frame_at`), lu par un fil ; `AudioStream` : pareil pour le son. Aller ailleurs
  dans le fichier = relancer le processus. Le processus est tué quand le flux est lâché (`Drop`), et il s'arrête
  aussi de lui-même si Kino disparaît (sa sortie standard se ferme).
- **Mixage (`kino-render::mix`)** : le son d'une séquence sur une plage, sans carte graphique ni périphérique :
  pistes non muettes, volume (dB) et panoramique animés, vitesse (rééchantillonnage, sens inverse), séquences
  imbriquées. Même code pour la lecture et l'export : ce qu'on entend est ce qu'on exporte.
- **Images en flux (`kino-render::StreamFrames`)** : une source d'images qui garde un `VideoStream` ouvert par
  média et par taille, et le relance seulement quand la demande n'est pas l'image suivante. C'est le « décodeur qui
  reste ouvert » ; la visionneuse fixe garde `MediaFrames` (accès au hasard).
- **Export (`kino-export`, nouvelle crate)** : préréglages (YouTube 1080p, vertical 9:16, haute qualité, audio
  seul, suite d'images PNG), choix du codec, détection des encodeurs. Le son est mixé d'abord dans un WAV
  temporaire, puis les images rendues sont envoyées à ffmpeg par son entrée standard avec ce WAV en seconde
  entrée : la synchronisation tient par construction. Progression par image, annulation (ffmpeg tué, fichier
  partiel retiré). Outils MCP `export` et `list_export_presets`.
- **Lecture (`kino-app`)** : un fil de rendu prépare les images à l'avance (tampon de quelques images) ; le
  moteur audio (cpal) lit le mixage dans le tampon circulaire et fait foi pour l'horloge : la visionneuse montre
  l'image de l'instant entendu, en sautant celles qui arrivent en retard plutôt que de hacher le son. Vumètres.
- **Proxys** : versions légères (H.264, 960 px de large, image clé toutes les 12 images) fabriquées en fond dans
  le cache (`%LOCALAPPDATA%\Kino\cache\proxys`), utilisées par la lecture et la visionneuse quand l'option est
  active, jamais par l'export. Pas dans le projet (principe 5).

## Étapes

| Étape | Contenu |
|---|---|
| 4.1 | `kino-media` : `VideoStream` et `AudioStream` (flux, relance pour aller ailleurs, arrêt du processus à la fin). Tests : images identiques à `frame_at`, son identique à `audio`, processus disparu après `Drop`. |
| 4.2 | Mixage d'une séquence (`kino-render::mix`) : volume et panoramique animés, muet, vitesse, imbrication. Tests par mesure (niveau, panoramique, durée, position d'un clic). |
| 4.3 | `kino-export` : préréglages, détection des encodeurs, rendu image par image vers ffmpeg, progression, annulation. Outils MCP. Test du critère : séquence de 60 s, durée et nombre d'images, clap synchronisé à moins d'une image. |
| 4.4 | `StreamFrames` (faite en 4.3) et lecture des images : fil de rendu en avance, images sautées en retard, mesure des images par seconde. |
| 4.5 | Moteur audio : cpal, tampon circulaire, horloge audio, lecture/pause (Espace), J/K/L, vumètres. |
| 4.6 | Proxys : fabrication en fond, utilisation en lecture, option dans l'interface. |
| 4.7 | Export dans l'interface : fenêtre de préréglages, barre de progression, annulation, fichier ouvert à la fin. |
| 4.8 | Mesures (lecture 1080p), relecture, `A_VERIFIER.md` (fluidité, son), README, étiquette `jalon-4`. |

## Risques

- **Fil audio** : un rappel qui attend (verrou, allocation, disque) donne un son haché. Parade : `rtrb`, mixage
  dans un autre fil, silence plutôt qu'attente quand le tampon est vide (compté et affiché).
- **Pas de carte son** dans les tests : le moteur se teste avec une fausse sortie qui consomme à la cadence
  voulue ; la vraie sortie est vérifiée par Elix.
- **Lecture 1080p** : décodage plus rendu plus affichage doivent tenir en 40 ms (25 i/s) ; sinon les proxys.
- **Encodeurs matériels** : voir ci-dessus ; le repli logiciel est toujours là.

## Notes de conception de 4.2 (fait, voir `DECISIONS.md`)

- `kino-render/src/mix.rs` : trait `SoundSource` (comme `FrameSource`) qui rend le son d'un média sur une plage,
  avec une fausse source dans les tests et `MediaSounds` en vrai. `MediaSounds` découpe chaque média en morceaux
  de 2 s alignés, gardés en cache (budget mémoire), et lus par un `AudioStream` qui reste ouvert tant que les
  morceaux se suivent. L'avant, l'envers et les sauts passent tous par ces morceaux.
- `mix_sequence(project, seq, premier échantillon, nombre, fréquence, sons) -> Mixed { samples, warnings }`, en
  stéréo entrelacé. Pistes audio non muettes seulement. Un échantillon n est à l'instant n·TICKS/fréquence
  (705 600 000 se divise exactement par 48 000 et par 44 100).
- Vitesse et sens inverse : position dans la source calculée en ticks (i128), interpolation linéaire. À la
  vitesse 1, on recopie exactement.
- `volume` en dB (10^(dB/20)), recalculé à chaque échantillon s'il est animé. Pour `pan`, loi de balance :
  gauche = min(1, 1−p), droite = min(1, 1+p), donc rien ne change au centre.
- Transition sur une piste audio : fondu à puissance constante, cos et sin de x·π/2.
- Séquence imbriquée sur une piste audio : son mixage fait par récursion, limité à MAX_DEPTH.
- Média illisible : un avertissement et du silence.
- Tests (`tests/mix.rs`, fausse source) : niveau à −6 dB, panoramique, piste muette, position d'un clic au
  bon échantillon, vitesse 2 et sens inverse, imbrication, volume animé, fondu, média manquant. Plus un test avec
  `MediaSounds` sur un vrai fichier, comparé à `audio()`.
