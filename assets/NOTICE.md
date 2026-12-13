# Données et ressources tierces

- `dxcc.tsv` : dérivé de [k0swe/dxcc-json](https://github.com/k0swe/dxcc-json) — licence Apache-2.0.
- `flags.png` : drapeaux de [lipis/flag-icons](https://github.com/lipis/flag-icons) — licence MIT.
- `carte.png` : terres et frontières de [Natural Earth](https://www.naturalearthdata.com) (1:50 m) — domaine public.
- `dxcc_pos.tsv` : position de chaque pays DXCC, tirée du fichier `cty.dat` de Jim Reisert AD1C ([country-files.com](https://www.country-files.com)).
- `Inter.ttf` (Rasmus Andersson) et `JetBrainsMono.ttf` (JetBrains) — SIL Open Font License 1.1 (voir `OFL-fonts.txt`).

Régénérer `dxcc.tsv` et `flags.png` : `python3 tools/gen_dxcc.py /tmp/travail` (nécessite rsvg-convert et ImageMagick).

Régénérer `carte.png` et `dxcc_pos.tsv` : `python3 tools/gen_carte.py /tmp/travail` (nécessite Pillow).
