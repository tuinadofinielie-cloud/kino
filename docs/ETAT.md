# État du travail

_Mis à jour après chaque commit._

- **Jalon en cours** : 2 (fondations du modèle et rendu GPU), partie 2a.
- **Étape en cours** : 2a.9 (montage courant). Faites : 2a.1 (format 2, séquences multiples),
  2a.2 (`Value` typé, Bézier), 2a.3 (`Clip.source` : média, séquence sans boucle, générateur), 2a.4 (`Clip.props`),
  2a.5 (`Clip.speed`), 2a.6 (`Clip.link` : clips liés, `audio_track_id` sur `add_clip`),
  2a.7 (`Track.transitions`, poignées vérifiées),
  2a.8 (repères de séquence et de clip),
  2a.9 en partie (`ripple_delete`, `insert_clip`).
- **Fait** : jalon 1 (`kino-media`), étiquette `jalon-1`. Mise en place du mode autonome (docs/, rustfmt, CI).
- **Prochaine action** : fin de l'étape 2a.9 (`duplicate_clip`, `paste_clip` : copie d'un clip, effets, propriétés
  et repères compris, avec de nouveaux identifiants).
- **Points ouverts** :
  - Le workflow `.github/workflows/ci.yml` n'a jamais tourné (pas de dépôt distant).
  - Le code du jalon 1 n'a pas été lancé sous Linux.
  - Étapes à venir qui créent des clips (2a.9 : `paste_clip`, `duplicate_clip`) : décider si la copie reste liée.
