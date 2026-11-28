# À décider par Elix

Chaque question a une recommandation, suivie en attendant la réponse.

| Question | Recommandation suivie en attendant | Quand ça devient bloquant |
|---|---|---|
| Nom définitif du logiciel | Garder « Kino » comme nom de code partout (crates, fichiers `.kino`). | Jalon 9 (installateur, icône). |
| Licence du projet | Aucune licence déclarée pour l'instant (tous droits réservés par défaut). Dépendances limitées à MIT, Apache-2.0, BSD, Zlib, MPL-2.0 pour garder les deux options ouvertes. | Avant toute publication du dépôt. |
| Version de FFmpeg à distribuer | Ne rien distribuer : Kino utilise le FFmpeg installé par Elix (build Gyan « full », GPL). | Jalon 9. Un build LGPL suffirait si Kino n'est pas libre, mais sans x264 (encodeurs matériels ou OpenH264 à la place). |
| Fournisseurs d'IA externes, et qui paie | Abstraction avec un faux fournisseur pour les tests ; modèles locaux d'abord ; aucun appel payant. | Jalon 7. |
| Dépôt distant | Fait : dépôt GitHub privé, branche de travail `claude/travail` (la session ne peut pas pousser d'étiquette : Elix les pose). | — |
| Modèles de détourage (jalon 7.7) | Aucun modèle distribué ; Kino lance le programme de segmentation choisi par Elix. Préférer un modèle sous licence MIT ou Apache-2.0 ; beaucoup (RMBG 2.0, par exemple) interdisent l'usage commercial. | Avant le jalon 9 (distribution). |
| Installer `whisper-cli` pour Elix (jalon 7.4) | Non : chemin à indiquer dans Réglages → IA ; modèles Whisper (MIT) téléchargés par Elix. | Jalon 9. |
| Licences ISC et CDLA-Permissive-2.0 (`ring`, `webpki-roots`, tirés par le client HTTP de 7.8) | Acceptées : aussi permissives que MIT. | Avant toute publication. |
| Un menu « IA » dans la barre de menus | Non : les fonctions d'IA restent dans Édition, Affichage et Fichier. | Quand Elix le voudra (toutes les captures seront refaites). |
