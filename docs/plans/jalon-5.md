# Plan du jalon 5 : agents dans l'application

Objectif : un agent (Claude Code, Codex, Gemini CLI…) lancé dans le terminal intégré de Kino monte le projet
ouvert, sous les yeux d'Elix ; chaque geste de l'agent est dans l'historique avec son auteur et s'annule d'un
Ctrl+Z comme les autres. Hors de l'application, `kino-mcp` continue de marcher seul sur un fichier.

Critères (ROADMAP) : une demande tapée dans le terminal intégré modifie la timeline sous les yeux d'Elix et Ctrl+Z
l'annule ; test de bout en bout avec un faux client MCP ; un effet créé par un agent se charge.

## Crates vérifiées (2026-11-15, `cargo info`)

| Crate | Version | Licence | Rôle |
|---|---|---|---|
| portable-pty | 0.9.0 | MIT | Pseudo-terminal : ConPTY sous Windows, `openpty` ailleurs. Lance le programme, donne ses entrée et sortie. |
| vt100 | 0.18.1 | MIT | Émulation du terminal : lit les séquences d'échappement, tient la grille de cellules (texte, couleurs, curseur). Plus petite qu'`alacritty_terminal` (Apache-2.0, 0.26.0), gardée en réserve si vt100 ne suffit pas aux interfaces plein écran des agents. |
| getrandom | 0.4.3 | MIT/Apache-2.0 | Le jeton du serveur local (32 octets du générateur du système). |

## Architecture

- **`kino-agent` (nouvelle crate, bibliothèque)** : tout le serveur MCP sort de `kino-mcp/src/main.rs` : protocole
  JSON-RPC, liste des outils, appels. Il parle à un `Backend` (trait) au lieu d'un `Editor` :
  - `FileBackend` : le mode autonome d'aujourd'hui (un `Editor`, le fichier enregistré après chaque changement) ;
  - `SessionBackend` (dans `kino-app`) : le projet ouvert, par `kino-session`, plus ce que seule l'application
    connaît (tête de lecture, sélection).
  `kino-mcp` (binaire) ne garde que les arguments, le choix du mode et la boucle stdio.
- **Auteur de chaque étape** : `Editor::apply_batch_as(commands, author)` ; l'historique garde, pour chaque étape,
  son auteur (« Elix », « claude-code »… tiré de `clientInfo.name` à l'initialisation MCP) et un résumé (« Ajouter
  un clip ×3 »). La règle 1 reste : tout passe par `apply`. Rien de neuf dans le format du fichier (l'historique
  n'est pas enregistré). Panneau Historique dans l'application : étapes, auteurs, cliquer pour revenir à une étape.
- **Serveur local dans l'application** : TCP sur `127.0.0.1`, port choisi par le système ; une ligne JSON par
  message, comme en stdio. Le premier message d'un client doit être le jeton (32 octets aléatoires, en hex) ; sinon
  la connexion est fermée. Port, jeton et numéro de processus dans `%LOCALAPPDATA%\Kino\agent.json`, écrit au
  démarrage, retiré à la fermeture (dossier de l'utilisateur : les autres comptes n'y lisent pas). Un fil par
  client ; les commandes passent par la session comme celles de l'interface. Un canal nommé Windows serait plus
  fermé qu'un port local, mais demande du code propre à Windows : le jeton suffit pour un usage sur la machine.
- **`kino-mcp` relais** : au démarrage, s'il trouve `agent.json`, que le processus vit, que la connexion et le jeton
  passent, et que le projet demandé (`--project`) est celui ouvert dans l'application (ou qu'aucun n'est demandé), il
  recopie stdin → socket et socket → stdout, ligne par ligne. Sinon, mode autonome sur le fichier. `--standalone`
  force le mode autonome. La première réponse dit dans quel mode il est (`instructions`).
- **Terminal intégré** : panneau en bas (onglet à côté de la timeline). `portable-pty` lance le programme choisi
  (PowerShell par défaut ; Claude Code, Codex, Gemini CLI… dans une liste modifiable des réglages), un fil lit sa
  sortie dans `vt100`, egui dessine la grille en police à chasse fixe ; le clavier va au programme quand le
  panneau a la main (Ctrl+C compris ; les raccourcis de Kino ne passent pas). Le programme reçoit `KINO_AGENT`
  (chemin d'`agent.json`) et le dossier du projet comme dossier courant. Bouton « Brancher Kino » : écrit (après
  confirmation) la configuration MCP de l'agent choisi (`.mcp.json` du projet pour Claude Code, équivalents pour les
  autres) avec le chemin de `kino-mcp.exe`.
