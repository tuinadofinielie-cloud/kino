# Idées hors du jalon en cours

- `kind` facultatif à l'import : ffprobe sait déjà si c'est une vidéo, un son ou une image.
- Vidéos à cadence variable : lire la liste des horodatages pour trouver l'image exacte.
- `ffmpeg-sidecar` ou équivalent pour télécharger ffmpeg au premier lancement (jalon 9).
- Tests d'images plus rapides : un seul processus ffmpeg qui sort plusieurs images.
- Option « ce clip seul » sur `move_clip`/`trim_clip` pour agir sur un clip lié sans le détacher (Alt-clic).
- Signaler un groupe image/son désynchronisé (même média, `source_in` différents à un même instant).
- Transition sur un seul bord de clip (fondu depuis le noir) sans passer par des images clés d'opacité.
- `set_transition` pour changer durée, place ou réglages sans retirer puis reposer.
- `set_marker` (renommer, déplacer, recolorer) ; exporter les repères de séquence en chapitres (MP4, YouTube).
- `paste_clips` : coller plusieurs clips (et leurs liaisons) en gardant leurs écarts et leurs pistes relatives.
- Undo par partage de structure (`Arc` sur les pistes ou les clips, copie à l'écriture) pour un historique sans plafond.
- `relink_media` sur tout un dossier : retrouver d'un coup les médias manquants par leur nom de fichier.
- Flou gaussien rapide pour les grands rayons : réduire l'image, flouter, agrandir (96 ms à rayon 200 en 1080p).
- Option de flou qui déborde du cadre du clip (agrandir le calque d'un rayon avant l'effet).
- Courbes à points libres (et par composante à la fois) : type de paramètre « liste de points » dans les manifestes.
- Incrustation : choix de la couleur à la pipette dans la visionneuse, nettoyage du masque (érosion, flou du bord).
