# Publier une version

L'app cherche ses mises à jour sur la page « Releases » du dépôt GitHub. Une version y arrive quand une étiquette `vX.Y.Z` est envoyée.

1. Dans `Cargo.toml`, changer `version` sous `[workspace.package]` (par exemple `0.2.0`), puis lancer `cargo check` : il met `Cargo.lock` à jour.
2. Enregistrer et envoyer :

   ```sh
   git add Cargo.toml Cargo.lock
   git commit -m "Version 0.2.0"
   git push
   ```

3. Créer l'étiquette (le nom de la version, accroché à cet envoi) et l'envoyer :

   ```sh
   git tag v0.2.0
   git push origin v0.2.0
   ```

GitHub compile, teste, puis publie (`.github/workflows/compilation.yml`). Si un test échoue ou si l'étiquette ne correspond pas à `Cargo.toml`, rien n'est publié.

## Fichiers publiés

| Fichier | Pour |
|---|---|
| `git-medulla-X.Y.Z-installateur.exe` | Première installation sous Windows |
| `git-medulla-x86_64-pc-windows-msvc.zip` | Mise à jour depuis l'app, Windows |
| `git-medulla-x86_64-unknown-linux-gnu.tar.gz` | Linux : première installation (`git-medulla/install-linux.sh`) et mise à jour |
| `*.sha256` | Empreintes : l'app refuse une archive qui ne correspond pas à la sienne |

Les noms des archives ne doivent pas changer : l'app les cherche tels quels.

La première version s'installe à la main. Les suivantes arrivent par Réglages › Mises à jour.

Windows affiche une alerte au premier lancement de l'installateur, car il n'est pas signé : « Informations complémentaires », puis « Exécuter quand même ».
