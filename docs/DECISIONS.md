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

## 2026-11-12 : valeurs typées et Bézier (2a.2)
- **Choix** : `Value` = nombre, booléen, texte, point `{x, y}`, couleur `{r, g, b, a}`, écrits en JSON sans
  étiquette de type. Un point ou une couleur est toujours un objet avec exactement ces champs (un tableau
  `[1, 2]` est refusé, pour ne pas le confondre avec une liste d'images clés). Un « choix dans une liste » est un texte.
- **Couleur** : composantes sRGB de 0 à 1 comme dans un sélecteur de couleur, alpha non prémultiplié, valeurs
  au-dessus de 1 admises. Le cœur interpole composante par composante sur ces valeurs ; la conversion en lumière
  linéaire est l'affaire de `kino-render` (à revoir en 2b si un dégradé animé paraît faux).
- **Images clés** : seulement sur nombre, point, couleur ; toutes les clés d'un paramètre ont le même type.
  Un paramètre fixe peut changer de type (le cœur ne connaît pas le manifeste de l'effet ; la validation contre
  le manifeste arrive en 2b.6).
- **Bézier** : `{"bezier": [x1, y1, x2, y2]}`, mêmes nombres que `cubic-bezier` en CSS, x1 et x2 dans 0..1 ;
  résolution par dichotomie (50 tours), sans dépendance. Les ordonnées peuvent dépasser 0..1 (rebond).
- **Écarté** : valeurs étiquetées (`{"type": "color", ...}`), plus lourdes à écrire pour un agent ; tangentes
  en unités absolues à la After Effects, plus difficiles à valider (pourront s'ajouter comme autre variante de `Interp`).
- **Compatibilité** : les nombres et les chaînes `hold`/`linear`/`smooth` des anciens fichiers se lisent tels
  quels ; pas de changement de `format_version`.
- **Retour arrière** : tout est dans `crates/kino-core/src/value.rs`.

## 2026-11-13 : source d'un clip (2a.3)
- **Choix** : `Clip.source` = `{"media": id}`, `{"sequence": id}` ou `{"generator": "solid" | "text" | "adjustment"}`.
  `add_clip` prend une seule source parmi `media_id`, `source_sequence_id`, `generator` ; l'écriture v0.1
  (`media_id` seul) marche toujours.
- **Séquence source** : va sur piste vidéo comme audio ; pas de limite de fin (son contenu peut changer, au-delà
  elle est vide) ; boucles directes et indirectes refusées ; une séquence utilisée ne peut pas être supprimée.
- **Générateur** : piste vidéo seulement, 5 s par défaut, étirable sans limite, `source_in` toujours 0.
  Ses réglages (couleur, texte) seront des propriétés du clip (2a.4).
- **Fichiers** : les fichiers format 2 écrits avant cette étape (avec `media_id` sur le clip) sont corrigés à la
  lecture (`clip_sources` dans `format.rs`), sans changer `format_version` (format 2 pas encore figé).
- **Écarté** : supprimer en cascade les clips qui utilisent une séquence supprimée (trop surprenant).
- **Retour arrière** : `Source` dans `model.rs`, `source_info`/`check_accepts` dans `command.rs`.

## 2026-11-13 : propriétés de clip (2a.4)
- **Choix** : `Clip.props` (table nom → `Param`, comme les paramètres d'effet) ne garde que les propriétés changées ;
  `Clip::prop(nom, t)` rend la valeur ou le défaut. La table `CLIP_PROPS` (`props.rs`) fixe type, défaut, bornes et
  clips concernés ; la description de l'outil MCP `set_clip_prop` en est tirée, donc ne peut pas diverger.
- **Unités** : position = décalage depuis le centre de l'image en pixels de la séquence (reste juste si on change la
  taille de la séquence) ; ancrage = décalage depuis le centre du clip ; échelle = point (1 = origine, négatif = miroir) ;
  rotation en degrés, sens horaire ; opacité 0..1 ; volume en dB (-96..+24) ; panoramique -1..1.
- **Rattachement** : image → pistes vidéo, son → pistes audio, `color`/`text`/`font_size` → générateurs concernés.
  Déplacer un clip vers une piste de l'autre type est refusé s'il porte une propriété qui n'y va pas.
- **Écarté** : champs fixes dans `Clip` (un par propriété) : plus de code dans les commandes, et chaque ajout
  toucherait le format ; position en coordonnées absolues avec défaut au centre (dépend de la taille de la séquence).
- **Retour arrière** : `props.rs`, `SetClipProp`/`SetClipKeyframe`/`RemoveClipKeyframe` dans `command.rs`.

## 2026-11-13 : vitesse d'un clip (2a.5)
- **Choix** : `Clip.speed` = `Speed(i64)` en millionièmes, écrit en JSON comme un rapport (`0.5`, `-1`), comme `Time`
  est stocké en ticks et écrit en secondes. Plage de source parcourue = `[source_in, source_in + duration × |vitesse|)` ;
  à l'envers, la même plage est lue de la fin vers le début (`Clip::source_time`).
- **`set_clip_speed`** : par défaut garde le contenu et change la durée (comme « vitesse/durée » des logiciels de
  montage) ; `keep_duration` garde la durée et change la plage de source. |vitesse| de 0,01 à 100. Refusé sur une
  image fixe ou un générateur.
- **Rognage et coupe** : avancent la source à la vitesse du clip ; à l'envers, c'est le bord droit qui correspond
  au début de la plage. Correction au passage : couper une image fixe ou un générateur laisse `source_in` à 0.
- **Images clés** : restent en temps de timeline (relatives au clip), donc ne s'étirent pas quand la vitesse change.
- **Écarté** : vitesse en `f64` (erreurs d'arrondi cumulées sur les temps) ; fraction num/den (plus lourde à écrire
  pour un agent, sans gain réel à cette précision). La vitesse variable avec courbe est prévue au jalon 6.
- **Retour arrière** : `Speed` dans `model.rs`, `SetClipSpeed` dans `command.rs`.

## 2026-11-13 : liaison de clips (2a.6)
- **Choix** : `Clip.link` = numéro de groupe (`Option<Id>`, pris dans la même suite d'identifiants). Les clips qui
  le partagent agissent ensemble : `move_clip` (même décalage, chacun sur sa piste ; seul le clip désigné change de
  piste), `trim_clip` (mêmes déplacements de bords, donc un montage en J ou en L garde son écart), `split_clip`
  (coupe ceux que le point traverse ; gauches et droites forment deux groupes), `remove_clip`, `set_clip_speed`.
  Tout ou rien : si un clip du groupe ne peut pas suivre (chevauchement, piste verrouillée), rien ne bouge.
- **`add_clip` + `audio_track_id`** : pose le son d'une vidéo ou d'une séquence au même endroit et lie les deux ;
  renvoie [image, son]. `link_clips` fusionne les groupes des clips donnés ; `unlink_clips` détache.
- **Invariant** : un groupe a au moins deux clips, dans une même séquence. Après chaque commande, les groupes
  réduits à un clip sont dissous (`tidy_links`) : cela couvre suppression de piste et détachement.
- **Écarté** : liste des partenaires dans chaque clip (à tenir à jour des deux côtés) ; groupes stockés à part dans
  la séquence (une table de plus à garder cohérente). Agir sur un seul clip lié sans le détacher (Alt-clic des
  logiciels de montage) : noté dans `IDEES.md`.
- **Retour arrière** : champ `link` dans `model.rs`, `group`/`tidy_links` et les branches concernées dans `command.rs`.

## 2026-11-13 : transitions (2a.7)
- **Choix** : `Track.transitions`, chacune nommée par ses deux clips (`left`, `right`), avec `kind` (texte libre comme
  les effets, relié à un shader en 2b), `duration`, `align` (`center` par défaut, `start_at_cut`, `end_at_cut`) et
  `params` (valeurs fixes ; le type `Param` les lira sans changement de format si on veut les animer).
- **Poignées** : pendant la transition chaque clip montre sa source au-delà de son bord ; elle doit exister
  (vitesse et sens de lecture compris). Les générateurs n'ont pas de limite. Chaque clip doit aussi contenir la part
  de ses transitions à ses deux bords.
- **Cohérence** : après chaque commande, les transitions dont les clips ne se touchent plus sont retirées d'office ;
  les autres sont revérifiées, et une commande qui en rendrait une impossible (ex. vitesse qui épuise la poignée,
  coupe dans la transition) est refusée avec un message qui dit quoi faire. Couper le clip de gauche reporte la
  transition sur sa moitié droite.
- **Écarté** : stocker les temps de la transition (il faudrait les recalculer à chaque déplacement) ; raccourcir
  d'office une transition devenue trop longue (changement silencieux) ; liste fermée de noms avant d'avoir le
  registre de shaders (2b). Fondu d'entrée ou de sortie sur un seul clip : faisable avec l'opacité et le volume animés ;
  noté dans `IDEES.md`.
- **Retour arrière** : `Transition`/`CutAlign` dans `model.rs`, `tidy_transitions`/`check_transitions`/`has_handles`
  et les deux commandes dans `command.rs`.

## 2026-11-13 : repères (2a.8)
- **Choix** : `Marker` (`time`, `duration` 0 = instant, `name`, `note`, `color` parmi sept) dans `Sequence.markers`
  et `Clip.markers`, triés par instant. Sur un clip, `time` est relatif à son début et doit tenir dans le clip ; le
  repère suit le contenu au rognage (comme les images clés) et, à la coupe, reste dans la moitié où il tombe (avec un
  nouvel identifiant à droite). Les repères de séquence ne dépendent d'aucune piste, donc pas du verrouillage.
- **Écarté** : couleur libre (code hexadécimal) : sept couleurs suffisent pour trier et restent lisibles par un
  agent ; type de repère (chapitre, commentaire…) : le nom et la couleur suffisent tant que l'export ne s'en sert pas.
- **Retour arrière** : `Marker`/`MarkerColor` dans `model.rs`, `AddMarker`/`RemoveMarker` dans `command.rs`.

## 2026-11-13 : montage en décalage (2a.9, première partie)
- **Choix** : `ripple_delete` supprime le clip et son groupe puis recule ce qui suit de la durée du clip désigné ;
  `insert_clip` (mêmes champs qu'`add_clip`) coupe ce qui est à cheval sur le point d'insertion et pousse la suite.
  Par défaut seules bougent les pistes concernées (celles du groupe supprimé ; celle du clip et de son son) ; avec
  `all_tracks`, toutes les pistes non verrouillées et les repères de la séquence bougent ensemble.
- **Sécurité** : refermer exige que l'espace soit libre sur chaque piste qui recule (sinon refus, rien n'est coupé
  d'office) ; un clip lié ne bouge jamais sans les siens (refus, avec `all_tracks` ou `unlink_clips` proposés).
  Les pistes verrouillées ne bougent pas, même avec `all_tracks`.
- **Écarté** : décaler toutes les pistes par défaut (déplace sans prévenir musique et titres posés ailleurs) ;
  raccourcir d'office un clip d'une autre piste pour refermer (perte de contenu silencieuse).
- **Retour arrière** : `RippleDelete`/`InsertClip`, `shift_after`, `ripple_tracks`, `relink_halves` dans `command.rs`.

## 2026-11-13 : copier des clips (2a.9, seconde partie)
- **Choix** : `duplicate_clip` copie le clip et tout son groupe (même écart, chacun sur sa piste, le clip désigné
  pouvant changer de piste dans la séquence) ; les copies sont liées entre elles, pas aux originaux. `paste_clip`
  reçoit un clip entier tel que `get_project` l'écrit et le pose n'importe où, autre séquence comprise ; sa liaison
  est ignorée. Le presse-papiers reste hors du document : c'est l'interface (ou l'agent) qui garde le clip copié.
- **Vérification** : les deux passent par `adopt_clip`, qui donne de nouveaux identifiants (clip, effets, repères),
  recale tous les temps sur la grille de la séquence d'arrivée et revérifie tout : vitesse, source, propriétés et
  paramètres d'effet (images clés reposées une à une, donc types homogènes). Un clip venu de l'extérieur ne peut pas
  contourner les règles des commandes.
- **Écarté** : un presse-papiers dans `Project` (état d'interface, pas de montage, et il partirait dans l'undo) ;
  coller plusieurs clips d'un coup (à faire avec une liste quand l'interface en aura besoin, voir `IDEES.md`).
- **Retour arrière** : `DuplicateClip`/`PasteClip`, `adopt_clip`, `place`, `checked_param` dans `command.rs`.

## 2026-11-13 : chemins des médias, reconnexion, historique (2a.10)
- **Chemins** : en mémoire, tous absolus (le serveur MCP rend absolu le chemin reçu, depuis son dossier courant,
  avant ffprobe). À l'enregistrement, un média rangé sous le dossier du fichier de projet est écrit en relatif avec
  des `/` ; les autres restent absolus. À l'ouverture, un chemin relatif part du dossier du projet. Un dossier de
  projet déplacé en entier, ou ouvert sur une autre machine, reste donc valable. Conversion faite dans
  `Editor::save`/`Editor::load` : `Project::to_json`/`from_json` restent purs.
- **Écarté** : chemins `../` vers l'extérieur du dossier (casse dès que le projet bouge seul) ; garder en mémoire
  le chemin tel qu'écrit (chaque lecteur de média devrait connaître le dossier du projet).
- **`relink_media`** : nouveau chemin et faits relus par ffprobe (même type exigé), les absents restent ; refus si
  un clip n'y tient plus ou perd son son sur une piste audio. Fichier illisible : seul le chemin change (projet
  ouvert avant que les fichiers soient copiés). `get_project` liste les médias introuvables (`missing_media`).
- **Performance (500 clips, 124 transitions, release)** : `examples/perf.rs`. Environ 0,5 ms par commande
  (move, trim, split, image clé), 1,4 ms pour `ripple_delete`/`insert_clip` sur toutes les pistes ; fichier de
  569 Ko écrit en 2 ms, relu en 17 ms. Le coût dominant est la copie du projet pour l'undo : largement assez
  pour l'aperçu interactif. À revoir (partage des pistes inchangées) si une séquence dépasse quelques milliers de clips.
- **Historique plafonné** : `UNDO_LIMIT` = 200 étapes. Chaque étape est une copie entière du projet ; sans
  plafond, un agent qui enchaîne des milliers de commandes fait grossir la mémoire sans limite. Retour arrière :
  changer la constante dans `editor.rs`.

## 2026-11-13 : espace de couleur des médias (2b.1)
- **Constat** : sans étiquette de couleur dans le fichier, ffmpeg convertit le YUV en RGB avec la formule BT.601 ;
  une vidéo HD (presque toujours BT.709) sortait faussée de 14 niveaux sur le rouge (mesuré : 194/49/32 au lieu
  de 208/64/32).
- **Choix** : `MediaInfo.color` (matrice BT.601/709/2020, plage pleine ou limitée, étiquetée ou déduite). Sans
  étiquette : BT.709 si largeur ≥ 1280 ou hauteur > 576 (règle de mpv), BT.601 sinon et pour les photos (norme JFIF) ;
  plage pleine pour les formats RGB, `yuvj…` et les images, limitée sinon. Le décodage impose la conversion à
  ffmpeg, à la taille d'origine, puis redimensionne en RGB : faire les deux dans le même `scale` décale encore les
  couleurs de quelques niveaux (mesuré : 202/59/24).
- **Pas dans `kino-core`** : la couleur est un fait de décodage, relu par ffprobe par celui qui décode ; le modèle
  de montage n'en a pas besoin. À reconsidérer si l'utilisateur doit pouvoir forcer l'espace d'un fichier mal étiqueté.
- **Écarté** : laisser le défaut de ffmpeg ; déduire de la cadence ou du codec (moins fiable que la taille).
- **Retour arrière** : `color_info` dans `probe.rs`, construction du filtre dans `frame.rs`.

## 2026-11-13 : socle du rendu GPU (2b.2)
- **Choix** : crate `kino-render` (wgpu 30, pollster, png). `Gpu::new` ouvre la carte la plus puissante sans
  fenêtre, à défaut le rendu logiciel du système ; `KINO_RENDER_SOFTWARE=1` l'impose (vérifié : Quadro P1000 en
  Vulkan, et « Microsoft Basic Render Driver » en DX12, mêmes résultats).
- **Format de travail** : `Image` = texture RGBA16F, lumière linéaire, alpha prémultiplié. Entrée : la `Frame`
  sRGB 8 bits passe par une texture `Rgba8UnormSrgb` (la carte linéarise) puis un shader prémultiplie. Sortie : un
  shader dé-prémultiplie et réencode en sRGB (les formats de stockage ne peuvent pas être sRGB), relu sans la marge
  de 256 octets par ligne. Aller-retour exact pour les couleurs opaques, ±1 avec transparence.
- **Shaders de calcul** plutôt que de dessin : pas de géométrie à décrire pour un traitement pixel par pixel, et le
  même modèle servira aux effets.
- **Écarté** : RGBA32F (deux fois plus de mémoire, sans gain visible en 8 ou 10 bits) ; travailler en sRGB
  (mélanges et flous faux, assombris) ; crate `half` pour lire les 16 bits flottants (dix lignes suffisent).
- **Limite** : l'intégration continue sous Linux devra installer un rendu logiciel Vulkan (lavapipe) ; noté dans
  `ETAT.md`.
- **Retour arrière** : supprimer `crates/kino-render` et sa ligne dans le `Cargo.toml` de l'espace de travail.

## 2026-11-13 : composition d'une séquence (2b.3)
- **Choix** : `render_sequence(gpu, projet, séquence, instant, échelle, images)` renvoie l'image et des
  avertissements. Les pistes vidéo se superposent dans l'ordre du tableau `tracks` : la première en bas (comme V1),
  une piste vidéo coupée (`muted`) est cachée. Chaque clip est posé par un shader de calcul qui lit le calque à
  travers la transformation inverse (bilinéaire), applique l'opacité et l'un des huit modes de fusion (formules
  séparables du W3C, sur couleurs dé-prémultipliées, résultat prémultiplié). Deux images alternent comme fond et
  destination.
- **Transformation** : en pixels de la séquence, le point `l` du calque (depuis son centre) va en
  `centre + position + ancre + R·S·(l − ancre)` : l'ancre est le pivot et, sans rotation ni échelle, ne déplace pas
  le clip. Rotation horaire (y vers le bas). Échelle nulle : clip invisible.
- **Sources des images** : trait `FrameSource` (le rendu ne lit pas les fichiers) ; `MediaFrames` passe par ffprobe
  et `FrameCache`, les tests fabriquent leurs images. En aperçu réduit, le décodage est demandé à la taille utile.
  Un clip à l'envers montre l'image qui s'achève à l'instant donné par le cœur (instant − 1 tick).
- **Transitions** : chaque clip est rendu seul sur du transparent, puis les deux sont mélangés (`mix.wgsl`) :
  `cross_dissolve`, `dip_to_black`, `dip_to_white` (vers la couleur sur la première moitié, depuis elle sur la
  seconde). Le mode de fusion des clips est ignoré pendant la transition (mélange normal). Une transition inconnue
  devient un fondu enchaîné, avec un avertissement : jusqu'au registre (2b.4), le cœur accepte tous les noms.
- **Erreurs non fatales** : média illisible ou absent, séquence introuvable, imbrication de plus de 16 niveaux :
  le clip est sauté et signalé dans `warnings`. Seuls une séquence inconnue ou une échelle hors (0, 4] sont des erreurs.
- **Pas encore** : texte (jalon 6), calque d'effets (rien à appliquer avant 2b.4), anticrénelage des bords,
  mipmaps pour les fortes réductions. La résolution interne d'une séquence imbriquée (taille × échelle) n'est pas
  couverte par un test : elle ne change que la netteté, pas la mise en page.
- **Mesure** (Quadro P1000, release) : trois calques vidéo 1080p transformés et à demi transparents, envoi des
  trois images et relecture compris : 13,6 ms par image ; 8,3 ms en aperçu moitié.
- **Écarté** : passe de dessin avec quadrilatère transformé (le calcul garde un seul modèle pour tout) ; fusion faite
  par l'état de mélange de la carte (ne connaît pas overlay, difference…).
- **Retour arrière** : `compose.rs`, `shaders/composite.wgsl`, `shaders/mix.wgsl` ; `Pass::dispatch` dans `gpu.rs`.

## 2026-11-13 : registre d'effets (2b.4)
- **Choix** : un effet = un dossier (`effect.json` + `shader.wgsl`), nom = nom du dossier. Les effets intégrés
  (`crates/kino-render/effects/`) sont embarqués par `build.rs`, qui lit le dossier : en ajouter un ne touche aucun
  code (règle 5). D'autres dossiers se chargent au lancement (`EffectRegistry::load`) ; un nom déjà pris est refusé.
  Guide d'écriture : `docs/EFFETS.md`.
- **Contrat du shader** : Kino préfixe un préambule qui déclare les images (`src`, `next`, `dst`), la structure
  `params` générée depuis le manifeste (disposition des tampons uniformes du WGSL calculée par Kino), `info`
  (taille, temps, avancement, échelle) et quelques fonctions. L'auteur n'écrit que `main` ; une disposition de
  branchements fixe (pipeline explicite) sert à tous les effets, qui peuvent ne pas tout utiliser.
- **Vérification au chargement** : manifeste strict (champ inconnu refusé, défaut typé et dans les bornes, options
  d'un choix), puis naga (même version que wgpu) analyse et valide le code complet, et `main` doit être en groupes de
  8 × 8. Les messages montrent la ligne fautive et disent combien de lignes compte le préambule. Un effet refusé est
  signalé et écarté, les autres restent. À la compilation sur la carte, une portée d'erreurs wgpu attrape ce que
  naga aurait laissé passer, au lieu de faire planter le programme. Les pipelines sont gardés, par code source.
- **Transitions** : `cross_dissolve`, `dip_to_black`, `dip_to_white` deviennent des effets intégrés de type
  `transition` (fin de `mix.wgsl`) ; une transition peut avoir des paramètres (`Transition.params`). Nom inconnu ou
  effet employé comme transition : fondu enchaîné et avertissement.
- **Rendu** : les effets d'un clip s'appliquent dans l'ordre à son image, avant sa transformation (une couleur unie
  devient alors une image de la taille de la séquence). Le calque d'effets passe ce qui est dessous par ses
  effets et pose le résultat sans transformation, avec son opacité et son mode de fusion. Un paramètre `pixels`
  est mis à l'échelle de l'image traitée. Valeur hors bornes ou de mauvais type : défaut et avertissement (le cœur
  ne connaît pas les manifestes ; `add_effect` et `set_param` seront vérifiés en 2b.6).
- **Écarté** : un fichier unique (le WGSL n'a pas de place naturelle pour un manifeste typé) ; laisser l'auteur
  déclarer ses branchements (erreurs de numéros, rien à vérifier côté Kino) ; tous les paramètres en `vec4`
  (plus simple à remplir, mais `params.amount.x` partout) ; dossier intégré lu à l'exécution (dépendrait de
  l'emplacement du programme).
- **Retour arrière** : `effects.rs`, `build.rs`, `effects/` ; rétablir `mix.wgsl` et sa branche dans `compose.rs`.

## 2026-11-13 : dix effets intégrés (2b.5)
- **Choix** : `gaussian_blur`, `brightness_contrast`, `saturation`, `hue_shift`, `exposure`, `vignette`, `sharpen`,
  `black_and_white`, `invert`, `crop`, un dossier chacun dans `crates/kino-render/effects/`. Tous calculent en
  lumière linéaire, sauf l'inversion, faite en sRGB (en linéaire, le gris moyen 0,18 deviendrait 0,82 : bien trop
  clair, et différent des autres logiciels). Contraste : autour du gris moyen 0,18. Teinte : rotation autour de
  l'axe des gris (Rodrigues). Vignette : distance normalisée au centre (1 dans les coins), donc elliptique sur une
  image large. Netteté : masque flou sur quatre voisins à `radius`. Recadrage : en parts de l'image, les bords
  deviennent transparents.
- **Plusieurs passages** : champ `passes` du manifeste et `info.pass_index` ; le flou gaussien fait horizontal puis
  vertical (2 × (2r + 1) lectures au lieu de (2r + 1)²). Rayon = 3 écarts types ; les bords du clip prolongent leurs
  pixels, et le flou ne déborde pas du cadre du clip (le calque garde sa taille).
- **Tests** : chaque effet est vérifié par le calcul sur une mire 128×64 (teintes, rampe de gris, gris uni, damier),
  sur les valeurs linéaires (tolérance des 16 bits flottants) ; le flou contre la gaussienne calculée à la main sur
  un point blanc, lumière totale conservée. Plus une image de référence par effet (écart permis : 2 niveaux, pour
  les différences entre cartes) ; mêmes résultats sur la Quadro et en rendu logiciel. Quatre mutations de shaders
  essayées, toutes détectées.
- **Mesure** (Quadro P1000, 1080p, envoi et relecture compris) : flou de rayon 10 : 17 ms ; 50 : 33 ms ; 200 : 96 ms.
  Au-delà de ~50 px, un flou sur image réduite sera nécessaire pour la lecture en temps réel (noté dans `IDEES.md`).
- **Écarté** : flou en une passe (coût au carré du rayon) ; flou en boîte répété (moins juste, artefacts) ;
  inversion en linéaire.
- **Retour arrière** : supprimer les dossiers d'effets ; `passes` est sans effet pour les autres.

## 2026-11-13 : effets et rendu côté agents (2b.6)
- **Choix** : outils MCP `list_effects` (effets et transitions, paramètres avec type, défaut, bornes, choix,
  `pixels` ; et les effets refusés au chargement) et `render_frame` (`time`, `sequence_id`, `scale`, `path` ;
  écrit un PNG, renvoie chemin, taille, avertissements et carte utilisée). Par défaut le PNG va dans le dossier
  temporaire (`kino-rendus/`) : rien n'est écrit à côté du projet sans qu'on le demande. L'instant est aligné sur
  la grille d'images. La carte n'est ouverte qu'au premier rendu ; un cache d'images de 512 Mo sert entre deux rendus.
- **Vérification contre les manifestes** dans `kino-mcp` (le cœur ne connaît pas les manifestes, règle 3) :
  `add_effect` (nom d'effet, paramètres), `add_transition` (nom de transition, paramètres), `set_param` et
  `set_keyframe` (paramètre de l'effet visé). Les messages donnent la liste des noms possibles, ou l'outil à
  utiliser quand on confond effet et transition. Seules les pistes vidéo sont vérifiées : les effets et la
  transition `crossfade` audio viendront avec le moteur audio. Un effet du projet absent du registre (dossier
  d'effets manquant) reste modifiable sans vérification ; une commande visant un effet créé dans le même lot passe
  aussi (il n'existe pas encore) : le rendu remplacera une valeur fausse par le défaut, avec un avertissement.
- **Option** `--effects dossier` (répétable) ; les problèmes de chargement vont sur stderr et dans `list_effects`.
- **Écarté** : renvoyer l'image en base64 dans la réponse (lourd pour le contexte des agents ; un chemin suffit
  aux clients qui savent lire un fichier) ; ouvrir la carte au lancement (lent et inutile sans rendu).
- **Retour arrière** : `crates/kino-mcp/src/effects.rs`, les deux outils dans `main.rs` et `tools.rs`.

## 2026-11-14 : quatre effets de plus, pour suivre la feuille de route (2b.7)
- **Constat** : à la relecture, la liste du plan (2b.5) s'écartait de celle de `ROADMAP.md`, qui fait foi. Ajoutés :
  `directional_blur`, `curves`, `chroma_key`, `mirror`. Les six autres effets faits en 2b.5 (exposition, noir et
  blanc, inversion…) restent : ils ne coûtent rien et servent.
- **Flou directionnel** : moyenne de `length + 1` lectures bilinéaires sur un segment centré (au plus 513).
- **Courbes** : cinq points à entrées fixes (0, ¼, ½, ¾, 1), Catmull-Rom, en sRGB, sur toutes les composantes ou
  une seule. Aux bouts, le point manquant est prolongé en ligne droite : sans cela, même la diagonale se courbait
  près du noir (trouvé par le test d'identité). Des points libres demanderont un type de paramètre « liste de
  points » (noté dans `IDEES.md`).
- **Incrustation** : distance dans le plan de chrominance (Cb, Cr BT.709, en sRGB), bord adouci par `softness`,
  reflet retiré en ôtant la part de chrominance dirigée vers la couleur du fond, luminance gardée.
- **Miroir** : symétrie (une moitié reflétée sur l'autre) ; retourner toute l'image se fait déjà par une échelle
  négative.
- **Critère du jalon** « un fondu du blanc au noir donne le gris attendu » : test dédié (0,5 linéaire, 188 en sRGB).
- **Retour arrière** : supprimer les quatre dossiers et leurs tests.

## 2026-11-14 : relecture et clôture du jalon 2 (2b.7)
- **Relecture** du diff depuis `jalon-1` (11 500 lignes) : recherche des panics possibles hors tests (les indices
  du cœur viennent tous de `locate_clip` ou de `position` juste avant : invariants tenus), puis lecture du rendu et
  du serveur avec les cas limites en tête. Trouvé et corrigé : une image plus grande que la limite de la carte
  faisait échouer toute l'image. La carte est maintenant ouverte avec ses vraies limites (`adapter.limits()`), le
  décodage est demandé à une taille qui tient, et un envoi impossible ne saute que le clip.
- **Écart avec la feuille de route** corrigé : quatre effets manquaient (voir l'entrée précédente).
- **Format 2 figé** : `crates/kino-core/tests/projets/v2-jalon2.kino` contient tout ce que le jalon a ajouté ; il
  doit s'ouvrir et se réécrire octet pour octet (`.gitattributes` impose LF, donc stable d'une machine à l'autre).
  Tout changement de format passe désormais par un format 3 et une migration.
- **Intégration continue** : le workflow installe lavapipe sous Linux et impose `KINO_RENDER_SOFTWARE=1` (les
  serveurs n'ont pas de carte). Toujours pas lancé : pas de dépôt distant.
- **Leçon** : un commit (`135dffa`) est parti alors que le passage en rendu logiciel échouait, parce que la commande
  enchaînait le commit sans s'arrêter sur l'échec. Corrigé au commit suivant (tolérance du test, pas un défaut du
  rendu) ; désormais, compter les échecs et ne committer qu'après avoir lu zéro.

## 2026-11-14 : jalon 3, architecture de l'application (plan)
- **Choix** : eframe/egui 0.37, dont le moteur egui-wgpu utilise wgpu 30 comme `kino-render` : l'application ouvre
  la carte une fois (`Gpu`) et la confie à eframe (`WgpuSetup::Existing`) ; les images rendues s'affichent par
  `register_native_texture`, sans copie en mémoire centrale. Tests d'instantané : egui_kittest 0.37. Dialogues :
  rfd 0.18. Journal : tracing. Détail des étapes : `docs/plans/jalon-3.md`.
- **Écarté** : deux cartes ouvertes (une pour egui, une pour le rendu) et copie des images par la mémoire centrale
  (plusieurs ms par image 1080p) ; une autre bibliothèque d'interface (la règle du projet impose egui).

## 2026-11-14 : `kino-session`, propriétaire unique du projet (3.1)
- **Choix** : nouvelle crate (ne dépend que de `kino-core`). Un fil possède l'`Editor` ; on lui envoie des
  `Request` (appliquer, annuler, rétablir, enregistrer, enregistrer sous) sans attendre, il répond par des `Event` :
  `Changed(Snapshot)` (projet en `Arc`, révision, annuler/rétablir possibles, modifié ou non, chemin), `Applied`
  (identifiants créés, avec l'étiquette de la demande), `Refused`, `Saved`, `SaveFailed`. Une fonction `notify`
  est appelée après chaque envoi (l'interface s'en sert pour se redessiner) ; les événements sont déjà dans le
  canal quand elle est appelée.
- **Récupération** : tant que des modifications ne sont pas enregistrées, le fil écrit `nom.kino.recovery` à côté
  du projet (ou un fichier choisi pour un projet sans nom) toutes les 30 s. Enregistrer ou fermer la session le
  retire ; s'il reste, c'est un plantage : `recovery_for` le signale, `Session::recover` le rouvre, marqué
  modifié, avec le chemin du vrai projet. Le fichier de récupération est à côté du projet pour que les chemins
  relatifs des médias restent justes.
- **Pourquoi une crate à part** : le serveur MCP devra passer par la même porte pour modifier la timeline ouverte
  en direct (principe 4) ; l'interface n'en est qu'un client.
- **Écarté** : un `Mutex<Editor>` partagé (l'interface pourrait bloquer derrière une tâche, et rien ne dirait aux
  autres que le projet a changé) ; copier le projet dans chaque événement sans `Arc`.
- **Retour arrière** : supprimer la crate ; rien d'autre n'en dépend encore.

## 2026-11-14 : `kino-app`, la fenêtre (3.2)
- **Choix** : binaire `kino` (crate `kino-app`, bibliothèque + `main.rs`). `Gpu` garde l'instance et la carte wgpu
  et les donne (`Gpu::handles`) à eframe par `WgpuSetup::Existing` : une seule carte ouverte, celle qui respecte
  `KINO_RENDER_SOFTWARE`. `kino-render` réexporte `wgpu` pour que les versions ne divergent pas.
  `KinoApp::show(ui)` dessine tout ; eframe et les tests l'appellent de la même façon.
- **Textes** : table `i18n::TEXTS` (clé, français, anglais). Un test vérifie que chaque clé employée par
  `self.t("…")` dans `src/` existe et que les deux langues sont remplies ; une clé inconnue s'affiche telle quelle.
  Langue : `KINO_LANG=en` ou le menu Affichage, en attendant le fichier de réglages (3.8/3.9).
- **Fermeture** : fermer un projet modifié affiche une question (enregistrer et quitter, quitter sans enregistrer,
  continuer) ; la fermeture voulue retire le fichier de récupération (comportement de `kino-session`).
- **Journal** : `tracing` vers `%LOCALAPPDATA%\Kino\logs\kino.log.AAAA-MM-JJ`, paniques comprises. Les messages
  de `wgpu_hal` sont écartés : le chargeur Vulkan y signale des couches absentes du registre au niveau ERROR à
  chaque démarrage, sans rapport avec Kino.
- **Instantané** : `tests/snapshots/fenetre.png` (1280×800), produit sur la Quadro ; le rendu logiciel (WARP) le
  reproduit dans la tolérance (seuil 1.0, 400 pixels). `UPDATE_SNAPSHOTS=1` le régénère.
- **Écarté** : laisser eframe ouvrir sa propre carte (deux appareils, copies d'images entre eux).
- **Retour arrière** : supprimer `crates/kino-app` et `Gpu::handles`.

## 2026-11-14 : visionneuse (3.3)
- **Choix** : un fil `kino-visionneuse` (`viewer::Viewer`) possède le cache d'images décodées (`MediaFrames`, 512 Mo)
  et rend à la demande : `Job` (instantané `Arc<Project>`, révision, séquence, instant, aperçu). Il vide le canal
  avant chaque rendu et ne garde que la dernière demande ; l'interface n'envoie rien si la demande est identique à
  la précédente (même révision, même instant, même aperçu). Après chaque image, il demande un nouvel affichage.
- **Affichage sans copie** : nouvelle passe `display.wgsl` dans `kino-render` (`Image::to_display` →
  `DisplayImage`) : image de travail posée sur du noir, opaque, encodée en sRGB dans une texture `Rgba8Unorm`, le
  format qu'egui attend de ses textures. eframe la reçoit par `register_native_texture`, puis
  `update_egui_texture_from_wgpu_texture` à chaque nouvelle image. Sans carte partagée (tests), le fil ramène
  aussi les pixels et l'interface les charge comme une texture egui ordinaire.
- **Icônes** : egui 0.37 ne livre plus de police d'emoji par défaut (⏮ ▶ provoquent une erreur) : les icônes
  de lecture sont dessinées (`icons.rs`), avec un nom accessible. egui_kittest vérifie que chaque widget a un nom.
- **Temps de rendu** : affiché au survol de l'image, pas en permanence (il change à chaque rendu et rendrait les
  images de référence instables).
- **Timecode** : `hh:mm:ss:ii`, à la cadence entière la plus proche pour 29,97 (sans saut d'images).
- **Vérifié dans la vraie fenêtre** (Quadro P1000, Vulkan) : projet de deux couleurs unies, l'image suit la tête
  de lecture.
- **Retour arrière** : retirer `viewer.rs`, `viewer_ui.rs`, `icons.rs` et la passe `display`.

## 2026-11-15 : bibliothèque (3.4)
- **Choix** : un fil `kino-bibliotheque` (`library::Library`) fait tout ce qui touche au disque : ffprobe à
  l'import, existence des fichiers, vignettes. Il rend des lots de commandes (`ImportMedia`, `RelinkMedia`) que
  l'application envoie à la session : un import, même de cent fichiers, est un seul pas d'annulation. Imports et
  reconnexions passent avant les vignettes.
- **Dialogues** : `rfd` 0.18 (MIT, dialogues natifs Windows, maintenu). Chaque dialogue tourne dans son propre fil
  et confie le choix au fil de la bibliothèque : la fenêtre continue de se dessiner pendant qu'il est ouvert. Un
  dialogue fermé sans choix envoie un import vide (le compteur « analyse en cours » retombe).
- **Glisser-déposer** : `RawInput::dropped_files` d'egui (eframe le remplit sous Windows). Un dossier déposé est
  parcouru avec ses sous-dossiers (extensions connues, 2 000 fichiers au plus, triés par nom).
- **Doublons et fichiers illisibles** : refusés un par un, affichés dans le panneau jusqu'à « Effacer » ; les autres
  fichiers du lot sont importés.
- **Vignettes** : 192×108 au plus, proportions gardées, image prise au dixième de la durée (la première est
  souvent un fondu au noir). Cache `%LOCALAPPDATA%\Kino\cache\vignettes\<clé>.vignette` : en-tête `KTH1`,
  dimensions, RGBA brut ; clé FNV-1a du chemin, de la taille et de la date du fichier (un fichier remplacé change
  de vignette). Écrit à côté puis renommé ; un fichier abîmé est ignoré et refait. Rien dans le projet.
- **Médias manquants** : chaque chemin nouveau du projet est vérifié une fois dans le fil. « Relier… » ouvre un
  dialogue sur le nom d'origine ; une fois le fichier choisi, les autres médias manquants dont un fichier du même
  nom est dans le nouveau dossier sont reliés dans le même lot (dossier de rushes déplacé : un seul clic). Un
  fichier d'un autre type (une photo pour une vidéo) est refusé.
- **Écarté** : `egui-file-dialog` (dialogue dessiné par egui, moins familier sous Windows) ; dialogue `rfd`
  bloquant dans le fil de l'interface (la fenêtre ne se redessine plus) ; PNG pour le cache (encodeur en plus,
  pour des fichiers de 80 Ko au plus).
- **Limite connue** : un fichier qui disparaît ou revient pendant que Kino est ouvert n'est pas revu (vérifié
  une fois par chemin) ; la visionneuse signale toujours l'image manquante.
- **Retour arrière** : retirer `library.rs`, `library_ui.rs` et `rfd`, rétablir la liste de noms dans `app.rs`.

## 2026-11-15 : timeline, affichage (3.5)
- **Choix** : la géométrie (`timeline.rs` : `TimeView`, graduations, ordre des pistes) est séparée du dessin
  (`timeline_ui.rs`) et testée sans fenêtre. Temps en ticks, seuls les pixels sont flottants. La timeline est
  dessinée au pinceau d'egui dans un seul rectangle (pas un widget par clip) : rapide avec des centaines de clips.
- **Souris** : molette = avancer ou reculer dans le temps (comme Premiere) ; Ctrl+molette = zoom autour de la
  souris ; Alt+molette = défiler les pistes. Clic ou glissé sur la règle = tête de lecture, calée sur une image.
  La vue suit la tête quand elle sort de l'écran (flèches, Fin, boutons de la visionneuse), en la plaçant au quart.
  Premier affichage d'une séquence non vide : toute la séquence dans la largeur.
- **Graduations** : timecode tous les 1, 2, 5, 10 images puis 1 s… 2 h, le premier pas laissant 100 px ; petites
  graduations au plus grand pas plus fin qui divise le grand et laisse 6 px.
- **Clips** : couleur par type (vidéo, son, image, séquence, générateurs), nom (fichier, séquence, texte du titre),
  vitesse, nombre d'effets, « lié » ; vignette au début (elle reste visible si le début sort de l'écran), couleur
  d'une couleur unie, repères de clip, infobulle détaillée. Transitions : rectangle barré d'une croix sur la coupe.
- **Formes d'onde** : calculées par le fil de la bibliothèque après les vignettes (son décodé en mono à 8 kHz,
  par morceaux de 60 s), une crête par centième de seconde (0 à 255), cache `<clé>.onde` à côté des vignettes
  (`KWF1`, longueur, valeurs). Dessinées colonne par colonne en suivant `Clip::source_time` (vitesse et sens
  compris). En rectangles pleins : des traits d'un point se rayaient à l'échelle 200 % de Windows.
- **Limite connue** : les pistes et les clips étant dessinés, ils n'existent pas pour l'accessibilité (lecteur
  d'écran, requêtes des tests) ; les tests passent par l'état du panneau et les images de référence.
- **Écarté** : un widget egui par clip (simple pour l'interaction, mais lent et lourd à défiler) ; la molette
  pour les pistes (DaVinci Resolve) : avancer dans le temps sert plus souvent.
- **Retour arrière** : retirer `timeline.rs`, `timeline_ui.rs`, `waveform.rs` et `Job::Waveform`.

## 2026-11-15 : timeline, montage (3.6)
- **Choix** : ce qu'un geste devient en commandes vit dans `timeline_edit.rs`, sans interface, testé en appliquant
  les lots à un vrai `Editor` ; le panneau ne fait que suivre la souris et dessiner l'aperçu. Un geste = un lot =
  un seul undo. Aucune commande nouvelle dans le cœur : `MoveClip`, `TrimClip`, `SplitClip`, `RemoveClip`,
  `RippleDelete`, `AddClip`, `AddTrack` et `SetTrackFlags` suffisent, et le cœur revérifie tout (un lot refusé
  ne change rien, son message va dans la barre d'état).
- **Sélection** : un clip choisi entraîne ses clips liés. Ctrl+clic ajoute ou retire, Maj+clic ajoute, glisser sur
  le fond trace un cadre, Ctrl+A choisit tout, Échap vide le choix (ou abandonne le geste en cours).
- **Déplacement** : calé sur les images, aimanté (8 px) sur 0, la tête de lecture, les bords des autres clips et
  les repères ; jamais avant 0. Les clips sont envoyés dans un ordre qui évite qu'ils se heurtent entre eux (vers la
  droite, le plus à droite d'abord). Changer de piste : seulement pour un clip et ses liés, vers une piste du même
  type non verrouillée. Un chevauchement est refusé par le cœur (pas d'écrasement : à venir, voir `IDEES.md`).
- **Rognage** : le bord saisi (6 px, moins pour un clip étroit) est borné par les voisins, une image de durée, et la
  source disponible (vitesse et sens compris) ; les clips liés suivent.
- **Couper** (Ctrl+B, comme DaVinci Resolve ; Ctrl+K reste à la palette de commandes) : les clips choisis sous la
  tête de lecture, ou tous ceux des pistes non verrouillées sans choix.
- **Supprimer en refermant le trou** (Maj+Suppr) : sur les pistes des clips supprimés, ou sur toutes les pistes non
  verrouillées si un clip qui glisse est lié à une autre piste (sinon l'image et le son se décaleraient). S'il y a
  conflit malgré tout, le cœur refuse.
- **Dépôt depuis la bibliothèque** : glisser-déposer d'egui (`dnd_drag_source`, charge `MediaDrag`). Une vidéo avec
  du son emporte son son, lié, sur la première piste audio non verrouillée ; un son ne va que sur une piste audio,
  une image ou une vidéo que sur une piste vidéo. Sans piste, la timeline dit d'en ajouter (« + Vidéo », « + Audio »).
- **Test** : l'aide `drop_at` de kittest retire le curseur dans la même image que le lâcher ; les tests lâchent
  le bouton sans le retirer. Pendant un glisser-déposer, egui ne tient pas la timeline pour « survolée » : la
  position vient de `pointer.latest_pos()`.
- **Écarté** : un mode « écraser » par défaut (Premiere) : refuser est plus sûr tant qu'on ne voit pas ce qui serait
  écrasé ; des commandes de cœur « déplacer plusieurs clips » (le lot ordonné suffit).
- **Retour arrière** : retirer `timeline_edit.rs` et les gestes de `timeline_ui.rs` (affichage seul, comme en 3.5).

## 2026-11-15 : inspecteur (jalon 3, 3.7)
- **Un réglage = une commande, envoyée à la fin du geste** : pendant qu'on glisse un curseur ou qu'on tape dans un
  champ, la valeur reste dans l'inspecteur (`pending`) ; elle part quand le bouton de la souris est relâché et que
  le clavier a quitté le champ. Un seul undo par geste, et pas de flot de commandes vers la session. La valeur
  envoyée reste affichée jusqu'à l'instantané suivant (au plus 1 s) pour que le contrôle ne saute pas en arrière.
  Prix : la visionneuse ne suit pas le curseur pendant le glisser (aperçu en direct noté dans `IDEES.md`).
- **Contrôles tirés des déclarations** : `PropSpec` dit maintenant ses bornes (`range`), ses choix (`choices`) et
  s'il s'anime (`animatable`) ; les effets viennent de leur manifeste (`min`/`max`, `options`, type). Nombre borné
  sur un écart raisonnable : curseur + champ ; sinon champ seul ; point : deux champs ; couleur : sélecteur sRGB 8
  bits (une valeur au-delà de 1, permise par le cœur, est ramenée à 1 si on la modifie à la main) ; booléen : case ;
  choix : liste. Aucune commande nouvelle dans le cœur.
- **Images clés** : posées à la tête de lecture, calée sur l'image, à l'intérieur du clip. Un réglage animé modifié
  pose (ou remplace) la clé à cet instant en gardant son interpolation ; un réglage fixe reste fixe. Le losange
  pose ou retire la clé ; les flèches amènent la tête de lecture sur la clé précédente ou suivante.
- **Transition** : réglée sur le clip de gauche. Pas de commande « modifier une transition » : changer le type, la
  durée ou le placement = retirer + ajouter dans le même lot (un undo). Durée par défaut : une seconde.
- **Sélection** : l'inspecteur montre le clip choisi et ses clips liés (image puis son) ; plusieurs clips non liés :
  un message, pas d'édition groupée pour l'instant.
- **Registre d'effets partagé** : `KinoApp` charge le registre une fois et le passe (`Arc`) à la visionneuse et à
  l'inspecteur.
- **Accessibilité** : chaque contrôle est relié au nom de sa ligne (`labelled_by`) ; le contrôle de kittest l'exige
  et les lecteurs d'écran en profitent. Boutons « Ajouter un effet… » et « Ajouter une transition… » en menus
  (un bouton nommé) plutôt qu'en listes déroulantes.
- **Écarté** : envoyer une commande à chaque image du glisser puis les fusionner dans l'historique (demande une
  fusion d'undo dans le cœur) ; un éditeur de courbes d'animation (plus tard, avec la timeline des clés).
- **Retour arrière** : retirer `inspector.rs` et remettre l'ancien panneau « Rien de sélectionné. » dans `app.rs`.

## 2026-11-15 : palette de commandes et raccourcis (jalon 3, 3.8)
- **Une liste d'actions** (`actions.rs`, sans interface) : identifiant stable (celui du fichier de réglages), nom
  traduit, raccourcis par défaut, « global » ou non. Le clavier, les menus, la palette et la fenêtre des raccourcis
  passent tous par `KinoApp::run(Action)`. Les raccourcis écrits en dur dans la timeline et la visionneuse sont
  retirés ; les bulles d'aide et les menus affichent le raccourci en vigueur (plus dans les textes traduits).
- **Correspondance** : egui accepte un Maj ou un Alt en trop ; la table essaie donc les raccourcis les plus précis
  d'abord (Ctrl+Maj+Z avant Ctrl+Z, Maj+Suppr avant Suppr). Un raccourci n'appartient qu'à une action : en changer
  le retire à l'ancienne, avec un message ; dans un fichier, le premier venu le garde.
- **Champ de texte qui a la main** : seules les actions globales (Ctrl+K, Ctrl+S) répondent. Changement : Ctrl+Z
  dans un champ annule la saisie du champ, plus la dernière commande du projet (avant 3.8, il partait au projet).
- **Palette ou question ouverte** : la table ne consomme que Ctrl+K, pour qu'Échap et les flèches restent à la palette.
- **Recherche** : tous les mots tapés doivent figurer dans le nom, sans tenir compte des accents ni de la casse ;
  le nom dans l'autre langue compte aussi (« split » trouve « Couper »). Ordre : nom qui commence par la recherche,
  puis mots qui commencent par les mots tapés, puis le reste, puis l'ordre de la liste. Une action sans objet
  (rien à rétablir, rien de choisi) est grisée et ne se lance pas.
- **Réglages** : `%APPDATA%\Kino\settings.json` (pas le cache : on veut les garder) ; seuls les raccourcis qui
  diffèrent des valeurs par défaut y sont écrits, au format « Ctrl+Shift+Z ». Champs inconnus gardés (pour 3.9).
  Écriture dans un fichier voisin puis renommage. Fichier illisible : copié en `settings.json.illisible`, valeurs
  par défaut, message dans la barre d'état ; un raccourci illisible ou une action inconnue : écartés avec un message.
- **Affichage** : « Ctrl+Maj+Z », « Suppr », « Gauche » en français. Pas de flèches dessinées : la police de
  l'interface (Ubuntu-Light et les icônes d'egui) n'a ni « ← » ni « ⏴ », et egui panique sur un glyphe absent.
- **Nouveaux raccourcis** : Ctrl+K (palette), Ctrl+I (importer), Ctrl++ / Ctrl+= et Ctrl+- (zoom), Maj+Z (ajuster).
- **Écarté** : une crate de recherche floue (`nucleo`, `fuzzy-matcher`) : trente actions, la recherche par mots suffit ;
  un éditeur de raccourcis dans la palette (moins lisible qu'une fenêtre qui montre tout).
- **Retour arrière** : retirer `actions.rs`, `palette.rs`, `shortcuts_ui.rs`, `settings.rs` et remettre les
  fonctions `keys` de la timeline et `shortcuts` de la visionneuse et de `app.rs` (commit 23092f7).

## 2026-11-15 : menu Fichier et récupération (jalon 3, 3.9)
- **Une « suite » pour tout ce qui ferme le projet** (`Next` : quitter, nouveau, dialogue d'ouverture, ouvrir un
  fichier). Projet modifié : une question d'abord (« Enregistrer / Ne pas enregistrer / Annuler ») ; « Enregistrer »
  garde la suite jusqu'à l'événement `Saved`, et l'abandonne si l'enregistrement échoue ou si le dialogue est fermé.
  La suite a lieu après la lecture de tous les événements de la session : sinon l'instantané qui suit `Saved`
  (ancien projet) écrasait celui du nouveau, bogue trouvé par le test.
- **Changer de projet = changer de session** : l'ancienne se ferme (fil arrêté), la nouvelle part de zéro ; timeline,
  inspecteur et tête de lecture aussi. La bibliothèque garde son cache (indexé par chemin de fichier).
- **Visionneuse** : une demande se compare maintenant par l'instantané lui-même (`Arc::ptr_eq`) et plus seulement
  par la révision, qui repart de zéro dans un autre projet (l'image de l'ancien projet restait affichée). Prix : une
  image refaite après chaque enregistrement (nouvel `Arc`, même contenu).
- **Récupération (kino-session)** : une session ne retire que la copie qu'elle a écrite ou reprise. Avant, fermer
  une session sans titre effaçait la copie laissée par un plantage, avant même qu'on la propose. Nouveau :
  `Session::recover_untitled`. Ouvrir un projet dont la copie est plus récente le propose (« Reprendre la copie »,
  « Ouvrir le fichier enregistré » qui supprime la copie, « Annuler ») ; au lancement sans projet, la copie d'un
  projet sans titre est proposée, et Échap ne suffit pas (une modification l'écraserait).
- **Enregistrer** sans fichier ouvre « Enregistrer sous » (plus de message « pas encore de fichier ») ; « .kino »
  ajouté s'il manque. Dialogues `rfd` dans leur fil, réponse par canal, fenêtre réveillée par `notify`.
- **Récents** : dix, dans `settings.json` (`recent`), chemins absolus, sans doublon (casse ignorée sous Windows),
  ajoutés à l'ouverture et à l'enregistrement ; un fichier introuvable est retiré avec un message.
- **Lancement** : `kino projet.kino` crée d'abord un projet vide puis ouvre le fichier comme le menu : une erreur va
  dans la barre d'état au lieu d'arrêter Kino, et la copie de récupération est proposée.
- **Écarté** : fermer un projet sans en ouvrir un autre (pas d'écran vide : « Nouveau » en tient lieu) ; plusieurs
  projets ouverts à la fois (un seul propriétaire de l'`Editor`, principe 4).
- **Retour arrière** : retirer `app/files.rs`, remettre `quit_dialog` (commit 3e91de8) ; dans `kino-session`,
  retirer `owns_recovery` rend l'ancien comportement.

## 2026-11-15 : fin du jalon 3 (3.10)
- **Mesures** : programme `crates/kino-app/examples/mesures.rs` (compilé par `cargo test`, lancé en `--release`),
  résultats dans `docs/MESURES.md`. Mémoire comptée par un allocateur global de l'exemple seulement (aucun `unsafe`
  dans les crates). Temps GPU arrêtés par `Gpu::finish` (rendue publique), sinon on ne mesure que l'envoi.
- **Undo** : 259 Ko par étape pour 500 clips, 51 Mo pour l'historique plein : la copie entière reste (principe 10 :
  le partage de structure n'est dû qu'au-delà de quelques Mo par étape).
- **Textes** : toute l'interface existe en anglais, et un test refuse un texte anglais resté en français (accents,
  guillemets). Les messages techniques (refus du cœur, erreurs de fichiers et de réglages) restent en français :
  noté dans `IDEES.md`.
- **Relecture du jalon** (49 fichiers, 9 000 lignes) : accès par index de piste vérifiés (mise en page refaite
  sur l'instantané courant avant chaque clic) ; aucun `unwrap` sur une donnée extérieure ; la liste des actions
  possibles n'est plus recalculée à chaque image quand la palette est fermée. Deux bogues trouvés et corrigés en
  3.9 (copie de récupération effacée, instantané de l'ancien projet), un test fragile en 3.9 (image prise avant
  la visionneuse).

## 2026-11-15 : décodeurs en flux (4.1)
- **`VideoStream` / `AudioStream`** : un ffmpeg lancé une fois, lu au fil de l'eau ; mêmes arguments que
  `frame_at` et `audio` (fonctions `decode_args` partagées), donc mêmes pixels et mêmes échantillons, vérifié par
  les tests. Aller en arrière ou à plus d'une seconde devant = relancer le processus (en deçà d'une seconde, décoder les images intermédiaires
  coûte moins qu'une relance). La dernière image est gardée : redemandée (pause), elle
  revient sans relancer. Le processus est tué au `Drop` ; ses erreurs sont lues par un petit fil pour qu'il ne
  bloque jamais sur un tuyau plein. Alternative écartée : lier libav (FFI, `unsafe`, licence et compilation).
- **Bogue trouvé** : à cadence constante (le défaut), ffmpeg doublait la première image après un saut (départ
  visé une demi-image avant). Invisible pour `frame_at`, qui ne lit qu'une image, mais un flux aurait été décalé
  d'une image. Correction : `-fps_mode passthrough` dans les arguments communs. Conséquence : pour un fichier à
  cadence variable, le flux compte les images telles que décodées ; les proxys (4.6) seront à cadence constante.
  Retour arrière : retirer l'option et sauter la première image après chaque relance.

## 2026-11-15 : mixage (4.2)
- **Où** : `kino-render::mix_sequence`, sans carte graphique ni périphérique, pour que lecture et export
  entendent la même chose. Sortie stéréo entrelacée ; l'échantillon n est à l'instant n / fréquence, exact à
  48 et 44,1 kHz (705 600 000 ticks se divisent par les deux).
- **Position dans la source** : calcul exact en entiers (i128, vitesse en millionièmes), interpolation linéaire
  entre deux échantillons. À vitesse 1 et aligné, la copie est exacte (vérifié sur un vrai WAV, échantillon par
  échantillon). À l'envers, la lecture part de l'échantillon qui précède la fin de la plage, comme l'image.
  Interpolation linéaire plutôt qu'un filtre de rééchantillonnage : simple et sans retard ; au ralenti, les
  aigus sont un peu adoucis. À revoir si Elix l'entend (idée notée).
- **Panoramique** : loi de balance (gauche = min(1, 1−p), droite = min(1, 1+p)) : rien ne change au centre, et
  un son mono (déjà copié sur les deux canaux) se place sans perdre de niveau. Alternative : loi à puissance
  constante, qui baisse le centre de 3 dB.
- **Transitions sur une piste audio** : fondu enchaîné à puissance constante (cos et sin), quel que soit le
  type de transition ; les poignées sont lues comme pour l'image.
- **Lecture des fichiers** : `MediaSounds` garde le son par morceaux de 2 s dans un budget mémoire, avec un
  `AudioStream` ouvert par fichier tant que les morceaux se suivent. L'avant, l'envers et les sauts passent par
  les mêmes morceaux ; à l'envers, chaque morceau relance ffmpeg (une fois toutes les 2 s).
- **Pas de limiteur** : des sons qui s'additionnent peuvent dépasser 1 ; les vumètres (4.5) le montreront.
- **Pas de commande ni d'outil MCP** : le mixage ne modifie pas le projet. L'outil d'export (4.3) s'en sert.

## 2026-11-15 : export (4.3)
- **Crate `kino-export`** : préréglages, choix de l'encodeur, export bloquant (à lancer dans un fil), progression
  par rappel, annulation par un `AtomicBool`. Ordre : son mixé dans `nom.partiel-son.wav` à côté du fichier, puis
  images composées et envoyées en RGBA à ffmpeg par son entrée standard, ce WAV en seconde entrée. Même début,
  même durée : la synchronisation tient par construction. Mesuré : 1 800 images, 60 s, bip à 0,04 ms de l'image
  blanche après encodage H.264 + AAC et relecture.
- **Fichiers** : écrits sous `nom.partiel.ext`, renommés à la fin. Annulé ou raté : processus tué, fichiers
  provisoires retirés, un fichier existant du même nom intact (testé). Le WAV va à côté du fichier plutôt que
  dans le dossier temporaire : même disque, et visible si Kino plante en plein export.
- **Encodeurs** : essayés (trois images encodées vers `null`, 20 s au plus), réponse gardée pour la durée du
  programme. Ordre : NVENC, Quick Sync, AMF, puis libx264/libx265. Ici, seul le logiciel marche (pilote NVIDIA
  581.80, voir `A_VERIFIER.md`). Qualité : CRF 18 en H.264, 22 en H.265, équivalents en matériel ; ProRes 422 HQ.
- **Couleurs** : image opaque sur noir (`to_display`, mélange en lumière linéaire), sRGB 8 bits, convertie en
  YUV BT.709 gamme TV par `scale=out_color_matrix=bt709:out_range=tv`, et le fichier étiqueté BT.709. Taille du
  préréglage atteinte sans déformation (bandes noires si les formes diffèrent), côtés rendus pairs.
- **`StreamFrames`** (prévue en 4.4, avancée ici : sans elle, l'export lançait ffmpeg à chaque image) : jusqu'à
  quatre `VideoStream` par média et par taille, on prend celui qui est juste derrière l'instant demandé.
- **Bogue de `kino-media` trouvé par le test de l'audio seul** : `-ss` avant `-i` tombait 16 ms trop loin dans un
  MKV en PCM (horodatages à la milliseconde, paquets de 21,33 ms). Correction : saut grossier une seconde avant,
  puis saut fin en décodant (`-ss` après `-i`). Touche `audio()` et `AudioStream`. Test ajouté (`beep.mkv`).
- **Outil MCP `export` bloquant** : le serveur attend la fin (progression sur stderr). Suffisant pour un agent ;
  un export en tâche de fond avec suivi viendra avec l'interface (4.7) si le besoin se montre.
- **Durée du test du critère** : environ 80 s en debug (encodage x264 1080p de 1 800 images). Gardé : c'est le
  critère du jalon, il doit tourner à chaque barrière.

## 2026-11-15 : lecture des images (4.4)
- **Fil `kino-lecture`** (`kino-app/src/playback.rs`), séparé de celui de la visionneuse : il compose les images
  à la suite avec `StreamFrames` et les pousse dans un canal borné à six images (`AHEAD`), ce qui borne l'avance
  et la mémoire sur la carte. La visionneuse fixe garde son fil et `MediaFrames` (accès au hasard).
- **Rester à l'heure** : avant chaque image, le fil saute à l'image de l'horloge s'il est derrière (« jamais
  rendues ») ; l'interface prend la plus récente image dont l'instant est passé et jette les plus anciennes
  (« en retard »). Les deux sont comptées et affichées avec les images par seconde (sur la dernière seconde).
- **Horloge** : un trait `Clock`. `WallClock` (montre du système) en attendant le son ; `ManualClock` pour les
  tests ; la visionneuse prend une fabrique (`set_clock`), que le moteur audio remplacera en 4.5.
- **Reprise** : si la tête de lecture bouge d'ailleurs (clic sur la règle, image suivante, inspecteur) ou si le
  projet change pendant la lecture, la lecture repart de là avec le nouvel instantané. Simple et toujours juste ;
  le coût (relancer les décodeurs) n'arrive qu'à ces moments-là.
- **Fin** : arrêt sur la dernière image ; Espace au bout repart du début.
- **Bouton Lecture en orange** : le triangle seul se confondait avec « image suivante ».
- Mesuré dans les tests : une prise 160×90 lue en 6,9 ms par image en debug, décodeur ouvert. La mesure en
  1080p est pour 4.8.

## 2026-11-15 : moteur audio (4.5)
- **Crates** : `cpal` 0.18.2 (Apache-2.0) pour la sortie, `rtrb` 0.4.1 (MIT/Apache-2.0) pour le tampon circulaire.
  Licences vérifiées par `cargo info`. Le téléchargement des dépendances des autres plateformes a échoué (réseau),
  sans effet sous Windows ; à revoir avant la première compilation Linux.
- **Trois fils** : mixage (`mix_sequence` par blocs de 1 024 instants vers un tampon de 200 ms), rappel audio du
  système (vide le tampon, `try_lock` seulement, aucune allocation, silence compté si vide), sortie (garde le
  `cpal::Stream`, qui ne peut pas changer de fil). Le tampon est rempli avant le départ : pas de silence initial.
- **Horloge du son** : départ + instants réellement joués (moins la latence annoncée par la carte) × vitesse. Si le
  mixage est en retard, l'horloge s'arrête avec le son et l'image attend : on préfère une image figée à un son
  haché. Mesuré sur la machine d'Elix (Conexant ISST, 48 kHz) : 0,478 s d'horloge pour 0,500 s de montre, soit
  22 ms de latence de la carte, aucun silence (`examples/sortie_son.rs`, sans bruit).
- **Changer d'endroit** : `play` coupe l'ancien son tout de suite (depuis l'interface : `playing` faux, tampon
  retiré, compteur à zéro), puis le fil de mixage installe un tampon neuf. Rien de l'ancien son ne ressort (testé).
- **`Transport`** (trait) remplace la fabrique d'horloge de 4.4 : `play`, `stop`, `levels`, `underruns`. Moteur audio,
  montre du système (pas de carte son : la lecture reste muette, avec un message), faux transport des tests.
- **J/K/L** : L lit en avant, chaque appui double la vitesse (×2, ×4, ×8) ; J pareil en arrière ; changer de sens
  repart à ×1 ; K arrête. Le son à ×k : k fois plus de son mixé, un instant sur k gardé (aigu, comme les autres
  logiciels ; pas de correction de hauteur). À l'envers : les blocs mixés sont relus à rebours. Le fil d'images
  connaît seulement le sens ; la vitesse est dans l'horloge, et il saute les images qu'il n'a pas le temps de faire.
- **Cartes non stéréo** : une voie reçoit la moyenne des deux ; au-delà de deux, les autres canaux sont muets.
- **Vumètres** : crêtes du rappel audio (maximum atomique), retombée d'environ 20 dB par seconde, de -60 à 0 dB,
  jaunes au-delà de -6 dB, rouges à pleine échelle (ce qui sera écrêté à l'export).
- La carte son n'est ouverte que par `kino.exe` (`with_audio`) : les tests n'en ont jamais besoin.

## 2026-11-15 : proxys (4.6)
- **Format** : H.264 (`libx264`, `veryfast`, CRF 23), 4:2:0 BT.709 « TV » étiqueté, sans son, `.mp4` avec
  `+faststart`. Le plus grand côté fait 960 pixels (et non la largeur : une vidéo verticale 1080×1920 serait sinon
  à peine réduite) ; seules les vidéos plus grandes en ont un. Image clé toutes les 12 images, sans images B ni
  coupure de scène (`-sc_threshold 0`) : un saut décode au plus 11 images. Toujours `libx264`, même quand un
  encodeur matériel existe : rapide, partout pareil, et la qualité d'un proxy importe peu.
- **Mêmes images aux mêmes instants** : `-fps_mode passthrough` (ni doublée ni sautée). Testé image par image sur
  une vidéo dont chaque image a sa couleur, avec la rotation et la couleur d'une vidéo HD sans étiquette.
- **Nom** : même clé que les vignettes (chemin, taille, date du fichier) : une vidéo modifiée a un nouveau proxy ;
  écrit en `.partiel.mp4` puis renommé, donc un proxy présent est complet et repris au démarrage sans vérification.
  Les anciens proxys ne sont pas effacés (à faire avec un nettoyage du cache, voir `IDEES.md`).
- **Utilisation** : `Job.proxies` (les proxys prêts, un `Arc` qui change quand un proxy s'ajoute : la visionneuse
  refait alors l'image). `ProxyFrames` remplace le chemin du média et rien d'autre : la géométrie vient toujours des
  dimensions de l'original, le rendu garde la taille de la séquence. Proxy illisible : retour à l'original. L'export
  ne reçoit pas de proxys : il ne peut pas s'en servir par erreur.
- **Option** : coupée par défaut, dans Affichage, gardée dans `settings.json` (`"proxies": true`). La couper arrête la
  fabrication en cours (ffmpeg tué au quart de seconde suivant, partiel effacé).
- Un seul fil de fabrication : deux encodages en parallèle ralentiraient la lecture sans finir plus tôt.

## 2026-11-15 : export dans l'interface (4.7)
- **Fenêtre non bloquante** : l'export tourne dans le fil `kino-export` sur l'instantané du projet pris au départ ;
  on peut continuer à monter (les changements ne sont pas dans l'export en cours). Fermer la fenêtre ne l'arrête
  pas (la barre d'état montre « Export 42 % ») ; fermer Kino l'annule, sans rien laisser.
- **Un seul export à la fois** : deux encodages ensemble se partageraient la carte et le processeur sans finir plus
  tôt. File d'attente d'exports : dans `IDEES.md` si le besoin vient.
- **Progression** : son 10 %, images 85 %, fin du fichier 5 % (l'audio seul : tout dans le son). Redessin dix fois par
  seconde au plus.
- **Encodeurs** : la liste n'affiche que ceux qui marchent (essai de `usable_encoders` dans un fil, la première fois
  qu'on ouvre la liste d'un codec) ; « Automatique » laisse `kino_export` prendre le premier qui marche.
- **Fichier** : proposé à côté du projet avec son nom (sinon dans « Vidéos »), extension qui suit le préréglage, sans
  extension pour une suite d'images (un dossier) ; un fichier existant est signalé et remplacé.
- **À la fin** : un bouton « Montrer dans l'Explorateur » (`explorer /select,`) plutôt qu'une ouverture automatique :
  on ne veut pas qu'une fenêtre surgisse quand on a déjà repris le montage, ni dans les tests.
- Raccourci Ctrl+M (celui de Premiere et de DaVinci pour exporter), actif même dans un champ de texte.

## 2026-11-15 : pré-roulage de la lecture (4.8)
- **Constat** (mesure de 4.8) : le son et la montre partaient à l'appui sur Espace, la première image arrivait 0,5 à
  0,7 s plus tard ; le fil d'images sautait alors 12 à 28 images pour rattraper l'heure : un début figé, son déjà
  parti.
- **Choix** : comme les logiciels de montage, la lecture démarre avec une horloge arrêtée (`Preroll`), rend sa
  première image, et c'est seulement quand la visionneuse la reçoit qu'elle lance le son (`Transport::play`) et
  branche la vraie horloge. Au plus 2 s d'attente (ou une image impossible) : le son part quand même.
- **Conséquence** : changer d'endroit pendant la lecture coupe l'ancien son tout de suite (`stop`), puis le nouveau
  part avec sa première image ; avant, il remplaçait l'ancien sans trou mais avec les images en retard. Résultat
  mesuré : 100 % des images en 1080p (voir `MESURES.md`).
- **Retour arrière** : dans `ViewerPanel::start_playing`, passer `self.transport.play(...)` à `Playback::start` au
  lieu du `Preroll`.

## 2026-11-15 : le serveur MCP en bibliothèque (5.1)
- **`kino-agent`** reçoit tout le protocole de `kino-mcp` (outils, vérification des effets, analyse ffprobe des
  imports, rendu, export, skills). Il parle à un trait `Backend` (projet, `apply` avec un auteur, annuler,
  rétablir, effets, dossiers de skills, carte graphique, phrase de description) : `FileBackend` pour le mode
  autonome, l'application aura le sien. Pourquoi une crate : `kino-app` doit héberger le même serveur sans
  dépendre d'un binaire ; et le code du protocole n'était testé par rien (aucun test avant 5.1).
- **Auteur** : le `clientInfo.name` de l'initialisation MCP (« claude-code »…), « agent » sinon. Passé à chaque
  `apply` ; le mode fichier l'ignore jusqu'à 5.2.
- **Skills** : plusieurs dossiers possibles, le premier gagne à nom égal (prépare le dossier global de 5.8).
- `git mv` de `tools.rs` et `effects.rs` : leur historique suit. `CLAUDE.md` pointe le nouveau chemin des outils.

## 2026-11-15 : historique avec auteurs (5.2)
- **Dans `Editor`** : chaque état de la pile d'annulation emporte son `Step` (auteur, noms des commandes du lot).
  `apply_batch` = `apply_batch_as(…, USER)` : rien ne change pour les appelants existants. Pas d'écriture dans le
  fichier du projet : l'historique vit le temps de la session, comme avant.
- **`Command::name`** : un `match` complet écrit une fois (le compilateur exige une ligne pour chaque nouvelle
  commande) ; un test vérifie qu'il donne le `type` JSON. Le cœur ne traduit rien : l'application affiche
  « Ajouter un clip » à partir de `cmd.add_clip` dans `i18n`, le nom brut si la traduction manque.
- **`go_to(n)`** (un clic dans la fenêtre) annule ou rétablit d'un coup et ne produit qu'un instantané. Au plafond
  de 200 étapes, rétablir fait tomber la plus ancienne : `go_to` refuse d'aller au-delà plutôt que de boucler.
- **Auteur** : `user` pour Elix (affiché « Vous »), le `clientInfo.name` du client MCP pour un agent, en bleu.
  `undo` d'un agent annule la dernière étape quel qu'en soit l'auteur ; sa description lui dit de vérifier
  `get_history` avant.
- **Fenêtre plutôt que panneau** : l'historique se consulte de temps en temps ; une fenêtre (Ctrl+H) ne prend pas
  de place à l'écran le reste du temps.

## 2026-11-16 : le serveur local dans l'application (5.3)
- **Une poignée sur la session** (`Session::handle`) : le canal des requêtes plus le dernier instantané, partagé
  sous un verrou que le fil du projet met à jour. Un agent lit le projet sans attendre l'interface, et ses
  modifications (`Request::Call`) attendent leur réponse sur un canal à elles. L'instantané part avant la
  réponse : l'agent qui relit aussitôt voit son changement. L'interface reçoit les mêmes `Changed` que pour ses
  gestes : rien de spécial à afficher. Comme des poignées gardent le canal ouvert, la fermeture d'une session
  envoie `Request::Close` au lieu de compter sur la fin du canal.
- **TCP sur `127.0.0.1`, port choisi par le système, jeton de 32 octets (`getrandom`)**, écrits dans
  `agent.json` du dossier local de l'utilisateur (écrit à côté puis renommé ; retiré à la fermeture s'il est
  encore le nôtre). Alternative : un tube nommé Windows, plus fermé mais propre à Windows et sans
  bibliothèque standard ; le jeton suffit à écarter les autres programmes de la machine qui ne lisent pas les
  fichiers de l'utilisateur. Comparaison du jeton en temps constant ; 10 s pour l'envoyer.
- **Un fil par client**, chacun avec son `Server` (son auteur). Arrêt : sous Windows, `shutdown` d'une copie du
  socket ne réveille pas une lecture bloquée ; chaque client lit donc par attentes de 200 ms et regarde le
  drapeau d'arrêt entre deux. Garder une copie du socket empêchait aussi le client refusé de voir la fermeture.
- **Changement de projet** : `KinoApp::replace` donne au serveur la poignée de la nouvelle session ; les clients
  connectés continuent sur le nouveau projet.
- **Retour arrière** : retirer `.with_agent_server(...)` dans `main.rs` ; le reste est inerte sans lui.

## 2026-11-16 : `kino-mcp` relais (5.4)
- **Le rendez-vous dans `kino-agent`** (`local` : `Info`, `Hello`, `connect`, `same_file`) : l'application et
  `kino-mcp` partagent le même format sans que `kino-mcp` dépende de `kino-app`.
- **Choix du mode** : sans `--project`, ou si le projet demandé est celui ouvert dans l'application (même fichier,
  casse ignorée sous Windows), relais ; sinon travail seul sur le fichier. Le plan prévoyait de vérifier que le
  processus de `agent.json` vit : la connexion au port suffit (une application plantée ne répond plus ; un autre
  programme sur le même port ne connaît pas le jeton), sans appel propre à Windows. Si l'application a un projet
  sans titre et qu'un fichier est demandé, travail seul : deux projets différents.
- **Relais bête** : lignes recopiées dans les deux sens, aucun décodage ; le protocole reste entièrement dans
  l'application. Fin de stdin → fermeture en écriture du socket → l'application ferme → `kino-mcp` sort ; fermeture
  de l'application → `kino-mcp` sort (`exit`, le fil de stdin restant bloqué en lecture).
- **Test de bout en bout dans `kino-mcp`** (dépendance de test vers `kino-app`) : c'est la seule crate où
  `CARGO_BIN_EXE_kino-mcp` existe.
- **Retour arrière** : `--standalone` dans la configuration de l'agent ; ou retirer la branche `if !standalone`.

## 2026-11-16 : les outils pour voir (5.5)
- **Pas de `Command` pour la tête de lecture et la sélection** : elles ne changent pas le projet (rien à annuler,
  rien dans le fichier), comme les clics de l'interface. La règle 1 ne vise que les modifications du `Project` ;
  elles passent donc par le `Backend` (quatre méthodes, « seulement dans l'application » par défaut). Le serveur
  vérifie avant de passer : instant aligné sur l'image la plus proche et ramené dans la séquence principale,
  clips qui existent dans la séquence principale (celle que montre l'interface).
- **Échange avec l'interface** : l'interface publie à chaque image (tête de lecture, lecture en cours,
  sélection) ; un agent dépose sa demande, réveille l'interface, qui l'applique au début de l'image suivante comme
  un geste. Une demande en attente compte déjà comme faite : l'agent qui relit aussitôt voit ce qu'il a demandé.
  Alternative écartée : passer par le fil de la session, qui ne connaît pas l'interface.
- **Planche-contact** : composée sur le processeur à partir des images rendues (filets de 4 pixels sombres),
  sans texte dessus ; les instants sont rendus dans l'ordre de lecture (`times`). Chaque image est prise au
  milieu de sa part de la plage, alignée sur la grille : ni la toute première ni la dernière image, souvent
  noires. Bornes : 1 à 48 images, 1 à 12 colonnes, 1 à 960 pixels de large.
- **`timeline_summary` en texte** plutôt qu'en JSON : c'est fait pour être lu d'un coup par l'agent ;
  `get_project` reste là pour les détails. Secondes à deux décimales, avec point.
- Au passage : trois descriptions d'outils (`get_history`, `list_export_presets`, `export`) contenaient de longues
  suites d'espaces, et `add_track` et les instructions un `\n` au milieu d'une phrase ; corrigé.
- **Retour arrière** : retirer les branches des six outils dans `Server::call` et leurs descriptions.

## 2026-11-16 : une seule carte graphique par processus en mode fichier
- Deux `Gpu` WARP qui rendent en même temps dans un processus plantent parfois (3 fois sur 40, deux tests de rendu
  en parallèle ; 0 sur 80 sinon). `FileBackend` ouvrait sa propre carte ; il prend maintenant celle du processus
  (ouverte au premier rendu, gardée ensuite), comme l'application qui partage déjà la sienne. Résultat : 0 sur 40.
  Préféré à un verrou dans les tests, qui cachait le problème au lieu de l'enlever.
- **Retour arrière** : `FileBackend::gpu` ouvre de nouveau `Gpu::new()` à chaque serveur.

## 2026-11-16 : le terminal intégré (5.6)
- **`portable-pty` 0.9 (ConPTY) + `vt100` 0.18**, comme prévu au plan ; toutes les dépendances indirectes sont sous
  MIT, Apache-2.0 ou BSD. Un fil lit la sortie et la passe à `vt100` (5 000 lignes d'historique) ; un autre attend la
  fin du programme (sous Windows, la sortie ne se ferme pas toujours à sa fin). Le terminal répond lui-même à la
  demande de position du curseur (`ESC[6n`), que ConPTY et beaucoup de programmes envoient au démarrage.
- **Dessin** : une `LayoutJob` par ligne en police à chasse fixe, fonds par cellule, palette proche du terminal de
  Windows, 256 couleurs et RVB, curseur plein quand le panneau a la main.
- **Clavier** : quand le terminal a la main, ses événements sont retirés de l'image avant le reste de l'interface :
  aucun raccourci de Kino ne part, sauf Ctrl+T (action globale, réservée) pour revenir à la timeline. egui change
  Ctrl+C et Ctrl+X en copier / couper : ils redeviennent 0x03 et 0x18. Ctrl+lettre est reconnu avec `ctrl` ou
  `command` (hors macOS). Changer d'onglet donne ou retire la main au terminal.
- **Onglets Timeline / Terminal** à la place du titre de la timeline (pas de ligne en plus). Le terminal demande au
  moins 220 px : sans cela, le panneau du bas restait à sa hauteur minimale et le programme démarrait sur 2 lignes.
- **Programme lancé** dans le dossier du projet (sinon le dossier personnel), avec `KINO_AGENT` (chemin d'`agent.json`)
  et `TERM=xterm-256color`. Liste modifiable dans `settings.json` (`terminal_programs`), vide = PowerShell, Claude
  Code, Codex, Gemini CLI.
- **Tests** : un vrai `cmd.exe` dans le pseudo-terminal (sortie, saisie, `KINO_AGENT`, taille, fin, programme
  absent), le dessin des couleurs en image de référence, et dans l'application : clic, saisie, Ctrl+Z qui va au
  programme sans rien annuler, Ctrl+T, puis Ctrl+Z qui annule de nouveau. Pour cmd, Ctrl+Z marque la fin de la saisie :
  le test efface la ligne avec Échap avant de taper.
- **Retour arrière** : retirer l'onglet Terminal et l'action ; les deux modules sont indépendants du reste.

## 2026-11-16 : « Brancher un agent » (5.7)
- **Où écrire** : Claude Code lit `.mcp.json` dans le dossier du projet, Gemini CLI `.gemini/settings.json` dans le
  dossier du projet : la configuration reste avec le projet et ne touche pas aux autres. Codex n'a qu'un fichier
  global (`~/.codex/config.toml`) : on le dit avant d'écrire. Claude Code et Gemini demandent un projet enregistré.
- **Contenu** : `command` = `kino-mcp.exe` à côté de `kino.exe`, `args` = `--project <fichier du projet>` : avec
  l'application ouverte sur ce projet, `kino-mcp` s'y relie ; sinon il travaille seul sur le fichier. Projet jamais
  enregistré (Codex seulement) : pas d'argument, `kino-mcp` sert le projet ouvert.
- **Rien n'est perdu** : JSON lu, seule l'entrée `mcpServers.kino` remplacée, le reste gardé (ordre des clés remis
  dans l'ordre alphabétique par `serde_json`) ; un JSON invalide est refusé sans rien écrire. Pour le TOML de Codex,
  pas de dépendance : la section `[mcp_servers.kino]` (et ses sous-sections) est remplacée ligne à ligne, le reste
  gardé tel quel. Chaînes TOML échappées (barres obliques inverses des chemins Windows).
- **Toujours montré avant** : fichier, nouveau ou existant, avertissements (kino-mcp absent, fichier global), contenu
  complet ; « Écrire » grisé quand c'est déjà fait. Pas d'outil MCP : c'est une action de l'utilisateur sur ses
  fichiers de configuration, pas une modification du projet.
- **Retour arrière** : retirer l'action et le bouton ; supprimer à la main l'entrée `kino` des fichiers écrits.

## 2026-11-18 : les skills (5.8)
- **Deux dossiers** : `skills` à côté du fichier du projet, puis `%APPDATA%\Kino\skills` (réglages à garder, comme
  `settings.json`, pas le cache). À nom égal, le projet gagne ; la liste le dit (`origin`, et « remplace un skill
  global » dans la fenêtre). Projet jamais enregistré : le dossier global seul.
- **Un seul module** `kino_agent::skills` (dossiers, liste, lecture, création) pour le serveur MCP et la fenêtre :
  la règle de priorité et la vérification des noms ne peuvent pas diverger. Noms : lettres, chiffres, `-`, `_`,
  64 caractères au plus ; rien d'autre n'est lu ni créé.
- **Dans l'application**, le dossier du projet suit le projet ouvert (lu dans l'instantané à chaque appel) : avant,
  le serveur des agents de l'application ne recevait aucun dossier, et `list_skills` y répondait vide.
- **`kino-mcp`** : `--skills` remplace le dossier du projet (le global reste) ; sans lui, `skills` à côté de
  `--project`. Avant, c'était `skills` du dossier courant.
- **Fenêtre Skills** (Affichage → Skills…) : liste à gauche, texte à droite en police à chasse fixe, Enregistrer /
  Abandonner / Montrer dans l'Explorateur. Les dossiers ne sont relus qu'à l'ouverture, après une écriture et sur
  « Actualiser ». Un skill modifié et non enregistré empêche d'en ouvrir un autre (rien ne se perd sans le
  vouloir). La création ne remplace jamais un fichier (`create_new`).
- **Pas d'outil MCP pour écrire un skill** : ce sont les consignes d'Elix aux agents ; un agent qui les réécrirait
  changerait ses propres règles. À reconsidérer si Elix le demande (`docs/IDEES.md`).
- **Retour arrière** : retirer l'action `Skills` et `skills_ui.rs` ; `Backend::skill_dirs` peut redevenir une
  liste de chemins.

## 2026-11-18 : les effets écrits par un agent (5.9)
- **`create_effect` (nom, manifeste, shader)** : vérifié par la même fonction que le chargement
  (`EffectRegistry::validate`, naga compris) avant d'écrire quoi que ce soit ; refusé, l'agent reçoit l'erreur du
  compilateur avec les numéros de ligne et peut corriger. Le manifeste est accepté en objet ou en texte.
- **Où** : `%APPDATA%\Kino\effects\<nom>\` (à garder, comme les réglages et les skills globaux). Ce dossier est
  désormais chargé au démarrage par l'application et par `kino-mcp` (avant, l'application ne chargeait que les
  intégrés). Écrit dans un dossier `.<nom>.partiel` puis renommé : jamais d'effet à moitié écrit.
- **Remplacement** : même nom = l'agent corrige son effet, permis seulement pour un effet de ce dossier. Un effet
  intégré, ou venu d'un dossier `--effects`, n'est jamais remplacé (refus avec la raison).
- **Registre à chaud** : `kino_render::Effects` (un `RwLock<Arc<EffectRegistry>>` et un numéro de génération).
  Chacun prend le registre courant au moment de s'en servir : la visionneuse à chaque image, l'inspecteur à chaque
  image de l'interface, la lecture et l'export à leur départ (une lecture en cours garde l'ancien jusqu'à la
  pause). La visionneuse refait l'image quand la génération change, même sans changement du projet. Le cache des
  pipelines est indexé par le source du shader : un effet remplacé n'en réutilise pas l'ancien. Alternative
  écartée : `arc-swap`, une dépendance pour quelques lectures par image.
- **Pas une `Command`** : créer un effet ne modifie pas le projet (rien dans l'historique, rien à annuler) ; la
  règle des quatre choses de `CLAUDE.md` vise les fonctions d'édition du projet. L'outil, ses tests et le README
  sont là.
- **Retour arrière** : retirer l'outil et `Effects` (revenir à `Arc<EffectRegistry>` partout) ; les effets déjà
  écrits restent des dossiers ordinaires.

## 2026-11-18 : fin du jalon 5, mesure du relais (5.10)
- **Budget d'un appel d'outil : 50 ms (médiane)**, mesuré par `kino-mcp/examples/relais.rs` de bout en bout
  (vrai `kino-mcp`, application sans fenêtre). L'agent réfléchit en secondes : 50 ms reste invisible et laisse de
  la marge aux outils plus lourds. Mesuré : 1 à 2 ms.
- **Une seule écriture par message, `TCP_NODELAY`** des deux côtés de la socket (serveur de l'application et
  `kino_agent::local::connect`), et le relais écrit chaque ligne d'un bloc. Avant, `writeln!(output, "{response}")`
  sur une socket sans tampon faisait une écriture par morceau du JSON : 19 ms pour `timeline_summary`. Un test
  (`each_reply_is_written_in_one_piece`) compte les écritures. Alternative écartée : un `BufWriter` autour de la
  socket, qui marche aussi mais laisse l'oubli d'un `flush` possible ; le message entier en `String` est plus
  simple à garantir.
- **Relecture du jalon** : les trois critères sont tenus par des tests (test de bout en bout avec un faux client
  MCP par le vrai `kino-mcp`, Ctrl+Z compris ; effet créé par un agent rendu dans l'application ouverte). La demande
  tapée dans le terminal intégré à un vrai agent ne peut être jugée que par Elix : `A_VERIFIER.md`.

## 2026-11-18 : le texte (6.1)
- **`cosmic-text` 0.19** (MIT/Apache-2.0) pour la mise en forme et la rastérisation : polices du système par
  `fontdb`, ligatures et écritures complexes par `harfrust`, glyphes par `swash`. Sans l'option `fontconfig`
  (Linux seulement ; `fontdb` lit quand même les dossiers de polices). Alternatives écartées : `ab_glyph` (pas de
  mise en forme : ni ligatures ni arabe), `glyphon` (rendu par la carte, mais pensé pour l'interface et sans
  contour).
- **Rastérisé sur le processeur, à l'échelle du rendu**, puis posé comme une image (`Content::Picture`) de la
  taille de la boîte du texte : transformation, opacité, fusion et effets s'appliquent comme à une vidéo, et un
  aperçu réduit reste net. Cache des 48 derniers textes rastérisés (clé : tout le style et l'échelle) : un titre
  fixe n'est fait qu'une fois. Un `FontSystem` par processus (charger les polices prend du temps).
- **Contour par transformée de distance** exacte (Felzenszwalb) sur la couverture des lettres, bord adouci d'un
  pixel ; le texte est peint par-dessus. Plus simple et plus juste qu'un contour vectoriel pour toutes les
  épaisseurs.
- **Boîte centrée sur la boîte logique** (largeur de la plus longue ligne, hauteur des lignes), agrandie de façon
  symétrique pour l'encre qui déborde (italiques, accents) : le point d'ancrage reste au centre du texte, que la
  police ait des débordements ou non.
- **`reveal`** compte les caractères (pas les octets) sur tout le texte ; les lettres cachées gardent leur place,
  le texte ne se recentre pas pendant qu'il s'écrit.
- **`letter_spacing` en pixels de la séquence**, converti en EM pour `cosmic-text`, qui l'ajoute entre les lettres
  d'un mot mais pas aux espaces (dit dans la description de la propriété).
- **Couleurs du texte en 8 bits sRGB** : une couleur au-delà du blanc est ramenée à 1 dans le texte (le reste de la
  composition est en 16 bits). Suffisant pour des titres ; à revoir si un titre lumineux en HDR est demandé.
- **Images de référence avec une police chargée par le test** (Hack, depuis `epaint_default_fonts`, déjà dans
  l'arbre par egui) : `kino_render::text::add_font`. Les résultats ne dépendent pas des polices de la machine.
- **Retour arrière** : retirer `text.rs` et la dépendance ; le générateur redevient invisible, les projets restent
  lisibles (les nouvelles propriétés ne sont que des entrées de `props`).

## 2026-11-18 : l'animation (6.2)
- **Interpolations nommées dans le modèle** (`EaseIn`, `EaseOut`, `EaseInOut`, `BackOut`), pas traduites en
  Bézier à la lecture comme prévu dans le plan : le nom reste dans le fichier, l'éditeur de courbes (6.3) pourra
  l'afficher, et un agent qui relit le projet retrouve ce qu'il a écrit. Elles calculent avec les courbes CSS
  connues. Un fichier qui en contient ne s'ouvre pas dans une version plus ancienne de Kino (accepté : on ne
  promet pas la compatibilité vers l'arrière).
- **`SetClipAnimation` (remplace toute l'animation d'une propriété)** : une commande de plus plutôt que des lots de
  `SetClipKeyframe`, parce que remplacer demande d'abord d'effacer (un lot ne sait pas « toutes les clés ») ;
  c'est aussi l'appel le plus simple pour un agent. Validation clé par clé, comme `SetClipKeyframe`.
- **Préréglages = fichiers JSON** (un par préréglage, comme les effets), dans `kino-agent` (partagé par l'agent et
  l'interface ; le cœur ne lit pas de JSON). Une clé donne sa valeur en absolu, en ajout (`offset`), en facteur
  (`factor`) ou en part de l'image (`frame_offset`), toujours depuis la valeur du clip au début du préréglage :
  un titre déjà placé glisse vers sa place. Les clés hors de la plage du préréglage restent : les préréglages se
  cumulent. Dossier de l'utilisateur : `%APPDATA%\Kino\presets` ; un nom d'intégré y est refusé.
- **Coller une animation recopie des valeurs absolues** (comme After Effects) ; `props` limite ce qu'on colle
  (ex. l'opacité seule, pour garder la place du clip). Une propriété qui ne va pas sur le clip visé est sautée.
- **Inspecteur** : la liste ne propose que les préréglages dont toutes les propriétés vont sur le clip (pas de
  machine à écrire sur une vidéo). L'animation copiée est le clip entier tel qu'il était : elle survit à sa
  suppression.
- **Critère du jalon tenu** : `kino-agent/tests/title.rs` monte un titre et un sous-titre animés par outils MCP
  seuls (préréglages, `set_clip_animation`, `paste_animation`, machine à écrire) et vérifie les images rendues.
- **Retour arrière** : retirer les quatre variantes (les fichiers qui les utilisent ne s'ouvriraient plus),
  `SetClipAnimation`, `presets.rs` et les trois outils.

## 2026-11-19 : l'éditeur de courbes (6.3)
- **Pas de nouvelle commande** : chaque geste (clé glissée, poignée tirée, transition, clé ajoutée ou retirée)
  envoie un `SetClipAnimation` avec toutes les clés de la propriété, à la fin du geste. Un geste = un Ctrl+Z, et
  un agent a déjà l'outil équivalent (`set_clip_animation`) : rien à ajouter côté MCP.
- **Une fenêtre** (comme Historique et Skills), pas un panneau fixe : on l'ouvre quand on règle une animation,
  elle ne prend pas de place le reste du temps. Elle suit le premier clip choisi.
- **Poignées = transition de la clé de départ** : tirer une poignée change la transition en `bezier` (les
  poignées d'une transition nommée sont données par `Interp::bezier()`, testé pour refaire la même courbe). Les
  poignées sont en fractions du segment, comme `cubic-bezier` en CSS : elles ne débordent pas dans le temps (x
  borné de 0 à 1), mais peuvent dépasser en valeur (rebond).
- **Une composante à la fois** pour un point (x, y) ou une couleur (r, g, b, a) ; les autres en pâle. Clés
  partagées : déplacer une clé dans le temps déplace toutes ses composantes, ce que veut le modèle (une clé par
  instant).
- **Retirer la dernière clé** laisse la valeur fixe (`SetClipProp`), comme le losange de l'inspecteur.
- **Retour arrière** : retirer `curves.rs`, l'action `Curves` et ses textes ; rien dans le format.

## 2026-11-19 : les masques et les caches (6.4)
- **Format 3** : `Clip.masks`, `Value::Path`, propriété `matte`. Rien d'ancien ne change : la migration ne fait que
  monter le numéro, et `masks` n'est écrit que s'il y en a (un fichier v2 réenregistré ne diffère que par son
  numéro, testé). Un fichier v3 figé sera ajouté à `tests/projets/` à la fin du jalon (6.12), comme pour le v2.
- **Un tracé est une valeur** (`Value::Path`, sommets avec poignées `in`/`out` relatives), pas une liste de
  paramètres par sommet : il s'anime comme le reste (`SetMaskAnimation`, interpolation sommet par sommet), un agent
  l'écrit en une fois, et le suivi (6.9) posera des clés de tracé entières. Même nombre de sommets à chaque clé
  (refusé sinon, avec le message). `Param` reste non étiqueté : `[]` se lirait comme un tracé vide plutôt qu'une
  animation vide ; un tracé vide est refusé et une animation vide n'est jamais écrite.
- **Masques en coordonnées du calque** (pixels de son image avant transformation, depuis son centre) : ils suivent
  le calque quand il bouge ou grandit, comme dans After Effects. Sur un calque d'effets, c'est l'image entière.
- **Rendu sur la carte, un seul passage par calque** : distance signée (rectangle arrondi exact, ellipse approchée
  à la façon d'Inigo Quilez, tracé = distance aux segments + enroulement non nul) ; le contour progressif est une
  rampe centrée sur le bord (lissée), un bord net garde un pixel d'anticrénelage. Les courbes de Bézier sont
  aplaties sur le processeur (24 morceaux par côté courbe). Combinaison : union, soustraction, intersection ; un
  premier masque qui retire part du calque entier.
- **Cache de piste = la piste juste au-dessus** (comme le « track matte » d'After Effects), qui n'est alors plus
  dessinée ; luma = luminance Rec. 709 du cache posé sur du noir. Pas de clip au-dessus à cet instant : cache vide.
  Le calque caché garde son mode de fusion.
- **Pas encore de dessin des masques dans l'aperçu** : le plan de l'étape ne le demande pas ; l'inspecteur crée,
  règle et retire, un agent donne les tracés. Noté dans `IDEES.md`.
- **Pas de commande par image clé de masque** : `SetMaskAnimation` remplace l'animation ; l'inspecteur modifie la
  clé sous la tête de lecture en renvoyant toute l'animation (un seul Ctrl+Z).
- **Retour arrière** : revenir au format 2 demanderait de retirer les masques des fichiers v3 ; le code (cinq
  commandes, `masks.rs`, deux shaders, la section de l'inspecteur) se retire sans toucher au reste.

## 2026-11-19 : le flou de mouvement (6.5)
- **Une propriété, pas un effet** (`motion_blur`, angle d'obturateur, de 0 à 720° comme After Effects) : le flou
  dépend de la transformation du calque, que les effets (appliqués avant elle) ne voient pas. Pas de nouvelle
  commande : `set_clip_prop` et l'inspecteur la règlent déjà, et elle s'anime.
- **Seul le mouvement du calque est flouté** : son image est calculée une fois (un seul décodage) puis posée à N
  instants de l'obturateur centré sur l'image, et moyennée. Le mouvement à l'intérieur d'une vidéo est déjà flou à
  la prise de vue ; une séquence imbriquée garde son propre flou.
- **N = pixels parcourus** par les coins de l'image pendant l'obturateur (de 2 à 32) : une traînée sans marches à
  la vitesse habituelle, un aperçu réduit en fait moins ; une seule pose (aucun surcoût) si rien ne bouge. Au-delà
  de 32 px, des poses se voient sur une traînée très longue : accepté pour le budget (mesuré en 6.12).
- **Retour arrière** : retirer la propriété, `blur_poses` et `accumulate.wgsl` ; rien dans le format au-delà
  d'une propriété ignorée si on revenait en arrière.

## 2026-11-19 : l'étalonnage et les oscilloscopes (6.6)
- **Deux effets ordinaires** (`color_wheels`, `lut`), un dossier chacun : la règle « un effet = un fichier » tient,
  et un agent les pose avec `add_effect` comme les autres. Pas de nouvelle commande ni de format de fichier.
- **Roues en valeurs sRGB** (gain, puis lift, puis gamma, par composante) : c'est ainsi qu'on règle à l'œil, comme
  dans Resolve. La teinte d'une roue est un point (Cb, Cr de la BT.709, de luma nulle) : elle colore sans éclaircir.
  Pas de widget de roue dédié pour l'instant : deux nombres x/y, comme tout point (noté dans `IDEES.md`).
- **Nouveau type de paramètre `lut`** plutôt qu'un « fichier » générique : la seule ressource extérieure utile
  aujourd'hui est une table 3D ; le préambule déclare une texture 3D (`binding 6`, un texel noir sans fichier) et
  `lut_lookup`. Un seul par effet, pas dans une transition. La valeur est un chemin complet (texte) ; un fichier
  absent ou mal formé est signalé dans les avertissements du rendu et l'image passe telle quelle.
- **Interpolation trilinéaire écrite à la main** (`lut_lookup`, huit lectures) : le filtrage 3D de la carte n'a
  qu'environ 8 bits de précision sur les poids, mesuré : 0,01 d'écart sur une table inverse ; à la main, l'écart
  tombe sous la tolérance des 16 bits flottants.
- **Lecture `.cube` maison** (`lut.rs`, 3D, domaine 0..1, de 2 à 128 points), et conversion en 16 bits flottants
  maison (pas de dépendance ajoutée). Les tables 1D et les autres domaines sont refusés avec un message clair.
  Cache par chemin et date de modification : un fichier modifié est relu.
- **Oscilloscopes sur la carte**, sur l'image d'affichage de la visionneuse (sRGB, sur noir) : un passage compte
  les pixels (compteurs atomiques, 2 × 256 × 256 cases), un second dessine (luminosité logarithmique). Les repères
  sont dessinés par egui. Calculés seulement fenêtre ouverte, une fois par nouvelle image (lecture comprise).
  Forme d'onde en luma seule (pas de parade RVB) ; vecteurscope à l'échelle 0,9 pour que les couleurs pures restent
  dans le cadre ; chaque case grossie à 3 × 3 pour qu'une couleur unie se voie.
- **Pas d'outil MCP pour les oscilloscopes** : ce n'est pas une fonction d'édition ; un agent mesure déjà l'image
  par `render_frame`. Une mesure chiffrée (niveaux, dominante) pour les agents est notée dans `IDEES.md`.
- **Retour arrière** : retirer les deux dossiers d'effets, `ParamKind::Lut` et le `binding 6`, `scopes.rs` et ses
  shaders, `scopes_ui.rs` ; rien dans le format des projets.

## 2026-11-27 : la rampe de vitesse et l'arrêt sur image (6.7)
- **Une propriété de clip, `speed_ramp`**, qui multiplie la vitesse du clip (`set_clip_speed`) à chaque instant,
  plutôt qu'une vitesse elle-même animée : la vitesse fixe garde son sens (durée du clip, sens inverse), la rampe
  s'anime avec les outils existants (`set_clip_animation`, l'éditeur de courbes, les préréglages). De 0 à 100 ; 1
  partout vaut « pas de rampe ». Pas de changement de format : une propriété inconnue est ignorée par un ancien Kino.
- **L'instant source est l'intégrale de la rampe, en ticks entiers** (`ramp_integral`) : exacte par morceaux
  fixes et linéaires, méthode de Simpson sur 32 pas pour les morceaux courbes (écart mesuré sous 1 000 ticks, soit
  1,4 µs). Jamais de somme image par image : la position reste exacte sur un long clip, et couper ou rogner ne fait
  pas sauter d'image (tests `speed_ramp.rs`).
- **Le son** suit la même intégrale, calculée exactement tous les 256 échantillons et en droite entre deux : la
  calculer pour chaque échantillon coûte trop, et l'écart entre deux points est inaudible.
- **Refus** : une rampe qui sortirait du média (message « rampe »), une rampe sur une image fixe ou un générateur
  (« ne défile pas »).
- **L'arrêt sur image est une commande** (`FreezeFrame`) qui coupe le clip et insère une copie à `speed_ramp` 0 :
  le segment arrêté est un clip ordinaire, qui se rogne, se coupe, reçoit des effets. La suite recule sur les pistes
  du clip et de ses liés (toutes avec `all_tracks`) ; le son lié laisse un silence. Dans l'application, Maj+F fige
  le clip vu à la tête de lecture : le clip choisi, sinon celui de la piste vidéo la plus haute ; un seul, pour ne
  pas faire reculer la suite deux fois.
- **Retour arrière** : retirer la propriété, `ramp_integral`, la commande et l'action ; rien dans le format.

## 2026-11-27 : passage en session cloud, premier passage sous Linux
- **Le travail continue dans une session cloud** (Linux, sans carte graphique ni écran), pour ne plus charger le
  PC d'Elix. Le dépôt est sur GitHub (privé) ; l'intégration continue vérifie Windows à chaque envoi.
- **Rendu logiciel lavapipe** pour les tests (`KINO_RENDER_SOFTWARE=1`), comme dans l'intégration continue.
- **Comparaison aux images de référence du rendu** (`kino-render/tests/common`) : en alpha prémultiplié (la
  couleur d'un pixel transparent ne compte pas : le fond vert s'écartait de 224 niveaux sur des pixels invisibles),
  écart de 8 niveaux au plus, et au plus 1 % des pixels au-delà de 2. Près du noir, l'encodage sRGB grossit un
  écart infime en lumière linéaire en 3 à 5 niveaux entre lavapipe et la Quadro. Les mêmes images servent partout.
- **Captures de l'interface : les mêmes partout, avec une tolérance** (`common::snapshot_options` : seuil 1,0,
  400 pixels ; 5 000 pour `montage` et `timeline`, qui montrent des vignettes vidéo). La mise à l'échelle de
  ffmpeg ne donne pas les mêmes pixels d'une machine à l'autre : la session cloud s'écartait de jusqu'à 3 600
  pixels sur les vignettes, alors que l'Ubuntu de l'intégration continue retombait sur les images de Windows.
  Une capture par système a été essayée puis retirée : elle dépendait de la machine, pas du système. Une mise en
  page changée touche bien plus de pixels que la tolérance.
- **Annulation d'un export sous Windows** : les fichiers provisoires restaient (vu sur l'intégration continue) ;
  un fichier que tenait ffmpeg, tué à l'instant, ou que lit l'antivirus, refuse un temps d'être supprimé.
  `remove_soon` réessaie pendant 2 s.
- **Capture `effet_agent`** : attendait 400 ms au lieu d'attendre l'image du projet à jour ; trop court pour le
  rendu logiciel de l'intégration continue.
- **Corrigés au passage, vus seulement sous Linux** : un chemin Windows (`C:\outils\codex.exe`) n'était pas
  reconnu ailleurs (`Agent::for_command`) ; la barre d'export reculait d'un cheveu entre la fin des images
  (0,95000005 en f32) et la finition (0,95) ; les tests du terminal lancent `sh` hors de Windows.
- **Intégration continue** : ajout des en-têtes ALSA et udev sous Linux (cpal, egui).

## 2026-11-27 : effets audio (étape 6.8)
- **Les effets audio sont les effets d'un clip d'une piste audio** (`Clip.effects`, déjà là) : pas de nouveau
  champ, pas de changement de format, et les commandes existantes servent (`AddEffect`, `SetParam`,
  `SetKeyframe`, `RemoveEffect`). Le cœur ne fait que stocker ; `kino-agent` vérifie le nom selon le type de piste
  (vidéo → effets vidéo, audio → effets audio). Alternative écartée : une liste `audio_effects` à part (plan du
  jalon), qui demandait un format 4 et cinq commandes en double.
- **Même registre que les effets vidéo, type `audio`** (`EffectKind::Audio`) : `list_effects` et l'inspecteur les
  montrent sans code à part, avec les mêmes paramètres typés et bornés. Ils sont intégrés (du Rust, pas du WGSL) :
  un fichier par effet dans `kino-render/src/audio_fx/`, plus une ligne dans `ALL`. Un `effect.json` de type
  `audio` est refusé au chargement.
- **Traités dans le mixage, avant le volume, le panoramique et les fondus enchaînés** : le compresseur entend le
  son du clip, pas celui qu'on a baissé.
- **Par morceaux d'une seconde calés sur le début du clip, avec leur contexte** (`context` : 100 ms pour
  l'égaliseur, cinq constantes de temps pour le compresseur, une fenêtre de chaque côté pour la réduction de
  bruit), jamais en dehors de là où le clip sonne. Le résultat ne dépend pas de la taille des blocs demandés
  (mesuré : écart nul entre 3 s d'un coup et des blocs de 1 024) : la lecture et l'export entendent la même
  chose, la lecture à l'envers aussi. Alternative écartée : garder l'état des filtres d'un bloc à l'autre, qui
  donnait un son différent selon le chemin suivi et cassait l'égalité avec l'export.
- **Mémoire des morceaux traités** (`EffectsCache`, dans `MediaSounds`, le quart de son budget) : la lecture
  demande des blocs de 21 ms, un morceau n'est traité qu'une fois. Clé : empreinte du clip sérialisé (effets,
  vitesse, plage…), de sa portée, de la fréquence, et de la séquence lue pour un clip de séquence (une séquence
  imbriquée plus bas n'y est pas : modifiée, elle n'invalide pas la mémoire, jusqu'au prochain changement du clip).
- **Effets** : gain (dB, s'anime) ; fondus (`fade_in`, `fade_out` en secondes depuis les bords du clip, courbe
  linéaire, douce ou à puissance constante) ; égaliseur trois bandes (biquadratiques de Bristow-Johnson : plateaux
  pente 1 et cloche) ; compresseur (crête des deux canaux, lissage attaque/relâchement en dB, gain de rattrapage) ;
  réduction de bruit (`rustfft`, fenêtres de Hann de 2 048 au quart, masque doux `(niveau/seuil)²` borné par la
  réduction, mêmes gains sur les deux canaux, fenêtres calées sur le début du clip). Mesurés dans
  `kino-render/tests/audio_effects.rs`.
- **Limite connue** : couper un clip copie ses fondus sur les deux moitiés (la moitié gauche descend à la coupe).
  Noté dans `IDEES.md`.
- **Retour arrière** : retirer `audio_fx`, la branche `processed` du mixage, `EffectKind::Audio` et la vérification
  des pistes audio ; les projets gardent leurs effets, ignorés et signalés.

## 2026-11-27 : suivi d'un point et stabilisation (étape 6.9)
- **Nouvelle crate `kino-analysis`** (dépend de `kino-core` et `kino-media`, pas de la carte) : l'analyse des images
  du jalon 7 (changements de plan, recadrage) viendra au même endroit. Alternative écartée : un module de
  `kino-render`, qui aurait tiré wgpu pour un calcul sur le processeur.
- **Corrélation croisée normalisée** sur la luminance, motif carré (31 pixels par défaut), recherche autour de la
  position prévue (dernière vitesse), affinage sous le pixel par une parabole sur les scores voisins. Insensible à
  un changement de luminosité ou de contraste. Le motif est repris dans l'image courante quand le score passe sous
  0,85 (l'aspect a changé) ; sous 0,5, le point est perdu et le suivi s'arrête là (`lost_at`). Mesuré : moins de
  0,15 pixel d'écart sur un objet synthétique, moins de 0,25 pixel du média sur une vraie vidéo (FFV1). Alternative
  écartée : flot optique (Lucas-Kanade) ; plus fin sur de petits mouvements, moins robuste aux grands sauts.
- **Suivi sur les images du média, à chaque image de la séquence** : le point est désigné en pixels de la séquence
  (ce que `render_frame` montre), ramené dans le calque par la transformation inverse du clip (`geometry.rs`, la
  même que `compose::to_uv`), suivi, puis reporté dans la séquence avec la transformation de chaque instant. Vitesse
  et rampe comprises (instant source par `Clip::source_time`). À rebours, le décodeur est rouvert à chaque image
  (lent, mais rare).
- **Le résultat devient des commandes existantes** (`SetClipAnimation` sur `position`, `SetMaskAnimation` sur
  `center` ou `path`), une clé par image, en un seul lot : pas de nouvelle commande, pas de changement de format,
  un Ctrl+Z. Un clip qui suit garde son écart du départ ; la stabilisation ajoute à la position l'inverse du
  mouvement du point dans la séquence ; un masque à tracé est déplacé en entier.
- **Optimisation des tests en mode debug** : `[profile.dev.package.kino-analysis] opt-level = 3` (la recherche
  compare des milliers de motifs par image).
- **Fenêtre « Suivre un point »** (`track_ui.rs`) : le point se règle en nombres (par défaut le centre du clip à
  l'écran), pas encore d'un clic dans la visionneuse (noté dans `IDEES.md`).
- **Retour arrière** : retirer la crate, l'outil `track_point`, la fenêtre et l'action ; rien dans le format.

## 2026-11-27 : sous-titres SRT (étape 6.10)
- **Lecture et écriture dans `kino-core`** (`subtitles.rs`, du texte seulement) ; lecture tolérante : marque d'ordre
  des octets, fins de ligne Windows, numéros absents, point décimal, positions après la fin, balises `<i>` et `{…}`
  retirées (le style est celui de la piste), UTF-8 puis Latin-1 en secours. Écriture en fins de ligne Windows,
  comprises partout.
- **Une commande `AddSubtitles`** (règle des 4 choses) plutôt qu'un lot fabriqué par l'outil : l'interface, l'outil
  `import_srt` et un agent qui pose sa propre transcription (`add_subtitles`, jalon 7) passent par la même porte, un
  seul Ctrl+Z. Elle s'appuie sur `AddTrack`, `AddClip` et `SetClipProp`, donc sur leurs vérifications.
- **Répliques calées sur les images** ; chevauchement : la première est raccourcie ; même image de départ : textes
  réunis. Style par défaut : 5 % de la hauteur, 10 % au-dessus du bas, contour noir de 8 % de la taille.
- **Export** : les clips de texte d'une piste, le texte de chaque clip à son début (un texte animé n'a pas de sens
  en SRT). Dans l'application : la piste du clip de texte choisi, sinon la plus haute piste vidéo qui a des textes.
- **Retour arrière** : retirer la commande, le module et les deux actions ; rien dans le format (les sous-titres
  posés sont des clips de texte ordinaires).

## 2026-11-27 : préréglages d'effets et bibliothèque (étape 6.11)
- **Un préréglage = un fichier JSON** (`kino_agent::effect_presets`, comme les préréglages d'animation) dans
  `%APPDATA%\Kino\effect_presets\<nom>.json` : libellé, description, type de piste, et la pile d'effets telle que
  dans le projet (paramètres fixes ou animés). Lisible, copiable, partageable ; rien dans le format du projet.
- **Appliquer = commandes ordinaires en un lot** : `RemoveEffect` si l'on remplace, `AddEffect` avec les valeurs
  fixes, puis `SetKeyframe` pour les clés. L'identifiant d'un effet créé dans le lot n'est connu qu'après coup : le
  lot est d'abord joué sur une copie du projet (`resolve`) pour relier chaque clé à son effet. Alternative écartée :
  une commande `ApplyEffectPreset` dans le cœur, qui aurait dû connaître le format des fichiers.
- **Clés après la fin d'un clip plus court : laissées de côté** (un `SetKeyframe` hors du clip serait refusé).
- **Bibliothèque en fenêtre** (Affichage → Effets et transitions…) plutôt qu'un onglet du panneau de gauche :
  la mise en page des panneaux ne change pas. Une transition posée depuis la bibliothèque dure une seconde, comme
  dans l'inspecteur.

## 2026-11-27 : fin du jalon 6 (étape 6.12)
- **Flou de mouvement en une passe** (`shaders/motion_blur.wgsl`, remplace `accumulate.wgsl`) : les poses (au plus
  32) sont passées au shader dans un tampon uniforme (une transformation et une opacité chacune) ; chaque pixel lit
  le calque à toutes les poses et écrit la moyenne. Neuf fois plus rapide mesuré (deux passes pleine image par pose
  auparavant), mêmes images. Retour arrière : la boucle d'avant est dans l'historique git (étape 6.5).
- **Critère du jalon** « une image de référence par fonction » : tenu pour le texte, les masques et les caches ;
  le flou de mouvement, l'étalonnage, les oscilloscopes, le son, le suivi et les sous-titres sont vérifiés par
  mesure (valeurs de pixels, niveaux, positions), plus précis qu'une image. « Un titre animé complet par outils MCP
  seuls » : `kino-agent/tests/title.rs`.

## 2026-11-28 : plan du jalon 7 (IA intégrée)
- **Modèles locaux dans des programmes séparés** (`whisper-cli` de whisper.cpp pour la transcription, un programme
  de segmentation pour le détourage), lancés comme FFmpeg et lus par leur sortie (JSON, PNG). Raisons : aucun code
  natif de plus à compiler chez Elix ni sur la CI, pas de téléchargement pendant la compilation, un programme qui
  plante ne fait pas tomber Kino. Alternatives écartées pour l'instant : `ort` 2.0.0-rc.15 (version « rc »,
  bibliothèque native téléchargée à la compilation) et `whisper-rs` 0.16 (CMake et libclang). Retour arrière : un
  fournisseur ONNX intégré derrière une option de compilation, sans toucher aux fonctions (le trait est le même).
- **Fonctions sans modèle en Rust** dans `kino-analysis` (silences, changements de plan, saillance pour le
  recadrage) : hors ligne, partout, testables sans faux fournisseur.
- **Clés** : `keyring` 4.2 (trousseau du système) derrière un trait `SecretStore` ; jamais dans `ai.json` ni dans un
  projet, vérifié par un test.
- **HTTP** : `ureq` 3.5 avec `rustls` (bloquant, dans un fil), plutôt que `reqwest` (tokio, beaucoup plus lourd).
- **Transcription enregistrée dans le projet** (`Media.transcript`, commande `SetTranscript`, format v4) plutôt
  qu'à côté : annulable, emportée avec le projet, lisible par les agents.

## 2026-11-28 : fournisseurs d'IA (étape 7.1)
- **`keyring-core` 1.1 et `windows-native-keyring-store` 1.1** plutôt que la crate `keyring` 4.2 : `keyring` 4 n'est
  plus qu'un regroupement de magasins (dont D-Bus sous Linux) ; on ne prend que le magasin Windows, seulement sous
  Windows. Ailleurs, pas de trousseau : les API à clé restent grisées avec l'explication. Retour arrière : ajouter
  le magasin d'un autre système derrière le même trait `SecretStore`.
- **Une clé écrite à la main dans `ai.json`** (champ `api_key`, `token`, `secret`…) est signalée, ignorée, et
  disparaît au prochain enregistrement des réglages : la seule façon d'enregistrer une clé est la fenêtre, qui la
  met au trousseau. Aucun outil MCP ne lit ni n'écrit de clé (test).
- **Réglages relus à chaque appel** par le serveur MCP (`AiSource`) : une clé saisie dans la fenêtre pendant qu'un
  agent est connecté sert tout de suite.
- **Fenêtre « Intelligence artificielle » dans le menu Affichage**, en attendant la page de réglages du jalon 9.
  Les messages renvoient à cette fenêtre (« fenêtre Intelligence artificielle, menu Affichage ») : la police de
  l'interface n'a pas la flèche « → ».

## 2026-11-28 : silences (étape 7.2)
- **Repérés sur le mixage de la séquence** (`mix_sequence`, par morceaux de 10 s) plutôt que sur chaque média :
  c'est ce qu'on entend, volumes, pistes muettes et effets compris ; une musique de fond sous une voix empêche
  donc de couper, ce qui est voulu (baisser le seuil sinon).
- **`RemoveRanges` agit sur toutes les pistes non verrouillées**, jamais une seule : retirer du temps sur une piste
  seulement désynchroniserait l'image et le son. Une piste verrouillée qui a du contenu après la première plage
  fait refuser la commande. Les plages sont traitées de la dernière à la première (les suivantes ne bougent pas
  pendant le calcul) ; les repères dans une plage vont à son bord.
- **Pas de marge au tout début ni à la toute fin** de la séquence : rien à y protéger.
- **Aperçu des plages en liste dans la fenêtre**, pas encore dessiné sur la timeline (prévu au plan) : la liste
  suffit pour vérifier, et la timeline n'a pas de calque pour des plages temporaires. Repris en 7.9 si besoin.

## 2026-11-28 : changements de plan (étape 7.3)
- **Histogrammes Y, Cb, Cr (16 cases chacun) sur des images réduites à 64×36**, distance L1 moyenne (0 à 1) entre
  deux images voisines. Coupe si la distance dépasse le seuil (0,3) **et** trois fois la moyenne des 12 dernières
  différences (+ 0,05), et si le plan précédent dure au moins 0,5 s. Alternatives écartées : différence pixel à
  pixel (trop sensible au mouvement) ; modèle appris (TransNet) : inutile pour les coupes franches, à revoir pour
  les fondus si besoin.
- **On parcourt les images de la séquence** et on lit l'image source correspondante (`Clip::source_time`) : la
  vitesse, les rampes et le sens inverse sont pris en compte sans code de plus ; une coupe tombe ainsi sur une image
  de la séquence, prête pour `SplitClip`.
- **Coupes posées de la dernière à la première** : la moitié gauche garde l'identifiant du clip, donc chaque
  `SplitClip` vise encore le bon clip, dans un seul lot.

## 2026-11-28 : transcription (étape 7.4)
- **Format 4** : `Media.transcript` (langue, fournisseur, segments, mots), en temps du média ; absent des fichiers
  qui n'en ont pas, donc un projet sans transcription se réécrit comme avant (au numéro près). `v3-jalon6.kino`
  figé pour le vérifier.
- **whisper-cli lancé avec `-ojf`** (JSON complet) : seule sortie qui donne le temps de chaque morceau de mot ; les
  morceaux sont réunis (une espace en tête ouvre un mot), les jetons spéciaux `[_…]` écartés, les segments qui se
  chevauchent de quelques millisecondes remis bout à bout pour que la transcription reste cohérente.
- **Son extrait par FFmpeg en WAV mono 16 kHz** dans un fichier temporaire : ce que whisper.cpp attend ; le reste
  du code ne dépend pas du fournisseur.
- **Temps du média → séquence par règle de trois** seulement pour un clip à vitesse fixe et à l'endroit
  (`source_to_sequence`) ; pour un clip à l'envers ou à rampe, l'outil le dit plutôt que de placer faux. Assez
  pour la parole, qu'on ralentit rarement.
- **Sous-titres** : deux lignes de 42 caractères au plus (usage courant), coupure équilibrée ; une phrase plus
  longue est découpée aux mots, avec leurs temps s'ils sont connus, sinon au prorata des caractères.
- **Pas d'interface à cette étape** : elle arrive avec le panneau de transcription de 7.5, qui en a besoin de
  toute façon.

## 2026-11-28 : montage par le texte (étape 7.5)
- **Une suite de mots choisis se retire d'un bloc**, pauses comprises : effacer « je veux dire » ne doit pas laisser
  les blancs entre ces mots. Deux mots choisis séparés par un mot gardé donnent deux plages.
- **Marge de 0,05 s par défaut**, bornée par la fin du mot gardé d'avant et le début du suivant : on attrape la
  fin d'une syllabe sans manger le voisin. Réglable par l'outil (`padding`).
- **Une fenêtre plutôt qu'un onglet du panneau du bas** : un troisième onglet aurait changé presque toutes les
  captures ; la fenêtre suit le clip choisi seul dans la timeline.
- **Désigner par le texte** (`text`) : première occurrence, sans casse ni ponctuation, à travers les segments :
  c'est ce qu'un agent sait faire le plus sûrement.

## 2026-11-28 : recadrage vertical (étape 7.6)
- **Précomposition** : la nouvelle séquence contient un seul clip, la séquence d'origine (et son son), dont la
  position est animée. Tout changement fait ensuite dans la séquence d'origine se retrouve dans la version verticale,
  et on peut retoucher le cadre à la main. Alternative écartée : copier et animer chaque clip (le montage serait
  dédoublé).
- **Saillance sans modèle** : contraste local + trois fois le mouvement d'une mesure à la suivante, au carré, avec une
  légère préférence pour le centre ; seul x compte (le format plus étroit garde toute la hauteur). Un détecteur de
  visages ou de personnes (modèle) pourra remplacer cette mesure sans changer le reste.
- **Lissage par plan, saut aux coupes** : moyenne glissante d'une seconde, remise à zéro au changement de clip ou de
  plan (le détecteur de 7.3) ; la clé d'avant la coupe est « hold », le cadre saute au lieu de glisser. Le saut
  tombe sur la mesure qui suit la coupe (au plus 0,2 s de retard) : à revoir si Elix le remarque.
- **Fichier temporaire de la transcription numéroté** (correction trouvée par la barrière) : deux transcriptions
  du même média en même temps ne partagent plus leur WAV.

## 2026-11-28 : détourage (étape 7.7)
- **Le résultat est un cache luma ordinaire** (jalon 6.4) : une vidéo de masques en gris sur la piste juste au-dessus
  du clip, et `matte = luma` sur le clip. Tout reste retouchable (rogner le cache, l'inverser, le retirer), et le
  rendu n'a pas changé. Alternative écartée : un nouvel effet « masque vidéo » (plus de code de rendu).
- **Nouvelle commande `MoveTrack`** plutôt qu'un champ `index` dans `AddTrack` : `AddTrack` est écrit en 109 endroits,
  et réordonner une piste sert aussi ailleurs (l'interface pourra s'en servir).
- **FFmpeg assemble les masques** (`format=gray`, `alphaextract` si le programme rend l'image détourée, puis
  `tmix=frames=3` contre le scintillement) : Kino ne décode aucun PNG de format inconnu (gris, RGB, 16 bits…).
- **Une image par image de la séquence**, lue avec `Clip::source_time` : vitesse et rampes comprises, et le cache a
  exactement la durée du clip. Le cache est rangé à côté du média (`<nom>.detourage-<clip>.mkv`), comme un proxy :
  le projet reste portable avec ses médias.
- **Une exécution du programme par image** : simple et universel (rembg, BiRefNet en script…), mais lent ; un mode
  « dossier entier » (une seule exécution) pourra s'ajouter au fournisseur si un programme le permet.

## 2026-11-28 : génération par API (étape 7.8)
- **Aucune API en dur** : une API se décrit dans `ai.json` (adresse, en-têtes, modèle de requête JSON où `{prompt}`
  est remplacé, chemin du résultat dans la réponse). Les fournisseurs changent souvent leurs formats ; Elix choisit
  et paie (`A_DECIDER.md`). Retour arrière : un fournisseur écrit en Rust pour une API précise, à côté.
- **`ureq` 3.5 avec rustls** : licences MIT/Apache-2.0 ; il tire `ring` (Apache-2.0 et ISC) et `webpki-roots`
  (CDLA-Permissive-2.0), deux licences permissives à ajouter à la liste de `A_DECIDER.md` (MIT, Apache-2.0, BSD,
  Zlib, MPL-2.0). Le proxy de l'environnement (`HTTPS_PROXY`, `NO_PROXY`) est suivi.
- **La clé est lue dans le trousseau au moment de l'appel**, jamais gardée ni écrite ; l'en-tête et le préfixe
  viennent de la description.
- **Base64 décodé à la main** (vingt lignes) plutôt qu'une crate de plus.
- **Fichiers générés dans `genere/` à côté du projet** (dossier temporaire si le projet n'est pas enregistré) puis
  `ImportMedia` ordinaire, analysé par ffprobe : un média comme un autre, et le Ctrl+Z retire l'import (le fichier
  reste sur le disque).

## 2026-11-28 : interface de l'IA (étape 7.9)
- **Pas de menu « IA » dans la barre de menus** : il aurait changé la première ligne de toutes les captures de
  l'interface (une vingtaine), sans gain pour Elix. Les fonctions sont dans Édition (silences, plans, recadrage,
  détourage), Affichage (Transcription, Intelligence artificielle) et Fichier (Générer un média). À regrouper si Elix
  le préfère (`A_DECIDER.md`).
- **Chaque fenêtre explique pourquoi une fonction n'est pas disponible** (la même phrase que l'outil MCP), plutôt
  que des entrées de menu grisées : egui n'a pas de bulle sur un élément de menu désactivé.
- **Toutes les commandes ont un nom lisible dans l'historique** : un test le vérifie pour chaque commande des agents.

## 2026-11-28 : fin du jalon 7 (étape 7.10)
- **Critères du jalon** : tests avec un faux fournisseur pour chaque fonction à modèle (transcription, détourage,
  génération) et des tests réels pour celles sans modèle (silences, plans, recadrage) ; aucune clé dans les fichiers
  (tests de `ai.json`, y compris une clé glissée dans les en-têtes d'une API) ; hors ligne dès qu'un programme local
  existe (whisper.cpp, détourage en ligne de commande). Licences des modèles : `A_DECIDER.md`.
- **Écart au plan** : pas de fournisseur ONNX intégré (programmes séparés, voir le plan) ; aperçu des silences en
  liste plutôt que sur la timeline ; pas de menu « IA ». Ces trois points sont notés plus haut avec leur raison.
- **Corrigé à la relecture** : un en-tête `X-Api-Key` ou `Authorization` écrit dans `ai.json` n'était pas reconnu
  comme une clé ; il l'est maintenant, et il est retiré au prochain enregistrement.

## 2026-11-28 : plan du jalon 8 (mode photo)
- **Un document photo est une séquence `still`** : les calques sont des pistes, et tout ce qui existe (effets,
  masques, texte, fusion, réglages, précompositions, détourage, outils MCP) sert sans être refait. Alternative
  écartée : un modèle à part pour la photo (deux moteurs à tenir).
- **La peinture est une liste de traits**, rendue par un shader, et non des pixels modifiés : un Ctrl+Z par trait,
  un projet léger, et un agent peut peindre avec une commande.
- **Masques bitmap** (baguette, sujet) : un média image en gris pointé par une forme de masque, comme le cache vidéo
  du détourage (7.7).
- **`image` 0.25 sans ses fonctions par défaut** (PNG, JPEG, WebP, TIFF seulement) et **`psd` 0.3** en lecture.

## 2026-11-28 : document photo (étape 8.1)
- **Format 5** : `Sequence.still`, absent des séquences vidéo (un projet sans image se réécrit comme avant).
- **Un calque d'image commence à 0 et dure une image** : `AddClip` impose ce placement dans une séquence `still`,
  quoi qu'on lui donne ; un agent ne peut pas produire une image « mal placée ».
- **« Nouvelle image » remplace le projet** comme « Nouveau projet » (même question s'il a changé) ; ajouter une
  image à un projet vidéo existant passe par `add_photo_document` (pour les agents, et l'interface plus tard).
