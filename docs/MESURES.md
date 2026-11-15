# Mesures

Budgets du principe 6 et mémoire de l'undo (principe 10). Pour mesurer :

```
cargo run --release -p kino-app --example mesures
```

Le programme construit un projet de 500 clips (40 prises, 200 clips vidéo dont la moitié avec un effet, leurs
200 sons liés, 100 couleurs unies à l'opacité animée), mesure, affiche le tableau et sort en erreur si un budget
est dépassé. Une régression de plus de 20 % par rapport à la dernière ligne ci-dessous se corrige avant d'avancer.

## 2026-11-15 : fin du jalon 3 (machine d'Elix : Quadro P1000 en Vulkan, build `--release`)

| Mesure | Résultat | Budget |
|---|---|---|
| Une étape d'undo (copie du projet de 500 clips) | 259 Ko | quelques Mo |
| Historique plein (200 étapes) | 50,7 Mo | < 400 Mo |
| Ouvrir le projet (500 clips, fichier de 272 Ko) | 5,0 à 6,7 ms | < 1000 ms |
| Enregistrer le projet | 4,7 à 6,1 ms | — |
| Appliquer une commande (`Editor`) | 0,30 ms | < 5 ms |
| Commande par la session, instantané reçu | 0,51 ms | < 5 ms |
| Image de l'interface, 500 clips visibles (calcul et mise en page) | 2,96 ms | < 16 ms |
| Image 1080p composée (4 calques, flou gaussien, luminosité) | 10,7 ms | < 16 ms |
| Même image en aperçu moitié | 2,6 ms | < 16 ms |

Conclusion pour l'undo : 259 Ko par étape, loin des « quelques Mo » qui imposeraient le partage de structure
(`Arc` par piste). La copie entière reste ; le plafond de 200 étapes borne l'historique à environ 50 Mo.

Non mesuré ici : le décodage des vidéos (ffmpeg en sous-processus, des dizaines de ms par image) ; la lecture
temps réel, avec un décodeur qui reste ouvert, est l'objet du jalon 4.
