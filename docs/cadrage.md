# Cadrage : constats et points ouverts

24 décembre 2026. Complète le cahier des charges sans le modifier.

## Constats

- **Moteur déplacé.** `~/.config/Epic/UnrealEngine/Install.ini` indique un dossier `5.7.4/` qui n'existe plus. Le Hub signalera « moteur introuvable » tant que le dossier n'est pas choisi à la main.
- **Extensions en majuscules.** Le modèle `.gitattributes` du cahier des charges ne reconnaît pas `.FBX` sous Linux. Quatre fichiers du projet test sont concernés. Le projet test utilise `*.[fF][bB][xX]` ; le Hub devra générer la même forme.
- **Serveur non vérifié.** L'étape 1 ne contacte pas le serveur : elle ne peut pas affirmer « à jour ». Voir `plan-etape-1.md`.
- **Connexion GitHub.** La documentation confirme que le device flow gère les jetons de 8 heures et leur renouvellement sans `client_secret`. Non essayé.
- **Secrets sous Linux.** Le `protect` de WorkTable y copie en clair : utiliser `keyring`.

## Points ouverts

- Validation de la direction artistique et des maquettes (rendu non vu par les agents).
- Nom et icône.
- Système principal : Windows ou Linux.
- Publication en MIT du code repris de WorkTable, qui n'a pas de licence.
- Documents : dossier `Docs/` seul ou tout le projet.
- Onglet « Réglages » d'un projet : le cahier des charges en fait un onglet, la règle 9 de Gardien DA veut un panneau. `plan-etape-1.md` l'affiche, les maquettes le masquent.
- Thèmes à garder : Monochrome seul ou ceux de WorkTable.

## Comparaison Gardien DA / inventaire

- **Deux défauts de WorkTable à ne pas recopier** : fond de panneau en couleur fixe (`search.rs:376`) et voile à coins carrés (`search.rs:366`). Vérifiés dans le code, ajoutés à l'inventaire.
- **« À jour » dans les maquettes** : impossible à affirmer à l'étape 1. Badges remplacés par « Aucun changement local » et « Serveur non vérifié ».
- **Thèmes** : les contrastes ne sont calculés que pour Monochrome. Garder les 12 thèmes demande de vérifier les 11 autres.
- **Focus clavier** : absent des éléments peints à la main de WorkTable, à ajouter partout.
