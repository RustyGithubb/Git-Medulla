# Hub de projets Unreal : cahier des charges

24 déc. 2026 · Dorian

> Transcription du PDF « Hub de projets Unreal cahier des charges ». Le contenu n'est pas modifié ; les écarts constatés depuis sont notés dans `docs/cadrage.md`.

Le Hub est une application Windows, libre et gratuite, qui réunit tous les projets Unreal d'une machine : les ouvrir, les cloner, les synchroniser et consulter leurs documents. Un plugin Unreal léger donne accès aux mêmes actions depuis l'éditeur. « Hub » est un nom provisoire.

## Objectifs et périmètre

Git doit travailler en arrière-plan : l'utilisateur récupère, envoie et réserve des fichiers sans connaître le vocabulaire Git.

### Public

- **D'abord :** Dorian, technical game designer, sur ses projets personnels de 3 à 4 Go au maximum.
- **Ensuite :** une mise à disposition en libre service, pour des équipes d'environ 10 personnes.

### Dans le périmètre

- Lister et ouvrir les projets Unreal présents sur la machine
- Connecter son compte Git, puis cloner, récupérer et envoyer
- Réserver un fichier pour éviter que deux personnes le modifient
- Consulter les PDF, PNG et documents du projet
- Créer et tenir à jour des documents, et suivre les tâches
- Héberger les projets personnels sur le NAS

### Hors périmètre

- Édition simultanée d'un même document et bases de données à la Notion
- Fusion automatique de deux versions d'un Blueprint ou d'une map
- Fonctions Git avancées : rebase interactif, cherry-pick, sous-modules
- Intégration d'une IA payante
- Publicité, abonnement et télémétrie

### Règles de travail pour Claude Code

- Ne jamais faire de commit, branche, tag ou push sans l'accord explicite de Dorian. Lui donner les commandes à lancer.
- Ne développer que ce qui est demandé dans l'étape en cours, sans ajout.
- Utiliser les agents du projet (explorateur, planificateur, build-fixer, relecteur) et Gardien DA pour l'interface.
- S'arrêter à la fin de chaque étape et attendre la validation.

## Recherches et décisions

Le Hub s'appuie sur Git et Git LFS, pas sur GitHub Desktop. GitHub Desktop est lui-même une interface posée sur Git : passer par lui ajouterait une couche sans rien apporter.

### Ce qui existe déjà

