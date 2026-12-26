# Direction artistique : Git Medulla

## Intentions
Un atelier calme : l'interface est grise, les projets apportent la couleur. En un coup d'œil on sait quels projets on a, lesquels ont des changements repérés (savoir lesquels sont à jour attend l'étape 2), et comment les ouvrir.

## Principes
1. **Les vignettes, les aperçus de documents et les pages du lecteur sont les seules choses très colorées ou claires.** Le reste est monochrome ; le laiton (`accent`) et le rouge (`DANGER`) restent en liserés et petits textes. **Exception voulue par Dorian** : les post-its d'équipe, en six teintes sourdes, décoratives (aucun sens porté par la couleur). Ils imitent de vrais post-its (papier à peine incliné, texte droit, ombre, coin plié) ; avec le livre ouvert du lecteur PDF, ce sont les seules imitations de papier. **Verre dépoli voulu par Dorian** : l'image du projet, floutée et assombrie, passe derrière les projets récents, la page d'un projet et le bas des vignettes.
2. **Un état = une forme, jamais la couleur seule.** L'icône seule est permise si chaque état a une forme distincte, avec bulle et nom accessible, et si les mots restent atteignables (fiche, page du projet). Les erreurs et ce qui demande une action (« Moteur introuvable ») gardent leur mot, comme les messages et les confirmations.
3. **Mots du quotidien** : Récupérer, Envoyer, Réserver / Libérer, Version. Jamais les noms des commandes Git dans l'interface.
4. **Lire avant d'agir** : à l'étape 1, rien n'est écrit dans les projets. Les boutons et onglets des étapes futures sont masqués, pas grisés.
5. **Clavier d'abord possible** : tout est atteignable, le focus est toujours visible.
6. **Un message d'erreur dit quoi faire** ; le détail technique est replié et copiable.

## Ce qui vient de WorkTable
- Thème Monochrome : fonds, surfaces, filets, texte, bleu des liens (`tokens.rs` donne fichier et ligne).
- Polices : titres Inter Bold, interface Ubuntu, texte Inter, code Hack.
- Barre latérale en pilule flottante, sélection en pastille claire ; pilule ⚙️ en bas.
- Depuis l'étape 2 : pilule Compte en haut à gauche, écran de connexion et panneau Compte, avec l'avatar GitHub.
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
| Changement de page | aucune transition | 300 ms ease-in-out avec flou | demande de Dorian ; les panneaux superposés restent à 0,14 s |
| Lecture d'un PDF | non repris | livre ouvert, pli et ombre, page qui tourne en 450 ms sans flou | demande de Dorian |
| Bouton destructif | texte terracotta | liseré et texte `DANGER`, icône, séparé | distinction nette |

## Ce qui n'est pas repris
Logo et raton laveur, galerie d'onglets, détachement d'onglets, heure en haut à droite, « Ne pas déranger », secousses et vague des panneaux, pastille liquide animée hors barre latérale et onglets, bulles d'autres comptes et import d'une image de profil, onglets mail, calendrier, HyperPlanning et Blueprint, toute donnée ou tout identifiant.

## Identité propre
- Laiton discret pour « il y a du nouveau » et la tuile choisie.
- La bibliothèque est une suite d'**étagères** : dernières versions en cartes larges, projets récents (un grand, puis des jaquettes), tous les projets. La jaquette montre toujours le nom et l'état en icônes ; les images dominent.
- La page d'un projet tient **sans onglet** : bande du projet (image portant le nom, état et faits, « Ouvrir »), documents en pages A4, post-its, puis dernières versions (graphe compact, agrandissable en superposition).
- Une icône dessinée pour le Hub (voir `noms-et-icones.md`), sans logo Unreal, Epic ou GitHub. Les maquettes utilisent une icône « maison » provisoire.

## Lecteur PDF
Un livre ouvert posé sur le fond : deux pages à plat, un pli et une ombre discrets, et pour seul mouvement la page qui tourne. L'effet ne doit jamais gêner la lecture : texte droit, ombres dans les marges, une seule page quand la fenêtre est trop petite, pas d'animation si le système demande de réduire les mouvements. Détails dans `composants.md`, « Lecteur ».

## Échelle des tailles et des espaces
Validée par Dorian. Valeurs déclarées une seule fois dans `crates/hub-app/src/theme.rs` ; aucune autre dans les écrans. Appliquée à la page projet et au panneau Récupérer ; les autres écrans suivent.

**Textes**, depuis 14, × racine du nombre d'or (1,272) à chaque cran :

| Catégorie | Taille | Usage |
|---|---|---|
| Détail | 11 | date, poids, chemin, auteur |
| Corps | 14 | phrases, boutons, noms dans les listes |
| Section | 18 | titre d'un bloc, avec une icône de 21 |
| Panneau | 23 | titre d'un panneau |
| Page | 37 | grand titre |
| Nom sur l'image | 59, 47, 37, 29 ou 23 | la plus grande qui tient |

**Espaces**, × nombre d'or (1,618) à chaque cran : 3 (nom et détail), 5 (icône et texte), 8 (même groupe), 13 (marge d'un bloc), 21 (entre deux blocs), 34 (entre deux parties), 55 (vide autour d'un message).

**Le reste** : ligne ou bouton 34, ligne à deux textes 55 ; icônes 13 ou 21 ; arrondis 8, 13 (5 et 21 si besoin) ; deux colonnes 62 % / 38 % ; image du projet 466 × 178 (étroit 322 × 123), soit le carré du nombre d'or. Le carré « Ouvrir » (89, étroit 71) et les deux boutons empilés deux fois plus longs (178 × 89, étroit 142 × 71) gardent les proportions choisies par Dorian. Hors échelle : traits, anneau de focus, points du graphe et miniatures de documents, qui imitent une page.

## Tailles d'écran
- Référence : 1024 × 640 (panneau des dernières versions et grand format + jaquettes des récents visibles sans défiler, calculé).
- **Écart à la mise en page WorkTable, à valider** : ni la bibliothèque ni les versions en grand n'ont de colonne gauche `SIDE_W` ; la bibliothèque a des filtres en pastilles et un menu « Dossiers » dans l'en-tête, et un seul panneau, celui des dernières versions. La page projet n'a ni colonne gauche ni en-tête : son nom est sur l'image, dans une bande en haut, avec le retour. Cette page n'a pas d'en-tête à onglets.
- Windows à 150 % : une fenêtre de 1024 × 640 pixels physiques ne fait que 683 × 427 points. Sous 900 points de large, les cartes rétrécissent, la recherche se replie, la page projet s'empile et défile sous l'en-tête, le panneau Réglages garde 5 % de marge sur les côtés et 6 % en haut et en bas au lieu de 16 % (**écart à la règle 9, à valider**).
- Fenêtre minimale proposée : 683 × 427 points.

## Étape 1 : points de vigilance pour le code
- Les « Dernières versions » (bibliothèque et page projet) demandent de lire le journal Git (lecture seule, mêmes précautions que l'état) et « Projets récents » demande de mémoriser la dernière ouverture dans la configuration de la machine : **ni l'un ni l'autre n'est dans `docs/plan-etape-1.md`**.
- **Les post-its écrivent dans le projet**, alors que l'étape 1 n'écrit rien (principe 4, plan : « Rien n'est écrit dans `.hub/` ») et ne sait pas Envoyer : à trancher avant le code.
- Lire l'état Git sans écrire : `git --no-optional-locks status`. Pas de `fetch` (il écrit dans `.git`) : « Nouveautés déjà repérées » reflète la dernière récupération faite hors du Hub, la date est affichée et « Serveur non vérifié » l'accompagne.
- Ouvrir un projet dans Unreal peut écrire dans le projet : c'est l'éditeur, pas le Hub.
- Scan, tailles, rendu PDF et décodage d'image dans des fils à part, avec progression et annulation.
