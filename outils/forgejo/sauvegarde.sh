#!/bin/bash
# Sauvegarde de Forgejo avec restic, lancée chaque nuit par forgejo-sauvegarde.timer.
# Forgejo ne s'arrête que le temps de copier ce qui a changé. À copier dans /usr/local/sbin/forgejo-sauvegarde.
#
# Réglages, donnés par le service : RESTIC_REPOSITORY (dossier des copies), RESTIC_PASSWORD_FILE (clé).
# Résultat : /var/lib/forgejo-sauvegarde/etat.json, et le journal du système.
set -uo pipefail

SOURCES=(${FORGEJO_SOURCES:-/var/lib/forgejo /etc/forgejo /usr/local/bin/forgejo})
ETAT=${FORGEJO_ETAT:-/var/lib/forgejo-sauvegarde}
# Présent : Forgejo a été arrêté ici et doit repartir. Le service le relance aussi, si ce script est tué.
RELANCER=${FORGEJO_RELANCER:-/run/forgejo-sauvegarde/relancer}
# Même nom partout : restic retrouve la copie précédente même si la machine est renommée.
COPIE=(restic backup --quiet --host forgejo --exclude "${SOURCES[0]}/data/tmp")

debut=$(date +%s)
pause=0

# Garde la date de la dernière copie réussie, même après un échec.
noter() { # réussie (true ou false), message
    local reussie_le
    if [ "$1" = true ]; then
        reussie_le=$(date +%s)
    else
        reussie_le=$(sed -n 's/^ *"derniere_reussie": \([0-9]*\).*/\1/p' "$ETAT/etat.json" 2>/dev/null)
    fi
    printf '{\n  "reussie": %s,\n  "message": "%s",\n  "date": %s,\n  "derniere_reussie": %s,\n  "pause_secondes": %s\n}\n' \
        "$1" "$2" "$debut" "${reussie_le:-null}" "$pause" >"$ETAT/etat.json.neuf" && mv "$ETAT/etat.json.neuf" "$ETAT/etat.json"
}

relancer() {
    [ -e "$RELANCER" ] || return 0
    systemctl start forgejo && rm -f "$RELANCER"
}

echec() {
    relancer || set -- "$1 Forgejo n'a pas redémarré."
    noter false "$1"
    echo "ÉCHEC : $1" >&2
    exit 1
}
trap 'echec "Sauvegarde interrompue."' INT TERM

# Avant tout arrêt : sans disque ou sans clé, Forgejo n'est pas dérangé.
restic cat config --no-lock >/dev/null || echec "Dossier des copies introuvable, ou mauvaise clé. Le disque est-il branché ?"
# Verrou laissé par une coupure de courant ; celui d'une copie en cours n'est pas touché.
restic unlock --quiet || echec "Dossier des copies illisible."

# 1. Forgejo tourne : le plus gros part maintenant. Un fichier peut changer pendant la lecture (code 3), l'étape 2 le reprend.
"${COPIE[@]}" --tag preparation "${SOURCES[@]}"
code=$?
[ $code = 0 ] || [ $code = 3 ] || echec "Copie impossible. Le disque est-il plein ?"

# 2. Forgejo arrêté : la base, les projets et les gros fichiers vont ensemble.
case $(systemctl is-active forgejo) in
inactive | failed) ;; # Arrêté par quelqu'un : le reste.
*)
    : >"$RELANCER" || echec "Dossier de travail absent."
    arret=$(date +%s)
    systemctl stop forgejo || echec "Forgejo ne s'arrête pas."
    ;;
esac
"${COPIE[@]}" --tag a-valider "${SOURCES[@]}"
code=$?
relancer || echec "Copie faite, à refaire."
[ -z "${arret:-}" ] || pause=$(($(date +%s) - arret))
[ $code = 0 ] || echec "Copie incomplète."
# Seules les copies « complet » servent à restaurer.
restic tag --quiet --host forgejo --tag a-valider --set complet latest || echec "Copie faite, mais pas validée."

# 3. Ménage : 7 jours, 4 semaines, 6 mois.
restic forget --quiet --host forgejo --tag preparation --tag a-valider --unsafe-allow-remove-all \
    && restic forget --quiet --host forgejo --tag complet --group-by host --keep-daily 7 --keep-weekly 4 --keep-monthly 6 --prune \
    || echec "Copie faite, mais le ménage des anciennes a échoué."

# 4. Le dimanche, relit un dixième des copies, un autre chaque semaine, pour repérer un disque qui s'abîme.
if [ "$(date +%u)" = 7 ] || [ -n "${FORGEJO_CONTROLE:-}" ]; then
    restic check --quiet --read-data-subset="$((10#$(date +%V) % 10 + 1))/10" || : >"$ETAT/abimee"
fi
# Reste signalé chaque nuit, jusqu'à ce que ce fichier soit supprimé.
[ ! -e "$ETAT/abimee" ] || echec "Copie faite, mais des copies sont abîmées : disque à remplacer."

noter true "Sauvegarde faite."
echo "Sauvegarde faite en $(($(date +%s) - debut)) s, Forgejo arrêté $pause s."
