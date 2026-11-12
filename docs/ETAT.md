# État du travail

_Mis à jour après chaque commit._

- **Jalon en cours** : 2 (fondations du modèle et rendu GPU), partie 2a.
- **Étape en cours** : 2a.3 (source d'un clip). Faites : 2a.1 (`format_version` 2, migration v1 → v2, séquences
  multiples) et 2a.2 (`Value` typé dans `value.rs`, images clés sur nombre/point/couleur, `Interp::Bezier`).
- **Fait** : jalon 1 (`kino-media`), étiquette `jalon-1`. Mise en place du mode autonome (docs/, rustfmt, CI).
- **Prochaine action** : étape 2a.3 de `docs/plans/jalon-2.md` (source d'un clip : média, séquence avec refus
  des cycles, ou générateur couleur unie / texte / calque d'effets).
- **Points ouverts** :
  - Le workflow `.github/workflows/ci.yml` n'a jamais tourné (pas de dépôt distant).
  - Le code du jalon 1 n'a pas été lancé sous Linux.
