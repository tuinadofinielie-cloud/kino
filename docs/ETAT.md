# État du travail

_Mis à jour après chaque commit._

- **Jalon en cours** : 2 (fondations du modèle et rendu GPU), partie 2a.
- **Étape en cours** : 2b.2 (socle wgpu). Fait en 2b : 2b.1 (espace de couleur des médias). Partie 2a terminée : Faites : 2a.1 (format 2, séquences multiples),
  2a.2 (`Value` typé, Bézier), 2a.3 (`Clip.source` : média, séquence sans boucle, générateur), 2a.4 (`Clip.props`),
  2a.5 (`Clip.speed`), 2a.6 (`Clip.link` : clips liés, `audio_track_id` sur `add_clip`),
  2a.7 (`Track.transitions`, poignées vérifiées),
  2a.8 (repères de séquence et de clip),
  2a.9 (`ripple_delete`, `insert_clip`, `duplicate_clip`, `paste_clip`),
  2a.10 (chemins relatifs, `relink_media`, historique plafonné à 200, mesures dans `DECISIONS.md`).
- **Fait** : jalon 1 (`kino-media`), étiquette `jalon-1`. Mise en place du mode autonome (docs/, rustfmt, CI).
- **Prochaine action** : étape 2b.2 de `docs/plans/jalon-2.md` (plan 2b détaillé) : crate `kino-render`, appareil wgpu
  sans fenêtre, texture RGBA16F linéaire prémultipliée, relecture sRGB, PNG.
- **Points ouverts** :
  - Le workflow `.github/workflows/ci.yml` n'a jamais tourné (pas de dépôt distant).
  - Le code du jalon 1 n'a pas été lancé sous Linux.
