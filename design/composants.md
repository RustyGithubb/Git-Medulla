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

## Carte de projet
Largeur 240 min (grille `auto-fill`), écart 12, rayon 12, fond `BG` dans le panneau, liseré `BORDER`.
- Vignette 16:9 (PNG du projet, puis `Saved/AutoScreenshot.png`, sinon fond `SURFACE_HI` + icône + « Aucune vignette »).
- Corps : marge 12, écart 8. Nom 15 gras tronqué (icône épingle devant si épinglé) ; faits 11 `TEXT_MUTED` (version, taille, date) ; badges (retour à la ligne) ; « Ouvrir » à gauche, épingler et « autres actions » à droite.
- Survol : liseré `TEXT_MUTED`. Focus : anneau. Clic ou Entrée : page du projet.
- Moteur introuvable : « Ouvrir » désactivé, la page reste accessible.
- Masqué : n'apparaît que dans « Masqués », avec « Réafficher ».

## Badges d'état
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
- Onglets de projet : sélecteur segmenté (`widgets::segmented`), pastille 26, texte 13, à côté du nom. Étape 1 : Aperçu, Documents. Changements, Tâches et Réglages sont masqués.
- Retour à la bibliothèque : bouton discret au-dessus du titre, et Échap.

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
