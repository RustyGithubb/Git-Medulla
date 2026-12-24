# Étape 1 : découpage

## Principes communs

- Seuls `hub-core` et `hub-app` sont créés.
- Aucun code d'interface (T5 et suivantes) avant la validation des maquettes et des tokens de `design/`.
- Aucune écriture dans les projets Unreal. Épinglage, masquage et moteurs choisis vont dans la configuration de la machine (`%APPDATA%`, ou son équivalent Linux).
- Chaque tâche se termine avec `cargo build` sans avertissement et des tests au vert.
- Les tests utilisent `tests/fixtures`, jamais le projet `test` réel. Le `.gitignore` du Hub ne doit pas exclure les faux dossiers `Saved` et `Binaries` des fixtures.
- Les textes affichés sont en français et regroupés. Les erreurs disent quoi faire, avec un détail technique copiable.

## Ce que l'étape 1 peut dire de Git

Sans `fetch`, le Hub ne connaît pas l'état du serveur.

| Situation locale | Affichage proposé |
|---|---|
| Pas de dépôt | « Sans Git » |
| Git absent ou en erreur | « État Git indisponible », avec le détail |
| Fichiers modifiés | « Changements locaux » |
| Versions en avance sur la dernière référence connue | « Versions non envoyées » |
| Rien de tout cela | « Aucun changement local » |
| Versions en retard sur la dernière référence connue | « Nouveautés déjà repérées » |
| Dépôt avec serveur distant, dans tous les cas | « Serveur non vérifié » en complément |

« À jour » ne s'affiche jamais à l'étape 1. Les maquettes doivent prévoir « Serveur non vérifié ». La colonne « lesquels ne sont pas à jour » ne sera complète qu'à l'étape 2.

## Tâches

Ordre : T1 à T6 donnent une première version utilisable (lister et ouvrir ses projets). T4 est indépendante et peut être faite dès le début.

### T1. Socle et configuration

- **Objectif :** créer le workspace et lire ou écrire les réglages de la machine (dossiers à scanner, moteurs, épinglés, masqués).
- **Fichiers :** `Cargo.toml`, `rustfmt.toml`, `.gitignore`, `LICENSE`, `crates/hub-core/{Cargo.toml, src/lib.rs, src/config.rs, src/paths.rs, src/error.rs}`.
- **Test automatique :** aller-retour de la configuration dans un dossier temporaire avec accents et espaces. Un fichier absent donne les valeurs par défaut. Un fichier corrompu est conservé en copie et signalé. Une écriture interrompue (erreur simulée, comme un disque plein) laisse l'ancien fichier intact.
- **Vérification Dorian :** `cargo test` passe sur Rocky.
- **Dépendances :** aucune.

### T2. Scan des projets

- **Objectif :** trouver les `.uproject` et lire nom et `EngineAssociation`.
- **Fichiers :** `crates/hub-core/src/projects/{mod.rs, scan.rs, uproject.rs}`, `tests/fixtures/projets/…`, `crates/hub-core/tests/scan.rs`.
- **Test automatique :** sur les fixtures, la liste exacte attendue est trouvée.
  - Les `.uproject` placés dans `Binaries`, `Intermediate`, `Saved` et `DerivedDataCache` sont ignorés.
  - Cas couverts : accents, espaces, chemin long, JSON invalide (projet signalé, scan poursuivi), dossier inexistant, lien symbolique en boucle (les liens vers des dossiers ne sont pas suivis, sauf un dossier choisi), annulation.
  - L'empreinte des fixtures (liste, tailles, dates, contenu) est identique avant et après.
- **Vérification Dorian :** aucune à ce stade.
- **Dépendances :** T1.

### T3. Détection et choix des moteurs

- **Objectif :** associer chaque projet à un dossier de moteur, ou le déclarer introuvable, avec un choix manuel prioritaire.
- **Fichiers :** `crates/hub-core/src/projects/engines/{mod.rs, linux.rs, windows.rs}`, `config.rs`, `tests/fixtures/moteurs/…`.
- **Règles :**
  - Linux : lire `~/.config/Epic/UnrealEngine/Install.ini`. Vérifier que chaque dossier existe.
  - `"5.7"` et `UE_5.7` désignent le même moteur.
  - La version d'un dossier choisi à la main est lue dans `Engine/Build/Build.version`.
  - Pour un identifiant de moteur compilé soi-même, l'utilisateur associe le dossier à cet identifiant.
  - Les analyseurs Windows reçoivent du texte ou des valeurs en entrée, pour être testables sous Linux.
