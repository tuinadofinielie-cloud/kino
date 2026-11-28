//! Description des outils exposés aux agents. Un bon schéma et une bonne
//! description comptent autant que le code : c'est tout ce que l'agent voit.

use kino_core::{PropGroup, CLIP_PROPS, MASK_PROPS};
use serde_json::{json, Value};

const COMMANDS: &[&str] = &[
    "import_media",
    "relink_media",
    "add_sequence",
    "add_photo_document",
    "remove_sequence",
    "set_sequence",
    "add_track",
    "remove_track",
    "move_track",
    "set_track_flags",
    "add_clip",
    "insert_clip",
    "remove_clip",
    "ripple_delete",
    "remove_ranges",
    "set_transcript",
    "duplicate_clip",
    "paste_clip",
    "move_clip",
    "trim_clip",
    "split_clip",
    "add_effect",
    "remove_effect",
    "add_subtitles",
    "set_param",
    "set_keyframe",
    "remove_keyframe",
    "set_clip_prop",
    "set_clip_keyframe",
    "remove_clip_keyframe",
    "set_clip_animation",
    "add_mask",
    "remove_mask",
    "set_mask",
    "set_mask_prop",
    "set_mask_animation",
    "set_clip_speed",
    "freeze_frame",
    "link_clips",
    "unlink_clips",
    "add_transition",
    "remove_transition",
    "add_marker",
    "remove_marker",
];

