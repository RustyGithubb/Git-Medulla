# Composants

Dimensions en points egui. Couleurs et constantes : `tokens.rs`.

## Règles communes
| État | Rendu |
|---|---|
| Repos | selon le composant |
| Survol | fond `blend(SURFACE_HI, TEXT, 0.06)`, liseré éclairci ; curseur main |
| Appui | `blend(SURFACE_HI, TEXT, 0.10)` |
| Focus clavier | anneau 2 px `TEXT`, écart 2 px, rayon du composant + 2. Sur les éléments peints à la main aussi (`resp.has_focus()`) |
| Désactivé | texte `TEXT_DISABLED`, liseré pointillé, pas de survol, bulle qui dit pourquoi |
| Destructif | liseré et texte `DANGER` + icône + verbe précis ; au survol fond `DANGER`, texte `BG` |

## Boutons
| Variante | Hauteur | Rayon | Repos | Usage |
|---|---|---|---|---|
| Principal | 34 | 10 | fond `TEXT`, texte `BG` gras | une seule action par écran (Ouvrir dans Unreal, Scanner) |
| Secondaire | 28 | 8 | `SURFACE_HI`, liseré `CONTROL_BORDER`, marge 12 × 6 | actions courantes |
| Discret | 28 | 8 | sans fond, texte `TEXT_MUTED` | icônes : zoom, épingler, autres actions (bulle obligatoire) |
| Destructif | 28 | 8 | contour `DANGER` | étape 2 et suivantes ; rien à l'étape 1 ne supprime de fichier |

## Bibliothèque en étagères
Pas de panneau autour de la bibliothèque : étagères directement sur `BG`, le tout défile. **En-tête sur une ligne** : sur-titre + « Projets » 24, filtres en pastilles (icône + nombre), recherche, « Dossiers » (icône + nombre), « Scanner » (icône). En étroit, la recherche se replie en loupe.

**Panneau « Dernières versions »** : fond `SURFACE`, liseré `CONTROL_BORDER`, rayon 12, marge 6 / 10 / 8 ; en-tête : icône horloge (bulle « Versions connues sur cette machine »), titre, flèches ‹ ›. Chaque version est une **carte** délimitée (fond `BG`, liseré `CONTROL_BORDER`, rayon 10, `TEXT` au survol) : vignette 248 × 128, message 13, puis projet et date 11. Entrée : page du projet, versions en grand.

**Autres étagères** : titre 15 Inter Bold (menu de tri), filet `BORDER`, flèches ‹ › de 28 (désactivées en butée, non montré). « Projets récents » : grand format puis jaquettes, repères Aujourd'hui / Hier / Il y a une semaine / Plus ancien, ordre de dernière ouverture. « Tous les projets » : jaquettes à la ligne, épinglés d'abord.

**Jaquette** (176 × 256, rayon 8 ; étroit 144 × 208) : image, puis **bande pleine `BG` toujours visible** : nom (épingle devant) et rangée d'icônes d'état. Aucun texte posé sur l'image.
**Fiche** (survol, ou focus sur la jaquette ou un de ses boutons) : fond `SURFACE` sur la zone d'image ; nom, version, taille, date, **états en toutes lettres** (la légende des icônes au clavier), boutons lecture, épingler, autres actions.
**Grand format** (420 × 256 ; étroit 320 × 208) : image, bouton lecture 44 × 44 plein `TEXT` avec contour `BG` de 2 en haut à gauche (visible sans défiler), bande : nom, états, version, taille, date.

**Vignette** : `.png` du projet, sinon `Saved/AutoScreenshot.png`. Recadrage « cover » centré, fichier jamais modifié (état `#recadrage`). Sans vignette : fond `SURFACE_HI`, nom en 16 gras et « Aucune vignette » ; la bande ne répète pas le nom.

Moteur introuvable : lecture désactivée, mot gardé sur la jaquette, page accessible. Masqué : seulement dans le filtre « Masqués ».

## Icônes
SVG 16 × 16, trait 1,5, `currentColor`, sans logo de marque. Toute icône seule a une bulle (`on_hover_text`) **et** un nom accessible identique ; tout bouton à icône garde l'anneau de focus.

