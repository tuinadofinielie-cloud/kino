# À vérifier par Elix

Ce que seul un humain peut juger. Chaque point donne les étapes exactes.

## Son mono en stéréo (jalon 1)
Vérifié par mesure (même crête en mono et en stéréo), pas à l'oreille.
1. Importer une voix enregistrée en mono et une musique stéréo.
2. À faire quand la lecture existera (jalon 4) : écouter si la voix a le niveau attendu par rapport à la musique.

## Effets intégrés (jalon 2, 2b.5)
Vérifiés par le calcul ; reste à juger à l'œil si les réglages « tombent bien ».
1. Ouvrir les images de `crates/kino-render/tests/reference/` (`mire.png` est l'original, 128×64 : zoomer).
2. Regarder surtout `vignette.png` (forme et douceur), `sharpen.png` (liserés colorés sur les bords francs : normal
   pour un masque flou, mais à juger), `brightness_contrast.png` et `invert.png` (inversion faite en sRGB).
3. Dire ce qui paraît faux ou mal dosé ; les réglages par défaut de chaque effet sont dans son `effect.json`.

## Incrustation fond vert sur une vraie prise (jalon 2)
Vérifiée sur des couleurs pures seulement.
1. Importer une prise sur fond vert, poser `chroma_key` (réglages par défaut), puis `render_frame`.
2. Juger le bord des cheveux et le reflet vert sur la peau ; noter les réglages qui donnent le meilleur résultat.
