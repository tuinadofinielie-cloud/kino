# Kino : instructions pour Claude Code

Kino (nom de code) est un logiciel de montage vidéo et photo en Rust, pensé pour être piloté
autant par des agents IA que par un humain. Cible : Windows d'abord. Interface : 100 % Rust (egui).
L'utilisateur, Elix, parle français : réponses, commentaires et messages d'erreur en français.

## Règles d'architecture (non négociables)

1. **Une seule porte d'entrée.** On ne modifie jamais un `Project` directement. Tout passe par
   `Editor::apply(Command)` ou `apply_batch`. L'interface, le terminal et les agents utilisent la même porte.
2. **Toute nouvelle fonction d'édition = 4 choses** : une variante de `Command` avec validation,
   des tests dans `crates/kino-core/tests/`, un outil MCP dans `crates/kino-agent/src/tools.rs`
   (schéma + description claire), et une ligne dans le README si c'est visible par l'utilisateur.
3. **Le cœur ne connaît ni les pixels ni l'interface.** `kino-core` ne dépend que de serde.
   Décodage, rendu et UI vivent dans leurs propres crates.
4. **Temps en ticks entiers** (`Time`, 1/705 600 000 s), jamais en flottants dans la logique.
   Les positions sont alignées sur la grille d'images (`Fps::snap`).
5. **Un effet = un fichier.** Un effet visuel est un shader WGSL plus une déclaration de ses
   paramètres, enregistré dans un registre. En ajouter un ne doit toucher aucun autre code.

## Façon de travailler et feuille de route

Voir **`ROADMAP.md`** : mode autonome, barrière avant commit, principes, jalons. En cas de
contradiction avec ce fichier, c'est `ROADMAP.md` qui gagne ; les règles d'architecture ci-dessus
restent valables.

Au début de chaque session : lire `CLAUDE.md`, `ROADMAP.md`, `docs/ETAT.md`, `docs/DECISIONS.md`
et `docs/BLOCAGES.md`, lancer la barrière, puis reprendre à la prochaine action de `docs/ETAT.md`.

Fichiers de suivi (dossier `docs/`) :

| Fichier | Contenu |
|---|---|
| `ETAT.md` | Jalon et étape en cours, prochaine action. Mis à jour après chaque commit. |
| `DECISIONS.md` | Chaque choix technique : date, raison, alternatives, retour arrière. |
| `BLOCAGES.md` | Tâches bloquées après trois tentatives. |
| `A_VERIFIER.md` | Ce que seul Elix peut juger (œil, oreille), avec les étapes à suivre. |
| `A_DECIDER.md` | Questions pour Elix, avec la recommandation suivie en attendant. |
| `IDEES.md` | Idées hors du jalon en cours. |
| `plans/jalon-N.md` | Plan de chaque jalon. |

## État actuel

L'état détaillé est dans `docs/ETAT.md`. En bref : `kino-core` (modèle, commandes, undo/redo),
`kino-media` (ffmpeg en sous-processus : `probe`, `frame_at`, `audio`, `FrameCache`), `kino-render`
(rendu wgpu, effets WGSL), `kino-agent` (le serveur MCP écrit à la main, en bibliothèque), `kino-mcp` (ce serveur en stdio), `kino-session` (fil propriétaire
du projet) et `kino-app` (l'application egui, `kino.exe`). Mesures : `docs/MESURES.md`. Vérifié sous Windows 11 ; seule la v0.1 d'origine l'a été sous Linux.

## Commandes utiles

```
cargo fmt --all && cargo test && cargo clippy --all-targets -- -D warnings   (la barrière)
cargo build --release
target\release\kino-mcp.exe --project demo.kino --skills skills
```
