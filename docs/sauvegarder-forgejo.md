# Sauvegarder Forgejo, et savoir le restaurer

Suite de `docs/installer-forgejo.md`, avec les mêmes mots à remplacer : `COMPTE`, `SERVEUR`, `PSEUDO`. Compter une demi-heure, plus la première copie.

Chaque nuit à 3 h, le serveur copie Forgejo sur un second disque : comptes, projets, gros fichiers, réglages, secrets et programme. La copie est chiffrée. Forgejo ne s'arrête que le temps de reprendre ce qui a changé. Sont gardés : 7 jours, 4 semaines, 6 mois.

Il faut un disque USB d'une taille au moins égale à celle des projets, le double pour être tranquille.

## 1. Le disque

Branche-le, puis sur le **serveur** :

```sh
lsblk -o NAME,SIZE,MODEL,FSTYPE,LABEL,MOUNTPOINTS
```

Liste les disques. Repère le tien à sa taille et à son modèle, par exemple `sdb`, avec sa partition `sdb1`. Celui qui contient `/` est le disque du serveur : n'y touche jamais.

**S'il contient déjà des fichiers à garder**, ne le formate pas : passe directement au montage.

**S'il est vide**, tu peux le formater. ⚠️ Cette commande **efface tout** sur la partition nommée. Relis son nom avant de valider :

```sh
sudo mkfs.ext4 -L sauvegarde /dev/sdX1
```

Prépare la partition pour Linux et la nomme « sauvegarde ». Remplace `sdX1` par la tienne.

Pour le monter à chaque démarrage :

```sh
sudo mkdir -p /mnt/sauvegarde
sudo blkid -s UUID -o value /dev/sdX1
```

1. Crée le dossier où le disque apparaîtra.
2. Affiche l'identifiant du disque, qui ne change pas d'un branchement à l'autre.

Dans la première ligne qui suit, **remplace `IDENTIFIANT`** par cette réponse. Ne la lance qu'une fois :

```sh
echo 'UUID=IDENTIFIANT /mnt/sauvegarde auto defaults,nofail,x-systemd.device-timeout=10s 0 2' | sudo tee -a /etc/fstab
sudo systemctl daemon-reload
sudo mount /mnt/sauvegarde
```

1. Demande au système de monter le disque au démarrage. `nofail` laisse le serveur démarrer même sans lui.
2. Fait relire cette liste au système.
3. Monte le disque maintenant.

✔ `findmnt /mnt/sauvegarde` affiche une ligne. Sinon, ne continue pas : les copies iraient sur le disque du serveur.

## 2. La clé

```sh
sudo apt install restic
sudo install -d -m 700 /etc/forgejo-sauvegarde
openssl rand -base64 32 | sudo tee /etc/forgejo-sauvegarde/cle >/dev/null
sudo chmod 600 /etc/forgejo-sauvegarde/cle
sudo cat /etc/forgejo-sauvegarde/cle
```

1. Installe `restic`, qui fait les copies chiffrées.
2. Crée un dossier que seul l'administrateur peut ouvrir.
3. Tire une clé au hasard et l'y range. **Une seule fois :** la changer couperait l'accès aux copies.
4. La réserve à l'administrateur.
5. L'affiche.

⚠️ **Copie cette clé dans ton gestionnaire de mots de passe, maintenant.** Si le serveur meurt et qu'elle n'était que là, les sauvegardes sont perdues.

```sh
sudo restic -r /mnt/sauvegarde/forgejo --password-file /etc/forgejo-sauvegarde/cle init
```

Crée le dossier des copies sur le disque.

✔ La réponse contient « created restic repository ».

## 3. La sauvegarde de nuit

Sur le **PC**, depuis le dossier de Git Medulla :

```sh
scp outils/forgejo/sauvegarde.sh outils/forgejo/forgejo-sauvegarde.service outils/forgejo/forgejo-sauvegarde.timer COMPTE@SERVEUR:
```

Copie les trois fichiers dans ton dossier personnel, sur le serveur.

Sur le **serveur** :

```sh
cd
sudo install -m 755 sauvegarde.sh /usr/local/sbin/forgejo-sauvegarde
sudo install -m 644 forgejo-sauvegarde.service forgejo-sauvegarde.timer /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable --now forgejo-sauvegarde.timer
sudo systemctl start forgejo-sauvegarde
```

1. Revient dans ton dossier personnel.
2. Met la sauvegarde à sa place.
3. Met en place sa fiche et son horaire.
4. Fait relire ces fiches au système.
5. Active l'horaire de nuit.
6. Lance une première sauvegarde et attend la fin. Elle peut être longue, Forgejo reste utilisable presque tout du long.

✔ `cat /var/lib/forgejo-sauvegarde/etat.json` affiche `"reussie": true`.
✔ `systemctl status forgejo` affiche toujours « active (running) ».
✔ `systemctl list-timers forgejo-sauvegarde` donne la prochaine sauvegarde.

## 4. Vérifier de temps en temps

```sh
cat /var/lib/forgejo-sauvegarde/etat.json
sudo journalctl -u forgejo-sauvegarde -n 30
sudo restic -r /mnt/sauvegarde/forgejo --password-file /etc/forgejo-sauvegarde/cle snapshots
```

1. Résultat de la dernière sauvegarde. Sa date se lit avec `date -d @NOMBRE`.
2. Détail, en cas d'échec.
3. Liste des copies. Celles marquées `complet` servent à restaurer.

