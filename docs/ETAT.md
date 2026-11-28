# État du travail

_Mis à jour après chaque commit._

- **Jalon en cours** : 8 (mode photo), plan dans `docs/plans/jalon-8.md` (10 étapes).
  Fait : 8.1 (document photo : `Sequence.still`, format 5, `Project::new_photo`, commande `AddPhotoDocument` et outil
  `add_photo_document`, calques forcés à 0 et une image, Fichier → Nouvelle image… ; capture des raccourcis
  refaite). Étape en cours : 8.2.
- **Jalon 7** (IA intégrée), fait, étiquette `jalon-7` à poser par Elix, plan dans `docs/plans/jalon-7.md`. Fait : 7.1 (crate `kino-ai` : fournisseurs local, ligne de commande et HTTP avec leur état expliqué, faux
  fournisseurs, `ai.json` sans clé (clé écrite à la main signalée et retirée), clés dans le trousseau de Windows ;
  outil `list_ai_providers` ; fenêtre Intelligence artificielle, capture `ia.png`). 7.2 (silences :
  `kino_analysis::silence` par fenêtres de 10 ms sur le mixage, commande `RemoveRanges`, outils `detect_silences`,
  `remove_silences`, `remove_ranges`, fenêtre Édition → Supprimer les silences…, capture `silences.png`).
  7.3 (changements de plan : `kino_analysis::scene`, histogrammes Y/Cb/Cr sur des images 64×36, seuil adaptatif,
  plan minimal ; outils `detect_scene_cuts`, `split_at_scene_cuts` ; fenêtre Édition → Repérer les plans…).
  7.4 (transcription : `Media.transcript`, format v4 (`v3-jalon6.kino` figé), `SetTranscript` ; trait
  `Transcriber`, `whisper-cli -ojf` lu et ses morceaux de mots réunis, faux transcripteur ; outils
  `transcribe_media`, `get_transcript`, `set_transcript`, `subtitles_from_transcript` ; pas d'interface : elle
  vient avec le panneau de 7.5 ; vrai whisper non essayé ici, voir `A_VERIFIER.md`). 7.5 (montage par le texte : `find_words`, `word_ranges`
  (marge bornée par les mots gardés, suites de mots d'un bloc), outil `delete_transcript_words`, fenêtre Affichage →
  Transcription… (transcrire dans un fil, mots cliquables, Maj+clic, supprimer, sous-titres automatiques ; capture
  `transcription.png`, capture des raccourcis refaite). 7.6 (recadrage vertical :
  `kino_analysis::reframe`, saillance mouvement + contraste toutes les 0,2 s sur la vidéo du dessus, lissage d'une
  seconde par plan, précomposition de la séquence et animation de `position` ; outil `reframe_sequence` ; fenêtre
  Édition → Recadrer en vertical…). 7.7 (détourage : trait `Segmenter`,
  ligne de commande `{input}`/`{output}` (masque gris ou transparence), faux détoureur ; images PNG par image de la
  séquence, masques lissés par `tmix` et écrits en FFV1 gris à côté du média ; commande `MoveTrack` ; outils
  `remove_background`, `move_track` ; fenêtre Édition → Supprimer l'arrière-plan…). 7.8 (génération par API : `ureq` 3.5,
  trait `Generator`, API décrite dans `ai.json` (`request` avec `{prompt}`, `response` base64/url/brut, `headers`,
  `extension`), clé lue au moment de l'appel ; outil `generate_media` ; tests contre un serveur local). 7.9 (interface : fenêtre Fichier → Générer un
  média… (fil, import comme un dépôt), noms lisibles dans l'historique pour toutes les commandes (test), pas de
  menu « IA » : les fonctions restent dans Édition et Affichage pour ne pas changer toutes les captures). 7.10 (mesures : silences, plans, recadrage dans
  `MESURES.md` ; relecture : une clé dans les en-têtes d'une API (`X-Api-Key`, `Authorization`) est aussi retirée de
  `ai.json` ; ROADMAP, A_VERIFIER).
- **Jalon 6** (animation et VFX), étiquette `jalon-6`, plan dans `docs/plans/jalon-6.md`.
  Fait : 6.1 (texte : `kino_render::text` avec `cosmic-text`, rastérisé à l'échelle du rendu et posé comme une
  image, cache ; propriétés `font`, `weight`, `style`, `align`, `line_height`, `letter_spacing`, `reveal`,
  `outline_width`, `outline_color` ; contour par transformée de distance ; police absente signalée ; image de
  référence `texte.png` avec la police Hack chargée par le test) ; 6.2 (animation : interpolations `ease_in`,
  `ease_out`, `ease_in_out`, `back_out` ; commande `SetClipAnimation` et outil `set_clip_animation` ;
  `kino_agent::presets` avec huit préréglages en JSON, `list_animation_presets`, `apply_animation_preset`,
  `paste_animation` ; inspecteur : liste des préréglages, copier et coller l'animation ; critère tenu : titre animé
  complet par outils MCP seuls, `kino-agent/tests/title.rs`) ; 6.3 (éditeur de courbes : `kino-app/src/curves.rs`,
  fenêtre « Courbes » (Ctrl+G), clés glissées sur la grille des images, poignées de Bézier, transition d'une clé,
  ajout d'une clé au double-clic, retrait ; une commande `SetClipAnimation` par geste ; `Interp::bezier()` donne
  les poignées de chaque transition nommée) ; 6.4 (masques : format 3, `Clip.masks` (rectangle, ellipse, tracé),
  `Value::Path`, `MASK_PROPS`, cinq commandes et leurs outils MCP ; rendu `masks.rs` + `shaders/mask.wgsl`
  (distance signée, enroulement non nul, contour progressif) ; cache de piste `matte` (`shaders/matte.wgsl`) ;
  inspecteur : section Masques et liste Cache ; référence `masques.png`) ; 6.5 (flou de mouvement : propriété
  `motion_blur`, angle d'obturateur ; le calque posé à N instants de l'obturateur, moyennés par
  `shaders/accumulate.wgsl` ; N = pixels parcourus, de 2 à 32 ; une seule pose s'il ne bouge pas) ; 6.6
  (étalonnage : effets `color_wheels` et `lut` ; type de paramètre `lut` (fichier `.cube` → texture 3D, `lut.rs`,
  cache par chemin et date, `lut_lookup` trilinéaire dans le préambule) ; oscilloscopes `scopes.rs` +
  `scope_count.wgsl` / `scope_draw.wgsl`, fenêtre `scopes_ui.rs`, Ctrl+Maj+G) ; 6.7 (vitesse : propriété `speed_ramp`, intégrale exacte en ticks (Simpson sur les morceaux
  courbes), son calé sur la même intégrale ; commande `FreezeFrame` et outil `freeze_frame`, action Maj+F) ; 6.8 (effets audio : `kino-render/src/audio_fx/`,
  un fichier par effet (`gain`, `fade`, `equalizer`, `compressor`, `denoise` avec `rustfft`), type `audio` dans le
  registre ; ce sont les effets d'un clip d'une piste audio, sans changement de format ; mixage par morceaux d'une
  seconde avec contexte, mémoire `EffectsCache` dans `MediaSounds` ; vérification par piste dans `kino-agent` ;
  inspecteur des clips audio) ; 6.9 (suivi : crate `kino-analysis` (`track.rs` corrélation normalisée et affinage
  sous le pixel, `geometry.rs` calque ↔ séquence, `follow.rs` suivi d'un clip et application : clip qui suit,
  stabilisation, masque) ; outil `track_point` ; fenêtre « Suivre un point » (`track_ui.rs`, fil `kino-suivi`,
  progression, arrêt) ; en un seul lot de commandes existantes) ; 6.10 (sous-titres : `kino-core/src/subtitles.rs`
  (lecture tolérante, écriture), commande `AddSubtitles`, outils `add_subtitles`, `import_srt`, `export_srt`, actions
  Fichier → Importer / Exporter des sous-titres) ; 6.11 (préréglages d'effets : `kino_agent::effect_presets`, outils
  `list_effect_presets`, `save_effect_preset`, `apply_effect_preset`, boutons de l'inspecteur ; fenêtre « Effets et
  transitions » `effects_ui.rs`) ; 6.12 (mesures du jalon dans `docs/MESURES.md`, indicatives en rendu logiciel ;
  flou de mouvement passé en une seule passe, neuf fois plus rapide ; relecture ; ROADMAP, README).
  Critères tenus : chaque fonction a ses tests (images de référence ou mesures) ; un titre animé complet par outils
  MCP seuls. Le jugement à l'œil et à l'oreille, et les budgets sur la Quadro, sont dans `A_VERIFIER.md`.
- **Jalon 5** (agents dans l'application), étiquette `jalon-5`, plan dans `docs/plans/jalon-5.md`.
  Fait : 5.1 (crate `kino-agent` : le serveur MCP en bibliothèque derrière le trait `Backend`, `FileBackend` ;
  `kino-mcp` réduit à la boucle stdio ; premiers tests du protocole et du binaire) ; 5.2 (auteur et commandes de
  chaque étape d'historique, `Editor::apply_batch_as` et `go_to`, `Request::GoTo`, outil `get_history`, fenêtre
  Historique, Ctrl+H) ; 5.3 (serveur local dans l'application : `Handle` de session pour les autres fils,
  `SessionBackend`, `AgentServer` en TCP sur `127.0.0.1` avec jeton, `%LOCALAPPDATA%\Kino\agent.json`, un fil par client) ; 5.4 (`kino-mcp` relais : `kino_agent::local` lit
  `agent.json` et fait la poignée de main, mode application ou autonome selon le projet demandé, `--standalone`,
  `--agent-file` ; test de bout en bout : application de test, vrai `kino-mcp`, client MCP en stdio, Ctrl+Z) ; 5.5 (outils pour voir : `timeline_summary`, `contact_sheet`, et dans
  l'application `get_playhead` / `set_playhead`, `get_selection` / `select_clips`, publiés par l'interface à chaque
  image ; en mode autonome, ces quatre-là répondent « seulement dans l'application ») ; 5.6 (terminal intégré :
  `terminal.rs` avec `portable-pty` et `vt100`, `terminal_ui.rs`, onglets Timeline / Terminal, Ctrl+T, clavier pris
  par le programme sauf Ctrl+T, `KINO_AGENT` passé au programme, programmes dans `settings.json`) ; 5.7 (« Brancher
  un agent » : `connect.rs` calcule le fichier et le contenu pour Claude Code, Codex, Gemini CLI en gardant
  l'existant, `connect_ui.rs` montre tout et n'écrit qu'après « Écrire ») ; 5.8 (skills : module
  `kino_agent::skills` partagé, dossier `skills` du projet puis `%APPDATA%\Kino\skills`, le projet gagne ;
  `origin` dans `list_skills` ; fenêtre Skills pour lire, modifier, créer depuis un modèle) ; 5.9 (`create_effect` :
  vérifié comme au chargement, écrit dans `%APPDATA%\Kino\effects\<nom>`, chargé aussi au démarrage ; registre
  remplaçable `kino_render::Effects`, l'application ouverte s'en sert sans redémarrer) ; 5.10 (mesure d'un appel
  d'outil par le relais, `kino-mcp/examples/relais.rs` : 1 à 2 ms ; une seule écriture par message et
  `TCP_NODELAY`, 19 ms → 1,1 ms pour `timeline_summary` ; relecture).
  Critères tenus : test de bout en bout avec un faux client MCP par le vrai `kino-mcp` (la timeline change, Ctrl+Z
  l'annule) ; un effet créé par un agent se charge dans l'application ouverte. La demande tapée à un vrai agent
  dans le terminal est à essayer par Elix (`A_VERIFIER.md`).
- **Jalon 4** (lecture et export), étiquette `jalon-4`, plan dans `docs/plans/jalon-4.md`.
  Fait : 4.1 (`VideoStream` et `AudioStream` : décodeurs ffmpeg qui restent ouverts, relancés pour aller ailleurs,
  processus tué à la fin) ; 4.2 (mixage d'une séquence, `kino-render::mix_sequence`, son lu par morceaux de 2 s
  avec `MediaSounds`) ; 4.3 (crate `kino-export`, `StreamFrames` dans `kino-render`, outils MCP `export` et
  `list_export_presets` ; critère tenu : 60 s, 1 800 images, son à 0,04 ms de l'image) ; 4.4 (lecture des images :
  fil `kino-lecture` avec `StreamFrames`, six images d'avance, saut à l'heure, Espace, i/s affichées) ; 4.5 (moteur
  audio `cpal` + `rtrb`, horloge du son, J/K/L jusqu'à ×8 dans les deux sens, vumètres) ; 4.6 (proxys H.264 960 px fabriqués en fond, option gardée
  dans les réglages, utilisés par la visionneuse et la lecture, jamais par l'export) ; 4.7 (fenêtre
  Exporter, Ctrl+M, export dans le fil `kino-export`, progression, annulation, Montrer dans l'Explorateur) ; 4.8 (mesures de la lecture dans `docs/MESURES.md` :
  1080p à 100 %, 4K fluide avec les proxys ; pré-roulage : le son part avec la première image ; relecture).
  Critères tenus : export de 60 s au bon nombre d'images, son à moins d'une image ; lecture 1080p fluide (mesurée,
  à confirmer par Elix dans `A_VERIFIER.md`).
- **Jalon 3** (application `kino-app`), étiquette `jalon-3`, plan dans `docs/plans/jalon-3.md`.
  Fait : 3.1 (`kino-session` : propriétaire unique du projet, sauvegarde automatique, récupération) ; 3.2
  (`kino-app` : fenêtre sur la carte partagée, thème, textes FR/EN, panneaux, journal, premier instantané) ; 3.3 (visionneuse
  rendue dans un fil, affichage sans copie, aperçu réduit, avertissements) ; 3.4 (bibliothèque : import par
  dialogue `rfd`, par dossier et par glisser-déposer, analyse en fond, vignettes en cache, médias manquants reliables,
  dossier déplacé relié en une fois) ; 3.5 (timeline
  en affichage : règle, repères, pistes, clips avec vignette et forme d'onde, transitions, zoom, défilement, tête de
  lecture) ; 3.6 (montage à la souris : choix, déplacer, rogner, couper, supprimer avec ou sans
  fermer le trou, aimantation, dépôt depuis la bibliothèque, pistes ajoutées, muettes, verrouillées) ; 3.7
  (inspecteur : propriétés, effets aux contrôles tirés du manifeste, images clés à la tête de lecture, transitions) ;
  3.8 (palette de commandes Ctrl+K, raccourcis modifiables dans une fenêtre et gardés dans `%APPDATA%\Kino\settings.json`) ; 3.9 (menu Fichier : nouveau, ouvrir,
  enregistrer sous, projets récents, question avant de fermer un projet modifié, récupération proposée) ;
  3.10 (mesures dans `docs/MESURES.md`, tous les budgets tenus ; textes anglais vérifiés ; relecture).
- **Fait** : jalon 1 (`kino-media`), étiquette `jalon-1`. Jalon 2 (modèle élargi, rendu GPU, effets), étiquette
  `jalon-2` : 2a.1 à 2a.10 (format 2, séquences, sources, paramètres typés, propriétés, vitesse, liaisons,
  transitions, repères, montage en décalage, copier-coller, chemins relatifs) ; 2b.1 à 2b.7 (espace de couleur,
  `kino-render`, composition, registre d'effets, quatorze effets, `list_effects` et `render_frame`, relecture,
  format 2 figé). Détails et mesures dans `DECISIONS.md`.
- **Prochaine action** : 8.2, panneau Calques à la place de la timeline pour un document photo : liste des pistes
  vidéo du haut vers le bas (nom, œil, verrou, opacité, mode de fusion), réordonner (`MoveTrack`), renommer, ajouter
  (image, couleur, texte, réglage), supprimer ; capture.
- **Points ouverts** :
  - **Étiquettes `jalon-6` et `jalon-7` à créer par Elix** (`jalon-7` sur `1f4b11f`, « Fin du jalon 7 ») : la session cloud peut pousser des branches mais pas d'étiquette
    (403 sur `git push origin jalon-6`, le 2026-11-28). La poser sur `ae3e7d5` depuis le PC
    (`git tag -a jalon-6 -m "Jalon 6 : animation et VFX" ae3e7d5 && git push origin jalon-6`) ou depuis GitHub
    (Releases → nouvelle étiquette sur ce commit). Les étiquettes des jalons suivants : pareil.
  - Session cloud : une compilation complète remplit environ 20 Go dans `target`, mais `target` grossit à chaque
    barrière (60 Go le 2026-11-28, disque plein) : `cargo clean` quand `df` passe sous 15 Go ; après une mise à jour de Rust
    (la CI prend la dernière stable, la session aussi depuis le 2026-11-27 : 1.100), faire `cargo clean` avant de
    recompiler, sinon le disque de la session se remplit.
  - Disque C: : 174 Go libres le 2026-11-18 (presque plein le 2026-11-16). Les compilations gardent
    `CARGO_INCREMENTAL=0` ; demander avant un `cargo clean`.
  - Travail en session cloud depuis le 2026-11-27 (voir `ROADMAP.md`, section 7) : la barrière complète passe
    sous Linux avec lavapipe. Le dépôt est sur GitHub (branche de travail `claude/travail`) ; le workflow est vert
    sous Windows et Ubuntu depuis le 2026-11-27 ; regarder son résultat après chaque envoi, c'est lui qui vérifie
    Windows.
  - Tests audio de `kino-app` instables sous Windows (intégration continue, 2026-11-27) : les quatre mixeurs
    restés bloqués environ 43 s ensemble dans leur premier décodage (ffprobe/ffmpeg lents à partir sur le serveur),
    alors que `listen` comptait ce démarrage dans ses 20 s. Corrigé dans le test : départ du son attendu jusqu'à
    180 s, puis 20 s au plus entre deux paquets, et l'état du tampon dans le message. Le moteur n'est pas en cause.
  - Échecs GPU intermittents vus le 2026-11-14 pendant des `cargo test` complets (lecture `[0,0,0,0]` dans
    `transparency_survives_premultiplication` et `adjustment_layers_change_what_is_below`), à un moment où
    d'autres essais GPU tournaient en parallèle. Non reproduits ensuite : 14 suites complètes, 6 suites
    `kino-render` (dont 8 sous charge ffmpeg), 3 200 allers-retours sur 8 fils avec cartes neuves, tous justes.
    Si ça revient : sérialiser envoi et relecture dans `Gpu` (verrou, attente sur l'index de l'envoi).
  - Rendu logiciel (WARP) : deux cartes ouvertes dans un même processus qui rendent en même temps le faisaient
    parfois planter (`STATUS_ACCESS_VIOLATION`, 3 fois sur 40 avec deux tests de rendu en parallèle ; jamais vu sur
    la Quadro). Corrigé à la source : `FileBackend` partage une seule carte par processus, comme l'application
    (0 sur 40 ensuite). Si ça revient ailleurs : chercher qui ouvre une deuxième carte.
