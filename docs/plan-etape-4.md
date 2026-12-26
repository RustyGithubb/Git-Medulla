# Étape 4 : documents et tâches

**Validé par Dorian ; T1 à T5 codées, retours attendus.** Fin de l'étape : on écrit les documents du jeu et on suit les tâches dans le Hub. Tout reste lisible dans un éditeur de texte ordinaire.

## Principes

- Tout est en fichiers Markdown dans le projet : documents dans `Docs/`, tâches dans `.hub/tasks/`.
- L'enregistrement est continu et local. L'envoi à l'équipe reste le bouton Envoyer.
- Rien n'est écrasé ni supprimé sans copie de secours. Une suppression demande une confirmation.
- Tout fonctionne sans réseau.
- Les écrans se font directement dans l'app, sans maquette.

## Tâches

### T1. Moteur des documents
- **Contenu :** enregistrer, renommer, déplacer dans un sous-dossier, supprimer ; copier une image dans `Docs/`.
- **À prévoir :** fichier changé par un autre programme pendant l'écriture : les deux versions sont gardées. Renommer corrige les liens des autres documents seulement après accord.
- **Test :** disque plein, fichier en lecture seule, noms avec accents, changement extérieur, lien qui sort du projet.

### T2. Éditeur
- **Contenu :** bouton Modifier dans le lecteur ; texte à gauche, rendu à droite, l'un ou l'autre en fenêtre étroite ; titres, gras, listes, cases, liens ; annuler et rétablir ; glisser une image.
- **En équipe :** avertir si le document a changé sur le serveur avant de le modifier.
- **Dépendances :** T1.

### T3. Modèles et classement
- **Contenu :** document vide, GDD, compte rendu, fiche mécanique ; sous-dossiers dans la section Documents ; renommer, déplacer et supprimer au clic droit.
- **Dépendances :** T1.

### T4. Moteur des tâches
- **Contenu :** une tâche par fichier : titre, colonne, responsable, échéance, étiquettes, lien vers un document ou un asset, texte libre.
- **Écart avec le cahier des charges :** un nom de fichier unique au lieu de `0001.md`. Deux personnes hors ligne créeraient sinon toutes les deux la même tâche `0002`.
- **Test :** fichier abîmé, champ inconnu conservé, deux personnes modifient deux tâches.

### T5. Tableau des tâches
- **Contenu :** trois colonnes (À faire, En cours, Fait), cartes à glisser d'une colonne à l'autre ; filtre « Les miennes » ; recherche ; échéance dépassée en rouge ; un clic ouvre la tâche.
- **Accès :** section « Tâches » sur la page du projet, agrandie en plein écran comme les dernières versions.
- **Dépendances :** T4.

### T6. Clôture
- Relecture, vérification de l'interface, essai sur une copie de projet.

## Hors de l'étape

Édition à plusieurs en même temps, bases de données, rappels et chronomètres, lien avec Todoist, Forgejo sur le NAS (étape 5).
