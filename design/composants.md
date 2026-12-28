# Composants

Dimensions en points egui. Couleurs et constantes : `tokens.rs`.

**L'échelle de `direction.md` (« Échelle des tailles et des espaces ») prime** sur les tailles des maquettes et de `tokens.rs`. Textes 11, 14, 18, 23, 37 ; espaces 3, 5, 8, 13, 21, 34, 55 ; ligne ou bouton 34, ligne à deux textes 55 ; icônes 13 ou 21 ; arrondis 8 et 13 (5 et 21 si besoin). Les maquettes d'origine gardent leurs anciennes tailles, sauf les post-its et `mise-sous-git.html`.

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
| Principal | 34 | 8 | fond `TEXT`, texte `BG` gras | une seule action par écran (Ouvrir dans Unreal, Scanner) |
| Secondaire | 34 | 8 | `SURFACE_HI`, liseré `CONTROL_BORDER`, marge 13 × 8 | actions courantes |
| Discret | 34 | 8 | sans fond, texte `TEXT_MUTED` | icônes : zoom, épingler, autres actions (bulle obligatoire) |
| Destructif | 34 | 8 | contour `DANGER` | étape 2 et suivantes ; rien à l'étape 1 ne supprime de fichier |

## Bibliothèque en étagères
**Trois onglets**, même page : « PROJETS UNREAL ENGINE » (`.uproject`), « PROJETS UNITY » (`ProjectSettings/ProjectVersion.txt`), « PROJETS » (dépôt Git sans moteur). Les dossiers scannés sont communs ; chaque projet va seul dans son onglet. Filtre et recherche repartent de zéro en changeant d'onglet. L'onglet Unity se retire dans les Réglages.

Pas de panneau autour de la bibliothèque : étagères directement sur `BG`, le tout défile. **En-tête** : titre de l'onglet seul sur sa ligne, 37, lettres resserrées de 30 % (−0,03 de la taille), réduit si la fenêtre est trop étroite ; dessous, filtres en pastilles (icône + nombre), recherche, « Dossiers » (icône + nombre), « Scanner » (icône). En étroit, la recherche se replie en loupe.

**Panneau « Dernières versions »** : sans titre, fond ni cadre ; la première carte s'aligne sur les titres et les vignettes. Cartes de 87 de haut (fond `SURFACE` uni, liseré `BORDER`, rayon 8, `TEXT` au survol) : en haut avatar 23, projet 11 gras, provenance et date 11 ; dessous, message 11 sur deux lignes, sur toute la largeur, marge 8 des quatre côtés ; auteur dans la bulle. À droite, quatre boutons de 34 : replier et **⋯** en haut, ‹ › en bas s'il y a de quoi défiler. Entrée : page du projet. Replié (300 ms, départ et arrivée doux ; choix retenu) : une bande de 34 avec l'horloge laiton, qui se déplie d'un clic n'importe où. **⋯** ouvre le choix des projets de la rangée : panneau sur fond flouté, recherche, « Tout afficher » / « Tout retirer », puis une ligne de 55 par projet (image, nom, interrupteur). Aucun projet choisi : la rangée reste, avec « Aucun projet choisi ».

**Autres étagères** : titre 18 Inter Bold avec icône 21 (menu de tri), filet `BORDER`, flèches ‹ › de 34 (désactivées en butée, non montré). « Projets récents » : grand format puis jaquettes, repères Aujourd'hui / Hier / Il y a une semaine / Plus ancien, ordre de dernière ouverture. « Tous les projets » : jaquettes à la ligne, épinglés d'abord. Derrière « Projets récents », l'image du dernier projet ouvert va **du filet de son titre à celui de l'étagère suivante**, sans jamais les dépasser, quelle que soit la fenêtre ; sur les côtés, elle s'arrête à la dernière carte et s'efface sur 21.

**« Sur GitHub »** : dernière étagère, sous « Tous les projets », filtre Tous seulement, soumise à la recherche. Projets du compte, de la sorte de l'onglet, absents de la machine, derniers envoyés d'abord. Mêmes jaquettes, un nuage 13 `TEXT_MUTED` à la place des états, sans bulles ; même soulèvement et même fond au survol. Un projet de même nom sur la machine n'y paraît pas. Sans image dans le dépôt : le logo d'Unreal, d'Unity ou de Git sur fond noir, comme pour toute vignette sans image. Projet sans moteur : le logo de l'app s'il y en a un (`logo`, `icon`, nom du projet… dans un dossier d'images, jamais une image quelconque), sur une teinte proche de sa couleur majoritaire ; sa page garde la teinte seule. Absente sans compte, sans connexion, ou si « Projets sur GitHub » (Réglages, activé de base) est coupé.

**Clic droit sur une vignette** : le menu du ⋯, déplié depuis la souris. Il contient « Voir sur GitHub » si le projet y est ; en ligne : « Télécharger », « Voir sur GitHub », taille et date.

**Page d'un projet en ligne** : la bande d'une page de projet, avec un seul bouton en `ACCENT` « Télécharger » à la place d'Ouvrir (désactivé : contour pointillé et raison au survol). Dessous, une carte : nuage et propriétaire, taille ou « Taille inconnue », date ; puis dossier et nom ; pendant le téléchargement, la jauge et Annuler à leur place. Une fois arrivé, la page normale du projet s'ouvre.

