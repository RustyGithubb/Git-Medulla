# Étape 2 : compte et synchronisation

**Proposition, à valider par Dorian.** Fin de l'étape : un cycle complet (cloner, modifier, envoyer, récupérer) réussi sur une copie de projet, puis sur un vrai projet.

## Principes communs

- C'est la première étape qui écrit dans les projets. Rien n'est écrasé ni supprimé sans copie de secours **et** confirmation.
- Mots affichés : Récupérer, Envoyer, Version, Copie de travail. Jamais les mots de Git.
- Une seule opération à la fois par projet, en arrière-plan, avec progression et « Annuler ».
- Git est lancé sans shell, avec `GIT_TERMINAL_PROMPT=0`. Aucun jeton dans un réglage, un journal, une adresse ou une ligne de commande. Seuls HTTPS et SSH sont acceptés.
- Les filtres et crochets définis par un dépôt restent neutralisés pour la simple lecture. Une opération qui écrit a besoin de LFS : seul le filtre `lfs` standard est alors permis.
- Essais automatiques sur un serveur Git local, dans un dossier temporaire. Essais manuels sur une copie de projet, jamais sur l'original.
- Chaque écran a sa maquette, faite par Gardien DA et validée, avant d'être codé.

## Tâches

### T0. Maquettes de l'étape
- **Objectif :** connexion du compte, clonage, changements et envoi, conflit, dernières versions, avec leurs états (vide, en cours, hors ligne, erreur, réussi).
- **Vérification Dorian :** valider les maquettes. T1 peut avancer pendant ce temps, elle n'a pas d'écran.

### T1. Moteur d'opérations
- **Objectif :** lancer une opération Git longue avec progression, annulation et messages en français.
- **Contenu :** une opération par projet, arrêt du programme et de ses enfants, erreurs traduites (hors ligne, accès refusé, disque plein, LFS absent, quota dépassé), détail technique sans secret.
- **Test :** annuler en route laisse le dossier intact ; serveur coupé donne « hors ligne » ; un jeton placé dans une erreur n'en ressort pas.
- **Dépendances :** aucune.

### T2. Vérifier le serveur et dernières versions
- **Objectif :** dire enfin « À jour » ou « Nouveautés sur le serveur », montrer le nombre exact de changements et le panneau « Dernières versions » de la page projet.
- **Contenu :** vérification à la demande et à l'ouverture d'un projet, jamais d'écriture dans la copie de travail.
- **À prévoir :** à la fermeture du Hub, annuler les opérations en cours, sinon Git continuerait seul sous Linux. Ne pas laisser un essai hors ligne changer la date du dernier échange (`--no-write-fetch-head`).
- **Test :** à jour, en retard, en avance, les deux ; hors ligne, l'état précédent reste avec sa date.
- **Vérification Dorian :** comparer avec GitHub sur le projet `test`.
- **Dépendances :** T0, T1.

### T3. Connexion GitHub
- **Objectif :** se connecter avec un code dans le navigateur, puis se déconnecter.
- **Écran (choix de Dorian) :** comme WorkTable. Pilule Compte ronde en haut à gauche avec l'avatar GitHub, écran de connexion centré avec « Continuer sans compte », panneau Compte. Pas de section dans les Réglages.
- **Contenu :** jeton rangé dans le gestionnaire d'identification du système (Windows, KDE, GNOME). Git le reçoit par le Hub lui-même, et seulement pour `github.com`.
- **Test :** faux serveur local : attente, ralentissement, refus, code expiré, renouvellement. Une recherche du jeton dans les fichiers et journaux ne trouve rien.
- **À faire par Dorian :** fait. C'est une **OAuth App**, portées `repo` et `workflow` (envoyer un projet dont la compilation automatique a changé). Elle remplace la GitHub App « Git Medulla », qui ne voyait que les dépôts où leur propriétaire l'avait installée : un contributeur ne pouvait pas les cloner.
- **Dépendances :** T0, T1.

