# Étape 3 : réservations et plugin Unreal

**Proposition, à valider par Dorian.** Fin de l'étape : deux comptes travaillent sur le même projet, sans pouvoir réserver le même fichier, et sans quitter Unreal pour réserver ou envoyer.

## Principes

- Une réservation est un verrou Git LFS, gardé par le serveur. Le Hub n'invente rien : une réservation faite dans Unreal se voit dans le Hub, et l'inverse.
- Mots affichés : Réserver, Libérer. Jamais « verrou » ni « lock ».
- Seuls les assets d'un projet en mode équipe se réservent. En solo, rien ne change.
- Forcer une libération demande une confirmation qui nomme la personne.
- Le plugin reste minimal : il appelle `hub-cli` et affiche la réponse.
- Les écrans se font directement dans l'app, sans maquette, et Dorian les corrige après essai.

## Tâches

### T1. Moteur des réservations (fait)
- **Objectif :** lister, réserver et libérer un ou plusieurs fichiers.
- **Contenu :** nom du propriétaire et date ; fichier déjà pris : le nom de la personne ; version locale périmée : refus, avec proposition de récupérer ; hors ligne : dernière liste connue, avec sa date.
- **À prévoir :** Git LFS refuse de libérer un fichier encore modifié : proposer d'abord d'envoyer. Un fichier non réservé reste en lecture seule ; après réservation, il doit redevenir modifiable.
- **Test :** faux serveur de réservations, deux comptes, réseau coupé, réponse abîmée.
- **Dépendances :** aucune.

### T2. Réservations dans le Hub (fait)
- **Objectif :** voir qui travaille sur quoi, et réserver depuis la page du projet.
- **Contenu :** nombre de réservations sur l'image du projet ; panneau avec « Les miennes » et « Celles de l'équipe » ; recherche d'un asset à réserver ; après un envoi, proposer de libérer ce qui vient de partir ; avant un envoi, avertir si un fichier est réservé par quelqu'un d'autre.
- **Dépendances :** T1.

### T3. `hub-cli` (fait)
- **Objectif :** un petit programme que le plugin appelle : `status`, `receive`, `send`, `lock`, `unlock`, `open`.
- **Contenu :** réponses JSON avec numéro de format ; même compte et mêmes protections que l'app. Ce qui demande une confirmation s'ouvre dans le Hub, le plugin ne décide jamais seul.
- **Dans l'éditeur, Récupérer ouvre le Hub :** les fichiers remplacés sont ouverts dans Unreal, qui doit être fermé.
- **Passage de relais :** `hub-cli open` dépose une demande dans le dossier des réglages. Le Hub ouvert la lit ; sinon il est lancé.
- **Test :** format vérifié, aucun jeton dans une réponse, Hub ouvert en même temps.
- **Dépendances :** T1.

### T4. Essai de Project Borealis (fait)
- **Résultat (25/12/2026, version 3.16, Unreal 5.7.4, Rocky 10) :** il compile avec un avertissement, se charge et s'active. Sans serveur joignable, il bloque l'éditeur une dizaine de secondes au démarrage. Les réservations n'ont pas été essayées sur un vrai serveur.
- **Décision :** le Hub n'en dépend pas, son plugin réserve et envoie seul.
- **Objectif :** savoir s'il marche avec Unreal 5.7.4 sous Rocky, avant de compter dessus.
- **Pourquoi d'abord un essai :** il est fourni sans version compilée, sa documentation parle seulement de Visual Studio, et ses notes de version s'arrêtent à Unreal 5.4. Des problèmes sont signalés avec 5.6 et 5.7.
- **S'il ne marche pas :** le plugin du Hub fait seul les réservations et l'envoi.
- **Dépendances :** aucune.

### T5. Plugin Hub pour Unreal (fait, à essayer par Dorian)
- **Où il est :** sources dans `plugin/GitMedulla`, incluses dans l'app. Le Hub les compile avec le moteur du projet (30 s), puis les place dans `Plugins/GitMedulla`.
- **Propre à la machine :** ce dossier est ignoré par Git ici seulement. Partagé sans ses fichiers compilés, il empêcherait un collègue sans compilateur d'ouvrir le projet.
- **Vérifié :** compilation, chargement, menus et appels à `hub-cli` dans l'éditeur 5.7.4 sans fenêtre. Pas encore vus à l'écran, ni essayés avec un vrai serveur ou sous Windows.
- **Objectif :** un menu Hub dans l'éditeur : Récupérer, Envoyer, Réserver, Ouvrir le Hub ; indicateur d'état ; « Réserver » et « Ouvrir la documentation » au clic droit sur un asset.
- **Contenu :** appels en arrière-plan ; proposition d'enregistrer les assets avant un envoi ; installation dans un projet depuis le Hub, après accord.
- **À prévoir :** compilé pour Unreal 5.7.4 sous Linux avec les outils fournis par le moteur. La version Windows ne pourra pas être essayée ici.
- **Dépendances :** T3, T4.

### T6. Clôture
- Test à deux comptes sur une copie de projet, puis relecture et revue de sécurité.

## Ce qu'il faudra de Dorian

- Un deuxième compte GitHub, ou une personne de confiance, pour T6. Les deux comptes doivent être contributeurs du dépôt d'essai.
- Son accord avant toute écriture dans `test` : les essais se font sur une copie.

## Hors de l'étape

Éditeur de documents et tâches (étape 4), Forgejo sur le NAS (étape 5), comparaison de Blueprints.
