# À décider par Elix

Chaque question a une recommandation, suivie en attendant la réponse.

| Question | Recommandation suivie en attendant | Quand ça devient bloquant |
|---|---|---|
| Nom définitif du logiciel | Garder « Kino » comme nom de code partout (crates, fichiers `.kino`). | Jalon 9 (installateur, icône). |
| Licence du projet | Aucune licence déclarée pour l'instant (tous droits réservés par défaut). Dépendances limitées à MIT, Apache-2.0, BSD, Zlib, MPL-2.0 pour garder les deux options ouvertes. | Avant toute publication du dépôt. |
| Version de FFmpeg à distribuer | Ne rien distribuer : Kino utilise le FFmpeg installé par Elix (build Gyan « full », GPL). | Jalon 9. Un build LGPL suffirait si Kino n'est pas libre, mais sans x264 (encodeurs matériels ou OpenH264 à la place). |
| Fournisseurs d'IA externes, et qui paie | Abstraction avec un faux fournisseur pour les tests ; modèles locaux d'abord ; aucun appel payant. | Jalon 7. |
| Dépôt distant | Aucun. Le workflow d'intégration continue est prêt dans `.github/workflows/`. | Quand Elix voudra pousser. |
