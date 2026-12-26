# Étape 5 : projets sur le NAS

**Validé par Dorian ; T1 à T3 codées, retours attendus ; guides de T4 et T5 écrits, à suivre sur le serveur.** Fin de l'étape : un projet personnel est hébergé sur le NAS depuis le Hub, et une sauvegarde restaurée sur une autre machine s'ouvre dans Unreal avec tous ses assets.

## Principes

- GitHub reste l'hébergeur des équipes. Chaque projet va d'un côté ou de l'autre, jamais les deux.
- L'adresse du serveur et le compte se saisissent dans le Hub : rien de propre au NAS de Dorian n'est écrit dans le code.
- Aucun port ouvert vers Internet pour Forgejo. Aucun mot de passe ni jeton dans un fichier, un journal ou une ligne de commande.
- Les commandes sur le serveur sont lancées par Dorian, chacune expliquée en une phrase.
- Trois parties : le Hub (T1 à T3), le serveur (T4 et T5), la console NAS (T6). La console est un autre dépôt, avec ses propres règles et ses propres commits.

## Choix proposés

| Sujet | Choix | Raison |
|---|---|---|
| Version de Forgejo | 15, à support long | Suivie jusqu'au 15 juillet 2027 ; la 17 s'arrête le 28 janvier 2027 |
| Installation | Programme seul et service système, base SQLite | Pas de Docker ; la documentation juge SQLite suffisant pour au moins 10 personnes |
| Accès à distance | Tailscale | HTTPS valide, réservé aux appareils du réseau privé, sans ouvrir de port |
| Sauvegarde | `restic`, chaque nuit, vers un autre disque | Libre, chiffré, ne recopie que ce qui a changé |

**À savoir sur Tailscale :** l'application est en grande partie libre, mais le service qui relie les appareils ne l'est pas. L'offre gratuite est réservée à un usage non commercial. Le nom de la machine et celui du réseau deviennent publics avec le certificat HTTPS : choisir des noms neutres. Solution entièrement libre : Headscale, plus lourd à installer et à entretenir.

## Tâches

### T1. Compte sur un serveur Forgejo
- **Contenu :** dans le panneau Compte, sous GitHub, « Mon serveur » : adresse et jeton, vérification, nom et avatar, déconnexion avec le lien pour révoquer le jeton. Le jeton va dans le coffre du système, à part de celui de GitHub.
- **Sécurité :** HTTPS seulement. Le jeton n'est donné à Git que pour cette adresse exacte, port compris.
- **Droits du jeton, vérifiés sur Forgejo 15.0.15 :** `repository` et `user`, en lecture et écriture. Ils suffisent pour le profil, la liste, la création, le clonage, l'envoi et les réservations.
- **Test :** faux serveur : jeton refusé, serveur éteint, certificat invalide, redirection vers une autre adresse. Le jeton n'apparaît nulle part sur le disque.

### T2. « Mon NAS » dans le Hub
- **Contenu :** cloner depuis la liste des dépôts du NAS ; choisir GitHub ou Mon NAS en mettant un projet sous Git ; créer le dépôt, privé, depuis le Hub ; petit logo de l'hébergeur sur le projet.
- **NAS éteint :** le travail continue, avec un message clair. Un transfert coupé peut être relancé sans tout reprendre.
- **Dépendances :** T1.

### T3. Essai avec un vrai Forgejo sur ce PC
- **Contenu :** Forgejo lancé dans un dossier temporaire, sur une copie du projet `test` : créer, envoyer, cloner ailleurs, comparer les fichiers.
- **Résultat, sur Forgejo 15.0.15 :** les fichiers clonés sont identiques à ceux envoyés. Un clonage coupé à mi-chemin reprend sans tout retélécharger.
- **Réservations :** elles marchent. Un second compte voit qui a réservé, et ne peut ni réserver ni libérer l'asset à sa place.
- **Pour recommencer :** test ignoré `vrai_forgejo`, dans `crates/hub-core/src/forgejo/tests.rs`.
- **Dépendances :** T2. Aucun besoin du NAS.

