# Kino : instructions pour Claude Code

Kino (nom de code) est un logiciel de montage vidéo et photo en Rust, pensé pour être piloté
autant par des agents IA que par un humain. Cible : Windows d'abord. Interface : 100 % Rust (egui).
L'utilisateur, Elix, parle français : réponses, commentaires et messages d'erreur en français.

## Règles d'architecture (non négociables)

1. **Une seule porte d'entrée.** On ne modifie jamais un `Project` directement. Tout passe par
   `Editor::apply(Command)` ou `apply_batch`. L'interface, le terminal et les agents utilisent la même porte.
2. **Toute nouvelle fonction d'édition = 4 choses** : une variante de `Command` avec validation,
   des tests dans `crates/kino-core/tests/`, un outil MCP dans `crates/kino-mcp/src/tools.rs`
   (schéma + description claire), et une ligne dans le README si c'est visible par l'utilisateur.
3. **Le cœur ne connaît ni les pixels ni l'interface.** `kino-core` ne dépend que de serde.
   Décodage, rendu et UI vivent dans leurs propres crates.
4. **Temps en ticks entiers** (`Time`, 1/705 600 000 s), jamais en flottants dans la logique.
   Les positions sont alignées sur la grille d'images (`Fps::snap`).
5. **Un effet = un fichier.** Un effet visuel est un shader WGSL plus une déclaration de ses
   paramètres, enregistré dans un registre. En ajouter un ne doit toucher aucun autre code.

## Façon de travailler

- Un jalon à la fois, dans l'ordre de la feuille de route. Ne pas commencer le suivant avant que
  les critères du précédent soient remplis.
- Avant de coder un jalon : proposer le plan (crates, dépendances, choix) et attendre l'accord d'Elix.
  Il veut comprendre le pourquoi avant de voir le code.
- Avant d'adopter une crate : vérifier son état actuel (version, maintenance, support Windows).
  Les noms cités ci-dessous sont des pistes, pas des décisions.
- `cargo test` et `cargo clippy --all-targets -- -D warnings` doivent passer avant chaque commit.
  Un commit par étape cohérente.
- Ne jamais affirmer qu'un rendu visuel ou sonore fonctionne sans l'avoir lancé. Pour ce qui se
  juge à l'œil ou à l'oreille, demander à Elix de vérifier et dire quoi regarder.
- Commentaires : expliquer le pourquoi d'un choix, pas paraphraser le code.

## État actuel (v0.1)

- `crates/kino-core` : modèle de projet, 14 commandes, undo/redo par copie, sauvegarde `.kino` (JSON). 17 tests.
- `crates/kino-media` (jalon 1 fait) : `probe`, `frame_at` (par `Time`), `audio`, `FrameCache` ; ffmpeg en
  sous-processus. Les tests génèrent leurs médias avec ffmpeg et échouent s'il est absent.
- `crates/kino-mcp` : serveur MCP stdio (JSON-RPC écrit à la main, sans SDK), 20 outils, lecture des skills `.md`.
  `import_media` complète les infos du fichier avec `kino_media::probe`.
- Vérifié sous Linux et sous Windows 11 (Rust 1.99) : `cargo test`, `cargo clippy` et `cargo build --release`
  passent ; `kino-mcp.exe` testé en stdio (fins de ligne CRLF, chemin accentué, ffprobe).

## Feuille de route

### Jalon 1 : média (`kino-media`)
Obtenir l'image d'un média à un instant donné, et son audio.
- Piste recommandée pour démarrer : piloter `ffmpeg`/`ffprobe` en sous-processus et lire les images
  brutes par un tube. Lier les bibliothèques FFmpeg sous Windows est pénible ; on y reviendra si
  les performances l'exigent. Présenter ce compromis à Elix.
- Critères : test qui extrait l'image n d'une vidéo générée et vérifie ses dimensions et son contenu ;
  cache d'images ; `import_media` remplit largeur, hauteur, cadence, présence d'audio.

### Jalon 2 : rendu (`kino-render`)
Composer une image de la timeline à l'instant t sur GPU (wgpu).
- Calques par piste, transformation (position, échelle, rotation, opacité), registre d'effets WGSL.
- Premiers effets : flou gaussien, luminosité/contraste/saturation, incrustation fond vert.
- Critères : rendu hors écran testé contre des images de référence ; paramètres animés lus via `Param::sample`.

### Jalon 3 : application (`kino-app`, egui/eframe)
Fenêtre avec bibliothèque de médias, visionneuse, timeline, inspecteur d'effets.
- Glisser, rogner, couper à la souris ; raccourcis clavier ; undo/redo. Tout via `Editor::apply`.
- Critères : Elix monte une séquence de 3 clips sans toucher au terminal.

### Jalon 4 : lecture et export
Lecture temps réel avec son synchronisé (piste : `cpal`), export H.264/AAC via FFmpeg, barre de progression.

### Jalon 5 : agents dans l'application
- Terminal intégré (pseudo-terminal + widget d'émulation) pour lancer Claude Code, Codex, Gemini CLI, etc.
- **Point d'architecture à régler ici** : aujourd'hui `kino-mcp` possède son propre `Editor` dans un
  processus séparé. Quand l'application tourne, l'agent doit modifier le projet ouvert, en direct.
  L'application doit donc héberger le serveur MCP (ou `kino-mcp` devient un relais vers elle).
- Outils MCP supplémentaires : capture de l'image courante, pour que l'agent voie ce qu'il monte.
- Critères : une demande tapée dans le terminal intégré modifie la timeline sous les yeux d'Elix, et Ctrl+Z l'annule.

### Jalon 6 : animation et VFX
Éditeur de courbes d'images clés, masques, flou de mouvement, texte et titres, transitions, étalonnage.

### Jalon 7 : mode photo
Document à calques, sélections, réglages non destructifs, en réutilisant le moteur de rendu et le registre d'effets.

### Jalon 8 : fournisseurs d'IA
Abstraction pour appeler des modèles externes ou locaux (sélection de sujet, sous-titres, génération) depuis des commandes.

## Commandes utiles

```
cargo test
cargo clippy --all-targets -- -D warnings
cargo build --release
target\release\kino-mcp.exe --project demo.kino --skills skills
```