- **Test automatique :**
  - `Install.ini` pointant vers un dossier disparu : « moteur introuvable », sans échec du scan.
  - `EngineAssociation = "5.7"` avec la clé `UE_5.7` : résolu.
  - Choix manuel d'un faux moteur 5.7.4 : prioritaire sur l'entrée périmée, et résolu.
  - Dossier choisi sans `Build.version` : refusé avec un message.
  - `Install.ini` absent ou mal formé.
  - Extraits Windows (registre et `LauncherInstalled.dat`), avec un identifiant entre accolades.
- **Vérification Dorian :** aucune avant T6.
- **Dépendances :** T1, T2.

### T4. Essai de rendu PDF (jetable)

- **Objectif :** choisir la bibliothèque PDF avant de construire le lecteur.
- **Fichiers :** `essais/pdf/` (hors workspace, sans interface), `docs/decision-pdf.md`, `tests/fixtures/docs/50-pages.pdf`.
- **Candidats** (licences de mémoire, à vérifier dans les dépôts) :
  - `pdfium-render` : liaison vers PDFium, licences permissives, mais une bibliothèque native à distribuer avec l'app.
  - `hayro` : tout en Rust, licence permissive, projet jeune.
  - `pdf_render` (projet pdf-rs) : tout en Rust, couverture du format à évaluer.
  - MuPDF (AGPL) et Poppler (GPL) sont écartés d'emblée pour une app MIT.
- **Critères :**
  - Licence compatible avec une distribution MIT.
  - Compilation et exécution sous Linux et Windows.
  - 50 pages sans figer : rendu page par page hors du fil d'interface. Seuil proposé : première page en moins d'une seconde.
  - Fidélité sur le PDF du cahier des charges (tableaux, polices, liens visibles).
  - Mémoire, taille ajoutée à l'exécutable, activité du projet.
- **Test automatique :** chaque candidat rend les 50 pages en images non vides. Temps de la première page, temps total et mémoire sont notés.
- **Vérification Dorian :** comparer les images de 3 pages par candidat et valider le choix.
- **Dépendances :** aucune.

### T5. Fenêtre de l'app et apparence

- **Objectif :** une app qui se lance, à la direction artistique validée, avec les règles 12 (cadre système) et 13 (matière).
- **Fichiers :** `crates/hub-app/{Cargo.toml, src/main.rs, src/app.rs, src/theme.rs, src/titlebar.rs, src/matiere.rs, src/widgets.rs, src/overlay.rs, src/prefs.rs, src/i18n.rs, src/sidebar.rs, src/settings.rs}`, adaptés de `/home/dnoirel/Documents/Git Projet/WorkTable/src`.
- **Test automatique :** les préférences font l'aller-retour, « Fusionner avec le système » est désactivé par défaut, et la matière par défaut est opaque.
- **Vérification Dorian :** lancer sous KDE. Basculer le cadre et les quatre matières, redémarrer, vérifier la conservation. Vérifier 1024 × 640, 150 % et le clavier avec focus visible.
- **Prévu, pas codé :** transition de 300 ms entre deux pages, ease-in-out, avec flou. Toute page change par `App::go`, seul endroit où la brancher. Elle arrive avec la deuxième page (T9).
- **Dépendances :** T1, maquettes et tokens validés. Le contenu des pages attend la validation de leur DA.

### T6. Premier lancement, bibliothèque et ouverture (première version utile)

- **Objectif :** choisir les dossiers, voir les projets, les ouvrir dans Unreal ou ouvrir leur dossier.
- **Fichiers :** `crates/hub-app/src/{first_run.rs, library.rs, settings.rs, jobs.rs}`, `crates/hub-core/src/projects/launch.rs`.
- **Contenu :** liste simple (nom, version, moteur introuvable), scan en arrière-plan avec progression et annulation, choix du dossier du moteur dans les réglages. La commande part sans shell, avec des arguments séparés.
- **Test automatique :** la commande construite est exacte pour Linux (`Engine/Binaries/Linux/UnrealEditor`) et Windows (`Engine/Binaries/Win64/UnrealEditor.exe`), avec accents et espaces. Sans moteur, on obtient une erreur et aucun processus.
- **Vérification Dorian :** ajouter `Unreal Projects`, voir `test` signalé sans moteur, choisir `App/Unreal Engine/Linux_Unreal_Engine_5.7.4`, ouvrir le projet, puis son dossier. Faire ensuite un premier essai sous Windows.
- **Dépendances :** T2, T3, T5.