**Jaquette** (176 × 256, rayon 8 ; étroit 144 × 208) : image sur toute la carte, puis **bande en verre toujours visible** (la même image, floutée et assombrie sur `BG`, contraste du texte ≥ 4,5 ; pleine `BG` sans image) : nom (épingle devant) et rangée d'icônes d'état. Aucun texte posé sur l'image nette.
**Survol** (ou focus sur la carte ou son ⋯) : la carte se soulève de 5 avec une ombre (200 ms, départ et arrivée doux), sans voile ni contour ; seul le focus clavier a un anneau. Le fond de l'accueil prend l'image du projet, comme sur sa page (fondu de 300 ms). États Git en **bulles de 21**, icône `BG`, mots en bulle d'aide et dans le nom de la carte : crayon sur `UNSENT` rouge (à envoyer), coche sur `BEHIND` violet (à récupérer), coche sur `TEXT_FAINT` gris (rien des deux) ; rouge et violet peuvent se suivre. **⋯** en haut à droite : un menu se déplie (200 ms) depuis le coin supérieur gauche du bouton, sans flou : « Ouvrir le projet » (`accent`), ouvrir le dossier, épingler, masquer, puis version, taille et date ; un problème y garde ses mots.
**Grand format** (420 × 256 ; étroit 320 × 208) : image, sans bouton lecture, bande : nom, états, version, taille, date.

**Vignette** : écran de lancement du projet, sinon son `.png`, `Saved/AutoScreenshot.png`, puis écran de lancement du moteur. Recadrage « cover » centré, fichier jamais modifié (état `#recadrage`). Sans vignette : fond `SURFACE_HI`, nom en 18 gras et « Aucune vignette » ; la bande ne répète pas le nom.

Moteur introuvable : lecture désactivée, mot gardé sur la jaquette, page accessible. Masqué : seulement dans le filtre « Masqués ».

## Icônes
SVG dessiné en 16 × 16, affiché à 13 ou 21, trait 1,5, `currentColor`, sans logo de marque, sauf ceux d'Unreal, d'Unity et de Git (onglets, vignettes sans image). Toute icône seule a une bulle (`on_hover_text`) **et** un nom accessible identique ; tout bouton à icône garde l'anneau de focus.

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
| triangle de lecture | action | Ouvrir dans Unreal, dans Unity |
| dossier (grand bouton) | action | Ouvrir le dossier : projet sans moteur, sans choix de version |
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
| maillon | action | Cacher un lien derrière le mot sélectionné |
| chevron gauche / droite | navigation | Retour à la bibliothèque, Précédents, Suivants, Voir les versions |

Restent en toutes lettres : noms, messages de version, titres d'étagères et de panneaux, « Ouvrir » de la page projet, erreurs, confirmations, Réglages.

## Page d'un projet
Une seule page, **aucun onglet et aucun en-tête séparé**. De haut en bas : **bande du projet**, **Documents**, post-its, « Dernières versions ». La page défile en entier ; le contenu commence sous la barre de titre (32), jamais sous les boutons de fenêtre.

**Bande du projet** : panneau sur toute la largeur, haut comme l'image au moins (178, étroit 123), il grandit si l'état a un détail. De gauche à droite :
- image 466 × 178 (322 × 123), recadrage « cover » ; **retour** en bouton 34 en haut à gauche de l'image, fond `BG` à 72 % (bulle « Retour à la bibliothèque (Échap) ») ; **nom du projet** en bas, par-dessus l'image ;
- **état** puis **faits**, séparés par un filet : icône + mots, « Serveur non vérifié » et date dessous ; version, taille, date, puis dossier (tronqué) et « Ouvrir le dossier ». En étroit, la date de modification et le chemin sont masqués (chemin dans la bulle du bouton) ;
- « Ouvrir » (bouton principal, seule action principale) tout à droite, sans son icône en étroit. Moteur introuvable : désactivé au même endroit.

**Nom sur l'image** : Inter Bold, `TEXT`, 2 lignes au plus, interligne 1,1. Taille : la plus grande de 59, 47, 37, 29 ou 23 où le nom tient en 2 lignes **sans couper un mot** ; au minimum, on coupe les mots trop longs puis « … », avec le nom complet en bulle et comme nom accessible. **Voile** : `BG` à alpha 184 (72 %) derrière le texte, précédé d'un dégradé de 34 (21) vers le transparent. Sur une image blanche, le voile donne `#515151` : `TEXT` à 6,8:1. **Sans image** : fond `SURFACE_HI`, pas de voile (`TEXT` 14,08:1), « Aucune vignette » en haut à droite.

**egui** : mesurer avec `fonts.layout_job` (`wrap.max_width` = largeur − 26, `max_rows` 2), accepter si `!galley.elided` et qu'aucune ligne ne finit au milieu d'un mot ; garder la taille en cache par (nom, largeur, pixels par point) au lieu de refaire la boucle à chaque image. Voile : rectangle plein + `Mesh` à couleurs par sommet pour le dégradé, puis le galley.

## Documents
En priorité, juste sous la bande, sur toute la largeur, directement sur `BG`. En-tête : icône 21, titre 18, recherche par nom (Ctrl+F), flèches ‹ › de 34.

Une **page A4 portrait** par document : 144 × 204 (étroit 100 × 141), rayon 3, écart 13, puis nom 14 et date 11 (bulle : chemin et date).

