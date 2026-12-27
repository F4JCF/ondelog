#!/bin/sh
# Régénère THIRD_PARTY_LICENSES.md (à lancer quand une bibliothèque est ajoutée ou change de version).
# Les parties écrites à la main (données, polices, bibliothèques C) sont dans tools/about.hbs.
# Nécessite : cargo install cargo-about --locked --features cli
set -e
cd "$(dirname "$0")/.."
cargo about generate tools/about.hbs -o THIRD_PARTY_LICENSES.md