### T4. Cloner
- **Objectif :** choisir un dépôt du compte ou coller une adresse, choisir le dossier, suivre, annuler.
- **Contenu :** clone dans un dossier provisoire, renommé à la fin ; rappel que le projet peut contenir du code exécuté par Unreal.
- **Test :** accents et espaces, dossier déjà pris refusé, annulation sans reste, adresse `file://` ou `ext::` refusée.
- **Dépendances :** T1, T3 (l'adresse collée marche sans compte).

### T5. Copies de secours et Récupérer
- **Objectif :** recevoir les nouveautés sans jamais perdre un fichier local.
- **Contenu :** vérifie toujours le serveur d'abord ; détecte Unreal ouvert sur ce projet et demande de le fermer ; copie de secours, hors du dépôt, de tout fichier local qui serait remplacé.
- **À prévoir :** sous Windows, l'annulation arrête Git sans qu'il retire son verrou `index.lock` ; le Hub doit retirer celui qu'il a causé, et lui seul.
- **Test :** en retard seulement ; changements locaux sur d'autres fichiers ; sur les mêmes (→ T7) ; coupure et disque plein au milieu.
- **Dépendances :** T2.

### T6. Changements et Envoyer
- **Objectif :** montrer ce qui va partir, demander un message, récupérer, puis envoyer.
- **Contenu :** choix des fichiers, alerte si un gros fichier n'est pas suivi par LFS ou si le nom et l'e-mail manquent.
- **Test :** cycle complet entre deux dossiers : fichiers identiques à l'octet. Serveur modifié entre-temps : rien n'est forcé.
- **Dépendances :** T5.

### T7. Conflits
- **Objectif :** « Garder ma version » ou « Prendre celle du serveur », fichier par fichier. L'autre va toujours dans les copies de secours.
- **Test :** conflit binaire, texte, modifié contre supprimé, abandon en route qui remet tout comme avant.
- **Dépendances :** T6.

### T8. Mettre un projet sous Git et vérifier la configuration
- **Objectif :** créer `.gitignore`, `.gitattributes` et la première version ; signaler ce qui manque dans un projet existant.
- **Contenu :** extensions reconnues en majuscules et minuscules ; modes solo et équipe ; un fichier existant n'est jamais remplacé, seulement complété après accord.
- **Test :** projet neuf, projet déjà configuré, assets non suivis par LFS, `git-lfs` absent.
- **Dépendances :** T6.

### T9. Post-its de l'équipe
- **Objectif :** 5 notes au plus par projet, colorées, avec liens cachés derrière des mots, selon `projet.html`.
- **Contenu :** enregistrées dans `.hub/`, elles partent avec « Envoyer ». Seuls les liens `http` et `https` sont acceptés.
- **Test :** deux personnes ajoutent chacune une note : aucune ne disparaît ; fichier abîmé signalé sans être écrasé.
- **Dépendances :** T6.

### T10. Clôture
- Cycle complet sur une copie de `test`, puis sur `test`, sous Rocky, Unreal ouvert puis fermé.
- Relecture, contrôle visuel et revue de sécurité (jeton, adresses, crochets).

État au 25 décembre 2026 : T0 à T9 codées. Cycle complet réussi sur une copie de `test` avec un dossier comme serveur : mise sous Git, envoi, copie ailleurs, échanges dans les deux sens, choix entre deux versions, fichiers identiques à l'octet.
Connexion au vrai GitHub réussie par Dorian. Revue de sécurité : le jeton n'est donné qu'à `github.com`, et aucun jeton trouvé dans les réglages du Hub ni dans la configuration et les journaux Git de `test`.
Reste, avec Dorian : le cycle complet avec le vrai GitHub, sur une copie de `test` puis sur `test`, Unreal ouvert puis fermé.

## Hors de l'étape

Réservations et plugin (étape 3 : d'ici là, le mode équipe marque les assets réservables, mais le Hub ne sait pas encore réserver), éditeur de documents et tâches (étape 4), Forgejo sur le NAS (étape 5). GitLab et les autres hébergeurs : clonage par adresse seulement.

## À vérifier en route

- Renouvellement du jeton après 8 heures : testé sur un faux serveur, pas encore avec le vrai GitHub.
- Coffre du système : essayé sous Rocky (KDE), pas sous Windows.
- Licences des bibliothèques : dans `docs/licences/bibliotheques.txt`, jointes à l'app par la compilation GitHub. À régénérer avec `python3 outils/licences.py` quand `Cargo.lock` change.
- Windows : Dorian n'a pas de machine. Seuls les tests automatiques de GitHub le couvrent. Restent à essayer par quelqu'un d'autre avant la publication : affichage, détection des moteurs, ouverture d'un projet, écran à 150 %.
