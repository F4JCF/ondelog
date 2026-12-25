#!/bin/sh
# Installe OndeLog pour l'utilisateur courant (sans droits administrateur)
set -e
DIR="$(cd "$(dirname "$0")" && pwd)"
mkdir -p "$HOME/.local/bin" "$HOME/.local/share/applications" "$HOME/.local/share/icons/hicolor/256x256/apps"
install -m 755 "$DIR/ondelog" "$HOME/.local/bin/ondelog"
install -m 644 "$DIR/ondelog.png" "$HOME/.local/share/icons/hicolor/256x256/apps/ondelog.png"
mkdir -p "$HOME/.local/share/doc/ondelog"
for f in LICENSE THIRD_PARTY_LICENSES.md; do
  if [ -f "$DIR/$f" ]; then install -m 644 "$DIR/$f" "$HOME/.local/share/doc/ondelog/$f"; fi
done
sed "s|^Exec=.*|Exec=$HOME/.local/bin/ondelog|" "$DIR/ondelog.desktop" > "$HOME/.local/share/applications/ondelog.desktop"
update-desktop-database "$HOME/.local/share/applications" 2>/dev/null || true
echo "OndeLog est installé : menu Démarrer > Radioamateur / Accessoires, ou commande 'ondelog'."
