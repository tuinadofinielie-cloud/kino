# État du travail

_Mis à jour après chaque commit._

- **Jalon en cours** : 2 (fondations du modèle et rendu GPU), partie 2a.
- **Étape en cours** : 2a.2 (valeurs typées, Bézier). 2a.1 est faite : `format_version` 2, migration v1 → v2,
  séquences multiples, outils MCP `add_sequence`, `remove_sequence`, `set_sequence`.
- **Fait** : jalon 1 (`kino-media`), étiquette `jalon-1`. Mise en place du mode autonome (docs/, rustfmt, CI).
- **Prochaine action** : étape 2a.2 de `docs/plans/jalon-2.md` (type `Value`, `Param` typé, interpolation de Bézier).
- **Points ouverts** :
  - README pas encore mis à jour pour les séquences (à faire avec 2a.2).
  - Descriptions d'outils MCP de `tools.rs` : des suites d'espaces parasites dans trois textes (import_media, add_clip, move_clip) à nettoyer.
  - Le workflow `.github/workflows/ci.yml` n'a jamais tourné (pas de dépôt distant).
  - Le code du jalon 1 n'a pas été lancé sous Linux.
