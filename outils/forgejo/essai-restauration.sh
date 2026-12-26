#!/bin/bash
# Vérifie une sauvegarde sur une autre machine : démarre le Forgejo restauré, puis en récupère un projet.
# Usage : essai-restauration.sh <dossier restauré> <compte/projet> <dossier du projet, à créer>
# Ne touche qu'au dossier restauré et au nouveau dossier. Rien n'est joignable d'une autre machine.
set -euo pipefail

[ $# = 3 ] || { sed -n '2,4s/^# //p' "$0"; exit 2; }
R=$(realpath "$1"); projet=$2; cible=$3; compte=${projet%%/*}; port=${PORT:-38080}
donnees=$R/var/lib/forgejo; ini=$R/essai.ini; forgejo=$R/usr/local/bin/forgejo
[ -x "$forgejo" ] && [ -f "$donnees/data/forgejo.db" ] || { echo "Pas une sauvegarde de Forgejo : $R" >&2; exit 1; }
[ ! -e "$cible" ] || { echo "Ce dossier existe déjà : $cible" >&2; exit 1; }
! (exec 3<>"/dev/tcp/127.0.0.1/$port") 2>/dev/null || { echo "Port $port déjà pris : relance avec PORT=38081 devant." >&2; exit 1; }

# Mêmes réglages, mais dans ce dossier et sur cette machine seulement. L'original reste intact.
sed "s#/etc/forgejo#$R/etc/forgejo#g; s#/var/lib/forgejo#$donnees#g
     s#^RUN_USER *=.*#RUN_USER = $(id -un)#; s#^HTTP_ADDR *=.*#HTTP_ADDR = 127.0.0.1#; s#^HTTP_PORT *=.*#HTTP_PORT = $port#
     s#^ROOT_URL *=.*#ROOT_URL = http://127.0.0.1:$port/#" "$R/etc/forgejo/app.ini" >"$ini"
fj() { env HOME="$donnees" FORGEJO_WORK_DIR="$donnees" "$forgejo" -c "$ini" "$@"; }

env HOME="$donnees" FORGEJO_WORK_DIR="$donnees" "$forgejo" web --config "$ini" >"$R/essai.log" 2>&1 &
serveur=$!
trap 'kill $serveur 2>/dev/null; wait $serveur 2>/dev/null || true' EXIT
for _ in $(seq 60); do
    curl -fs -o /dev/null "http://127.0.0.1:$port/api/healthz" && break
    kill -0 $serveur 2>/dev/null || { echo "Forgejo ne démarre pas :" >&2; tail -5 "$R/essai.log" >&2; exit 1; }
    sleep 1
done
echo "✔ Forgejo restauré démarre."

# Jeton créé dans la copie seulement, donné à Git par l'environnement.
JETON=$(fj admin user generate-access-token --username "$compte" --token-name "essai-$(date +%s)" --scopes read:repository --raw)
export JETON GIT_TERMINAL_PROMPT=0
git -c credential.helper= -c credential.helper='!f() { echo username=x; echo "password=$JETON"; }; f' \
    -c filter.lfs.smudge='git-lfs smudge -- %f' -c filter.lfs.process='git-lfs filter-process' -c filter.lfs.required=true \
    clone --quiet "http://127.0.0.1:$port/$projet.git" "$cible"
echo "✔ Projet récupéré."
git -C "$cible" fsck --no-progress --no-dangling
git -C "$cible" lfs fsck
[ -z "$(git -C "$cible" lfs ls-files | awk '$2 == "-"')" ] || { echo "Des gros fichiers manquent." >&2; exit 1; }
echo "✔ $(git -C "$cible" lfs ls-files | wc -l) gros fichiers présents et intacts, $(du -sh --exclude=.git "$cible" | cut -f1) en tout."
echo "Ouvre maintenant ce projet dans Unreal : $cible"
