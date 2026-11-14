# État du travail

_Mis à jour après chaque commit._

- **Jalon en cours** : 3 (application `kino-app`, egui/eframe). Plan à écrire : `docs/plans/jalon-3.md`.
- **Fait** : jalon 1 (`kino-media`), étiquette `jalon-1`. Jalon 2 (modèle élargi, rendu GPU, effets), étiquette
  `jalon-2` : 2a.1 à 2a.10 (format 2, séquences, sources, paramètres typés, propriétés, vitesse, liaisons,
  transitions, repères, montage en décalage, copier-coller, chemins relatifs) ; 2b.1 à 2b.7 (espace de couleur,
  `kino-render`, composition, registre d'effets, quatorze effets, `list_effects` et `render_frame`, relecture,
  format 2 figé). Détails et mesures dans `DECISIONS.md`.
- **Prochaine action** : écrire `docs/plans/jalon-3.md` (vérifier eframe/egui, wgpu partagé avec `kino-render`,
  dialogues de fichiers), puis l'étape 3.1.
- **Points ouverts** :
  - Le workflow `.github/workflows/ci.yml` n'a jamais tourné (pas de dépôt distant).
  - Le code du jalon 1 n'a pas été lancé sous Linux.
  - Les tests de `kino-render` n'ont tourné que sous Windows (Quadro en Vulkan, et WARP) ; le workflow prévoit
    lavapipe sous Linux.
