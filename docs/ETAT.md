# État du travail

_Mis à jour après chaque commit._

- **Jalon en cours** : 2 (fondations du modèle et rendu GPU), partie 2a.
- **Étape en cours** : 2a.6 (liaison vidéo/audio). Faites : 2a.1 (format 2, séquences multiples),
  2a.2 (`Value` typé, Bézier), 2a.3 (`Clip.source` : média, séquence sans boucle, générateur), 2a.4 (`Clip.props`), 2a.5 (`Clip.speed`).
- **Fait** : jalon 1 (`kino-media`), étiquette `jalon-1`. Mise en place du mode autonome (docs/, rustfmt, CI).
- **Prochaine action** : étape 2a.6 de `docs/plans/jalon-2.md` (`link_clips`, `unlink_clips`, `audio_track_id` sur
  `add_clip` ; déplacer, rogner, couper, supprimer, changer la vitesse agissent sur le groupe).
- **Points ouverts** :
  - Le workflow `.github/workflows/ci.yml` n'a jamais tourné (pas de dépôt distant).
  - Le code du jalon 1 n'a pas été lancé sous Linux.