### T7. Cartes de projet complètes

- **Objectif :** ajouter vignette, taille, date de modification, épinglage et masquage.
- **Fichiers :** `crates/hub-core/src/projects/metadata.rs`, `crates/hub-app/src/library.rs`, `config.rs`.
- **Test automatique :**
  - Vignette : `.png` du projet, sinon `Saved/AutoScreenshot.png`, sinon visuel par défaut. Une image corrompue donne le visuel par défaut.
  - Taille et date exactes sur les fixtures.
  - Épinglé et masqué conservés après rechargement, fixtures inchangées.
- **Vérification Dorian :** la vignette de `test` s'affiche, la taille est proche de celle du dossier entier (environ 125 Mo le 24 décembre 2026, dont 44 Mo de `Content`), un projet masqué peut être réaffiché.
- **Dépendances :** T6.

### T8. État Git en lecture seule

- **Objectif :** afficher l'état local selon le tableau ci-dessus.
- **Fichiers :** `crates/hub-core/src/vcs/{mod.rs, git.rs}`, `crates/hub-app/src/library.rs`, `crates/hub-core/tests/git_status.rs`.
- **Règles :**
  - Commande `git --no-optional-locks -c core.fsmonitor=false status --porcelain=v2 --branch -z -- .`, avec `GIT_OPTIONAL_LOCKS=0` et `GIT_TERMINAL_PROMPT=0`.
  - Aucune commande réseau.
  - Filtres définis dans le dépôt lui-même neutralisés aussi : ce sont des programmes, qu'un projet reçu en archive ferait lancer. Chaque sous-module est lu à part, avec les mêmes protections.
  - Limite connue : avec `core.splitIndex` (rare), Git change la date de `.git/sharedindex.*`, pas son contenu.
  - Filtres LFS neutralisés : ils écrivent dans `.git/lfs` pendant `status` (vérifié le 24 décembre 2026). Le Hub compare lui-même taille et empreinte SHA-256 des fichiers signalés avec leur pointeur LFS.
  - `core.fsmonitor` est neutralisé parce qu'il peut exécuter un programme configuré dans le dépôt.
- **Test automatique :** dépôts créés à l'exécution dans un dossier temporaire.
  - Chaque ligne du tableau, plus un projet en sous-dossier d'un dépôt et des noms accentués.
  - Fichier « touché » sans changement de contenu : `.git/index` et tout l'arbre, `.git` compris, restent identiques octet par octet.
  - Même contrôle dans un dépôt LFS, avec un asset touché puis un asset vraiment modifié.
  - Adresse distante injoignable : le résultat est identique, sans attente.
- **Vérification Dorian :** sur une copie d'un projet sous Git, modifier un asset et voir l'état, réseau coupé.
- **Dépendances :** T6.

### T9. Page d'un projet

- **Objectif :** une page unique sans onglets, selon `design/maquettes/projet.html` (validée le 24 décembre 2026). Les post-its de l'équipe sont reportés à l'étape 2.
- **Transition :** brancher ici le passage entre pages (300 ms, ease-in-out, flou).
- **Fichiers :** `crates/hub-app/src/{icons.rs, transition.rs, library/project.rs}`, `library.rs`.
- **Contenu :** état du projet, bouton d'ouverture, dossier et moteur, selon la maquette. Épingler et masquer restent dans la bibliothèque. Pas encore prévu dans une tâche : le panneau « Dernières versions » et le nombre exact de changements. Rien n'est écrit dans `.hub/`.
- **Test automatique :** le moteur choisi pour un projet est relu après redémarrage. Couvrir ici les projets sans `EngineAssociation`, que T3 signale sans proposer de choix.
- **Vérification Dorian :** aller de la bibliothèque à la page et revenir, à la souris et au clavier.
- **Dépendances :** T7, T8.

### T10. Documents et lecteur d'images

