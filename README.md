# Kino (nom de code)

Logiciel de montage vidéo pensé pour les agents IA, en Rust.

## État actuel : v0.1, le cœur et les médias

| Crate | Rôle |
|---|---|
| `kino-core` | Document de projet (pistes, clips, effets, images clés), commandes validées, undo/redo, sauvegarde `.kino` (JSON) |
| `kino-media` | Lecture des médias via FFmpeg : infos d'un fichier, image à un instant donné (RGBA), son (f32), cache d'images |
| `kino-mcp` | Serveur MCP (stdio) qui expose ces commandes à n'importe quel agent |

Pas encore là : aperçu/lecture/export, rendu des effets (wgpu), interface (egui), terminal intégré.
Les effets sont stockés et animables, mais rien ne les dessine encore.

## Principe

On ne modifie jamais un `Project` directement : tout passe par `Editor::apply(Command)`.
L'interface, le terminal et les agents utiliseront la même porte, donc tout ce que
l'humain peut faire, l'IA peut le faire, et l'undo marche pour tout le monde.

## Compiler et tester (Windows)

1. Installer Rust : https://rustup.rs
2. Installer FFmpeg et l'ajouter au PATH (sert à lire les médias ; les tests en ont besoin) : `winget install Gyan.FFmpeg`.
   Sans PATH, indiquer le chemin de `ffmpeg.exe` dans la variable `KINO_FFMPEG` (`ffprobe.exe` doit être à côté).
3. Dans ce dossier :

```
cargo test
cargo build --release
```

Le serveur est dans `target\release\kino-mcp.exe`.

## Brancher un agent

Claude Code, depuis le dossier où se trouvent tes vidéos :

```
claude mcp add kino -- C:\chemin\vers\kino-mcp.exe --project demo.kino --skills C:\chemin\vers\kino\skills
```

Puis demande par exemple : « importe intro.mp4, pose-le sur une piste vidéo et coupe-le à 3 secondes ».
À l'import, Kino lit lui-même la durée, les dimensions, la cadence et la présence de son : l'agent n'a qu'à
donner le chemin. Une vidéo sans son est refusée sur une piste audio.

Tout autre client MCP fonctionne pareil : la commande à lancer est `kino-mcp.exe --project ... --skills ...`.

## Skills

Chaque fichier `.md` du dossier `skills/` est un guide que les agents peuvent lister et lire
(`list_skills`, `read_skill`) : style de montage, recettes d'effets, règles de la chaîne, etc.