### T4. Installer Forgejo sur le NAS
- **Guide :** `docs/installer-forgejo.md`, avec `outils/forgejo/app.ini` et `outils/forgejo/forgejo.service`. Réglages essayés avec Forgejo 15.0.15 sur ce PC ; service et Tailscale pas encore.
- **Contenu :** un guide pas à pas et les fichiers de service : Forgejo, LFS, données sur le SSD, inscriptions fermées, compte créé à la main, Tailscale sur le NAS et le PC.
- **À prévoir :**
  - Durée des autorisations LFS portée à 3 heures : une page de la documentation annonce 20 minutes par défaut, or 4 Go en prennent environ 27 à 20 Mbit/s.
  - Caddy occupe déjà le port HTTPS du NAS : Forgejo prend le 8443.
- **Mesure :** débit réel en Wi-Fi, puis en Ethernet si possible.
- **Dépendances :** T3, et Dorian devant le serveur.

### T5. Sauvegarde et restauration
- **Guide :** `docs/sauvegarder-forgejo.md`, avec les scripts et services de `outils/forgejo/`.
- **Essayé sur ce PC**, avec Forgejo 15.0.15 et restic 0.18 : sauvegarde (Forgejo arrêté 2 s), pannes, restauration, puis tous les Blueprints du projet restauré compilés par Unreal 5.7 sans erreur. Pas encore essayés : les services sur Debian et le vrai disque.
- **Contenu :** chaque nuit, Forgejo s'arrête le temps de copier la base, les dépôts, les assets LFS et ses réglages. Anciennes copies : 7 jours, 4 semaines, 6 mois. Une copie ratée laisse Forgejo redémarrer et se signale.
- **Clé de la sauvegarde :** à garder hors du NAS. Sans elle, rien n'est récupérable.
- **Test :** restauration complète sur une autre machine, puis ouverture du projet dans Unreal. C'est la condition de fin de l'étape.
- **Dépendances :** T4 et un second support.

### T6. Carte Forgejo dans la console NAS
- **Contenu :** service actif, espace utilisé, date et résultat de la dernière sauvegarde, bouton Redémarrer avec confirmation.
- **Plan détaillé :** `docs/plan-carte-forgejo.md` dans le dépôt NAS, à valider. Le code peut commencer avant T4 et T5, l'essai réel les attend.

### T7. Clôture
- Relecture, vérification de l'interface, contrôle du code pour Windows, cycle complet sur le vrai NAS.

## Ordre

T1, T2 et T3 peuvent se faire tout de suite, sans toucher au NAS. T4 à T6 demandent le serveur et le support de sauvegarde.

## À trancher par Dorian

- **Support de la sauvegarde.** Si le SSD du NAS tombe en panne, tout ce qu'il contient est perdu : il faut une deuxième copie ailleurs. Proposition : un disque USB branché au NAS, d'une taille au moins égale à celle des projets. Une copie hors de la maison protégerait aussi du vol et de l'incendie. Bloque T5 seulement.
- **Tailscale ou Headscale.** Tranché : Tailscale.

## Hors de l'étape

Transfert automatique d'un projet entre GitHub et le NAS, copie sur les deux à la fois, comptes pour d'autres personnes, accès public à Forgejo, installeur et publication (étape suivante).

## Sources

- [Versions de Forgejo](https://forgejo.org/releases/), [installation](https://forgejo.org/docs/latest/admin/installation/binary/), [sauvegarde](https://forgejo.org/docs/latest/admin/setup/backup/), [droits des jetons](https://forgejo.org/docs/latest/user/token-scope/)
- [Tailscale Serve](https://tailscale.com/kb/1312/serve), [HTTPS](https://tailscale.com/kb/1153/enabling-https), [offres](https://tailscale.com/pricing), [code libre](https://tailscale.com/opensource)