Une sauvegarde ratée n'efface aucune copie et relance Forgejo. **Personne ne te prévient :** regarde ce fichier une fois par semaine. Dans la console NAS, une sauvegarde ratée apparaît aussi en échec dans l'onglet Services. Le dimanche, un dixième des copies est relu, un autre chaque semaine, pour repérer un disque qui s'abîme.

- **« Copies abîmées » :** remplace le disque et refais les étapes 1 et 2 avec la **même clé**, sans la ligne `openssl`. Puis `sudo rm /var/lib/forgejo-sauvegarde/abimee` arrête l'alerte.
- **« Disque plein » :** cette commande retire les copies trop anciennes et libère leur place. Si rien ne se libère, il faut un disque plus grand.

```sh
sudo restic -r /mnt/sauvegarde/forgejo --password-file /etc/forgejo-sauvegarde/cle forget --host forgejo --tag complet --group-by host --keep-daily 7 --keep-weekly 4 --keep-monthly 6 --prune
```

## 5. L'essai de restauration

**À faire une fois maintenant**, puis deux fois par an. Une sauvegarde jamais restaurée n'en est pas une.

Il se fait sur le PC, avec le disque et la clé seulement, comme si le serveur n'existait plus. Sur le **serveur**, débranche le disque proprement :

```sh
sudo umount /mnt/sauvegarde
```

Termine les écritures et libère le disque. Tu peux le débrancher.

Branche-le sur le **PC**. Sous Rocky, `restic` vient des paquets EPEL. Le disque apparaît en général dans `/run/media/ton-compte/sauvegarde` : adapte la quatrième ligne.

```sh
sudo dnf install epel-release
sudo dnf install restic git-lfs
mkdir ~/essai-forgejo
sudo restic -r /run/media/$USER/sauvegarde/forgejo restore latest --tag complet --target ~/essai-forgejo
sudo chown -R "$USER": ~/essai-forgejo
```

1. Ajoute les paquets EPEL à Rocky.
2. Installe `restic` et le complément de Git pour les gros fichiers.
3. Crée un dossier d'essai.
4. Y restaure la dernière copie. La clé est demandée : colle celle de ton gestionnaire de mots de passe.
5. Te donne ces fichiers.

Puis, depuis le dossier de Git Medulla :

```sh
bash outils/forgejo/essai-restauration.sh ~/essai-forgejo PSEUDO/PROJET ~/essai-projet
```

Démarre le Forgejo restauré sur ce PC, y récupère un projet, vérifie chaque gros fichier, puis arrête tout.

✔ Trois lignes ✔, puis le chemin du projet. **Ouvre-le dans Unreal** et parcours un niveau.

Ensuite, efface `~/essai-forgejo` : il contient les secrets du serveur, en clair. Remets le disque sur le serveur, puis `sudo mount /mnt/sauvegarde`.

## 6. Le jour où le serveur est perdu

Sur un serveur neuf :

1. Refais les étapes 1 et 2 de `docs/installer-forgejo.md`, **sans** l'étape 3 : les secrets sont dans la sauvegarde. Pour garder la même adresse, retire l'ancien serveur de la console Tailscale et donne son nom au nouveau.
2. Monte le disque (étape 1 ci-dessus, **sans formater**).
3. Remets ta clé. **Ne refais pas l'étape 2 :** elle en tirerait une nouvelle, qui n'ouvre pas tes copies.

```sh
sudo apt install restic
sudo install -d -m 700 /etc/forgejo-sauvegarde
sudo sh -c 'umask 077; cat > /etc/forgejo-sauvegarde/cle'
```

Installe `restic`, recrée le dossier de la clé, puis attend que tu la colles : fais-le, tape Entrée, puis Ctrl+D.

4. Restaure :

```sh
sudo restic -r /mnt/sauvegarde/forgejo --password-file /etc/forgejo-sauvegarde/cle restore latest --tag complet --target /
sudo chown -R git:git /var/lib/forgejo
sudo chown -R root:git /etc/forgejo
```

Remet tout à sa place d'origine, puis redonne les fichiers au bon compte. ⚠️ Seulement sur un serveur neuf : les fichiers déjà présents sont remplacés.

5. Si l'adresse Tailscale a changé, corrige-la : `sudo nano /etc/forgejo/app.ini`.
6. Remets le service en route. Depuis le **PC** : `scp outils/forgejo/forgejo.service COMPTE@SERVEUR:`. N'envoie pas `app.ini`, tes réglages viennent d'être restaurés. Puis sur le **serveur** :

```sh
cd
sudo install -m 644 forgejo.service /etc/systemd/system/forgejo.service
sudo systemctl daemon-reload
sudo systemctl enable --now forgejo
```

Met en place la fiche du service, la fait relire au système, puis démarre Forgejo.

7. Refais l'étape 5 de `docs/installer-forgejo.md`, puis l'étape 3 ci-dessus. Ton compte existe déjà.

## Ce que cette sauvegarde ne couvre pas

Un vol ou un incendie emporte les deux disques. Pour les projets importants, garde une copie ailleurs, par exemple un second disque échangé de temps en temps.

## Sources

[Sauvegarde de Forgejo](https://forgejo.org/docs/v15.0/admin/upgrade/), [documentation de restic](https://restic.readthedocs.io/).