| Cas | Page | Entrée ou clic |
|---|---|---|
| PDF | première page rendue | lecteur |
| Markdown | début du texte mis en page sur papier clair | lecteur |
| Image | posée entière dans la page blanche, sans recadrage | lecteur |
| Autre format (.docx…) | `SURFACE_HI`, icône, extension en 18 gras, « Sans aperçu » | application par défaut |
| Aperçu en calcul | `SURFACE_HI`, indicateur tournant, « Aperçu en cours… » | lecteur |
| Illisible | liseré `DANGER`, triangle, « Illisible », cause courte | lecteur, qui affiche l'erreur |
| Aucun document | cadre pointillé « Aucun document dans ce projet. » | |

- **Débordement** : une seule rangée à défilement horizontal (le reste de la page ne bouge pas), flèches désactivées en butée. Molette avec Maj ou pavé tactile aussi.
- **Clavier** : Tab passe de page en page ; ← → , Début et Fin se déplacent dans la rangée ; la page qui reçoit le focus est amenée à l'écran (`scroll_to_me`) ; Entrée ouvre.
- **egui** : aperçus calculés dans un fil à part (PDF, décodage et réduction d'image), jamais dans `update` ; résultat envoyé par canal puis chargé en texture, `request_repaint` ; calcul seulement pour les pages visibles, annulable. Cache sur disque dans le dossier de l'application (pas dans le projet), clé = chemin + date + taille du fichier + pixels par point. Markdown : mis en page et peint par egui sur la page, seul le début est lu. Un fichier qui fait échouer le rendu donne « Illisible », jamais un plantage.

## Post-its d'équipe
Sous les documents, posés directement sur `BG` : 5 emplacements fixes puis une case « + » de 40 (32 en étroit). Sans note : ligne fine de 34 avec « + ». Une note est un **mot court, toujours lisible en entier**.

| | Large | Étroit (< 900) |
|---|---|---|
| Note (carrée) | 128 × 128 | 100 × 100 |
| Écart | 13 | 8 |
| Hauteur du bandeau | 141 (5 au-dessus, 8 pour l'ombre) | 113 |
| Marge du texte (côtés, haut) | 8, 8 | 8, 5 |
| Texte | 14, 5 lignes de 19 | 11, 5 lignes de 15 |
| Mot-lien | 18 gras | 14 gras |
| Pied (11), à 8 à gauche, 16 à droite, 5 du bas | auteur · date | auteur seul (date en bulle et dans la note ouverte) |

- **Note** : papier carré de teinte pleine à coins droits, texte `TEXT`, pied `POSTIT_META`. **12 mots et 70 caractères** au plus (proposition), voir « Longueur ». Toute la note est un bouton (Entrée) qui l'ouvre en entier. Sans bande ni scotch.
- **Inclinaison du papier seul** : `NOTE_ANGLES_DEG[FNV-1a(identifiant) % 6]` (-1, -0,7, -0,5, 0,5, 0,7, 1), autour du centre. Stable d'un affichage et d'une machine à l'autre (`DefaultHasher` ne le garantit pas). **Texte, pied, liens et anneau de focus restent droits**, sur les coordonnées de l'emplacement ; leur marge (8 au moins) absorbe le débord du papier (1,1 au plus).
- **Coin plié** : coin bas droit coupé sur 13, rabattu en triangle `blend(teinte, TEXT, 0.18)`. Décoratif, aucun texte dessus.
- **Ombre** : décalage (1, 7), flou 12, noir alpha 150 ; au survol et au focus (1, 10), flou 18, en `FADE_S`. Rien d'autre ne bouge ; la note survolée passe devant ses voisines (bulle).
- **Ajouter** : « + » ; à 5 notes, « 5/5 » atteignable au clavier, bulle « 5 notes au plus : supprime-en une pour en ajouter ».
- **Modifier** : `egui::Modal` de 360, qui défile si la fenêtre est basse, titre « Note d'équipe » : zone de texte, bouton « Lien », liste des liens, 6 pastilles de 34 (liseré `CONTROL_BORDER`, choisie : liseré `TEXT` 2 + coche, bulle = nom de la couleur, flèches), compteur, « Enregistrer », « Annuler », corbeille `DANGER` à l'écart. Ctrl+Entrée enregistre, Échap annule.
- **Supprimer** : confirmation destructive, focus sur « Annuler ».
- **Partage** : la note est un fichier du projet. Tant qu'elle n'est pas envoyée, icône « flèche haute », bulle « Note pas encore envoyée : l'équipe ne la voit pas » (sans Git : « cette note reste sur cette machine »). Une note non envoyée compte comme changement local.

### Cas à coder
- **Ajouter** : « + » ouvre la même fenêtre, texte vide avec le focus, couleur = la première des six qu'aucune note n'utilise, pas de corbeille. « Enregistrer » désactivé sans mot, bulle « Écris au moins un mot ».
- **Ordre** : par date de création, la plus ancienne à gauche. Modifier ne déplace pas la note.
- **Qui** (proposition) : chacun peut modifier ou supprimer toute note. L'auteur reste celui qui l'a créée ; la date est celle du dernier enregistrement.
- **Fermer** : Échap et « Annuler » abandonnent. Clic à côté : ferme seulement si rien n'a changé.
- **Plus de 5 notes** (deux personnes en ont ajouté chacune de son côté) : toutes affichées, rangée à défilement horizontal, case « 6/5 » désactivée. Aucune ne disparaît.
- **Note illisible** (`#note-illisible`) : à sa place, sans papier ni inclinaison, liseré pointillé `DANGER`, triangle 21, « Note illisible » 11. Compte parmi les 5. Entrée ou clic (`#note-illisible-ouverte`) : « Le fichier de cette note est abîmé. Le Hub ne le modifie pas. », chemin du fichier, « Ouvrir le dossier », « Copier le détail technique », « Fermer ». Ni modification ni suppression.
- **Enregistrement impossible** (proposition) : la fenêtre reste ouverte, texte gardé, bandeau d'erreur « La note n'a pas pu être enregistrée » et détail technique.
- **Sans Git** (`#note-sans-git`) : sous les couleurs, « Reste sur cette machine : le projet n'est pas sous Git. » à la place de « Visible par l'équipe après Envoyer. » ; confirmation : « « … » sera retirée de ce projet, sur cette machine. »
- **Note pas encore envoyée** : flèche haute 13 à droite du pied, nom accessible ajouté à celui de la note.
- **Nom accessible** : « Note sable de Dorian, aujourd'hui : texte ».

### Liens cachés derrière un mot
- **Écriture et stockage** : `[mot](adresse)` dans le texte. L'auteur sélectionne un mot, « Lien » (Ctrl+K ; désactivé sans sélection, bulle « Sélectionne un mot pour y cacher un lien »), un champ « Adresse cachée derrière « mot » » s'ouvre : Entrée ajoute, Échap ferme le champ seul. Dans la zone de texte la syntaxe reste visible, l'adresse en `POSTIT_META`. Dessous, la liste « mot · adresse complète » avec un bouton pour retirer le lien (état `#note-lien`).
- **Affichage** : mot en Inter Bold 18, étroit 14 (le texte est en 14, étroit 11), `TEXT`, souligné. Pas de `LINK` : 3,9:1 sur Graphite. Survol : fond `TEXT` à 14 %. Focus : fond `TEXT`, texte de la teinte, anneau 2 px.
- **Cible** : rectangle du mot élargi à 24 de haut au moins. Tab : la note, puis ses liens dans l'ordre. Un lien coupé par la troncature n'est ni cliquable ni atteignable ; il l'est dans la note ouverte.
- **Bulle** (survol **et** focus, sans délai) : domaine en gras, puis l'adresse complète, coupée à la largeur (260) mais jamais tronquée. Domaine non ASCII montré en `xn--`. La note ouverte liste aussi toutes les adresses.
- **Sécurité** : les notes viennent d'autres personnes. Seuls `http://` et `https://`, vérifiés **à la saisie, à la lecture du fichier et au clic** (le fichier peut être modifié à la main). Adresse refusée à la saisie : liseré `DANGER` + « Seules les adresses http et https sont acceptées. » (état `#note-lien-refuse`) ; dans un fichier : le mot reste du texte simple, sans clic. Refuser aussi espaces, caractères de contrôle ou d'inversion de sens et `utilisateur@domaine` (proposition).

### Longueur
- **Mot** : suite séparée par des espaces qui contient au moins une lettre ou un chiffre (« : » ne compte pas, « l'équipe » compte pour un). **Un mot-lien compte pour un mot** ; un lien porte sur un seul mot (sélection de plusieurs mots : « Lien » désactivé, bulle « Sélectionne un seul mot »).
- **Plafonds** : 12 mots, 70 caractères affichés, et le texte doit tenir dans les lignes de la note la plus étroite (mesure du galley : des mots-liens larges peuvent déborder avant 70). `[`, `](`, `)` et l'adresse sont exclus. Adresse : 500 caractères au plus.
- **Saisie** : jamais bloquée. Compteur « 9/12 mots » ; à partir de 55 caractères, « · 64/70 car. ». Au-delà : compteur `DANGER` avec triangle, « Enregistrer » désactivé, bulle « Trop long : 12 mots et 70 caractères au plus » ou « Trop long pour la note » (état `#note-trop-longue`).
- **Fichier modifié à la main** : la note est tronquée par « … » et se lit en entier une fois ouverte.

### Faisabilité egui 0.37 (lu dans les sources, pas encore essayé)
- Seul le papier est incliné : `Shape::convex_polygon` des 5 points tournés par `emath::Rot2` autour du centre (la coupe reste convexe), le pli en un second polygone.
- Ombre, peinte avant le papier : `Shadow { offset: [1, 7], blur: 12, spread: 0, color }.as_shape(rect, 0).with_angle(angle)`.
- Texte droit et normal : un `LayoutJob` avec deux `TextFormat` (14 interface ; 18 `FontFamily::Name` d'Inter Bold, `underline`), `line_height: Some(19.0)` sur les deux (étroit 11 et 14, ligne 15), `wrap.max_rows` 5. egui n'a pas de gras synthétique : la police grasse est obligatoire.
- Liens : rectangles donnés par `galley.pos_from_cursor` au début et à la fin du mot (un par ligne s'il passe à la ligne), un `ui.interact` chacun, ajouté **après** celui de la note pour passer devant. Un clic ou un focus sur un lien n'ouvre pas la note.
- Bulle : affichée dès le survol ou `has_focus()`, sans `tooltip_delay` ni attente d'une souris immobile. Ouverture : `ctx.open_url`.
- Éditeur : `TextEdit::multiline` avec un `layouter` qui colore l'adresse ; la sélection vient de `TextEditOutput::cursor_range`.

## Versions d'un projet
**Panneau compact** : icône horloge, titre, bouton agrandir ; 4 lignes de 34 au plus (graphe 55, étiquettes réduites à leur icône avec bulle, message, date ; auteur en bulle). Entrée sur une ligne : vue en grand. Lecture seule. Sans version, Sans Git, chargement (bref, lu sur la machine), erreur : message dans le panneau, sans bouton agrandir.

**En grand** : panneau large qui suit les règles 1 à 11 (`Backdrop`, `overlay_frame`, `Order::Tooltip`, marges 16 % — 5 % et 6 % en étroit, écart à valider —, fondu et disparition inversée). En-tête fixe « Projet / Versions » et bouton réduire ; Échap, clic à côté et réduire ferment. Graphe à gauche, détail à droite, 38 % de la largeur (empilés en étroit).
**Ligne** (34) : graphe, étiquettes, message, flèche « non envoyée », date. Sélection : fond `TEXT` et texte `BG` hors graphe, anneau autour du point ; flèches haut / bas.
**Graphe** : trois voies à x = 14, 32, 50 : trait plein, tirets, points (`GRAPH_LANES`). Point plein : version ; creux à centre plein : réunion de copies ; changements en cours : pointillés. Au-delà de trois voies : à prévoir avant le code.
**Étiquettes** : copie de travail (icône + nom, coche pour l'active) ; serveur (nuage + nom, liseré pointillé), position à la dernière récupération.
**Détail** : message, auteur, date, identifiant copiable, emplacement, fichiers (nom, dossier, icône plus / crayon / moins, totaux).

## Badges d'état
Badges à mots : page d'un projet. Dans la bibliothèque, les mêmes états sont des icônes seules (voir « Icônes »).

Hauteur 21, rayon 13, texte 11, icône 13.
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
- Barre latérale : pilule de 56, boutons ronds de 40 (repris de WorkTable), sélection pastille `TEXT`. Un bouton par onglet, avec le logo d'Unreal, d'Unity ou de Git (blancs, `assets/`) ; la page d'un projet garde son onglet allumé. ⚙️ seul dans la pilule du bas.
- Page d'un projet : aucun onglet.
- Retour à la bibliothèque : bouton discret à gauche du titre, et Échap.

## Listes
- Ligne de 34 min (55 à deux textes), marge 13, rayon 8 ; survol `overlay(7)` ; sélection fond `TEXT`, texte `BG` ; compteur 11 à droite.
- Texte long : tronqué, chemin complet en bulle.
- Titre de section : 11 gras capitales `TEXT_MUTED` ; titre de bloc : 18 Inter Bold avec icône 21 ; titre de panneau : 23.

## Champ de recherche
Hauteur 34, rayon 8, liseré `CONTROL_BORDER`, loupe à gauche, indication avec le raccourci.

## Retours
- Bandeau (dans le panneau) : rayon 13, marge 13, `SURFACE_HI`, icône + phrase + action ; erreur : liseré `DANGER` et détail replié « Détail technique » + « Copier ».
- Progression : indicateur tournant + phrase ; barre de 6 si on connaît l'avancement ; « Annuler » toujours.
- Notification (action réussie) : en bas à droite, rayon 10, icône + phrase, 3 s ; une erreur ne passe jamais par là.
- État vide : centré, titre `TEXT_MUTED`, aide 11 `TEXT_FAINT`, un bouton si une action existe.

## Fenêtre de confirmation
`egui::Modal` comme dans WorkTable (`tabs/notes.rs:1011`) : largeur 360, titre 18 gras en question, texte `TEXT_MUTED` qui nomme l'objet et dit ce qui arrive aux fichiers.
- Ordre : action à gauche, « Annuler » à sa droite, **focus sur « Annuler »** ; Échap annule.
- Non destructive (retirer un dossier du Hub) : bouton secondaire.
- Destructive (étapes suivantes : remplacer ma version, forcer une libération) : bouton destructif, icône, écart de 21 avec « Annuler », mention de la copie de secours.

## Panneau Réglages
Panneau type Ctrl+Espace (règles 1 à 11) : marges 16 %, rayon 16, `overlay_frame` en `SURFACE`, en-tête « Application / Réglages ». Sections de l'étape 1 : Dossiers scannés ; Apparence (Fusionner avec le système, Style de fenêtre, Matière, Thème). La maquette le montre sans listes déroulantes ni animation.

## Lecteur
Pas de barre latérale. Une ligne : Retour, nom, pages (PDF), zoom − / % / + / Ajuster, recherche par nom, « Ouvrir ailleurs ». Sous 900 points, les boutons à texte passent en icônes avec bulle et la recherche se replie en loupe (Retour, Ajuster : quatre coins ; Ouvrir ailleurs : flèche sortant d'un cadre). Échap revient à la page du projet. Maquette : `maquettes/lecteur.html`.

### PDF : livre ouvert
Deux pages côte à côte au centre de la scène (marge 16 tout autour), sur le fond de la fenêtre, sans panneau. Les pages sont à plat : **le texte reste droit**, seul un voile d'ombre marque le pli.

| Élément | Dessin |
|---|---|
| Papier | page rendue, coins droits, sans liseré |
| Ombre du livre | `Shadow` décalage (0, 8), flou 24, noir alpha 140 |
| Pli | de chaque côté, dégradé noir alpha 56 → 0 sur 7 % de la largeur de page, plus un filet de 1 point alpha 72 |
| Nombre de pages | « Pages 4-5 / 50 », « Page 1 / 50 » pour une page seule |

Le dégradé tient dans la marge habituelle d'une page A4 (20 mm, soit 9,5 %). Même sur un texte qui touche le bord, du noir sur blanc reste au-dessus de 12:1 au plus sombre du pli (le filet de 1 point mis à part).

**Appariement** (proposition : comme un livre imprimé) : page 1 seule (couverture), puis 2-3, 4-5… Une page seule (couverture, ou dernière page quand le nombre total est **pair**) est centrée, sans pli. Quand le nombre est impair, la dernière ouverture est complète. En ouvrant la couverture ou en refermant sur la dernière page, le livre glisse d'une demi-page pendant que la page tourne.

| Cas | Rendu |
|---|---|
| 1 page | une page centrée, sans pli, flèches désactivées (bulles « Première page », « Dernière page ») |
| Paysage (plus de la moitié des pages plus larges que hautes) | une page à la fois, entière dans la scène, sans pli ; décidé à l'ouverture |
| Tailles différentes | chaque moitié a la boîte A4 (diapositives : 16:9) ; chaque page y tient entière, collée au pli, centrée en hauteur. La page qui tourne passe progressivement d'une taille à l'autre |
| Une page paysage dans un document portrait | réduite dans sa moitié ; le zoom permet de la lire |
| Page plus étroite que la largeur de page calculée | jamais agrandie au-delà de la boîte, jamais rognée ni étirée |

### Taille et fenêtre étroite
- **Ajuster = 100 %** : largeur de page = min((scène − 32) / 2, (hauteur de scène − 32) × ratio). Zoom de 50 à 400 % par pas de 25.
- **Deux pages si cette largeur atteint 300 points**, sinon une. À 1024 × 640 : deux pages d'environ 376 × 532. À 683 × 427 : deux pages feraient 231 de large (texte illisible), donc **une page**, ajustée à la largeur (560 au plus) et défilante en hauteur.
- Le passage d'une à deux pages garde la page courante : on reste sur l'ouverture qui la contient.
- Au-delà de 100 %, la mise en page (une ou deux pages) ne change pas, la scène défile dans les deux sens.

### Tourner les pages
- **450 ms ease-in-out** (`PAGE_TURN_S`, `emath::easing::cubic_in_out`), sans flou : le flou des passages de page de l'app rendrait le texte illisible et coûterait cher.
- **En avant** : la page de droite pivote autour du pli, de 0 à 180° ; son verso est la page de gauche suivante. Le bord extérieur traîne de 0,35 rad au plus (page souple) et grandit de 6 % au plus (relief). Elle s'assombrit jusqu'à alpha 56 et porte une ombre (alpha 69, 15 % d'une page) sur la page qu'elle découvre. **En arrière** : le même mouvement à l'envers.
- **Une seule page** (étroit, diapositives) : la page pivote autour de son bord gauche de 0 à 90°, à plat, et découvre la suivante ; en arrière, la précédente se rabat de 90 à 0°.
- **Tourner vite** : une seule page en l'air. Nouvel appui pendant le mouvement : la page en cours se pose aussitôt, la suivante part. Sens inverse : la même page revient depuis sa position, sans saut. Appuis à moins de 150 ms (touche maintenue) : changement sans animation. Le numéro suit chaque appui, sans attendre.
- **Sans animation** : au-delà de 100 % de zoom, et quand le système demande de réduire les mouvements (changement immédiat, sans fondu ; l'indicateur de chargement ne tourne pas). egui ne donne pas ce réglage : sous Windows, `SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION)` ; sous KDE, `AnimationDurationFactor=0` dans `kdeglobals`.
- Après un changement de page, la scène revient en haut.

### États
| État | Rendu |
|---|---|
| Ouverture du fichier | indicateur, « Ouverture de GDD.pdf… », « Annuler » ; Retour annule aussi |
| Page en calcul | papier `DOC_PAPER`, indicateur et « Page 5… » en `READER_PAPER_META` (6,7:1), après 200 ms seulement. Tourner n'attend jamais |
| Page illisible | à sa place : `SURFACE_HI`, liseré et triangle `DANGER`, « Page 5 illisible » ; les autres pages restent lisibles |
| Fichier illisible | « Impossible d'ouvrir ce PDF », « Ouvrir ailleurs » (principal), « Copier le détail technique » |
| 0 page | « Ce PDF ne contient aucune page », mêmes boutons |
| Protégé | « Ce PDF est protégé par un mot de passe », « Ouvrir ailleurs » seul ; pas de saisie du mot de passe |

Dans les trois derniers cas, ni pages ni zoom dans la ligne d'outils.

### Clavier, bulles, fenêtre
- Page bas / → : page suivante ; Page haut / ← : précédente. Au-delà de 100 %, les flèches font défiler et seuls Page haut / Page bas tournent. Dans le champ de recherche, les flèches restent au texte.
- Tab : ligne d'outils puis le livre (anneau de focus autour de l'ouverture), nom accessible « Pages 4-5 / 50 ». Les pages sont des images : ni sélection ni lecture vocale du texte.
- Bulles : « Retour (Échap) », « Page précédente (Page haut, ←) », « Page suivante (Page bas, →) », « Zoom arrière (Ctrl+−) », « Zoom avant (Ctrl++) », « Ajuster (Ctrl+0) », « Fichier par nom (Ctrl+F) », « Ouvrir avec l'application par défaut ».
- **Fusionner avec le système** : la barre de titre et les boutons de l'app disparaissent, la ligne d'outils remonte (8 au-dessus) et la scène gagne la hauteur. Aucun bouton du lecteur n'est dans la barre de titre. La matière de fenêtre se voit autour du livre, les pages restent opaques.

### Faisabilité egui 0.37 (non essayé)
- Rendu `hayro` dans un fil à part, à la taille affichée en pixels (4096 au plus par côté), annulable ; un plantage du moteur devient « Page illisible ». Cache de textures : ouverture courante, précédente et suivante (6 pages, environ 11 Mo à 1024 × 640 et 150 %) ; au-delà de 100 %, les pages visibles seulement. Redimensionnement : l'ancienne texture est étirée, nouveau rendu 150 ms après le dernier changement.
- Page à plat : `painter.image` sur un rectangle arrondi au pixel (texte net). Ombre du livre : `Shadow::as_shape`. Pli et ombres portées : `egui::Mesh` à couleurs par sommet (4 sommets par dégradé).
- Page qui tourne : `Mesh::with_texture`, grille de 24 bandes verticales × 4 rangées (125 sommets). Pour chaque colonne, l'angle local donne x et la profondeur ; la profondeur agrandit la hauteur. La couleur des sommets assombrit la texture. Les bandes tournées vers l'arrière vont dans un second maillage avec la texture du verso (u inversé). Dessiner du pli vers le bord. Les rangées évitent la déformation des triangles sur les trapèzes.
- Les maillages ne sont pas lissés : repasser le contour de la page en `Shape::line` de 1 point, noir alpha 90. Rognage à la scène (`with_clip_rect`).
- Animation : temps propre au lecteur et `request_repaint` seulement pendant le mouvement.
- **Trop coûteux ou écarté** : page enroulée en cylindre avec shader (`PaintCallback`, dépendant du moteur graphique), coin saisi et tiré à la souris, éclairage par pixel, flou de mouvement, rendu du PDF à chaque image.

## Clavier (proposition)
| Touche | Effet |
|---|---|
| Tab / Maj+Tab | parcourt barre latérale, en-tête, colonne gauche, contenu |
| Flèches | déplacent dans la grille et les listes |
| Entrée / Espace | activent l'élément |
| Ctrl+F | recherche |
| Ctrl+K | note en modification : lien sur le mot sélectionné |
| Échap | ferme panneau ou fenêtre, sinon revient en arrière |
| Ctrl++ / Ctrl+− / Ctrl+0 | zoom du lecteur |
| Page haut / Page bas, ← → | page du PDF (flèches : à 100 % ou moins) |

Aucun raccourci pour les Réglages (règle 9) : la pilule ⚙️ doit être atteignable par Tab.

## Étape 2 : nouveaux composants
Maquettes : `connexion.html`, `clonage.html`, `envoi.html`, `conflit.html`, `mise-sous-git.html`, `versions.html` (proposition : `projet.html` n'est pas modifié).

**Panneaux** : Cloner, Changements et Deux versions sont des panneaux larges (mêmes règles que « Versions en grand »), en-tête fixe « projet / titre », pied fixe (phrase d'aide à gauche, actions à droite). Sous 900 points : marges 5 % et 6 %, les deux colonnes s'empilent et défilent ensemble. Le compte a sa pilule, son écran de connexion et son panneau (ci-dessous), pas de section dans les Réglages.

**Code de connexion** : 8 cases de 32 × 42 en Hack 24 gras, fond `BG`, liseré `CONTROL_BORDER`, tiret au milieu ; sélectionnable, bouton « Copier le code », nom accessible « Code XXXX-XXXX ».

**Bandeau d'avertissement** : bandeau à liseré et icône `accent`, titre gras, explication 12 `TEXT_MUTED`. L'erreur garde le liseré `DANGER`.

**Progression** : indicateur, phrase, temps restant estimé ; barre de 6, pourcentage, « Annuler ».

**Étapes** : « Vérifier le serveur, Récupérer, Envoyer » en pastilles numérotées de 24 ; en cours : liseré `TEXT` 2 et indicateur ; faite : coche et « fait ».

**Ligne de fichier** : case à cocher, icône plus / crayon / moins, nom et dossier, état et taille en toutes lettres à droite.

**Choix de version** : deux cartes à bouton radio côte à côte ; choisie : liseré `TEXT` 2, coche et « Choisie ». Dessous, le dossier des copies de secours. Le choix ne remplace rien ; seul le bouton destructif « Remplacer et continuer », confirmé, le fait.

**Initiales** : rond de 20, 24 ou 48, fond `SURFACE_HI`, liseré `CONTROL_BORDER`, nom complet en bulle et nom accessible.

**Dernières versions (étape 2)** : initiales de l'auteur à la place du nom ; compteurs « flèche basse + n » (`accent`) et « flèche haute + n » à côté du titre ; flèche basse au bout des versions pas encore récupérées. « Vérifié à » avec bouton « Vérifier le serveur » remplace « Serveur non vérifié ». « Récupérer » et « Envoyer » sont empilés à droite de la bande (ci-dessous) ; « Ouvrir » reste la seule action principale.

## Panneau « Mettre sous Git » (T8)
Maquette : `mise-sous-git.html`. Même cadre que Cloner : panneau large (règles 1 à 11), en-tête fixe « nom du projet » 11 / titre 23 (« Mettre sous Git », ou « Configuration » pour un projet déjà sous Git) et fermer 34 ; zone défilante ; pied fixe (phrase 11 à gauche, actions à droite, écart 8). Sections séparées par un filet (8 avant et après), titre 18 avec icône 21. Fichiers en lignes de 55 (nom 14 gras, détail 11), contrôles de la liste « en ordre » en lignes de 34. « Seul » / « En équipe » : deux cartes à bouton radio de 55 au moins, côte à côte (empilées en étroit), choisie : liseré `TEXT` 2. « Seul » par défaut.

- **Rien n'est envoyé** par ce panneau (proposition) : l'adresse est retenue, « Envoyer » fait le reste.
- **Fichier présent** : lignes ajoutées en Hack 11 sur fond `BG`, case « J'accepte ces ajouts » ; décochée, le bouton est désactivé.
- **Assets hors LFS** : liste et explication, aucun bouton de réparation.
- **Échec ou annulation** (proposition, à garantir par le code) : le projet revient comme avant.
- Fermer pendant l'opération ne l'arrête pas ; rouvert, le panneau montre la progression.

## Compte (repris de WorkTable)
**Pilule** (`sidebar.rs`, `account_button`) : ronde de 56, x = 16, y = 36 depuis le haut de la fenêtre, même fond, liseré et ombre que les autres pilules, sans marge intérieure. Contenu : avatar GitHub rond ; sinon initiales ; sans compte, icône de personne. Liseré `BORDER`, `TEXT_MUTED` au survol, `TEXT` de 2 quand le panneau est ouvert, anneau de focus. Bulle « Compte », nom accessible « Compte : nom » ou « Compte : non connecté ». Visible sur la bibliothèque et la page projet, masquée dans le lecteur. La pilule des pages reste centrée, bornée entre `36 + 56 + 16` et la pilule ⚙️.

**Écran de connexion** (`login_screen.rs`) : au lancement sans compte, ou depuis le panneau Compte. Sans pilules. Bloc centré de 380, marge 28, rayon 16, `overlay_frame` en `SURFACE`, fondu et glissement de 12 en 0,25 s. Titre 28, bouton principal de 40 à la largeur du bloc, avertissement « TOUS tes dépôts », filet, « Continuer sans compte ». Le code remplace le contenu du même bloc. Réussi : avatar de 104, nom, puis fondu flou (0,3 s) et révélation de l'app (0,7 s).

**Panneau Compte** (`account_panel.rs`) : règles 1 à 11, 640 de large, haut et bas à 16 %. En-tête centré : avatar de 96 (64 sous 900 de large), nom 26, identifiant, « Se déconnecter » ; filet ; zone défilante « Signature des versions » (Nom, E-mail). La confirmation de déconnexion s'affiche à la place du bouton, focus sur « Annuler ». Un seul compte : ni bulles d'autres comptes, ni import d'image.

**Avatar** : reçu de GitHub, affiché rond. En cours de réception ou en échec : initiales, sans bloquer.

## Bande du projet : deux boutons empilés et « Ouvrir » (étape 2)
Remplace, pour l'étape 2, le bouton « Ouvrir » seul de « Page d'un projet ». Maquette : `versions.html`.

| | Large (≥ 900) | Étroit (< 900) |
|---|---|---|
| Récupérer et Envoyer empilés (bloc l × h), écart 5 (3) | 178 × 89 | 142 × 71 |
| Ouvrir (carré) | 89 | 71 |
| Écart entre le bloc et Ouvrir | 8 | 8 |
| Marge à droite, écarts avec l'image et l'état | 13 | 8 |
| Icône, mot, compteur | 21, 14, 11 | 13, 11, 11 |
| Largeur minimale de l'état | 180 | 150 |
| Image de la bande | 466 × 178 au plus | 322 × 123 au plus |

- **Largeur de l'image** : `min(max, intérieur − 2 écarts − marge − bloc − 8 − Ouvrir − minimum de l'état)`.
- **Bouton** : rayon 8, icône à gauche, mot, compteur calé à droite. Récupérer : flèche qui descend dans un bac ; Envoyer : flèche qui monte hors du bac.
- **Compteurs** : Récupérer, le nombre de versions ; Envoyer, crayon + fichiers changés et flèche haute + versions à envoyer. Sans rien : pas de compteur, bouton désactivé avec bulle.
- **État dans la bande** : formes courtes, « 3 changements », « 2 nouveautés ».
- **Désactivés** (liseré pointillé, bulle qui dit pourquoi) : pendant une opération les deux boutons, et « Ouvrir » pendant une récupération ; hors ligne et accès refusé, les deux ; Unreal ouvert, « Récupérer » ; moteur introuvable, « Ouvrir ».
- **Sans Git** : un seul bouton « Mettre sous Git » (T8) à la taille du bloc, 178 × 89 (142 × 71). Un projet sous Git ouvre le même panneau par « Vérifier la configuration » (menu « Autres actions » de la page, proposition).
- **Tabulation** : retour, état (vérifier, détail, Annuler), « Ouvrir le dossier », Récupérer (ou Mettre sous Git), Envoyer, Ouvrir. Un bouton désactivé est sauté.