| Icône (forme) | Sens | Bulle / nom |
|---|---|---|
| coche | état | Aucun changement local |
| crayon + nombre | état | 3 changements locaux |
| flèche haute sur un trait | état | Versions non envoyées |
| flèche basse sur un trait, laiton | état | Nouveautés déjà repérées |
| cercle pointillé | état, filtre | Sans Git |
| triangle + mot, `DANGER` | erreur | Moteur introuvable |
| nuage | complément | Serveur non vérifié |
| épingle | état, action, filtre | Épinglé / Épingler / Désépingler |
| quatre carrés | filtre | Tous les projets : n |
| courbe de pouls | filtre | Changements repérés : n |
| œil barré / œil | filtre / action | Masqués : n / Réafficher |
| triangle de lecture | action | Ouvrir dans Unreal |
| trois points | action | Autres actions : ouvrir le dossier, masquer |
| flèche circulaire | action | Scanner les dossiers |
| dossier | dossiers | Dossiers scannés : n / Ouvrir le dossier |
| loupe | recherche | Rechercher un projet (Ctrl+F) |
| cube | métadonnée | Version du moteur |
| disque | métadonnée | Taille |
| horloge | métadonnée | Date, Modifié, Dernière récupération |
| personne | détail | Auteur |
| dièse | détail | Identifiant |
| écran | détail | Où se trouve la version |
| deux feuilles | action | Copier l'identifiant |
| fourche dessinée | étiquette + nom | Copie de travail (coche en plus : active) |
| nuage + nom, liseré pointillé | étiquette | Serveur, à la dernière récupération |
| plus / crayon / moins | fichier | Ajouté / Modifié / Supprimé |
| flèches vers les coins / vers le centre | action | Voir les versions en grand / Réduire |
| flèche haute sur un trait (note) | état | Note pas encore envoyée |
| plus / corbeille | action | Ajouter / Supprimer une note |
| chevron gauche / droite | navigation | Retour à la bibliothèque, Précédents, Suivants, Voir les versions |

Restent en toutes lettres : noms, messages de version, titres d'étagères et de panneaux, « Ouvrir » de la page projet, erreurs, confirmations, Réglages.

## Page d'un projet
Une seule page, **aucun onglet**. De haut en bas : en-tête (retour, « Projet » + nom, « Ouvrir » à droite), bandeau de post-its, ligne d'état, puis deux colonnes : image et faits (340) à gauche ; « Dernières versions » puis « Documents » à droite. L'en-tête ne défile pas. Sous 900 points, le reste défile : bandeau, état, versions, documents, image et faits.

**Ligne d'état** (44) : icône + mots, « Serveur non vérifié » et date à droite. La liste des fichiers modifiés se lit dans les versions en grand (ligne « Changements en cours »).
**Documents** : panneau avec recherche par nom (Ctrl+F) ; une ligne par document, ouverture dans le lecteur.

## Post-its d'équipe
Bandeau tout en haut : 5 emplacements égaux et une case de 40. Sans note : ligne fine de 28 avec « + ».
- **Note** (hauteur 80, rayon 6, teinte pleine) : texte 12 sur 3 lignes (2 en étroit) tronqué, puis auteur · date 11. **140 caractères** au plus (proposition). Toute la note est un bouton (Entrée) qui l'ouvre en entier.
- **Ajouter** : « + » ; à 5 notes, « 5/5 » atteignable au clavier, bulle « 5 notes au plus : supprime-en une pour en ajouter ».
- **Modifier** : `egui::Modal` de 360 : zone de texte, 6 pastilles de 28 (liseré `CONTROL_BORDER`, choisie : liseré `TEXT` 2 + coche, bulle = nom de la couleur, flèches), compteur, « Enregistrer », « Annuler », corbeille `DANGER` à l'écart. Ctrl+Entrée enregistre, Échap annule.
- **Supprimer** : confirmation destructive, focus sur « Annuler ».
- **Partage** : la note est un fichier du projet. Tant qu'elle n'est pas envoyée, icône « flèche haute », bulle « Note pas encore envoyée : l'équipe ne la voit pas » (sans Git : « cette note reste sur cette machine »). Une note non envoyée compte comme changement local.

## Versions d'un projet
**Panneau compact** : icône horloge, titre, bouton agrandir ; 5 lignes de 28 au plus (graphe 64, étiquettes réduites à leur icône avec bulle, message, date ; auteur en bulle). Entrée sur une ligne : vue en grand. Lecture seule. Sans version, Sans Git, chargement (annulable), erreur : message dans le panneau, sans bouton agrandir.