| Solution | Ce qu'elle apporte | Limite pour ce projet | Usage retenu |
|---|---|---|---|
| [Anchorpoint](https://www.anchorpoint.app/policies/facts) | Git pour artistes, verrous rapides, plugin Unreal | Gratuit seulement en solo et non commercial | Référence d'ergonomie |
| [Project Borealis UEGitPlugin](https://github.com/ProjectBorealis/UEGitPlugin) | Git, LFS et verrous dans Unreal, licence MIT | À compiler soi-même avec Visual Studio | Réutilisé tel quel |
| [GitGud](https://raw.githubusercontent.com/qiral/gitgud/main/README.md) | Client Git libre (MIT), cœur Rust, connexion GitHub | Début de développement ; LFS et verrous non mentionnés | Exemple de code à étudier |
| [Lore](https://raw.githubusercontent.com/EpicGames/lore/main/README.md) | Outil de versions d'Epic, MIT, écrit en Rust | Avant la 1.0 : formats et API peuvent changer | À réévaluer à la 1.0 |

### Constats qui orientent la conception

- **Aucun de ces outils ne réunit tout.** Bibliothèque de projets, documents, tâches et Git au même endroit : c'est là que le Hub a sa place.
- **Le stockage GitHub gratuit se remplit vite.** Un compte gratuit inclut [10 Gio de stockage LFS et 10 Gio de téléchargement par mois](https://docs.github.com/en/billing/concepts/product-billing/git-lfs). Chaque version d'un fichier compte en entier : un asset de 500 Mo modifié une fois occupe 1 Go.
- **Un verrou ne suffit pas.** On peut verrouiller et modifier une version périmée si l'on n'a pas [récupéré les changements avant](https://www.stevestreeting.com/2020/08/09/my-unreal-engine-vcs-setup-gitea--git--lfs--locking/). Le Hub vérifie donc toujours le serveur avant de réserver.
- **Unreal sait comparer deux Blueprints.** Son [outil de diff](https://dev.epicgames.com/documentation/en-us/unreal-engine/ue-diff-tool-in-unreal-engine) couvre les Blueprints et les types proches. Le Hub l'ouvre au lieu d'en recréer un.

### Décisions

| Sujet | Choix | Raison |
|---|---|---|
| Accès à Git | Lancer `git` et `git-lfs` installés | Même comportement qu'en ligne de commande, verrous LFS compris |
| Plugin | Borealis pour les versions, plus un petit plugin compagnon | Pas de fork à entretenir |
| Documents | Markdown dans le dépôt | Ni serveur ni format propriétaire |
| Hébergement | GitHub ou Forgejo, choisi projet par projet | Équipes sur GitHub, projets personnels sur le NAS |
| Licence | MIT | Simple, et compatible avec Borealis |
| Système | Windows d'abord | Machine principale de Dorian |

## Architecture

Toute la logique vit dans un cœur Rust commun. L'app et le plugin ne font qu'afficher et demander, ce qui évite de coder deux fois chaque fonction.

**App et plugin partagent un seul cœur**

- **App Hub (Windows)** : projets, synchronisation, documents, tâches. Fonctionne même quand Unreal est fermé. → cœur
- **Plugin Unreal (C++)** : quelques boutons dans l'éditeur. Appelle `hub-cli`, aucune logique propre. → cœur
- **Cœur Rust (hub-core)** : catalogue de projets, moteur de versions, verrous, documents et tâches, comptes. Le moteur de versions est une interface : Git aujourd'hui, Lore éventuellement plus tard. Il s'appuie sur :
  - **git et git-lfs**, programmes installés sur la machine, reliés à :
    - **GitHub** : projets d'équipe et code
    - **Forgejo sur le NAS** : projets personnels, 3 à 4 Go
  - **Dossier du projet** : `.uproject`, `Content`, `Docs` et `.hub` (réglages, tâches)
  - **Unreal Editor** : ouverture du projet, comparaison de Blueprints

L'app utilise le cœur directement ; le plugin passe par `hub-cli`, un petit programme qui répond en JSON.

### Base technique

Le Hub reprend l'interface et les notes de WorkTable, dans un **dépôt séparé**. Avant d'écrire du code, Claude Code inspecte WorkTable et liste ce qui est réutilisable, ce qui doit être adapté et ce qui ne doit pas être copié.

- Garder le framework d'interface de WorkTable, sauf blocage constaté.
- Ne reprendre aucune donnée personnelle, aucun identifiant et aucun historique Git de WorkTable.
- Laisser de côté mail, calendrier, HyperPlanning et l'onglet Blueprint.

### Organisation du dépôt

```text
hub/
  crates/
    hub-core/        logique, sans interface
    hub-cli/         commandes, réponses JSON
    hub-app/         application Windows
  plugin/HubUnreal/  plugin Unreal léger
  design/            livrables de Gardien DA
  docs/              installation, contribution
  tests/fixtures/    faux projets Unreal, très légers
  LICENSE            MIT
```

### Modules du cœur

| Module | Rôle |
|---|---|
| `projects` | Trouver les `.uproject`, lire la version d'Unreal, ouvrir l'éditeur |
| `vcs` | Interface générique : état, récupérer, envoyer, historique, verrous |
| `vcs::git` | Mise en œuvre avec `git` et `git-lfs` |
| `accounts` | Connexion, stockage protégé des jetons, liste des dépôts |
| `library` | Index des PDF, images et documents |
| `tasks` | Lecture et écriture des tâches |
| `config` | Réglages de la machine et du projet |

### Fichiers ajoutés à un projet

Documents et tâches sont de simples fichiers dans le dépôt. Ils sont clonés et versionnés avec le jeu, et restent lisibles sans le Hub.

```text
MonProjet/
  MonProjet.uproject
  Content/
  Docs/              documents Markdown, PDF, PNG
  .hub/
    project.toml     réglages partagés
    tasks/0001.md    une tâche par fichier
```

Une tâche par fichier limite les conflits quand deux personnes modifient le tableau. Les réglages propres à la machine (dossiers à scanner, taille de fenêtre) restent dans `%APPDATA%`, hors du dépôt.

```toml
# .hub/project.toml
schema = 1
name = "Mon Projet"
mode = "solo"            # solo ou equipe
docs_dir = "Docs"
task_columns = ["À faire", "En cours", "Terminé"]
```

## Fonctionnalités

Chaque fonction est terminée quand son critère est vérifié sur un vrai projet, pas seulement dans les tests.

### Vocabulaire de l'interface

| Mot affiché | Action Git |
|---|---|
| Récupérer | `fetch`, puis fusion si elle est sans risque |
| Envoyer | `add`, `commit`, puis `push` |
| Réserver / Libérer | `git lfs lock` / `git lfs unlock` |
| Version | commit |
| Branche | `branch`, `switch` |

### Bibliothèque de projets (étape 1)

- Scanner les dossiers choisis par l'utilisateur à la recherche de fichiers `.uproject`.
- Ignorer `Binaries`, `Intermediate`, `Saved` et `DerivedDataCache`.
- Afficher nom, vignette, version d'Unreal, taille, date de modification et état Git.
- Lire la version dans `EngineAssociation`. C'est un numéro pour un moteur du launcher, un identifiant pour un moteur compilé soi-même.
- Chercher la vignette dans l'écran de lancement du projet (`Content/Splash`), puis dans son image `.png`, dans `Saved/AutoScreenshot.png` et dans l'écran de lancement du moteur, sinon afficher un visuel par défaut.
- Ouvrir le projet dans Unreal, ouvrir son dossier, l'épingler ou le masquer.

**Critère :** tous les projets des dossiers choisis apparaissent. Un projet dont le moteur manque est signalé, sans faire échouer le scan.

### Page d'un projet et lecture (étape 1)

- Onglets : Aperçu, Changements, Documents, Tâches, Réglages. Les onglets d'une étape future restent masqués.
- Lire PDF, PNG, JPG et Markdown sans quitter l'app, avec zoom et recherche par nom.
- Ouvrir tout autre format avec l'application Windows par défaut.

**Critère :** un PDF de 50 pages et une image 4K s'ouvrent sans figer l'interface.

### Synchronisation (étape 2)

- **Cloner :** choisir un dépôt dans la liste du compte ou coller une adresse, choisir le dossier, suivre la progression, annuler.
- **Récupérer :** toujours vérifier le serveur d'abord. Si Unreal est ouvert sur ce projet, demander de le fermer avant de remplacer des assets.
- **Envoyer :** montrer les fichiers modifiés, demander un message, récupérer les nouveautés, puis envoyer.
- **Conflit sur un asset :** proposer « garder ma version » ou « prendre celle du serveur ». L'autre version est toujours copiée dans un dossier de secours.
- **Mettre un projet sous Git :** créer `.gitignore` et `.gitattributes`, activer LFS, faire la première version.
- **Vérifier la configuration :** Git et LFS présents, assets bien suivis par LFS, fichiers trop lourds, nom et e-mail renseignés.

Modèle de `.gitattributes`, à créer avant le premier envoi :

```gitattributes
*.uasset filter=lfs diff=lfs merge=binary -text lockable
*.umap   filter=lfs diff=lfs merge=binary -text lockable
*.fbx    filter=lfs diff=lfs merge=binary -text
*.png    filter=lfs diff=lfs merge=binary -text
*.wav    filter=lfs diff=lfs merge=binary -text
*.pdf    filter=lfs diff=lfs merge=binary -text
```

Avec `lockable`, Git LFS met les fichiers en lecture seule tant qu'ils ne sont pas réservés. C'est utile en équipe et gênant seul : le mode **solo** retire cet attribut, le mode **équipe** le garde.

**Critère :** cloner, modifier, envoyer, puis récupérer sur un second dossier redonne des fichiers identiques. Une coupure réseau au milieu ne perd aucun fichier local.

### Réservations (étape 3)

- Voir qui a réservé quoi et depuis quand.
- Réserver ou libérer un ou plusieurs fichiers.
- Refuser la réservation d'un fichier dont la version locale est périmée, et proposer de récupérer.
- Forcer une libération seulement après une confirmation qui nomme la personne concernée.

**Critère :** deux comptes ne peuvent pas réserver le même fichier, et le second voit le nom du premier.

### Documents et tâches (étape 4)

- Créer, modifier, renommer et classer des documents Markdown, à partir de modèles (GDD, compte rendu, fiche mécanique).
- Glisser une image dans un document : elle est copiée dans `Docs/`.
- Tableau de tâches par colonnes : titre, responsable, échéance, étiquettes, lien vers un document ou un asset.
- En équipe, prévenir si un document a changé sur le serveur avant de le modifier.
- Enregistrer localement en continu. L'envoi reste une action volontaire.

**Critère :** les documents et tâches créés dans le Hub s'ouvrent correctement dans un éditeur de texte ordinaire.

### Exigences générales

- **Sécurité des fichiers :** aucune action ne supprime ou n'écrase un travail local sans copie de secours et confirmation.
- **Réactivité :** les opérations Git tournent en arrière-plan, avec progression et annulation.
- **Hors ligne :** bibliothèque, lecture, documents et tâches fonctionnent sans réseau.
- **Erreurs :** un message en français dit quoi faire, le détail technique reste copiable.
- **Langues :** français d'abord, textes regroupés pour permettre l'anglais.

## Connexion du compte Git

L'utilisateur connecte son compte GitHub depuis les réglages, en validant un code dans son navigateur. Le Hub ne voit jamais son mot de passe.

### Parcours GitHub

1. L'utilisateur clique sur « Connecter GitHub ».
2. Le Hub affiche un code à 8 caractères et ouvre `github.com/login/device`.
3. L'utilisateur saisit le code et autorise l'app.
4. Le Hub reçoit un jeton, le range dans le Gestionnaire d'identification Windows, puis affiche le nom et l'avatar du compte.
5. La liste des dépôts devient disponible pour le clonage.

Cette méthode, le [device flow de GitHub](https://docs.github.com/en/apps/oauth-apps/building-oauth-apps/authorizing-oauth-apps), convient à une app libre : elle n'exige aucun secret, qui serait visible dans un code public.

### Points techniques

- Créer une OAuth App sur GitHub et y activer le device flow. Sans cela, l'API répond `device_flow_disabled`.
- Interroger GitHub au rythme indiqué par `interval`, et ralentir de 5 secondes sur `slow_down`.
- Le code expire au bout de 15 minutes : prévoir « Obtenir un nouveau code ».
- Gérer le refus (`access_denied`) et l'expiration (`expired_token`).
- Activer les jetons expirants : 8 heures, renouvelés automatiquement.

### Type d'application GitHub

Le choix de départ est une **OAuth App** avec la portée `repo`, plus simple à prendre en main. Elle donne accès à tous les dépôts de l'utilisateur, ce que l'écran de connexion doit dire clairement.

Une [GitHub App](https://docs.github.com/en/apps/oauth-apps/building-oauth-apps/differences-between-github-apps-and-oauth-apps) limite l'accès aux dépôts choisis, mais il faut l'installer sur chaque compte ou organisation. À réexaminer avant la mise en libre service.

### Compte sur le NAS (Forgejo)

Pour Forgejo, l'utilisateur saisit l'adresse du serveur et un **jeton d'application aux droits limités**, créé dans son compte Forgejo. La connexion OAuth de Forgejo n'est pas retenue : [elle ne gère pas encore les portées](https://forgejo.org/docs/latest/user/authentication/oauth2-provider/), donc un jeton obtenu ainsi peut tout faire au nom de l'utilisateur.

### Autres hébergeurs

GitLab, Bitbucket et Azure DevOps passent par [Git Credential Manager](https://github.com/git-ecosystem/git-credential-manager), qui ouvre sa propre fenêtre de connexion. Le clonage se fait alors par adresse, sans liste de dépôts.

### Règles de sécurité

- Aucun jeton dans un fichier de réglages, un journal, une adresse de dépôt ou une ligne de commande.
- Transmettre le jeton à Git par un assistant d'identification, uniquement pour l'hôte concerné.
- Lancer Git sans passer par un shell, avec des arguments séparés, et désactiver ses questions en terminal (`GIT_TERMINAL_PROMPT=0`).
- N'accepter que HTTPS et SSH pour les adresses distantes.
- Avant d'ouvrir un projet cloné, rappeler qu'il peut contenir du code et des plugins exécutés par Unreal.
- « Déconnecter » efface le jeton de la machine et indique où révoquer l'accès sur GitHub.

**Critère :** connexion, redémarrage de l'app, clonage d'un dépôt privé, puis déconnexion. Après cela, une recherche du jeton dans les fichiers et les journaux ne trouve rien.

## Apparence : mission de Gardien DA

Gardien DA définit l'apparence du Hub avant tout développement d'interface, et valide ensuite chaque écran. Aucun écran n'est codé sans sa maquette ou son accord.

### Point de départ

- Partir de la direction artistique monochrome de WorkTable : mêmes onglets, mêmes réglages, même famille visuelle.
- Donner au Hub une identité propre, car il sera publié séparément.
- Laisser la place aux vignettes des projets, seuls éléments très colorés de l'interface.
- Ne pas reprendre les logos d'Unreal, d'Epic ou de GitHub comme identité du Hub.

### Écrans à concevoir

| Écran | Ce que l'utilisateur doit comprendre tout de suite | Étape |
|---|---|---|
| Premier lancement | Quels dossiers scanner | 1 |
| Bibliothèque | Quels projets j'ai, lesquels ne sont pas à jour | 1 |
| Page d'un projet | Où en est ce projet, comment l'ouvrir | 1 |
| Lecteur PDF, image, Markdown | Le document, avec le moins d'interface possible | 1 |
| Connexion du compte | Le code à saisir et ce que j'autorise | 2 |
| Clonage | Quel dépôt, où, combien de temps il reste | 2 |
| Changements et envoi | Ce que je vais envoyer | 2 |
| Conflit | Les deux versions, et laquelle je garde | 2 |
| Réservations | Qui travaille sur quoi | 3 |
| Panneau du plugin Unreal | Les quatre actions principales | 3 |
| Éditeur de document et tableau de tâches | Le contenu avant les outils | 4 |

### États à prévoir sur chaque écran

Vide, chargement, hors ligne, erreur, opération en cours, action réussie. Pour un projet : à jour, changements locaux, nouveautés sur le serveur, les deux à la fois, sans Git, moteur introuvable.

### Contraintes

- Une information ne repose jamais sur la couleur seule : toujours une icône ou un mot avec.
- Contraste d'au moins 4,5:1 pour le texte courant.
- Tout est utilisable au clavier, avec un focus visible.
- Fenêtre utilisable dès 1024 × 640, et avec Windows réglé à 150 %.
- Les actions qui écrasent ou suppriment se distinguent nettement des autres.
- Le plugin suit le style de l'éditeur Unreal. Il reprend les mots et icônes du Hub, pas son habillage.

### Livrables, dans `design/`

- [ ] `direction.md` : intentions, principes, ce qui vient de WorkTable et ce qui change
- [ ] `tokens` : couleurs, typographie, espacements et rayons, dans le format utilisé par WorkTable
- [ ] `composants.md` : boutons, cartes de projet, onglets, listes, badges d'état, fenêtres de confirmation
- [ ] Maquettes des écrans de l'étape 1, avec leurs états
- [ ] Trois propositions de nom et d'icône pour l'app

**Critère :** Dorian valide la direction et les maquettes de l'étape 1 avant que le développement de l'interface commence. Les maquettes suivantes sont faites au début de chaque étape.

## Plugin Unreal

Le plugin compagnon ajoute un menu Hub dans l'éditeur et délègue tout au cœur. La gestion des versions dans Unreal reste assurée par Project Borealis.

### Fonctions

- Quatre boutons : Récupérer, Envoyer, Réserver, Ouvrir le Hub.
- Un indicateur d'état : à jour, changements locaux, nouveautés sur le serveur.
- « Réserver » et « Ouvrir la documentation » dans le menu contextuel d'un asset.
- Avant un envoi, proposer d'enregistrer les assets modifiés.
- « Récupérer » passe par le Hub quand des assets ouverts doivent être remplacés, pour éviter les fichiers bloqués.

### Échange avec le cœur

`hub-cli` reçoit une commande et répond en JSON, avec un numéro de version du format. Le plugin l'appelle en arrière-plan pour ne pas figer l'éditeur.

```text
hub-cli status --project "D:/Jeux/MonProjet" --json
{ "schema": 1, "ok": true, "data": { "local_changes": 3, "behind": 0, "locks": 1 } }
```

### Points d'attention avec Project Borealis

Ces points viennent de [sa documentation](https://github.com/ProjectBorealis/UEGitPlugin) :

- Il faut le compiler avec Visual Studio, même pour un projet entièrement en Blueprint.
- Les règles LFS doivent viser `*.uasset` et `*.umap`, pas `Content/**`.
- `bSCCAutoAddNewFiles=False` est nécessaire dans la configuration du projet.
- `r.Editor.SkipSourceControlCheckForEditablePackages=1` est recommandé dans `DefaultEngine.ini`. Un utilisateur signale des enregistrements très lents sans ce réglage.
- L'envoi depuis Unreal libère la réservation.

Les versions d'Unreal prises en charge n'y sont pas indiquées. Il faut donc tester avec la version de Dorian au début de l'étape 3.

**Critère :** sur un projet Blueprint, réserver, modifier et envoyer un asset se fait sans quitter Unreal, et le Hub affiche le même état.

## Intégration du NAS

Le NAS héberge les projets personnels avec Forgejo, un serveur Git libre et léger. Les projets d'équipe restent sur GitHub.

### Mise en place

- Installer Forgejo sur le Mac mini sous Debian, avec LFS activé et les données sur le SSD.
- Fermer les inscriptions publiques et créer les comptes à la main.
- Permettre l'accès à distance par un réseau privé de type Tailscale, car la box ne permet pas d'ouvrir de ports.
- Ajouter à la console NAS une carte Forgejo : service actif, espace utilisé, dernière sauvegarde, redémarrage.
- Dans le Hub, proposer « Mon NAS » comme destination au moment de mettre un projet sous Git.

### Débit

À 20 Mbit/s, cloner un projet de 4 Go prend environ 27 minutes, puis seuls les fichiers modifiés circulent. Le Wi-Fi du Mac mini est lent et coupe souvent : mesurer le débit réel, et préférer l'Ethernet, au besoin par adaptateur USB.

### Sauvegarde

Un seul disque n'est pas une sauvegarde. Il faut une copie régulière sur un autre support, avec trois éléments : base de données, dépôts et fichiers LFS.

Sur Gitea, dont Forgejo est issu, la commande `dump` n'inclut pas les fichiers LFS, donc les assets. Vérifier ce point sur la version de Forgejo installée et copier le dossier LFS à part si nécessaire.

**Critère :** un projet restauré depuis la sauvegarde, sur une autre machine, s'ouvre dans Unreal avec tous ses assets.

## Étapes de construction

Chaque étape donne une app utilisable et se termine par une validation de Dorian.

1. **Cadrage.** Inspection de WorkTable, direction artistique et maquettes de l'étape 1 par Gardien DA.
   - Fin : inventaire de réutilisation et maquettes validés.
2. **Étape 1, Hub local.** Bibliothèque, page de projet, lecture des PDF, images et Markdown. Aucune écriture dans les projets.
   - Fin : Dorian ouvre ses projets depuis le Hub au quotidien.
3. **Étape 2, compte et synchronisation.** Connexion GitHub, clonage, récupération, envoi, conflits, vérification de la configuration.
   - Fin : un cycle complet réussi sur une copie de projet, puis sur un vrai projet.
4. **Étape 3, réservations et plugin.** Verrous dans le Hub, `hub-cli`, plugin compagnon, Project Borealis.
   - Fin : test à deux comptes sur un même projet.
5. **Étape 4, documents et tâches.** Éditeur Markdown, modèles, tableau de tâches.
   - Fin : un projet réel est suivi dans le Hub.
6. **Étape 5, NAS.** Forgejo, accès à distance, carte dans la console, sauvegarde.
   - Fin : une restauration complète réussie.
7. **Publication.** Installeur, documentation, guide de contribution, revue de sécurité.
   - Fin : installation réussie sur une machine vierge par quelqu'un d'autre.

Le NAS peut avancer en parallèle dès la fin de l'étape 2, car il ne dépend ni du plugin ni des documents.

### Tests

- **Automatiques :** cœur testé sur de faux projets légers et un serveur Git local. Cas à couvrir : accents et espaces dans les chemins, chemins longs, réseau coupé, disque plein, historique divergent, conflit binaire, jeton expiré.
- **Manuels :** toujours sur une copie de projet, avec Unreal ouvert puis fermé.
- **Avant chaque validation :** compilation sans avertissement, tests au vert, passage du relecteur, contrôle visuel par Gardien DA.

### Risques

| Risque | Conséquence | Réponse |
|---|---|---|
| Perte de travail local | Très grave | Copies de secours, confirmation, tests sur copies |
| Périmètre qui grossit vers un Notion complet | Projet jamais fini | Liste « hors périmètre », une étape à la fois |
| Plugin à recompiler à chaque version d'Unreal | Maintenance régulière | Plugin minimal, logique dans le cœur |
| Quota LFS GitHub dépassé | Envois bloqués | Alerte avant l'envoi, NAS pour les projets personnels |
| NAS lent ou injoignable | Synchronisation impossible | Travail hors ligne, reprise automatique, Ethernet |
| App non signée | Alerte Windows à l'installation | L'expliquer dans la documentation |

### Points à trancher

- [ ] Quelle version d'Unreal sert de référence pour le plugin ?
  - 5.7.4
- [ ] Quel nom et quelle icône ? (propositions de Gardien DA)
  - Nom temporaire : Ue Hub
- [ ] Quel débit réel vers le NAS, et l'Ethernet est-il possible ?
  - Je ne peux dire actuellement.
- [ ] Sur quel support faire la sauvegarde du NAS ?
  - Je ne comprends pas la question.
- [ ] Les tâches restent-elles seulement dans le Hub, ou faut-il un lien avec Todoist ?
  - Non, nous créerons notre propre outil de programmation.

## Première consigne pour Claude Code

À coller dans une session ouverte sur le nouveau dépôt, avec ce document dans `docs/cahier-des-charges.md` et WorkTable accessible en lecture :

```text
Lis docs/cahier-des-charges.md en entier. Réalise uniquement le cadrage.

1. Avec l'agent explorateur, inspecte WorkTable sans le modifier. Écris
   docs/inventaire-worktable.md : framework, modules réutilisables, éléments
   à adapter, éléments à ne pas copier.
2. Confie à Gardien DA la section « Apparence : mission de Gardien DA ».
   Il produit ses livrables dans design/.
3. Avec l'agent planificateur, propose le découpage de l'étape 1 en petites
   tâches, chacune avec un test.

N'écris aucun code d'application. Ne fais ni commit ni push : donne-moi les
commandes. Termine par tes questions et attends ma validation.
```

Recherches consultées en décembre 2026 ; les pages liées dans le texte servent de sources.
