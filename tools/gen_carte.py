#!/usr/bin/env python3
"""Génère assets/carte.png (terres et frontières, projection équirectangulaire 4096x2048,
palette : 0 mer, 1 terre, 2 frontière) et assets/dxcc_pos.tsv (position de chaque entité DXCC).
Sources : Natural Earth (domaine public) et cty.dat d'AD1C (country-files.com).
Usage : python3 tools/gen_carte.py <dossier_de_travail>   (nécessite Pillow)"""
import json, os, re, sys, urllib.request
from PIL import Image, ImageDraw

work = sys.argv[1]
os.makedirs(work, exist_ok=True)
root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
NE = "https://raw.githubusercontent.com/nvkelso/natural-earth-vector/master/geojson/"
SRC = {
    "land": NE + "ne_50m_land.geojson",
    "pays": NE + "ne_50m_admin_0_countries.geojson",
    "cty": "https://raw.githubusercontent.com/WSJTX/wsjtx/master/cty.dat",
}
path = {}
for k, url in SRC.items():
    path[k] = os.path.join(work, url.rsplit("/", 1)[1])
    if not os.path.exists(path[k]):
        urllib.request.urlretrieve(url, path[k])

W, H = 4096, 2048
S = 2  # suréchantillonnage pour lisser les côtes avant réduction


def xy(lon, lat):
    return ((lon + 180.0) / 360.0 * W * S, (90.0 - lat) / 180.0 * H * S)


def rings(geom):
    t, c = geom["type"], geom["coordinates"]
    polys = [c] if t == "Polygon" else c if t == "MultiPolygon" else []
    for p in polys:
        for i, r in enumerate(p):
            yield i, r


land = Image.new("L", (W * S, H * S), 0)
d = ImageDraw.Draw(land)
for f in json.load(open(path["land"]))["features"]:
    for i, r in rings(f["geometry"]):
        d.polygon([xy(*p) for p in r], fill=0 if i else 255)
land = land.resize((W, H), Image.LANCZOS)

bord = Image.new("L", (W, H), 0)
d = ImageDraw.Draw(bord)
for f in json.load(open(path["pays"]))["features"]:
    for _, r in rings(f["geometry"]):
        pts = [(x / S, y / S) for x, y in (xy(*p) for p in r)]
        d.line(pts, fill=255, width=1)

out = Image.new("P", (W, H))
out.putpalette([0, 0, 0, 255, 255, 255, 128, 128, 128] + [0] * 759)
lp, bp = land.load(), bord.load()
px = out.load()
for y in range(H):
    for x in range(W):
        if lp[x, y] >= 128:
            px[x, y] = 2 if bp[x, y] else 1
out.save(root + "/assets/carte.png")

# Positions : préfixe principal de cty.dat -> entité DXCC de dxcc.tsv (préfixe le plus long)
pref, names = {}, {}
for line in open(root + "/assets/dxcc.tsv", encoding="utf-8"):
    c = line.rstrip("\n").split("\t")
    names[c[1].lower()] = int(c[0])
    for p in c[6].split(","):
        if p:
            pref.setdefault(p, int(c[0]))


def match(p):
    for n in range(len(p), 0, -1):
        if p[:n] in pref:
            return pref[p[:n]]


# noms de cty.dat qui diffèrent de ceux de dxcc.tsv
ALIAS = {"Bouvet": "Bouvet Island", "Heard Island": "Heard Island and McDonald Islands",
         "ITU HQ": "International Telecommunication Union Headquarters",
         "Juan Fernandez Islands": "Juan Fernández Islands", "French Polynesia": "French Polynesia",
         "Ogasawara": "Ogasawara Islands", "Peter 1 Island": "Peter I Island",
         "San Andres & Providencia": "San Andrés and Providencia", "San Felix & San Ambrosio": "Desventuradas Islands",
         "United Nations HQ": "United Nations Headquarters", "Minami Torishima": "Minami-Tori-shima",
         "Malpelo Island": "Malpelo Island"}
pos = {}
entries, cur = [], None
for line in open(path["cty"], encoding="latin-1"):
    if not line[:1].isspace() and ":" in line:
        c = [x.strip() for x in line.split(":")]
        cur = [c, ""]
        entries.append(cur)
    elif cur:
        cur[1] += line.strip()
for exact in (True, False):  # d'abord préfixe principal ou nom exacts, puis vote sur les préfixes
    for c, alias in entries:
        if c[7].startswith("*"):
            continue  # entités WAE seulement
        lat, lon = float(c[4]), -float(c[5])  # cty.dat : longitude positive vers l'ouest
        e = names.get(ALIAS.get(c[0], c[0]).lower(), pref.get(c[7].upper()))
        if e is None and not exact:
            votes = {}
            for a in alias.rstrip(";").split(","):
                if a and not a.startswith("="):
                    m = match(re.sub(r"[\(\[<{~].*", "", a).upper())
                    if m is not None and m not in pos:
                        votes[m] = votes.get(m, 0) + 1
            e = max(votes, key=votes.get) if votes else None
        if e is not None:
            pos.setdefault(e, (lat, lon))
with open(root + "/assets/dxcc_pos.tsv", "w") as f:
    for e in sorted(pos):
        f.write(f"{e}\t{pos[e][0]:.2f}\t{pos[e][1]:.2f}\n")
print(len(pos), "positions")
