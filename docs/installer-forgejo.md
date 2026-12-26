# Installer Forgejo sur son serveur

Pour un serveur sous Debian 13, avec Tailscale. Compter une heure. À la fin, Git Medulla se connecte à `https://ADRESSE:8443`, de chez soi comme d'ailleurs, sans rien ouvrir sur Internet.

Mots à remplacer dans les commandes :

- `COMPTE` : ton compte sur le serveur ;
- `SERVEUR` : son nom ou son adresse sur le réseau de la maison ;
- `ADRESSE` : son nom Tailscale, obtenu à l'étape 1, par exemple `nas.tail1234.ts.net` ;
- `PSEUDO` et `EMAIL` : ton futur compte Forgejo.

Fais les étapes dans l'ordre. Si un contrôle ✔ ne donne pas le résultat annoncé, arrête-toi là.

**Juste après :** mets en place la sauvegarde avec `docs/sauvegarder-forgejo.md`. D'ici là, garde toujours tes projets aussi sur ton PC.

## 1. Tailscale

Crée un compte sur [tailscale.com](https://tailscale.com). L'offre gratuite est réservée à un usage non commercial.

Sur le **serveur** :

```sh
sudo apt install curl
curl -fsSL https://pkgs.tailscale.com/stable/debian/trixie.noarmor.gpg | sudo tee /usr/share/keyrings/tailscale-archive-keyring.gpg >/dev/null
curl -fsSL https://pkgs.tailscale.com/stable/debian/trixie.tailscale-keyring.list | sudo tee /etc/apt/sources.list.d/tailscale.list
sudo apt update && sudo apt install tailscale
sudo tailscale up
```

1. Installe `curl`, l'outil de téléchargement.
2. Enregistre la clé qui prouve que les paquets viennent de Tailscale.
3. Ajoute leur adresse à celles où Debian cherche ses logiciels.
4. Relit les listes, puis installe Tailscale.
5. Relie le serveur à ton compte : ouvre le lien affiché.

Sur le **PC**, sous Rocky ou Red Hat 10 (pour Windows : [tailscale.com/download](https://tailscale.com/download)) :

```sh
sudo dnf config-manager --add-repo https://pkgs.tailscale.com/stable/rhel/10/tailscale.repo
sudo dnf install tailscale
sudo systemctl enable --now tailscaled
sudo tailscale up
```

1. Ajoute l'adresse des paquets de Tailscale.
2. L'installe.
3. Le démarre, maintenant et à chaque allumage.
4. Relie le PC au **même** compte.

Dans la [console Tailscale](https://console.tailscale.com/admin/dns) :

1. Page **Machines**, menu du serveur : **Disable key expiry**. Sinon le serveur se déconnecte au bout de six mois.
2. Son nom deviendra public avec le certificat. S'il en dit trop, renomme-le maintenant, dans le même menu.
3. Page **DNS** : active **MagicDNS**, puis **Enable HTTPS**.

✔ Sur le PC, `tailscale status` montre les deux machines. Le nom complet du serveur, sur sa page dans la console, est ton `ADRESSE`.

**À savoir :** tes appareils Tailscale voient tous les services du serveur, SSH compris. Tailscale fait passer ses règles avant celles du pare-feu `ufw`. Protège donc ce compte par une double authentification, et n'y invite personne sans régler ses droits.

## 2. Le programme Forgejo

Sur le **serveur**. Version vérifiée : 15.0.15. Avant de commencer, regarde sur [la page des versions](https://codeberg.org/forgejo/forgejo/releases) s'il existe une 15.0 plus récente, et change le numéro de la première ligne.

```sh
V=15.0.15
sudo apt install git git-lfs curl gpg
cd "$(mktemp -d)"
curl -fLO https://codeberg.org/forgejo/forgejo/releases/download/v$V/forgejo-$V-linux-amd64
curl -fLO https://codeberg.org/forgejo/forgejo/releases/download/v$V/forgejo-$V-linux-amd64.asc
gpg --keyserver keys.openpgp.org --recv EB114F5E6C0DC2BCDD183550A4B61A2DC5923710
gpg --verify forgejo-$V-linux-amd64.asc forgejo-$V-linux-amd64
```

1. Retient le numéro de version pour la suite. Reste dans le même terminal.
2. Installe Git, son complément pour les gros fichiers, et les outils de téléchargement et de vérification.
3. Se place dans un dossier temporaire.
4. Télécharge Forgejo (112 Mo).
5. Télécharge sa signature.
6. Récupère la clé publique de l'équipe Forgejo.
7. Vérifie que le programme vient bien d'elle.

✔ La réponse contient « Good signature » ou « Bonne signature », avec l'empreinte `EB11 4F5E 6C0D C2BC DD18 3550 A4B6 1A2D C592 3710`. L'avertissement « clef pas certifiée » est normal.

```sh
sudo install -m 755 forgejo-$V-linux-amd64 /usr/local/bin/forgejo
sudo useradd --system --user-group --shell /usr/sbin/nologin --home-dir /var/lib/forgejo --no-create-home git
sudo install -d -o git -g git -m 750 /var/lib/forgejo
sudo install -d -o root -g git -m 750 /etc/forgejo /etc/forgejo/secrets
```

1. Copie le programme à sa place définitive.
2. Crée le compte `git`, sans mot de passe, qui fera tourner Forgejo.
3. Crée le dossier des projets, réservé à ce compte.
4. Crée les dossiers des réglages, que ce compte peut lire mais pas modifier.

✔ `forgejo --version` affiche le numéro choisi.

## 3. Les secrets

**À faire une seule fois.** Refaire ces commandes plus tard rendrait illisible une partie des données.

```sh
forgejo generate secret SECRET_KEY     | sudo tee /etc/forgejo/secrets/cle     >/dev/null
forgejo generate secret INTERNAL_TOKEN | sudo tee /etc/forgejo/secrets/interne >/dev/null
forgejo generate secret LFS_JWT_SECRET | sudo tee /etc/forgejo/secrets/lfs     >/dev/null
forgejo generate secret JWT_SECRET     | sudo tee /etc/forgejo/secrets/oauth2  >/dev/null
sudo chown -R root:git /etc/forgejo/secrets
sudo chmod -R u=rwX,g=rX,o= /etc/forgejo/secrets
```

1. Les quatre premières tirent chacune un secret au hasard et le rangent sans l'afficher.
2. La cinquième les donne à l'administrateur et au compte `git`.
3. La dernière en interdit la lecture à tous les autres.

✔ `sudo ls -l /etc/forgejo/secrets` montre quatre fichiers, tous en `-rw-r-----` et `root git`.

## 4. Les réglages et le service

Sur le **PC**, depuis le dossier de Git Medulla :

```sh
scp outils/forgejo/app.ini outils/forgejo/forgejo.service COMPTE@SERVEUR:
```

Copie les deux fichiers dans ton dossier personnel, sur le serveur.

Sur le **serveur** :

```sh
cd
sed -i 's/ADRESSE/nas.tail1234.ts.net/' app.ini
sudo install -o root -g git -m 640 app.ini /etc/forgejo/app.ini
sudo install -m 644 forgejo.service /etc/systemd/system/forgejo.service
sudo systemctl daemon-reload
sudo systemctl enable --now forgejo
```

1. Revient dans ton dossier personnel.
2. Écrit l'adresse de ton serveur dans les réglages : **remplace `nas.tail1234.ts.net` par la tienne**.
3. Met les réglages en place, lisibles par Forgejo seulement.
4. Met en place la fiche de démarrage du service.
5. Fait relire ces fiches au système.
6. Démarre Forgejo, maintenant et à chaque allumage.

✔ `systemctl status forgejo` affiche « active (running) ».
✔ `ss -ltn | grep 3000` affiche `127.0.0.1:3000`, et surtout pas `0.0.0.0:3000` ni `*:3000`.

En cas d'échec, `sudo journalctl -u forgejo -n 50` montre les dernières lignes du journal.

## 5. L'ouvrir à tes appareils

Sur le **serveur** :

```sh
sudo tailscale serve --bg --https=8443 3000
sudo tailscale serve status
```

1. Publie Forgejo en HTTPS sur le port 8443, pour tes appareils Tailscale seulement. Le réglage survit aux redémarrages.
2. Montre ce qui est publié.

Le port 8443 laisse le 443 à Caddy, s'il est déjà installé. Ne lance pas `tailscale funnel` : lui ouvre à tout Internet.

✔ Sur le PC, `https://ADRESSE:8443` montre la page de connexion, sans alerte. La première ouverture peut prendre quelques secondes, le temps d'obtenir le certificat.
✔ Sur un téléphone en 4G, **sans** Tailscale, la même adresse ne s'ouvre pas.

## 6. Ton compte

Sur le **serveur** :

```sh
sudo -u git forgejo -w /var/lib/forgejo -c /etc/forgejo/app.ini admin user create --username PSEUDO --email EMAIL --admin --random-password --random-password-length 20
```

Crée ton compte administrateur et affiche un mot de passe provisoire.

Connecte-toi sur `https://ADRESSE:8443` : Forgejo demande un nouveau mot de passe. Garde-le dans ton gestionnaire de mots de passe.

## 7. Git Medulla

1. **Compte → Mon serveur → Connecter un serveur Forgejo**, avec l'adresse `https://ADRESSE:8443`.
2. **Créer un jeton** ouvre la bonne page de Forgejo. Donne-lui les droits **repository** et **user**, en lecture et écriture.
3. Colle le jeton dans Git Medulla, puis **Connecter**.

✔ Ton nom apparaît sous « Mon serveur ».

Essaie d'abord avec une **copie** d'un petit projet : Mettre sous Git → Mon serveur, Envoyer, puis Cloner dans un autre dossier.

## 8. Mesurer le débit

`iperf3` mesure la vitesse entre deux machines. Installe-le des deux côtés (`sudo apt install iperf3`, `sudo dnf install iperf3`). Si l'installation propose de le lancer en permanence, réponds non.

```sh
iperf3 -s -1 -B "$(tailscale ip -4)"    # serveur : attend une seule mesure, par Tailscale seulement
iperf3 -c ADRESSE                       # PC : mesure l'envoi vers le serveur
tailscale ping ADRESSE                  # PC : dit par où passe la liaison
```

Relance les deux premières en ajoutant `-R` à celle du PC pour mesurer la réception.

✔ À la maison, `tailscale ping` finit par « via » suivi d'une adresse de ton réseau. « via DERP » veut dire que tout passe par un relais, bien plus lent.

| Débit mesuré | Envoyer 4 Go |
|---|---|
| 20 Mbit/s | 27 min |
| 100 Mbit/s | 5 min 30 |
| 900 Mbit/s | 36 s |

À noter : en Wi-Fi, puis en Ethernet si possible.

## Mettre à jour

Reste en 15.0 jusqu'à sa fin de suivi, le 15 juillet 2027. Fais une sauvegarde juste avant : une fois les données converties, l'ancienne version ne sait plus les lire.

Télécharge et vérifie la nouvelle version comme à l'étape 2 (premier bloc), puis :

```sh
sudo systemctl stop forgejo
sudo install -m 755 forgejo-$V-linux-amd64 /usr/local/bin/forgejo
sudo systemctl start forgejo
```

Arrête Forgejo, remplace le programme, le redémarre. Tailscale se met à jour avec Debian.

## Revenir en arrière

```sh
sudo tailscale serve --https=8443 off
sudo systemctl disable --now forgejo
```

Ferme l'accès, puis arrête Forgejo pour de bon. Les projets restent dans `/var/lib/forgejo` : rien n'est effacé.

## Sources

Forgejo : [installation](https://forgejo.org/docs/v15.0/admin/installation/binary/), [signature](https://forgejo.org/download/), [mise à jour](https://forgejo.org/docs/v15.0/admin/upgrade/). Tailscale : [paquets](https://pkgs.tailscale.com/stable/), [Serve](https://tailscale.com/docs/reference/tailscale-cli/serve), [HTTPS](https://tailscale.com/kb/1153/enabling-https), [expiration](https://tailscale.com/kb/1028/key-expiry), [pare-feu](https://tailscale.com/docs/reference/netfilter-modes), [offres](https://tailscale.com/pricing).