- **Outils pour voir** : `get_playhead`, `set_playhead`, `get_selection`, `select_clips`, `timeline_summary` (texte
  court : pistes, clips dans l'ordre, trous, durées), `contact_sheet` (planche PNG de N images d'une plage). Les
  outils qui demandent l'application répondent clairement en mode autonome (« seulement dans l'application »).
- **Skills** : dossier global `%APPDATA%\Kino\skills` et dossier `skills` du projet (le projet gagne sur le global
  à nom égal) ; `list_skills` et `read_skill` lisent les deux ; panneau Skills pour lire, modifier, créer depuis un
  modèle.
- **Effets écrits par un agent** : outil `create_effect` (nom, manifeste, WGSL) : le shader est validé (naga, comme
  au chargement) avant d'écrire dans `%APPDATA%\Kino\effects\<nom>\` ; le registre de l'application est remplacé
  par un nouveau (`Arc`) qui le contient, sans redémarrer. Un effet refusé renvoie l'erreur du compilateur à
  l'agent, qui peut corriger.

## Étapes

| Étape | Contenu |
|---|---|
| 5.1 | Crate `kino-agent` : le serveur MCP en bibliothèque derrière le trait `Backend`, `FileBackend` ; `kino-mcp` réduit à la boucle stdio. Premiers tests du protocole (il n'y en avait aucun) : initialize, tools/list, chaque famille d'outils, erreurs. |
| 5.2 | Auteur et résumé de chaque étape d'historique (`kino-core`, `kino-session`) ; outil `get_history` ; panneau Historique dans l'application. |
| 5.3 | Serveur local dans l'application : `SessionBackend`, TCP + jeton, `agent.json`, un fil par client ; tests avec un faux client TCP. |
| 5.4 | `kino-mcp` relais : découverte, jeton, choix du mode ; test de bout en bout (application de test + `kino-mcp` + faux client MCP en stdio : la timeline change, Ctrl+Z l'annule). |
| 5.5 | Outils pour voir : tête de lecture, sélection, résumé de timeline, planche-contact. |
| 5.6 | Terminal intégré : `portable-pty` + `vt100`, panneau, clavier, couleurs, défilement, programmes proposés. |
| 5.7 | « Brancher Kino » : configuration MCP proposée pour Claude Code, Codex, Gemini CLI. |
| 5.8 | Skills : deux dossiers, panneau, modèle. |
| 5.9 | `create_effect` : validation, dossier utilisateur, registre remplacé à chaud. |
| 5.10 | Mesures (temps d'un appel d'outil par le relais), relecture, `A_VERIFIER.md` (une vraie demande à Claude Code dans le terminal), README, ROADMAP, étiquette `jalon-5`. |

## Risques

- **Interfaces plein écran des agents** dans le terminal (Claude Code redessine tout l'écran, couleurs 24 bits,
  souris) : `vt100` gère l'écran alternatif et les couleurs ; si un agent s'affiche mal, essayer
  `alacritty_terminal`. Vérifié à l'œil par Elix (`A_VERIFIER.md`).
- **Deux écrivains** (Elix et un agent en même temps) : la session sérialise déjà les commandes ; un lot de l'agent
  construit sur un projet déjà changé peut être refusé (identifiant disparu) : l'erreur revient à l'agent, qui relit
  et recommence. Pas de verrou.
- **Sécurité** : le serveur n'écoute que `127.0.0.1` et exige le jeton ; un outil ne lit ni n'écrit de fichier hors
  de ce qu'il annonce (export, effet, rendu). Les chemins donnés par l'agent restent ceux de l'utilisateur : Kino
  tourne avec ses droits, comme l'agent lui-même.
- **Ctrl+C dans le terminal** contre Ctrl+C de Kino : quand le terminal a la main, toutes les touches sont à lui.
