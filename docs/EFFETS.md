# Écrire un effet ou une transition

Un effet est un dossier contenant deux fichiers. Le nom du dossier est le nom de l'effet : des minuscules, des
chiffres et `_`, en commençant par une lettre (`gaussian_blur`, `dip_to_black`).

- Effets intégrés : `crates/kino-render/effects/<nom>/`. Ils sont embarqués à la compilation ; ajouter un dossier
  suffit, aucun code à toucher.
- Effets de l'utilisateur : `%APPDATA%\Kino\effects\<nom>\`, chargé par l'application et par `kino-mcp`, et tout
  dossier passé avec `--effects` (un sous-dossier par effet). Un nom déjà pris par un effet intégré est refusé.
- Effets écrits par un agent : l'outil MCP `create_effect` (nom, manifeste, shader) vérifie l'effet comme au
  chargement, puis l'écrit dans `%APPDATA%\Kino\effects\<nom>\` ; l'application ouverte le prend aussitôt.

Un effet invalide (manifeste mal écrit, shader qui ne compile pas) est écarté avec un message qui dit pourquoi ; les
autres se chargent normalement. Des exemples complets, bons et mauvais, sont dans `crates/kino-render/tests/effects/`.

## `effect.json`

```json
{
  "kind": "effect",
  "label": "Teinte",
  "description": "Remplace la couleur par une autre, en gardant la transparence.",
  "params": [
    {"name": "color", "type": "color", "default": {"r": 1, "g": 1, "b": 1}, "description": "couleur posée"},
    {"name": "amount", "type": "number", "default": 1, "min": 0, "max": 1},
    {"name": "offset", "type": "point", "default": {"x": 0, "y": 0}, "pixels": true},
    {"name": "invert", "type": "bool", "default": false},
    {"name": "mode", "type": "choice", "default": "soft", "options": ["soft", "hard"]}
  ]
}
```

| Champ | Sens |
|---|---|
| `kind` | `effect` (sur un clip ou un calque d'effets, par défaut) ou `transition` (sur une coupe) |
| `passes` | Nombre de passages du shader, de 1 (défaut) à 8 ; chacun relit le résultat du précédent (`info.pass_index` dit lequel). Ex. : flou horizontal puis vertical |
| `label` | Nom affiché, obligatoire |
| `description` | Pour l'inspecteur et les agents |
| `params[].type` | `number`, `point`, `color`, `bool`, `choice`, `lut` (chemin d'un fichier `.cube`, défaut `""` ; un seul par effet, pas dans une transition) |
| `params[].default` | Obligatoire, du bon type, dans les bornes |
| `min`, `max` | Bornes d'un nombre ; une valeur hors bornes est remplacée par le défaut au rendu, avec un avertissement |
| `options` | Valeurs permises d'un choix |
| `pixels` | Nombre ou point exprimé en pixels de la séquence : le rendu le met à l'échelle de l'image traitée (aperçu réduit) |

Un champ inconnu est une erreur (une faute de frappe ne passe pas inaperçue).

## `shader.wgsl`

Un shader de calcul WGSL, avec un point d'entrée `@compute @workgroup_size(8, 8) fn main`. Kino le fait précéder
d'un préambule (constante `PRELUDE` de `crates/kino-render/src/effects.rs`) qui déclare :

| Nom | Contenu |
|---|---|
| `src` | L'image d'entrée ; pour une transition, le clip qui s'en va |
| `next` | Transition : le clip qui arrive (pour un effet : la même image que `src`) |
| `dst` | L'image à écrire, de la même taille |
| `params` | Les paramètres du manifeste, sous leur nom : `f32`, `vec2<f32>`, `vec4<f32>` (couleur en lumière linéaire, prémultipliée), `u32` (booléen : 0 ou 1 ; choix : rang dans `options` ; table : 1 si un fichier est chargé) |
| `lut`, `lut_lookup(rgb)` | La table 3D du paramètre `lut` (texture_3d ; un texel noir sans fichier) ; `lut_lookup` y cherche une couleur sRGB de 0 à 1, interpolée entre ses huit voisins |
| `smp` | Lecture filtrée bilinéaire, bords prolongés |
| `info.size` | Taille de l'image en pixels |
| `info.time` | Secondes depuis le début du clip (ou de la transition) |
| `info.progress` | Transition : avancement de 0 à 1 |
| `info.scale` | Pixels de l'image par pixel de la séquence |
| `info.pass_index` | Rang du passage en cours (0, 1…) |
| `inside(id)`, `uv_of(id)` | Le pixel est-il dans l'image ; son centre en coordonnées 0..1 |
| `premultiply`, `unpremultiply`, `luma` | Alpha, et luminance BT.709 |
| `to_srgb`, `to_linear` | Courbe sRGB, pour les réglages qui se font « à l'œil » (ex. l'inversion) |

Les images sont en lumière linéaire, alpha prémultiplié, 16 bits flottants : les valeurs peuvent dépasser 1. Dans les
messages d'erreur, les numéros de ligne comptent les lignes du préambule (le message dit combien).

```wgsl
@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (!inside(id)) {
        return;
    }
    let c = textureLoad(src, vec2<i32>(id.xy), 0);
    let tinted = vec4<f32>(params.color.rgb * c.a, c.a);
    textureStore(dst, vec2<i32>(id.xy), mix(c, tinted, params.amount));
}
```

Chaque effet intégré a un test (calcul attendu sur une mire) et une image de référence dans
`crates/kino-render/tests/reference/` ; `KINO_UPDATE_REFERENCES=1 cargo test -p kino-render` les régénère, à
faire seulement après les avoir regardées.

Attention aux mots réservés du WGSL (`from`, `type`, `loop`…) comme noms de variables ou de paramètres.
