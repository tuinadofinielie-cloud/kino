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
- Bibliothèque : revérifier les fichiers manquants quand la fenêtre reprend le focus ; bouton « tout revérifier ».
- Bibliothèque : vignette animée au survol (parcourir la vidéo en glissant la souris), tri et recherche, dossiers.
- Annulation d'un import très long (dossier de milliers de fichiers) ; barre de progression fichier par fichier.
- Timeline : bande de vignettes sur toute la longueur d'un clip vidéo ; hauteur des pistes réglable.
- Timeline : nœuds d'accessibilité (accesskit) pour les pistes et les clips, aussi utiles aux tests.
- Formes d'onde en échelle logarithmique (dB) au choix, et par canal.
- Timeline : mode « écraser » (Premiere) en option ; défilement automatique quand on glisse près du bord.
- Timeline : montage roulant (coupe entre deux clips), glissement du contenu (slip), rognage avec fermeture du trou.
- Timeline : un média lâché sous les pistes crée la piste qu'il faut ; changer de piste avec plusieurs clips choisis.
- Inspecteur : aperçu en direct pendant qu'on glisse un curseur (rendu d'un projet provisoire, sans undo).
- Manifestes d'effets : nom affiché de chaque réglage, en français et en anglais (aujourd'hui le nom technique).
- Inspecteur : réglage groupé de plusieurs clips ; ordre des effets par glisser ; effet désactivé sans le retirer.
- Inspecteur : choix de l'interpolation d'une clé (maintien, linéaire, douce, Bézier) et éditeur de courbes.
- Sélecteur de couleur en 16 bits et au-delà du blanc (valeurs > 1).
- Palette : actions récentes en tête ; chercher aussi les effets (« ajouter flou » sur le clip choisi) et les médias.
- Raccourcis : séquences de touches (J/K/L de lecture au jalon 4), profils tout faits (Premiere, Resolve).
- Fichier : épingler des projets récents ; vignette et date dans la liste ; date de la copie dans la question de récupération.
- Messages d'erreur du cœur et des fichiers traduits (codes d'erreur dans `kino-core`, texte dans `i18n`) : en
  anglais, l'interface est traduite mais un refus du cœur s'affiche encore en français.
- Rééchantillonnage de meilleure qualité que l'interpolation linéaire pour les clips ralentis ou accélérés (filtre
  sinc fenêtré), si Elix entend la différence.
- Nettoyage du cache (`%LOCALAPPDATA%\Kino\cache`) : proxys et vignettes des fichiers disparus ou modifiés, taille maximale réglable, bouton « Vider le cache » (noté en 4.6).
- Première image de la lecture plus rapide (0,4 à 1,3 s aujourd'hui) : garder les infos de ffprobe de la visionneuse,
  lancer le décodeur de la position courante dès la pause (noté en 4.8).
- Décodage par la carte (NVDEC, D3D11VA) pour lire la 4K sans proxy ; aujourd'hui 3 % des images (noté en 4.8).
- Outil MCP `write_skill` (un agent qui note une recette apprise pendant le montage), avec confirmation d'Elix dans la fenêtre Skills avant d'écrire. Écarté pour 5.8 : les skills sont les consignes d'Elix aux agents.
- Préréglages d'animation : nom affiché en anglais aussi (aujourd'hui le libellé du fichier, en français) ;
  aperçu animé au survol dans la liste de l'inspecteur ; enregistrer l'animation d'un clip comme préréglage.
- Coller une animation « en relatif » (les décalages plutôt que les valeurs), pour garder la place de chaque clip.
- Masques dans l'aperçu : dessiner un tracé au clic, déplacer sommets et poignées, voir le contour par-dessus
  l'image ; ajouter des images clés de masque depuis l'inspecteur (losange) et dans l'éditeur de courbes.
- Cache de piste pris sur une piste choisie (pas seulement celle du dessus), comme les dernières versions d'After
  Effects.
- Widget de roue de couleur dans l'inspecteur (disque et point qu'on tire) pour les paramètres `*_color` des
  roues ; parade RVB et histogramme dans la fenêtre des oscilloscopes.
- Outil MCP de mesure de l'image (niveaux min / max, luma moyenne, dominante de couleur) pour qu'un agent étalonne
  sans regarder ; chemins de LUT relatifs au projet.

- Effets audio : couper un clip copie l'effet `fade` sur les deux moitiés. Mettre `fade_out` à 0 sur la moitié
  gauche et `fade_in` à 0 sur la droite demanderait au cœur de connaître cet effet ; à reprendre avec des fondus en
  propriétés du clip si c'est gênant. Autres pistes : réverbération, limiteur, profil de bruit appris sur un
  passage choisi, égaliseur paramétrique à N bandes.

- Suivi : désigner le point d'un clic dans la visionneuse et dessiner la trajectoire par-dessus l'image ; suivre
  deux points pour la rotation et l'échelle ; lisser le résultat ; reprendre un suivi perdu à la main.