- **Objectif :** lister les documents, les chercher par nom, lire PNG et JPG avec zoom, ouvrir les autres formats avec l'app du système.
- **Fichiers :** `crates/hub-core/src/documents.rs`, `crates/hub-app/src/render.rs`, `crates/hub-app/src/library/{documents.rs, reader.rs}`.
- **Contenu :** tout le projet est parcouru, sauf les dossiers cachés et les quatre dossiers ignorés ; `Docs/` vient en premier, puis les plus récents (2 000 documents au plus). Première page des PDF avec `hayro`, début des Markdown. Seuls des formats de documents connus sont listés et ouverts, jamais un programme.
- **Test automatique :** l'index classe PDF, image, Markdown et autre, et exclut les quatre dossiers ignorés. La recherche trouve sans tenir compte de la casse. Une image 4K générée est décodée hors du fil d'interface, et une image corrompue donne une erreur.
- **Vérification Dorian :** ouvrir une image 4K, zoomer, redimensionner pendant le chargement, ouvrir un `.docx` hors de l'app.
- **Dépendances :** T9.

### T11. Lecteur Markdown

- **Objectif :** lire un document Markdown avec zoom, titres, listes imbriquées, tableaux et images locales.
- **Fichiers :** `crates/hub-app/src/{markdown.rs, library/reader/markdown.rs}`, `crates/hub-app/Cargo.toml`, `tests/fixtures/docs/`.
- **Contenu :** parseur `pulldown-cmark` (MIT). Images locales seulement ; une image en ligne est remplacée par son texte. Liens et images limités au dossier du projet ; un lien web s'ouvre dans le navigateur, au clic. Texte de 1 Mo au plus. Non pris en charge : liens vers un titre (`#titre`), notes de bas de page, formules.
- **Test automatique :** le document de référence produit la suite de blocs attendue. Une image absente ou distante ne déclenche ni erreur fatale ni accès réseau.
- **Vérification Dorian :** ouvrir le cahier des charges copié dans une copie de projet, puis comparer les tableaux avec un autre lecteur.
- **Dépendances :** T10.

### T12. Lecteur PDF et clôture de l'étape

- **Objectif :** lire un PDF avec zoom sans figer, puis vérifier les critères de l'étape.
- **Fichiers :** `crates/hub-app/src/{pdf.rs, library/reader/pdf.rs}`, `docs/licences/`. `hayro` ne demande aucun fichier natif.
- **Contenu :** livre ouvert selon `design/maquettes/lecteur.html`, première page seule comme une couverture (choix de Dorian), pages qui tournent en 450 ms.
- **Test automatique :** le PDF de 50 pages donne 50 pages, la première est rendue hors du fil d'interface et le rendu s'annule à la fermeture. Un PDF corrompu ou protégé donne un message en français.
- **Vérification Dorian :**
  - PDF de 50 pages et image 4K fluides, réseau coupé.
  - Sous Windows : détection des moteurs, ouverture, chemin long, 150 %.
  - Passage du relecteur et contrôle visuel par Gardien DA.
- **Dépendances :** T4, T10.

## Hypothèses non vérifiées

**Windows (emplacements lus dans le code source d'Unreal 5.7.4, pas essayés sur une machine)**

- `%ProgramData%\Epic\UnrealEngineLauncher\LauncherInstalled.dat` : JSON avec `InstallationList`, `AppName` (`UE_5.x`) et `InstallLocation`.
- Moteurs compilés sous `HKCU\SOFTWARE\Epic Games\Unreal Engine\Builds`, sous forme identifiant puis chemin.
- Chemins longs et `git` avec des chemins longs.

**Linux**
- Constaté : `Install.ini` pointe vers `.../5.7.4/Linux_Unreal_Engine_5.7.4`, alors que le moteur est dans `.../Unreal Engine/Linux_Unreal_Engine_5.7.4`, avec `UnrealEditor` et `Build.version`.
- Non vérifié : la forme des entrées d'`Install.ini` pour un moteur compilé soi-même, et le lancement effectif de l'éditeur avec le `.uproject` en argument.
- Constaté : le projet `test` a `.gitignore` et `.gitattributes`, et aucun `.git/HEAD` à sa racine. Il devrait donc s'afficher « Sans Git », sauf s'il est dans un dépôt parent.

**Choix d'interprétation**
- « Taille » compte tout le dossier du projet, `Saved` et `Intermediate` compris.
- « Date de modification » est la plus récente hors des quatre dossiers ignorés.
- La « recherche par nom » porte sur les noms de fichiers, pas sur le texte des documents.

**Bibliothèques et droits**
- Les licences et capacités des candidats PDF ne sont pas vérifiées (c'est l'objet de T4).

## Question

L'onglet Documents doit-il lister seulement le dossier `Docs/` du projet, ou tous les PDF, images et Markdown du projet (hors dossiers ignorés) ?
