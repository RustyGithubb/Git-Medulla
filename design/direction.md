# Direction artistique : UE Hub (nom provisoire)

## Intentions
Un atelier calme : l'interface est grise, les projets apportent la couleur. En un coup d'œil on sait quels projets on a, lesquels ont des changements repérés (savoir lesquels sont à jour attend l'étape 2), et comment les ouvrir.

## Principes
1. **Les vignettes sont les seules choses très colorées.** Le reste est monochrome ; le laiton (`accent`) et le rouge (`DANGER`) restent en liserés et petits textes.
2. **Un état = une icône + une phrase ou un mot.** Jamais la couleur seule.
3. **Mots du quotidien** : Récupérer, Envoyer, Réserver / Libérer, Version. Jamais les noms des commandes Git dans l'interface.
4. **Lire avant d'agir** : à l'étape 1, rien n'est écrit dans les projets. Les boutons et onglets des étapes futures sont masqués, pas grisés.
5. **Clavier d'abord possible** : tout est atteignable, le focus est toujours visible.
6. **Un message d'erreur dit quoi faire** ; le détail technique est replié et copiable.

## Ce qui vient de WorkTable
- Thème Monochrome : fonds, surfaces, filets, texte, bleu des liens (`tokens.rs` donne fichier et ligne).
- Polices : titres Inter Bold, interface Ubuntu, texte Inter, code Hack.
- Barre latérale en pilule flottante, sélection en pastille claire ; pilule ⚙️ en bas.
- En-tête sur-titre + grand titre, colonnes `pane_columns` avec colonne gauche de 260 px.
- Barre de titre, option « Fusionner avec le système », styles Windows et macOS Custom (règle 12).
- Matière de fenêtre (opaque, transparent, verre, aquarelle) et synchro Entraille (règle 13).
- Réglages en panneau superposé, tuiles et interrupteurs encadrés (`matiere.rs`), fondu de 0,14 s.

## Ce qui change
| Sujet | WorkTable | Hub | Raison |
|---|---|---|---|
| Accent | terracotta `#D06A4E` | laiton `#C9B27C` | identité propre |
| Texte secondaire | `#8C8C8C` | `#B0B0B0` | 4,21:1 au survol |
| Texte discret | `#555555` | `#9C9C9C` | 2,21 à 2,59:1 |
| Liseré des contrôles | `#2A2A2A` | `#787878` | moins de 3:1 |
| Focus clavier | pas d'anneau commun | anneau 2 px `TEXT`, écart 2 px | exigence du cahier des charges |
| Fond des panneaux | couleur fixe `#1C1C1C` (`search.rs:376`) | `SURFACE` du thème | règle 11 |
| Voile du fond flouté | coins carrés (`search.rs:366`) | `titlebar::window_corner` | règle 12 |
| Bouton destructif | texte terracotta | liseré et texte `DANGER`, icône, séparé | distinction nette |

## Ce qui n'est pas repris
Logo et raton laveur, galerie d'onglets, détachement d'onglets, heure en haut à droite, « Ne pas déranger », secousses et vague des panneaux, pastille liquide animée hors barre latérale et onglets, pilule Compte (elle arrivera à l'étape 2), onglets mail, calendrier, HyperPlanning et Blueprint, toute donnée ou tout identifiant.

## Identité propre
- Laiton discret pour « il y a du nouveau » et la tuile choisie.
- La **carte de projet** est l'élément signature : grande vignette 16:9, nom, une ligne de faits, badges en toutes lettres.
- Une icône dessinée pour le Hub (voir `noms-et-icones.md`), sans logo Unreal, Epic ou GitHub. Les maquettes utilisent une icône « maison » provisoire.

## Tailles d'écran
- Référence : 1024 × 640 (colonne gauche 260 px, deux colonnes de cartes).
- Windows à 150 % : une fenêtre de 1024 × 640 pixels physiques ne fait que 683 × 427 points. Sous 900 points de large, la colonne gauche devient une rangée de filtres, la page projet s'empile et défile, le panneau Réglages garde 5 % de marge au lieu de 16 % (**écart à la règle 9, à valider**).
- Fenêtre minimale proposée : 683 × 427 points.

## Étape 1 : points de vigilance pour le code
- Lire l'état Git sans écrire : `git --no-optional-locks status`. Pas de `fetch` (il écrit dans `.git`) : « Nouveautés déjà repérées » reflète la dernière récupération faite hors du Hub, la date est affichée et « Serveur non vérifié » l'accompagne.
- Ouvrir un projet dans Unreal peut écrire dans le projet : c'est l'éditeur, pas le Hub.
- Scan, tailles, rendu PDF et décodage d'image dans des fils à part, avec progression et annulation.