/// Une ligne par propriété de masque, tirée de la table du cœur.
fn mask_props_doc() -> String {
    let lines = MASK_PROPS.iter().map(|p| {
        let shapes: Vec<_> = p.shapes.iter().map(|s| json!(s).as_str().unwrap_or("?").to_string()).collect();
        format!("- {} ({}) : {}", p.name, shapes.join(", "), p.description)
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// Une ligne par propriété de clip, tirée de la table du cœur.
fn clip_props_doc() -> String {
    let lines = CLIP_PROPS.iter().map(|p| {
        let target = match p.group {
            PropGroup::Visual => "clips des pistes vidéo".to_string(),
            PropGroup::Audio => "clips des pistes audio".to_string(),
            PropGroup::Timed => "clips vidéo ou audio dont la source défile".to_string(),
            PropGroup::Generator(list) => {
                let names: Vec<_> = list.iter().map(|g| json!(g).as_str().unwrap_or("?").to_string()).collect();
                format!("générateurs {}", names.join(", "))
            }
        };
        format!("- {} ({target}) : {}", p.name, p.description)
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// Le schéma d'une interpolation (transition d'une image clé vers la suivante).
fn interp_schema() -> Value {
    json!({
        "description": "Transition vers la clé suivante, linear par défaut. hold = la valeur ne bouge pas jusqu'à la \
                        clé suivante ; smooth = départ et arrivée en douceur ; ease_in = démarre doucement ; ease_out \
                        = arrive doucement (une entrée qui se pose) ; ease_in_out = doucement aux deux bouts ; \
                        back_out = dépasse un peu l'arrivée puis y revient (une apparition qui rebondit) ; \
                        {\"bezier\": [x1, y1, x2, y2]} = courbe comme cubic-bezier en CSS (x1 et x2 entre 0 et 1).",
        "oneOf": [
            {
                "type": "string",
                "enum": ["hold", "linear", "smooth", "ease_in", "ease_out", "ease_in_out", "back_out"],
            },
            {
                "type": "object",
                "properties": {
                    "bezier": { "type": "array", "items": { "type": "number" }, "minItems": 4, "maxItems": 4 },
                },
                "required": ["bezier"],
            },
        ],
    })
}

pub fn is_command(name: &str) -> bool {
    COMMANDS.contains(&name)
}

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": { "type": "object", "properties": properties, "required": required },
    })
}

pub fn list() -> Vec<Value> {
    let id = |what: &str| json!({ "type": "integer", "description": what });
    let secs = |what: &str| json!({ "type": "number", "description": format!("{what} (secondes)") });
    let fps = |what: &str| {
        json!({
            "type": "object",
            "description": what,
            "properties": { "num": { "type": "integer" }, "den": { "type": "integer" } },
            "required": ["num", "den"],
        })
    };
    // Une valeur typée de paramètre (voir `kino_core::Value`).
    let value = |what: &str| {
        json!({
            "description": format!(
                "{what} : un nombre, un booléen, un texte, un point {{\"x\": 960, \"y\": 540}} ou une couleur \
                 {{\"r\": 1, \"g\": 0.5, \"b\": 0, \"a\": 1}} (composantes sRGB de 0 à 1, `a` facultatif)"
            ),
            "oneOf": [
                { "type": "number" },
                { "type": "boolean" },
                { "type": "string" },
                {
                    "type": "object",
                    "properties": { "x": { "type": "number" }, "y": { "type": "number" } },
                    "required": ["x", "y"],
                    "additionalProperties": false,
                },
                {
                    "type": "object",
                    "properties": {
                        "r": { "type": "number" },
                        "g": { "type": "number" },
                        "b": { "type": "number" },
                        "a": { "type": "number" },
                    },
                    "required": ["r", "g", "b"],
                    "additionalProperties": false,
                },
            ],
        })
    };
    // Une valeur de propriété de masque : un nombre, un point ou un tracé.
    let mask_value = |what: &str| {
        let point = json!({
            "type": "object",
            "properties": { "x": { "type": "number" }, "y": { "type": "number" } },
            "required": ["x", "y"],
            "additionalProperties": false,
        });
        json!({
            "description": format!(
                "{what} : un nombre, un point {{\"x\": 0, \"y\": 0}} ou un tracé (au moins trois sommets) \
                 [{{\"x\": 0, \"y\": -100, \"in\": {{\"x\": -50, \"y\": 0}}, \"out\": {{\"x\": 50, \"y\": 0}}}}, …] \
                 (`in` et `out` : poignées relatives au sommet, absentes pour un coin)"
            ),
            "oneOf": [
                { "type": "number" },
                point.clone(),
                {
                    "type": "array",
                    "minItems": 3,
                    "items": {
                        "type": "object",
                        "properties": { "x": { "type": "number" }, "y": { "type": "number" }, "in": point.clone(), "out": point },
                        "required": ["x", "y"],
                        "additionalProperties": false,
                    },
                },
            ],
        })
    };
    let mask_mode = json!({
        "type": "string",
        "enum": ["add", "subtract", "intersect"],
        "description": "Combinaison avec les masques d'avant : add (ajoute sa zone, défaut), subtract (la retire), \
                        intersect (ne garde que ce qui est aussi dedans)",
    });
    let mask_prop_name = json!({
        "type": "string",
        "enum": MASK_PROPS.iter().map(|p| p.name).collect::<Vec<_>>(),
        "description": "Nom de la propriété du masque",
    });
    let none = json!({});
    let prop_name = json!({
        "type": "string",
        "enum": CLIP_PROPS.iter().map(|p| p.name).collect::<Vec<_>>(),
        "description": "Nom de la propriété",
    });

    // Partagé par add_clip et insert_clip.
    let add_clip_props = json!({
        "track_id": id("Piste de destination"),
        "media_id": id("Média à poser"),
        "source_sequence_id": id("Séquence à poser comme un clip (précomposition)"),
        "generator": {
            "type": "string",
            "enum": ["solid", "text", "adjustment"],
            "description": "solid = couleur unie ; text = texte ; adjustment = calque d'effets, dont les \
                            effets s'appliquent à tout ce qui est en dessous",
        },
        "start": secs("Position sur la timeline"),
        "source_in": secs("Point d'entrée dans le média ou la séquence, 0 par défaut"),
        "duration": secs("Durée ; par défaut tout le reste du média ou de la séquence, ou 5 s pour une image ou un générateur"),
        "audio_track_id": id("Piste audio où poser aussi le son de la vidéo ou de la séquence, lié à l'image"),
    });

    let command_tools = vec![
        tool(
            "import_media",
            "Ajoute un fichier à la bibliothèque du projet. Renvoie l'identifiant du média. Durée, dimensions, \
             cadence et présence de son sont lues avec ffprobe : ne donne que `path` et `kind`, sauf si ffprobe \
             ne peut pas lire le fichier.",
            json!({
                "path": { "type": "string", "description": "Chemin du fichier" },
                "kind": { "type": "string", "enum": ["video", "audio", "image"] },
                "duration": secs("Durée du média ; lue avec ffprobe si absente"),
                "width": { "type": "integer", "description": "Largeur affichée en pixels ; lue avec ffprobe si absente" },
                "height": { "type": "integer", "description": "Hauteur affichée en pixels ; lue avec ffprobe si absente" },
                "fps": fps("Cadence d'une vidéo en fraction (ex. {\"num\": 30000, \"den\": 1001}) ; lue avec ffprobe si absente"),
                "has_audio": { "type": "boolean", "description": "La vidéo a-t-elle du son ? Lu avec ffprobe si absent" },
            }),
            &["path", "kind"],
        ),
        tool(
            "relink_media",
            "Reconnecte un média dont le fichier a bougé ou qu'on remplace (get_project liste dans `missing_media` \
             ceux qui sont introuvables). Le nouveau fichier est relu avec ffprobe : il doit être du même type, et \
             chaque clip qui s'en sert doit encore y tenir (sinon refus, rien ne change). Les chemins relatifs \
             partent du dossier du serveur ; dans le fichier de projet, les médias rangés sous son dossier sont \
             écrits en relatif, donc un dossier de projet déplacé en entier reste valable.",
            json!({
                "media_id": id("Média à reconnecter"),
                "path": { "type": "string", "description": "Nouveau chemin du fichier" },
            }),
            &["media_id", "path"],
        ),
        tool(
            "add_sequence",
            "Crée une séquence (une timeline indépendante, avec ses pistes). Les réglages non donnés reprennent \
             ceux de la séquence principale. Renvoie son identifiant.",
            json!({
                "name": { "type": "string" },
                "width": { "type": "integer", "description": "Largeur de l'image en pixels" },
                "height": { "type": "integer", "description": "Hauteur de l'image en pixels" },
                "fps": fps("Cadence, ex. {\"num\": 25, \"den\": 1}"),
                "sample_rate": { "type": "integer", "description": "Fréquence du son en Hz" },
            }),
            &[],
        ),
        tool(
            "remove_sequence",
            "Supprime une séquence et tout ce qu'elle contient. Un projet garde au moins une séquence.",
            json!({ "sequence_id": id("Séquence") }),
            &["sequence_id"],
        ),
        tool(
            "set_sequence",
            "Renomme une séquence ou change sa taille d'image. La cadence ne se change que sur une séquence sans clip.",
            json!({
                "sequence_id": id("Séquence"),
                "name": { "type": "string" },
                "width": { "type": "integer" },
                "height": { "type": "integer" },
                "fps": fps("Nouvelle cadence (séquence vide uniquement)"),
            }),
            &["sequence_id"],
        ),
        tool(
            "add_track",
            "Crée une piste vidéo ou audio. Renvoie son identifiant. Les pistes vidéo se superposent dans l'ordre de création : la première est tout en bas, la dernière passe par-dessus les autres.",
            json!({
                "sequence_id": id("Séquence ; par défaut la séquence principale"),
                "kind": { "type": "string", "enum": ["video", "audio"] },
                "name": { "type": "string" },
            }),
            &["kind"],
        ),
        tool(
            "remove_track",
            "Supprime une piste et tous ses clips.",
            json!({ "track_id": id("Piste") }),
            &["track_id"],
        ),
        tool(
            "set_track_flags",
            "Coupe le son/l'image d'une piste (`muted`) ou la verrouille contre toute modification (`locked`).",
            json!({ "track_id": id("Piste"), "muted": { "type": "boolean" }, "locked": { "type": "boolean" } }),
            &["track_id"],
        ),
        tool(
            "add_clip",
            "Pose un clip sur une piste. Donne exactement une source : `media_id` (un fichier importé), \
             `source_sequence_id` (une autre séquence, jouée comme un seul clip ; une séquence ne peut pas \
             finir par se contenir elle-même) ou `generator` (contenu fabriqué par Kino, piste vidéo seulement). \
             Refusé s'il chevauche un clip existant, ou si c'est une vidéo sans son posée sur une piste audio. \
             Pour une vidéo avec son, donne aussi `audio_track_id` : le son est posé au même endroit sur cette \
             piste audio et les deux clips sont liés (ils se déplacent, se rognent et se coupent ensemble). \
             Renvoie l'identifiant du clip, ou [image, son] avec `audio_track_id`.",
            add_clip_props.clone(),
            &["track_id", "start"],
        ),
        tool(
            "insert_clip",
            "Comme add_clip, mais au lieu d'être refusé quand la place est prise, pousse vers la droite tout ce qui \
             commence à `start` ou après, sur la piste (et sur la piste du son avec `audio_track_id`), ou sur toutes \
             les pistes non verrouillées et les repères de la séquence avec `all_tracks`. Un clip à cheval sur \
             `start` est coupé en deux et sa fin repart après le nouveau clip. Refusé si un clip poussé laisserait \
             en place un clip qui lui est lié (ajoute alors `all_tracks`). Renvoie comme add_clip.",
            {
                let mut props = add_clip_props;
                props["all_tracks"] = json!({
                    "type": "boolean",
                    "description": "Pousser toutes les pistes et les repères, pour garder tout synchronisé ; false par défaut",
                });
                props
            },
            &["track_id", "start"],
        ),
        tool(
            "ripple_delete",
            "Supprime un clip (et ses clips liés) et referme le trou : ce qui suit sur les mêmes pistes recule de la \
             durée du clip. Avec `all_tracks`, toutes les pistes non verrouillées et les repères de la séquence \
             reculent ensemble ; refusé alors si un clip d'une autre piste occupe l'espace à refermer. Refusé aussi \
             si un clip qui recule laisserait en place un clip qui lui est lié.",
            json!({
                "clip_id": id("Clip à supprimer"),
                "all_tracks": { "type": "boolean", "description": "Refermer sur toutes les pistes ; false par défaut" },
            }),
            &["clip_id"],
        ),
        tool(
            "remove_ranges",
            "Retire des plages de temps de la séquence sur toutes ses pistes non verrouillées et referme les trous : \
             ce qui suit recule, image et son ensemble (les clips à cheval sont coupés aux bords). Les plages sont \
             alignées sur les images ; celles qui se chevauchent sont réunies ; les repères suivent. Refusé si une \
             piste verrouillée a du contenu après la première plage (elle se désynchroniserait). Un seul Ctrl+Z.",
            json!({
                "sequence_id": id("Séquence (par défaut la principale)"),
                "ranges": {
                    "type": "array",
                    "description": "Plages à retirer, en secondes de la séquence",
                    "items": {
                        "type": "object",
                        "properties": { "start": { "type": "number" }, "end": { "type": "number" } },
                        "required": ["start", "end"],
                    },
                },
            }),
            &["ranges"],
        ),
        tool(
            "duplicate_clip",
            "Copie un clip, avec ses effets, propriétés, vitesse et repères, à `start` sur sa piste ou sur `track_id` \
             (même séquence). Ses clips liés sont copiés avec lui, au même écart et sur leurs propres pistes, et les \
             copies sont liées entre elles. Refusé si une copie chevauche un clip. Renvoie les identifiants des \
             copies, celle du clip désigné en premier. Pour copier vers une autre séquence : paste_clip.",
            json!({
                "clip_id": id("Clip à copier"),
                "track_id": id("Piste de la copie (optionnel, même séquence)"),
                "start": secs("Position de la copie"),
            }),
            &["clip_id", "start"],
        ),
        tool(
            "paste_clip",
            "Pose une copie d'un clip donné en entier, tel qu'il apparaît dans get_project (objet avec source, \
             source_in, duration, effects, props, speed, markers…), sur n'importe quelle piste, y compris d'une \
             autre séquence. Ses identifiants, sa position et sa liaison sont ignorés ; tout le reste est \
             revérifié comme pour un nouveau clip. Renvoie l'identifiant de la copie.",
            json!({
                "track_id": id("Piste de destination"),
                "start": secs("Position de la copie"),
                "clip": { "type": "object", "description": "Le clip à copier, tel que get_project le donne" },
            }),
            &["track_id", "start", "clip"],
        ),
        tool(
            "remove_clip",
            "Supprime un clip, et les clips qui lui sont liés.",
            json!({ "clip_id": id("Clip") }),
            &["clip_id"],
        ),
        tool(
            "move_clip",
            "Déplace un clip dans le temps et, si `track_id` est donné, vers une autre piste (une vidéo sans son \
             ne peut pas aller sur une piste audio). Les clips liés suivent du même décalage, chacun sur sa piste.",
            json!({ "clip_id": id("Clip"), "track_id": id("Nouvelle piste (optionnel)"), "start": secs("Nouvelle position") }),
            &["clip_id", "start"],
        ),
        tool(
            "trim_clip",
            "Rogne ou étire un clip en déplaçant son bord gauche (`start`) et/ou droit (`end`), en positions \
             timeline. Le contenu ne glisse pas. Les bords des clips liés bougent d'autant : un décalage voulu \
             entre l'image et le son (montage en J ou en L) est gardé.",
            json!({ "clip_id": id("Clip"), "start": secs("Nouveau bord gauche"), "end": secs("Nouveau bord droit") }),
            &["clip_id"],
        ),
        tool(
            "split_clip",
            "Coupe un clip en deux, ainsi que les clips liés que le point de coupe traverse. Renvoie les \
             identifiants des moitiés droites, celle du clip désigné en premier ; les gauches gardent les leurs. \
             Les moitiés gauches restent liées entre elles, les droites aussi.",
            json!({ "clip_id": id("Clip"), "at": secs("Point de coupe sur la timeline") }),
            &["clip_id", "at"],
        ),
        tool(
            "add_effect",
            "Ajoute un effet à un clip. Piste vidéo : un effet vidéo (`kind: effect` dans list_effects), ou sur un \
             calque d'effets, appliqué à tout ce qui est dessous. Piste audio : un effet audio (`kind: audio` : gain, \
             fade, equalizer, compressor, denoise), appliqué au son du clip avant son volume et son panoramique. Les \
             effets d'un clip s'enchaînent dans l'ordre d'ajout. Noms, paramètres, types et bornes : `list_effects` ; \
             un nom inconnu, du mauvais type de piste ou une valeur hors bornes est refusé. Renvoie l'identifiant de \
             l'effet (pour set_param, set_keyframe, remove_effect).",
            json!({
                "clip_id": id("Clip"),
                "kind": { "type": "string", "description": "Nom de l'effet, ex. gaussian_blur" },
                "params": {
                    "type": "object",
                    "additionalProperties": value("Valeur du paramètre"),
                    "description": "Valeurs initiales, ex. {\"radius\": 8, \"tint\": {\"r\": 1, \"g\": 0.5, \"b\": 0}}",
                },
            }),
            &["clip_id", "kind"],
        ),
        tool("remove_effect", "Retire un effet.", json!({ "effect_id": id("Effet") }), &["effect_id"]),
        tool(
            "add_subtitles",
            "Pose des sous-titres : chaque réplique devient un clip de texte, calé sur la grille d'images (deux \
             répliques qui se chevauchent : la première est raccourcie ; qui commencent sur la même image : réunies). \
             Sans `track_id`, une nouvelle piste vidéo « Sous-titres » est créée. Style par défaut : blanc cerné de \
             noir, 5 % de la hauteur, en bas ; `style` le remplace en partie. Un seul Ctrl+Z. Renvoie [piste, clips…]. \
             Pour un fichier .srt : import_srt.",
            json!({
                "cues": {
                    "type": "array",
                    "description": "Les répliques",
                    "items": {
                        "type": "object",
                        "properties": {
                            "start": secs("Début"),
                            "end": secs("Fin"),
                            "text": { "type": "string", "description": "Texte ; une nouvelle ligne avec \\n" },
                        },
                        "required": ["start", "end", "text"],
                    },
                },
                "track_id": id("Piste vidéo où les poser (libre à ces endroits) ; par défaut une nouvelle piste"),
                "sequence_id": id("Séquence ; par défaut la séquence principale"),
                "style": {
                    "type": "object",
                    "additionalProperties": value("Valeur"),
                    "description": "Propriétés de texte des clips (font_size, font, weight, color, outline_width, outline_color, position, align…), ex. {\"font_size\": 64, \"color\": {\"r\": 1, \"g\": 1, \"b\": 0, \"a\": 1}}",
                },
            }),
            &["cues"],
        ),
        tool(
            "set_param",
            "Fixe un paramètre d'effet à une valeur constante (supprime son animation).",
            json!({ "effect_id": id("Effet"), "name": { "type": "string" }, "value": value("Nouvelle valeur") }),
            &["effect_id", "name", "value"],
        ),
        tool(
            "set_keyframe",
            "Pose une image clé pour animer un paramètre d'effet. Seuls un nombre, un point ou une couleur \
             s'animent, et toutes les clés d'un même paramètre doivent avoir le même type.",
            json!({
                "effect_id": id("Effet"),
                "param": { "type": "string" },
                "time": secs("Instant relatif au début du clip"),
                "value": value("Valeur à cet instant (nombre, point ou couleur)"),
                "interp": interp_schema(),
            }),
            &["effect_id", "param", "time", "value"],
        ),
        tool(
            "remove_keyframe",
            "Supprime une image clé.",
            json!({ "effect_id": id("Effet"), "param": { "type": "string" }, "time": secs("Instant de la clé, relatif au début du clip") }),
            &["effect_id", "param", "time"],
        ),
        tool(
            "set_clip_speed",
            "Change la vitesse de lecture d'un clip vidéo ou audio : 1 normale, 0.5 ralenti de moitié, 2 deux fois \
             plus vite, négatif = à l'envers (-1 à l'envers à vitesse normale). Valeur absolue de 0.01 à 100. Par \
             défaut le clip montre le même contenu et sa durée change (refusé s'il mord alors sur le clip suivant) ; \
             avec keep_duration, il garde sa durée et c'est la portion de source utilisée qui change. Le rognage et \
             la coupe tiennent compte de la vitesse. Sans effet possible sur une image fixe ou un générateur. \
             S'applique aussi aux clips liés. Pour une vitesse qui varie (rampe, ralenti progressif), animer la              propriété `speed_ramp` du clip avec set_clip_animation : elle multiplie cette vitesse.",
            json!({
                "clip_id": id("Clip"),
                "speed": { "type": "number", "description": "Rapport de vitesse, ex. 0.5, 2, -1" },
                "keep_duration": { "type": "boolean", "description": "Garder la durée du clip ; false par défaut" },
            }),
            &["clip_id", "speed"],
        ),
        tool(
            "freeze_frame",
            "Arrêt sur image : à l'instant `at` (temps de la séquence, dans le clip), l'image du clip vidéo est tenue pendant `duration` secondes (défaut 2). Le clip est coupé à `at`, un segment arrêté (copie du clip avec speed_ramp à 0, mêmes effets et propriétés) est inséré, et ce qui suit sur les pistes du clip et de ses clips liés recule d'autant (le son lié laisse un silence) ; avec all_tracks, toutes les pistes reculent. Renvoie l'identifiant du segment arrêté. Refusé sur une image fixe, un générateur ou une piste audio.",
            json!({
                "clip_id": id("Clip vidéo"),
                "at": secs("Instant à arrêter, temps de la séquence"),
                "duration": secs("Durée de l'arrêt (défaut 2)"),
                "all_tracks": { "type": "boolean", "description": "Faire reculer toutes les pistes ; false par défaut" },
            }),
            &["clip_id", "at"],
        ),
        tool(
            "link_clips",
            "Lie des clips d'une même séquence, par exemple l'image et le son d'une prise : déplacer, rogner, \
             couper, supprimer ou changer la vitesse de l'un agit alors sur tous. Un clip déjà lié fait entrer \
             tout son groupe. Le champ `link` d'un clip (dans get_project) donne son groupe.",
            json!({
                "clip_ids": { "type": "array", "items": { "type": "integer" }, "minItems": 2, "description": "Clips à lier" },
            }),
            &["clip_ids"],
        ),
        tool(
            "unlink_clips",
            "Détache des clips de leur groupe, pour agir sur l'un sans les autres (ex. rogner le son seul). \
             Un groupe réduit à un clip disparaît. `link_clips` les relie ensuite.",
            json!({
                "clip_ids": { "type": "array", "items": { "type": "integer" }, "minItems": 1, "description": "Clips à détacher" },
            }),
            &["clip_ids"],
        ),
        tool(
            "set_clip_prop",
            &format!(
                "Fixe une propriété d'un clip à une valeur constante (supprime son animation). Une propriété \
                 jamais fixée garde sa valeur par défaut. Propriétés :\n{}",
                clip_props_doc()
            ),
            json!({
                "clip_id": id("Clip"),
                "name": prop_name.clone(),
                "value": value("Nouvelle valeur, du type de la propriété"),
            }),
            &["clip_id", "name", "value"],
        ),
        tool(
            "set_clip_keyframe",
            "Pose une image clé pour animer une propriété d'un clip (voir `set_clip_prop` pour la liste). Seuls \
             les nombres, les points et les couleurs s'animent (pas blend_mode ni text).",
            json!({
                "clip_id": id("Clip"),
                "prop": prop_name.clone(),
                "time": secs("Instant relatif au début du clip"),
                "value": value("Valeur à cet instant"),
                "interp": interp_schema(),
            }),
            &["clip_id", "prop", "time", "value"],
        ),
        tool(
            "set_clip_animation",
            "Remplace toute l'animation d'une propriété d'un clip par ces images clés, en un seul appel (et un \
             seul Ctrl+Z) : le plus simple pour animer un titre. Les clés existantes de cette propriété \
             disparaissent. Ex. un titre qui monte en apparaissant : prop position, keys [{\"time\": 0, \
             \"value\": {\"x\": 0, \"y\": 80}, \"interp\": \"ease_out\"}, {\"time\": 0.8, \"value\": \
             {\"x\": 0, \"y\": 0}}]. Pour des animations toutes faites, voir apply_animation_preset.",
            json!({
                "clip_id": id("Clip"),
                "prop": prop_name.clone(),
                "keys": {
                    "type": "array",
                    "minItems": 1,
                    "description": "Les images clés, dans n'importe quel ordre ; `time` relatif au début du clip",
                    "items": {
                        "type": "object",
                        "properties": {
                            "time": secs("Instant relatif au début du clip"),
                            "value": value("Valeur à cet instant (nombre, point ou couleur)"),
                            "interp": interp_schema(),
                        },
                        "required": ["time", "value"],
                    },
                },
            }),
            &["clip_id", "prop", "keys"],
        ),
        tool(
            "add_mask",
            &format!(
                "Ajoute un masque à un clip d'une piste vidéo : seule la zone du masque reste visible (bord net ou \
                 adouci). Plusieurs masques se combinent dans l'ordre d'ajout selon leur `mode`. Coordonnées en \
                 pixels du calque (son image avant transformation), depuis son centre, y vers le bas : le masque \
                 suit le calque. Renvoie l'identifiant du masque. Ex. un cercle adouci au centre : shape ellipse, \
                 props {{\"size\": {{\"x\": 400, \"y\": 400}}, \"feather\": 40}}. Propriétés :\n{}",
                mask_props_doc()
            ),
            json!({
                "clip_id": id("Clip"),
                "shape": { "type": "string", "enum": ["rectangle", "ellipse", "path"], "description": "Forme" },
                "mode": mask_mode.clone(),
                "inverted": { "type": "boolean", "description": "Garder l'extérieur au lieu de l'intérieur ; faux par défaut" },
                "props": {
                    "type": "object",
                    "description": "Valeurs de départ, par nom de propriété (les absentes ont leur valeur par défaut)",
                    "additionalProperties": mask_value("Valeur"),
                },
            }),
            &["clip_id", "shape"],
        ),
        tool(
            "remove_mask",
            "Retire un masque d'un clip.",
            json!({ "clip_id": id("Clip"), "mask_id": id("Masque") }),
            &["clip_id", "mask_id"],
        ),
        tool(
            "set_mask",
            "Change le mode de combinaison d'un masque ou son inversion (donner l'un, l'autre ou les deux).",
            json!({
                "clip_id": id("Clip"),
                "mask_id": id("Masque"),
                "mode": mask_mode.clone(),
                "inverted": { "type": "boolean", "description": "Garder l'extérieur au lieu de l'intérieur" },
            }),
            &["clip_id", "mask_id"],
        ),
        tool(
            "set_mask_prop",
            "Fixe une propriété d'un masque (voir add_mask pour la liste) ; retire son animation.",
            json!({
                "clip_id": id("Clip"),
                "mask_id": id("Masque"),
                "name": mask_prop_name.clone(),
                "value": mask_value("Valeur"),
            }),
            &["clip_id", "mask_id", "name", "value"],
        ),
        tool(
            "set_mask_animation",
            "Remplace toute l'animation d'une propriété d'un masque par ces images clés, en un seul appel. Un \
             tracé (`path`) s'anime sommet par sommet : chaque clé doit avoir le même nombre de sommets. Ex. un \
             cercle qui s'ouvre : prop size, keys [{\"time\": 0, \"value\": {\"x\": 0, \"y\": 0}, \
             \"interp\": \"ease_out\"}, {\"time\": 1, \"value\": {\"x\": 1200, \"y\": 1200}}].",
            json!({
                "clip_id": id("Clip"),
                "mask_id": id("Masque"),
                "prop": mask_prop_name.clone(),
                "keys": {
                    "type": "array",
                    "minItems": 1,
                    "description": "Les images clés ; `time` relatif au début du clip",
                    "items": {
                        "type": "object",
                        "properties": {
                            "time": secs("Instant relatif au début du clip"),
                            "value": mask_value("Valeur à cet instant"),
                            "interp": interp_schema(),
                        },
                        "required": ["time", "value"],
                    },
                },
            }),
            &["clip_id", "mask_id", "prop", "keys"],
        ),
        tool(
            "remove_clip_keyframe",
            "Supprime une image clé d'une propriété de clip. La dernière retirée laisse sa valeur, fixe.",
            json!({ "clip_id": id("Clip"), "prop": prop_name, "time": secs("Instant de la clé, relatif au début du clip") }),
            &["clip_id", "prop", "time"],
        ),
        tool(
            "add_transition",
            "Pose une transition sur la coupe entre `clip_id` et le clip qui le suit bord à bord sur la même piste. \
             En vidéo, le nom doit être une transition de `list_effects` (ex. cross_dissolve, dip_to_black, \
             dip_to_white) ; en audio : crossfade. Pendant la transition, chaque clip montre du contenu de sa source au-delà de son \
             bord : à cheval sur la coupe (`center`, par défaut), il en faut après la fin du clip de gauche et \
             avant le début de celui de droite ; `start_at_cut` ne demande que le premier, `end_at_cut` que le \
             second. La transition disparaît d'elle-même si les deux clips ne se touchent plus ; une coupe dans \
             le clip de gauche la reporte sur sa moitié droite. Renvoie l'identifiant de la transition.",
            json!({
                "clip_id": id("Clip à gauche de la coupe"),
                "kind": { "type": "string", "description": "Nom de la transition, ex. cross_dissolve" },
                "duration": secs("Durée totale"),
                "align": {
                    "type": "string",
                    "enum": ["center", "start_at_cut", "end_at_cut"],
                    "description": "Place par rapport à la coupe ; center par défaut",
                },
                "params": {
                    "type": "object",
                    "additionalProperties": value("Valeur du paramètre"),
                    "description": "Réglages propres à la transition, ex. {\"angle\": 45} pour un volet",
                },
            }),
            &["clip_id", "kind", "duration"],
        ),
        tool(
            "remove_transition",
            "Retire une transition (les clips restent en coupe franche).",
            json!({ "transition_id": id("Transition") }),
            &["transition_id"],
        ),
        tool(
            "add_marker",
            "Pose un repère nommé (chapitre, passage à revoir, temps fort…). Sur une séquence, `time` est une \
             position sur la timeline (sans `sequence_id` : la séquence principale). Avec `clip_id`, le repère va \
             sur le clip : `time` est relatif à son début, le repère doit tenir dans le clip et suit son contenu \
             quand on le rogne ou le coupe. Avec `duration`, le repère couvre une plage. Renvoie son identifiant.",
            json!({
                "sequence_id": id("Séquence ; par défaut la principale"),
                "clip_id": id("Clip qui porte le repère, à la place de `sequence_id`"),
                "time": secs("Instant du repère"),
                "duration": secs("Longueur de la plage ; 0 par défaut (un instant)"),
                "name": { "type": "string", "description": "Nom court, ex. « Chapitre 2 »" },
                "note": { "type": "string", "description": "Commentaire libre" },
                "color": {
                    "type": "string",
                    "enum": ["blue", "red", "orange", "yellow", "green", "purple", "white"],
                    "description": "Couleur ; blue par défaut",
                },
            }),
            &["time"],
        ),
        tool(
            "add_photo_document",
            "Crée un document photo : une séquence d'image fixe de `width` × `height` dont les pistes vidéo sont des \
             calques (la dernière par-dessus), avec un calque « Fond » de couleur unie (`background`, blanc par \
             défaut). Tout clip posé dedans commence à 0 et dure une image ; effets, masques, texte, modes de fusion \
             (`blend`) et calques de réglage servent comme en vidéo. Avec `main`, elle devient la séquence principale \
             (celle que montre l'application). Renvoie [séquence, piste du fond, clip du fond].",
            json!({
                "width": { "type": "integer", "description": "Largeur en pixels (1 à 16 384)" },
                "height": { "type": "integer", "description": "Hauteur en pixels (1 à 16 384)" },
                "name": { "type": "string", "description": "Nom (par défaut « Image N »)" },
                "background": { "type": "object", "description": "Couleur du fond {r, g, b, a} de 0 à 1" },
                "main": { "type": "boolean", "description": "En faire la séquence principale (défaut : non)" },
            }),
            &["width", "height"],
        ),
        tool(
            "move_track",
            "Change la place d'une piste dans sa séquence : `index` 0 = tout en bas ; une piste vidéo recouvre celles \
             d'en dessous, et un clip réglé en cache (`matte`) prend son cache sur la piste juste au-dessus. Le \
             contenu ne bouge pas dans le temps. Refusé pour une piste verrouillée.",
            json!({
                "track_id": id("Piste à déplacer"),
                "index": { "type": "integer", "minimum": 0, "description": "Nouvelle place, 0 = tout en bas" },
            }),
            &["track_id", "index"],
        ),
        tool(
            "remove_marker",
            "Retire un repère de séquence ou de clip.",
            json!({ "marker_id": id("Repère") }),
            &["marker_id"],
        ),
        tool(
            "set_transcript",
            "Pose (ou retire avec null) la transcription d'un média, écrite à la main ou corrigée : segments \
             {start, end, text, words: [{start, end, text}]} en secondes du média, dans l'ordre et sans chevauchement. \
             Pour en produire une, transcribe_media.",
            json!({
                "media_id": id("Média"),
                "transcript": {
                    "type": ["object", "null"],
                    "properties": {
                        "language": { "type": "string" },
                        "segments": { "type": "array", "items": { "type": "object" } },
                    },
                },
            }),
            &["media_id", "transcript"],
        ),
    ];
    debug_assert!(command_tools.iter().all(|t| is_command(t["name"].as_str().unwrap())));
    debug_assert_eq!(command_tools.len(), COMMANDS.len());

    let mut tools = vec![tool(
        "get_project",
        "Renvoie tout le projet : médias, séquences (réglages, pistes, clips, effets, transitions) avec leurs identifiants, \
         et la durée de chaque séquence.",
        none.clone(),
        &[],
    )];
    tools.extend(command_tools);
    tools.extend([
        tool(
            "batch",
            "Applique plusieurs commandes d'un coup : tout ou rien, et un seul undo. Chaque élément est \
             l'objet d'arguments d'un outil de modification, plus un champ `type` égal au nom de l'outil, \
             ex. {\"type\":\"split_clip\",\"clip_id\":3,\"at\":4.5}.",
            json!({ "commands": { "type": "array", "items": { "type": "object", "required": ["type"] } } }),
            &["commands"],
        ),
        tool("undo", "Annule la dernière modification.", none.clone(), &[]),
        tool("redo", "Rétablit la dernière modification annulée.", none.clone(), &[]),
        tool(
            "get_history",
            "L'historique des modifications : `done` (faites, la plus ancienne d'abord) et `undone` (annulées, la prochaine à rétablir d'abord). Chaque étape : `author` (\"user\" pour l'utilisateur, sinon le nom de l'agent) et `commands` (noms des commandes du lot). `undo` annule la dernière de `done`, quel qu'en soit l'auteur : vérifie-la avant d'annuler.",
            none.clone(),
            &[],
        ),
        tool(
            "list_skills",
            "Liste les skills : des guides .md écrits par l'utilisateur (styles de montage, recettes d'effets). Chacun : `name`, `summary` (sa première ligne) et `origin` (\"project\" : dossier `skills` à côté du projet ; \"global\" : ceux de l'utilisateur pour tous ses projets). À nom égal, celui du projet gagne. Lis ceux qui concernent la demande avant de monter.",
            none.clone(),
            &[],
        ),
        tool(
            "read_skill",
            "Lit le texte complet d'un skill de `list_skills` (le nom, sans `.md`).",
            json!({ "name": { "type": "string", "description": "Nom donné par list_skills, par exemple \"montage-dynamique\"." } }),
            &["name"],
        ),
        tool(
            "list_effects",
            "Liste les effets (pour add_effect ; `kind` : effect pour la vidéo, audio pour le son) et les \
             transitions (pour add_transition) : nom, description, paramètres avec type, défaut, bornes et choix \
             possibles. `pixels: true` = valeur en pixels de la \
             séquence. `problems` : effets refusés au chargement, et pourquoi.",
            none.clone(),
            &[],
        ),
        tool(
            "create_effect",
            "Crée un effet (ou une transition) que Kino ne propose pas : un manifeste et un shader de calcul WGSL. \
             L'effet est vérifié comme au chargement (manifeste, shader compilé) ; s'il est refusé, rien n'est \
             écrit et l'erreur du compilateur est renvoyée : corrige et rappelle. Accepté, il est écrit dans le \
             dossier des effets de l'utilisateur (%APPDATA%\\Kino\\effects\\<name>) et utilisable aussitôt avec \
             add_effect, y compris dans l'application ouverte. Rappeler avec le même nom remplace un effet créé \
             ainsi ; un effet intégré n'est jamais remplacé.\n\
             Le shader n'écrit que `main` ; Kino ajoute avant lui un préambule qui déclare : `src` (image \
             d'entrée, texture_2d<f32>, lumière linéaire, alpha prémultiplié), `dst` (sortie, \
             texture_storage_2d<rgba16float, write>), `params` (un champ par paramètre du manifeste : number → \
             f32, point → vec2<f32>, color → vec4<f32> linéaire prémultiplié, bool → u32, choice → u32 = rang de \
             l'option, lut → u32 = 1 si un fichier est chargé), `smp` (échantillonneur bilinéaire), `next` (transition : le clip qui arrive), `info` \
             (size: vec2<f32> en pixels, time: secondes depuis le début du clip, progress: 0 à 1 pour une \
             transition, scale, pass_index), `lut` (texture_3d de la table .cube du paramètre de type lut), et les \
             fonctions inside(id), uv_of(id), premultiply, unpremultiply, luma, to_srgb, to_linear, \
             lut_lookup(rgb sRGB) → rgb sRGB. Exemple complet :\n\
             @compute @workgroup_size(8, 8)\n\
             fn main(@builtin(global_invocation_id) id: vec3<u32>) {\n\
             \x20   if (!inside(id)) { return; }\n\
             \x20   let p = vec2<i32>(id.xy);\n\
             \x20   let c = textureLoad(src, p, 0);\n\
             \x20   textureStore(dst, p, vec4<f32>(c.rgb * exp2(params.stops), c.a));\n\
             }",
            json!({
                "name": {
                    "type": "string",
                    "description": "Nom de l'effet (pour add_effect) : minuscules, chiffres et _, en commençant par une lettre, ex. \"vignette_douce\"",
                },
                "manifest": {
                    "type": "object",
                    "description": "Le contenu de effect.json : {\"kind\": \"effect\" ou \"transition\" (défaut effect), \"label\": nom affiché, \"description\": une phrase, \"passes\": 1 à 8 (défaut 1), \"params\": [{\"name\": identifiant, \"type\": \"number\"|\"point\"|\"color\"|\"bool\"|\"choice\"|\"lut\" (chemin d'un fichier .cube, défaut \"\", un seul par effet, pas pour une transition), \"default\": valeur, \"min\"/\"max\" (nombres), \"options\" (choix), \"pixels\": true si la valeur est en pixels de la séquence, \"description\"}]}. Ex. {\"label\": \"Exposition\", \"params\": [{\"name\": \"stops\", \"type\": \"number\", \"default\": 0, \"min\": -10, \"max\": 10}]}",
                },
                "shader": { "type": "string", "description": "Le code WGSL : au moins `@compute @workgroup_size(8, 8) fn main(@builtin(global_invocation_id) id: vec3<u32>)`" },
            }),
            &["name", "manifest", "shader"],
        ),
        tool(
            "list_animation_presets",
            "Les animations toutes faites (fondu entrant ou sortant, glissé, montée, apparition qui rebondit, \
             machine à écrire pour un texte, zoom lent…) : nom, description, place (start = au début du clip, \
             end = à la fin, whole = sur tout le clip), durée par défaut et propriétés animées.",
            json!({}),
            &[],
        ),
        tool(
            "apply_animation_preset",
            "Pose une animation toute faite (voir list_animation_presets) sur un ou plusieurs clips, en un seul \
             Ctrl+Z. Elle part de la valeur actuelle du clip (un titre déjà placé glisse vers sa place) et ne \
             touche pas aux clés de ces propriétés hors de sa plage : fade_in puis fade_out se cumulent.",
            json!({
                "clip_ids": { "type": "array", "items": { "type": "integer" }, "description": "Les clips à animer" },
                "preset": { "type": "string", "description": "Nom du préréglage, ex. rise_in" },
                "duration": secs("Durée de l'animation, à la place de celle du préréglage (sauf place whole)"),
            }),
            &["clip_ids", "preset"],
        ),
        tool(
            "paste_animation",
            "Recopie les animations d'un clip (ses propriétés animées : position, opacité, échelle…) sur \
             d'autres clips, aux mêmes instants depuis leur début, en un seul Ctrl+Z. Les animations de ces \
             propriétés sur les clips visés sont remplacées ; une propriété qui ne leur va pas est sautée.",
            json!({
                "from_clip_id": id("Clip dont on copie l'animation"),
                "to_clip_ids": { "type": "array", "items": { "type": "integer" }, "description": "Les clips qui la reçoivent" },
                "props": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Seulement ces propriétés (toutes les animées par défaut)",
                },
            }),
            &["from_clip_id", "to_clip_ids"],
        ),
        tool(
            "list_ai_providers",
            "État des fonctions d'IA : pour chacune (transcribe, segment, generate_image, generate_voice, \
             generate_music, generate_video), si elle est prête et avec quel fournisseur, sinon l'explication à \
             transmettre à l'utilisateur (programme à installer, clé à enregistrer par l'utilisateur dans la fenêtre Intelligence artificielle). Puis les \
             fournisseurs : nom, sorte (local = programme sur la machine, command = ligne de commande, http = API \
             externe, souvent payante), fonctions, état. Les clés ne sont jamais montrées ni modifiables par les \
             outils : seul l'utilisateur les saisit.",
            none.clone(),
            &[],
        ),
        tool(
            "detect_silences",
            "Repère les silences de la séquence dans ce qu'on entend (le mixage de toutes les pistes, volumes et \
             effets compris), sans rien changer : plages en secondes (marges déjà retirées), nombre, durée totale. \
             À montrer à l'utilisateur ou à vérifier avant remove_silences. Hors ligne, sans modèle.",
            json!({
                "sequence_id": id("Séquence (par défaut la principale)"),
                "threshold_db": { "type": "number", "description": "Sous ce niveau, c'est du silence (dB, -40 par défaut ; -30 pour une pièce bruyante, -50 pour un studio)" },
                "min_duration": secs("Durée minimale d'un silence retiré (0,5 par défaut ; une respiration plus courte est gardée)"),
                "padding": secs("Silence gardé de chaque côté (0,1 par défaut), pour ne pas couper le souffle des mots"),
            }),
            &[],
        ),
        tool(
            "remove_silences",
            "Repère les silences comme detect_silences, puis les retire de toutes les pistes et referme les trous \
             (remove_ranges), en un seul Ctrl+Z. Renvoie les plages retirées et la durée avant et après.",
            json!({
                "sequence_id": id("Séquence (par défaut la principale)"),
                "threshold_db": { "type": "number", "description": "Sous ce niveau, c'est du silence (dB, -40 par défaut ; -30 pour une pièce bruyante, -50 pour un studio)" },
                "min_duration": secs("Durée minimale d'un silence retiré (0,5 par défaut ; une respiration plus courte est gardée)"),
                "padding": secs("Silence gardé de chaque côté (0,1 par défaut), pour ne pas couper le souffle des mots"),
            }),
            &[],
        ),
        tool(
            "transcribe_media",
            "Transcrit ce qui est dit dans un média (vidéo avec son, ou son) avec le transcripteur des réglages \
             (whisper.cpp sur la machine, hors ligne ; voir list_ai_providers), et range la transcription dans le \
             projet : segments et mots horodatés, en temps du média. Peut prendre du temps (environ le dixième de la \
             durée du média avec un petit modèle). Un seul Ctrl+Z. Renvoie la langue, le nombre de segments et le \
             début du texte.",
            json!({
                "media_id": id("Média à transcrire"),
                "language": { "type": "string", "description": "Langue parlée (fr, en…) ; par défaut celle des réglages, sinon détectée" },
            }),
            &["media_id"],
        ),
        tool(
            "get_transcript",
            "La transcription d'un média (transcribe_media) : segments avec leur texte, et leurs mots avec `words`. \
             Avec `media_id` : temps du média. Avec `clip_id` : seulement ce que montre le clip, en temps de la \
             séquence (null pour un clip à l'envers ou à rampe de vitesse), prêt pour remove_ranges ou add_marker.",
            json!({
                "media_id": id("Média"),
                "clip_id": id("Clip (à la place du média) : temps de la séquence"),
                "words": { "type": "boolean", "description": "Inclure chaque mot et son temps (défaut : non)" },
            }),
            &[],
        ),
        tool(
            "subtitles_from_transcript",
            "Sous-titres automatiques : les répliques de ce que montre le clip, tirées de la transcription de son média, \
             posées comme add_subtitles (deux lignes de 42 caractères au plus, une longue phrase coupée aux mots ; \
             nouvelle piste « Sous-titres » ou `track_id` ; `style`). Un seul Ctrl+Z.",
            json!({
                "clip_id": id("Clip dont on sous-titre la parole"),
                "track_id": id("Piste vidéo où les poser ; par défaut une nouvelle piste"),
                "style": { "type": "object", "additionalProperties": value("Valeur"), "description": "Propriétés de texte, comme add_subtitles" },
            }),
            &["clip_id"],
        ),
        tool(
            "delete_transcript_words",
            "Montage par le texte : retire du montage les mots que fait entendre un clip, comme on efface du texte — \
             tics (« euh »), phrase ratée, redite. Désigner les mots par `text` (première occurrence, sans casse ni \
             ponctuation, éventuellement sur plusieurs segments) ou par `words` (places données par get_transcript \
             avec `words`). Image et son reculent ensemble sur toutes les pistes (remove_ranges), en un seul Ctrl+Z. \
             Demande une transcription avec le temps des mots (transcribe_media).",
            json!({
                "clip_id": id("Clip qui fait entendre ces mots"),
                "text": { "type": "string", "description": "Les mots à retirer, ex. \"euh\" ou \"je veux dire\"" },
                "words": {
                    "type": "array",
                    "description": "À la place de `text` : les mots par leur place {segment, word} (à partir de 0)",
                    "items": {
                        "type": "object",
                        "properties": { "segment": { "type": "integer" }, "word": { "type": "integer" } },
                        "required": ["segment", "word"],
                    },
                },
                "padding": secs("Marge retirée autour des mots, sans toucher aux mots voisins (0,05 par défaut)"),
            }),
            &["clip_id"],
        ),
        tool(
            "reframe_sequence",
            "Recadre une séquence (16:9) vers un format plus étroit pour les réseaux : crée une nouvelle séquence \
             « <nom> 9:16 » de même hauteur, qui montre la séquence d'origine (précomposition, son compris) et dont \
             la position suit le sujet de gauche à droite : là où l'image bouge et contraste, sur la vidéo du dessus, \
             lissé dans chaque plan et qui saute aux coupes. Le résultat est une animation de `position` ordinaire, \
             retouchable (set_clip_animation). Hors ligne, sans modèle. Un seul Ctrl+Z. Renvoie la nouvelle séquence.",
            json!({
                "sequence_id": id("Séquence à recadrer (par défaut la principale)"),
                "aspect": { "type": "string", "description": "Format voulu, « largeur:hauteur » : 9:16 (défaut), 4:5, 1:1" },
                "smoothing": secs("Lissage du mouvement du cadre (1 par défaut ; plus grand = plus calme)"),
            }),
            &[],
        ),
        tool(
            "remove_background",
            "Supprime l'arrière-plan d'un clip vidéo : chaque image qu'il montre passe par le détoureur des réglages \
             (programme local, voir list_ai_providers), les masques lissés dans le temps deviennent une vidéo de \
             cache (FFV1, à côté du média) posée sur une piste « Détourage » juste au-dessus du clip, et le clip \
             passe en cache luma (`matte`) : seul le sujet reste visible, les pistes du dessous apparaissent \
             derrière. Long : une exécution du programme par image. Un seul Ctrl+Z.",
            json!({ "clip_id": id("Clip vidéo à détourer") }),
            &["clip_id"],
        ),
        tool(
            "generate_media",
            "Génère une image, une voix, une musique ou une vidéo d'après une demande en texte, par l'API externe \
             décrite dans les réglages de l'IA (voir list_ai_providers : souvent payante, à n'utiliser que si \
             l'utilisateur l'a demandé), puis l'importe comme un média ordinaire (fichier rangé dans le dossier \
             « genere » à côté du projet). Ne pose pas de clip : utiliser ensuite add_clip. Un seul Ctrl+Z.",
            json!({
                "kind": { "type": "string", "enum": ["image", "voice", "music", "video"], "description": "Ce qu'il faut générer" },
                "prompt": { "type": "string", "description": "La demande : description de l'image, texte à dire, style de musique…" },
            }),
            &["kind", "prompt"],
        ),
        tool(
            "detect_scene_cuts",
            "Repère les changements de plan dans les clips vidéo de la séquence (les couleurs de l'image changent d'un \
             coup ; seuil adaptatif, qui ne se laisse pas tromper par un plan qui bouge), sans rien changer : instant \
             de la séquence où commence chaque nouveau plan, clip concerné, force de la coupe (0 à 1). Les bords des \
             clips ne sont pas des coupes. Hors ligne, sans modèle ; environ une seconde de calcul par minute de vidéo.",
            json!({
                "sequence_id": id("Séquence (par défaut la principale)"),
                "threshold": { "type": "number", "description": "Différence de couleurs minimale pour une coupe, de 0.05 à 1 (0.3 par défaut ; plus bas trouve les fondus plus doux, et plus de fausses coupes)" },
                "min_shot": secs("Plan le plus court accepté (0,5 par défaut)"),
            }),
            &[],
        ),
        tool(
            "split_at_scene_cuts",
            "Repère les changements de plan comme detect_scene_cuts, puis coupe les clips à chacun (split_clip : le \
             son lié est coupé avec l'image), ou pose un repère « Plan » à chacun avec `as_markers`. Un seul Ctrl+Z.",
            json!({
                "sequence_id": id("Séquence (par défaut la principale)"),
                "threshold": { "type": "number", "description": "Différence de couleurs minimale pour une coupe, de 0.05 à 1 (0.3 par défaut ; plus bas trouve les fondus plus doux, et plus de fausses coupes)" },
                "min_shot": secs("Plan le plus court accepté (0,5 par défaut)"),
                "as_markers": { "type": "boolean", "description": "Poser des repères au lieu de couper (défaut : non)" },
            }),
            &[],
        ),
        tool(
            "list_effect_presets",
            "Liste les préréglages d'effets enregistrés (save_effect_preset) : nom, libellé, type de piste (video ou \
             audio) et effets qu'ils posent.",
            none.clone(),
            &[],
        ),
        tool(
            "save_effect_preset",
            "Enregistre la pile d'effets d'un clip (effets, réglages, images clés) sous un nom, pour la réappliquer \
             ailleurs avec apply_effect_preset. Un préréglage du même nom est remplacé. Dans \
             %APPDATA%\\Kino\\effect_presets\\<name>.json.",
            json!({
                "clip_id": id("Clip dont on enregistre les effets"),
                "name": { "type": "string", "description": "Identifiant : minuscules, chiffres et _, ex. \"look_chaud\"" },
                "label": { "type": "string", "description": "Nom affiché (par défaut le nom)" },
                "description": { "type": "string", "description": "Une phrase sur ce que fait le préréglage" },
            }),
            &["clip_id", "name"],
        ),
        tool(
            "apply_effect_preset",
            "Pose un préréglage d'effets sur des clips du même type de piste, à la suite de leurs effets (ou à leur \
             place avec `replace`), en un seul Ctrl+Z. Les images clés après la fin d'un clip plus court sont \
             laissées de côté.",
            json!({
                "name": { "type": "string", "description": "Nom donné par list_effect_presets" },
                "clip_ids": { "type": "array", "items": { "type": "integer" }, "description": "Clips qui le reçoivent" },
                "replace": { "type": "boolean", "description": "Retirer d'abord les effets de ces clips (défaut : non)" },
            }),
            &["name", "clip_ids"],
        ),
        tool(
            "import_srt",
            "Importe un fichier de sous-titres .srt : chaque réplique devient un clip de texte, comme \
             add_subtitles (mêmes options `track_id`, `sequence_id`, `style`). `offset` décale toutes les \
             répliques (secondes, négatif pour avancer ; celles qui tomberaient avant 0 sont écartées). Renvoie la \
             piste, le nombre de répliques et les identifiants des clips.",
            json!({
                "path": { "type": "string", "description": "Chemin du fichier .srt (UTF-8)" },
                "offset": secs("Décalage ajouté à chaque réplique"),
                "track_id": id("Piste vidéo où les poser ; par défaut une nouvelle piste « Sous-titres »"),
                "sequence_id": id("Séquence ; par défaut la séquence principale"),
                "style": { "type": "object", "additionalProperties": value("Valeur"), "description": "Comme pour add_subtitles" },
            }),
            &["path"],
        ),
        tool(
            "export_srt",
            "Écrit les clips de texte d'une piste dans un fichier .srt (dans l'ordre, le texte de chaque clip à \
             son début). Renvoie le chemin et le nombre de répliques.",
            json!({
                "track_id": id("Piste dont les textes deviennent les répliques"),
                "path": { "type": "string", "description": "Fichier .srt à écrire (remplacé s'il existe)" },
            }),
            &["track_id", "path"],
        ),
        tool(
            "track_point",
            "Suit un point d'un clip vidéo image par image (corrélation sur les images du média, précise sous le \
             pixel), puis pose le résultat en images clés, en un seul Ctrl+Z : `apply: \"clip\"` fait suivre le point \
             à un autre clip (titre, image… : sa position garde l'écart du départ), `\"stabilize\"` stabilise le clip \
             suivi (le point reste immobile à l'écran), `\"mask\"` fait suivre un masque (son centre, ou tout son \
             tracé), `\"none\"` (défaut) ne fait que mesurer. Choisir un point contrasté (un coin, une tache), pas une \
             zone unie ; regarder l'image avec render_frame d'abord. Le suivi s'arrête où le point est perdu (`lost_at`). \
             Renvoie le nombre d'images suivies et quelques positions (toutes avec `all_samples`).",
            json!({
                "clip_id": id("Clip vidéo à suivre"),
                "point": { "type": "object", "properties": { "x": { "type": "number" }, "y": { "type": "number" } }, "required": ["x", "y"], "description": "Le point, en pixels de la séquence, tel que render_frame le montre à `time`" },
                "time": secs("Instant de la timeline où le point est désigné ; par défaut le début du clip"),
                "until": secs("Jusqu'où suivre ; par défaut la fin du clip. Avant `time` : à rebours"),
                "apply": { "type": "string", "enum": ["none", "clip", "stabilize", "mask"], "description": "Où poser le suivi (défaut none)" },
                "target_clip_id": id("Pour apply clip : le clip qui suit ; pour apply mask : le clip qui porte le masque (défaut : le clip suivi)"),
                "mask_id": id("Pour apply mask : le masque qui suit"),
                "patch": { "type": "integer", "minimum": 2, "maximum": 100, "description": "Demi-côté du motif reconnu, en pixels du média (défaut 15 : un carré de 31)" },
                "search": { "type": "integer", "minimum": 1, "maximum": 200, "description": "Déplacement maximal d'une image à l'autre, en pixels du média, au-delà du mouvement prévu (défaut 32)" },
                "all_samples": { "type": "boolean", "description": "Rendre la position de chaque image (défaut : une sur dix)" },
            }),
            &["clip_id", "point"],
        ),
        tool(
            "render_frame",
            "Compose l'image d'une séquence à un instant (pistes, effets, transitions) et l'écrit en PNG ; \
             renvoie son chemin, sa taille et les avertissements (média illisible, effet inconnu…). Sert à \
             vérifier le résultat d'un montage en regardant l'image.",
            json!({
                "time": secs("Instant sur la timeline, aligné sur la grille d'images"),
                "sequence_id": id("Séquence ; par défaut la séquence principale"),
                "scale": { "type": "number", "description": "Réduction de l'image (0,5 = moitié de côté) ; 1 par défaut, de 0 à 4" },
                "path": { "type": "string", "description": "Fichier .png à écrire ; par défaut dans le dossier temporaire" },
            }),
            &["time"],
        ),
        tool(
            "contact_sheet",
            "Planche-contact : `count` images régulièrement réparties dans une plage de la séquence, côte à côte \
             sur un seul PNG (de gauche à droite, puis de haut en bas). Renvoie son chemin, les instants de chaque \
             image dans l'ordre (`times`) et les avertissements. Pour juger d'un coup d'œil le rythme, les couleurs \
             ou la suite des plans, au lieu de plusieurs render_frame.",
            json!({
                "start": secs("Début de la plage ; 0 par défaut"),
                "end": secs("Fin de la plage ; fin de la séquence par défaut"),
                "count": { "type": "integer", "description": "Nombre d'images, de 1 à 48 ; 12 par défaut" },
                "columns": { "type": "integer", "description": "Images par ligne, de 1 à 12 ; 4 par défaut" },
                "tile_width": { "type": "integer", "description": "Largeur de chaque image en pixels, de 1 à 960 ; 320 par défaut" },
                "sequence_id": id("Séquence ; par défaut la séquence principale"),
                "path": { "type": "string", "description": "Fichier .png à écrire ; par défaut dans le dossier temporaire" },
            }),
            &[],
        ),
        tool(
            "timeline_summary",
            "Résumé court d'une séquence en texte : réglages et durée, puis chaque piste (V1, V2… puis A1…) avec \
             ses clips dans l'ordre (identifiant, début → fin, durée, source, point d'entrée, effets, liaison), les \
             trous entre eux, les transitions et les repères. Plus léger que get_project pour se repérer.",
            json!({ "sequence_id": id("Séquence ; par défaut la séquence principale") }),
            &[],
        ),
        tool(
            "get_playhead",
            "La tête de lecture de l'application (séquence principale) : `time` en secondes, `frame` (numéro de \
             l'image), `playing`. Seulement quand Kino est ouvert : c'est l'endroit que l'utilisateur regarde.",
            none.clone(),
            &[],
        ),
        tool(
            "set_playhead",
            "Place la tête de lecture de l'application (séquence principale), alignée sur l'image la plus proche \
             et ramenée dans la séquence ; l'utilisateur voit l'image à cet endroit. Renvoie l'instant retenu. \
             Seulement quand Kino est ouvert.",
            json!({ "time": secs("Instant sur la timeline") }),
            &["time"],
        ),
        tool(
            "get_selection",
            "Les clips choisis par l'utilisateur dans la timeline (`clip_ids`). Seulement quand Kino est ouvert. \
             Quand l'utilisateur dit « ce clip » ou « ceux-là », c'est d'eux qu'il parle.",
            none.clone(),
            &[],
        ),
        tool(
            "select_clips",
            "Choisit des clips de la séquence principale dans la timeline (remplace le choix actuel ; [] pour tout \
             désélectionner), pour montrer à l'utilisateur de quoi tu parles. Ne modifie pas le projet. Seulement \
             quand Kino est ouvert.",
            json!({ "clip_ids": { "type": "array", "items": { "type": "integer" }, "description": "Identifiants de clips" } }),
            &["clip_ids"],
        ),
        tool(
            "list_export_presets",
            "Liste les préréglages d'export (id, description, extension, taille, codecs) et les encodeurs vidéo qui marchent vraiment sur cette machine (essayés, le premier est choisi par défaut).",
            none,
            &[],
        ),
        tool(
            "export",
            "Exporte une séquence dans un fichier : son mixé et images composées comme à la lecture, synchronisés. Peut prendre du temps (environ la durée de la séquence en 1080p) ; renvoie le chemin, le nombre d'images, la durée, l'encodeur et les avertissements. Un export raté ne laisse aucun fichier et n'abîme pas un fichier existant du même nom.",
            json!({
                "path": { "type": "string", "description": "Fichier à écrire, avec l'extension du préréglage (.mp4, .mov, .wav) ; un dossier pour png_sequence" },
                "preset": { "type": "string", "description": "Id d'un préréglage de list_export_presets ; youtube_1080p par défaut" },
                "sequence_id": id("Séquence ; par défaut la séquence principale"),
                "start": secs("Début de la plage exportée ; 0 par défaut"),
                "end": secs("Fin de la plage ; par défaut la fin du dernier clip"),
                "encoder": { "type": "string", "description": "Encodeur vidéo (ex. libx264, h264_nvenc) ; auto par défaut" },
            }),
            &["path"],
        ),
    ]);
    tools
}
