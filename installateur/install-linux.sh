#!/usr/bin/env bash
# Installe Git Medulla pour l'utilisateur courant, sans droits d'administrateur. Depuis l'archive ouverte :
#   ./git-medulla/install-linux.sh
# - programmes : ~/.local/bin (modifiable : la mise à jour depuis l'app fonctionne)
# - lanceur    : ~/.local/share/applications/git-medulla.desktop
# Relançable sans risque. Les réglages et les copies de secours ne sont pas touchés.
set -eu

ici=$(cd "$(dirname "$0")" && pwd)
bin="$HOME/.local/bin"
apps="${XDG_DATA_HOME:-$HOME/.local/share}/applications"

for f in git-medulla hub-cli; do
  [ -f "$ici/$f" ] || { echo "$f introuvable à côté de ce script ($ici)." >&2; exit 1; }
done

mkdir -p "$bin" "$apps"
for f in hub-cli git-medulla; do
  # Renommé en place : un programme ouvert ne peut pas être réécrit.
  install -m 755 "$ici/$f" "$bin/.$f.nouveau"
  mv -f "$bin/.$f.nouveau" "$bin/$f"
done

cat > "$apps/git-medulla.desktop" <<FIN
[Desktop Entry]
Type=Application
Name=Git Medulla
Comment=Projets Unreal : versions, documents et tâches
Exec="$bin/git-medulla"
Icon=applications-development
Terminal=false
Categories=Development;
StartupWMClass=git-medulla
FIN

if command -v update-desktop-database >/dev/null; then update-desktop-database "$apps" || true; fi
echo "Git Medulla installé : $bin/git-medulla. Lance-le depuis le menu des applications."