**En grand** : panneau large qui suit les règles 1 à 11 (`Backdrop`, `overlay_frame`, `Order::Tooltip`, marges 16 % — 5 % et 6 % en étroit, écart à valider —, fondu et disparition inversée). En-tête fixe « Projet / Versions » et bouton réduire ; Échap, clic à côté et réduire ferment. Graphe à gauche, détail de 260 à droite (empilés en étroit).
**Ligne** (32) : graphe, étiquettes, message, flèche « non envoyée », date. Sélection : fond `TEXT` et texte `BG` hors graphe, anneau autour du point ; flèches haut / bas.
**Graphe** : trois voies à x = 14, 32, 50 : trait plein, tirets, points (`GRAPH_LANES`). Point plein : version ; creux à centre plein : réunion de copies ; changements en cours : pointillés. Au-delà de trois voies : à prévoir avant le code.
**Étiquettes** : copie de travail (icône + nom, coche pour l'active) ; serveur (nuage + nom, liseré pointillé), position à la dernière récupération.
**Détail** : message, auteur, date, identifiant copiable, emplacement, fichiers (nom, dossier, icône plus / crayon / moins, totaux).

## Badges d'état
Badges à mots : page d'un projet. Dans la bibliothèque, les mêmes états sont des icônes seules (voir « Icônes »).

Hauteur 22, rayon 11, texte 12, icône 13.
| Badge | Icône | Liseré / texte | Étape |
|---|---|---|---|
| Aucun changement local | coche | `BORDER` / `TEXT` | 1 |
| N changements locaux | crayon | `BORDER` / `TEXT` | 1 et 2 |
| Versions non envoyées | flèche vers le haut | `BORDER` / `TEXT` | 1 et 2 |
| Nouveautés déjà repérées (retard sur la dernière référence connue) | flèche vers le bas | `accent` | 1 |
| À jour | coche | `BORDER` / `TEXT` | 2 seulement |
| Nouveautés sur le serveur | flèche vers le bas | `accent` | 2 seulement |
| Sans Git | cercle pointillé | pointillé / `TEXT_MUTED` | 1 et 2 |
| Moteur introuvable | triangle | `DANGER` (s'ajoute à l'état Git) | 1 et 2 |
| État Git indisponible (détail replié) | triangle | `DANGER` | 1 et 2 |
| En cours de lecture | indicateur tournant + mot | `BORDER` / `TEXT` | 1 et 2 |

Étape 1 : le serveur n'est pas contacté. Tout projet avec un serveur distant porte en complément « Serveur non vérifié » (icône nuage + mots, sans cadre, 11 `TEXT_FAINT`) ; la page du projet y ajoute la date de la dernière récupération.

« Les deux à la fois » = les deux badges côte à côte.

## Navigation et onglets
- Barre latérale : pilule de 56, boutons ronds de 40, sélection pastille `TEXT`. Étape 1 : Bibliothèque en haut, ⚙️ seul dans la pilule du bas.
- Page d'un projet : aucun onglet.
- Retour à la bibliothèque : bouton discret à gauche du titre, et Échap.

## Listes
- Ligne de 32 min, marge 10, rayon 6 ; survol `overlay(7)` ; sélection fond `TEXT`, texte `BG` ; compteur 12 à droite.
- Texte long : tronqué, chemin complet en bulle.
- Titre de section : 11 gras capitales `TEXT_MUTED` ; titre de panneau : 15 Inter Bold.

## Champ de recherche
Hauteur 30, rayon 8, liseré `CONTROL_BORDER`, loupe à gauche, indication avec le raccourci.

## Retours
- Bandeau (dans le panneau) : rayon 10, `SURFACE_HI`, icône + phrase + action ; erreur : liseré `DANGER` et détail replié « Détail technique » + « Copier ».
- Progression : indicateur tournant + phrase ; barre de 6 si on connaît l'avancement ; « Annuler » toujours.
- Notification (action réussie) : en bas à droite, rayon 10, icône + phrase, 3 s ; une erreur ne passe jamais par là.
- État vide : centré, titre `TEXT_MUTED`, aide 11 `TEXT_FAINT`, un bouton si une action existe.

## Fenêtre de confirmation
`egui::Modal` comme dans WorkTable (`tabs/notes.rs:1011`) : largeur 360, titre 16 gras en question, texte `TEXT_MUTED` qui nomme l'objet et dit ce qui arrive aux fichiers.
- Ordre : action à gauche, « Annuler » à sa droite, **focus sur « Annuler »** ; Échap annule.
- Non destructive (retirer un dossier du Hub) : bouton secondaire.
- Destructive (étapes suivantes : remplacer ma version, forcer une libération) : bouton destructif, icône, écart de 24 avec « Annuler », mention de la copie de secours.

## Panneau Réglages
Panneau type Ctrl+Espace (règles 1 à 11) : marges 16 %, rayon 16, `overlay_frame` en `SURFACE`, en-tête « Application / Réglages ». Sections de l'étape 1 : Dossiers scannés ; Apparence (Fusionner avec le système, Style de fenêtre, Matière, Thème). La maquette le montre sans listes déroulantes ni animation.

## Lecteur
Pas de barre latérale. Une ligne : Retour, nom, pages (PDF), zoom − / % / + / Ajuster, recherche par nom, « Ouvrir ailleurs ». Sous 900 points, les boutons à texte passent en icônes avec bulle (non montré dans la maquette, qui les fait passer à la ligne).

## Clavier (proposition)
| Touche | Effet |
|---|---|
| Tab / Maj+Tab | parcourt barre latérale, en-tête, colonne gauche, contenu |
| Flèches | déplacent dans la grille et les listes |
| Entrée / Espace | activent l'élément |
| Ctrl+F | recherche |
| Échap | ferme panneau ou fenêtre, sinon revient en arrière |
| Ctrl++ / Ctrl+− / Ctrl+0 | zoom du lecteur |
| Page haut / Page bas | page du PDF |

Aucun raccourci pour les Réglages (règle 9) : la pilule ⚙️ doit être atteignable par Tab.
