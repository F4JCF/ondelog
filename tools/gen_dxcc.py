#!/usr/bin/env python3
"""Génère assets/dxcc.tsv et assets/flags.png (atlas de drapeaux 32x24).
Sources : k0swe/dxcc-json (Apache-2.0) et lipis/flag-icons (MIT).
Usage : python3 tools/gen_dxcc.py <dossier_de_travail>"""
import json, os, subprocess, sys, urllib.request
work = sys.argv[1]
os.makedirs(work + "/svg", exist_ok=True)
os.makedirs(work + "/png", exist_ok=True)
root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
src = work + "/dxcc.json"
if not os.path.exists(src):
    urllib.request.urlretrieve("https://raw.githubusercontent.com/k0swe/dxcc-json/main/dxcc.json", src)
d = json.load(open(src))["dxcc"]
SPECIAL = {223: "gb-eng", 279: "gb-sct", 294: "gb-wls", 265: "gb-nir", 246: "", 167: "fi", 247: ""}
rows, codes = [], set()
for e in d:
    if e["deleted"] or not e["prefix"]:
        continue
    code = SPECIAL.get(e["entityCode"], e["countryCode"].lower())
    if code in ("zz",):
        code = ""
    if code:
        codes.add(code)
    rows.append((e["entityCode"], e["name"], code, ",".join(e["continent"]), ",".join(map(str, e["cq"][:1])), e["prefix"].replace(" ", "")))
ok = []
for c in sorted(codes):
    svg = f"{work}/svg/{c}.svg"
    if not os.path.exists(svg):
        try:
            urllib.request.urlretrieve(f"https://raw.githubusercontent.com/lipis/flag-icons/main/flags/4x3/{c}.svg", svg)
        except Exception as ex:
            print("pas de drapeau", c, ex); continue
    png = f"{work}/png/{c}.png"
    subprocess.run(["rsvg-convert", "-w", "32", "-h", "24", svg, "-o", png], check=True)
    ok.append(c)
cols = 16
subprocess.run(["montage", *[f"{work}/png/{c}.png" for c in ok], "-tile", f"{cols}x", "-geometry", "32x24+0+0",
                "-background", "none", "PNG32:" + root + "/assets/flags.png"], check=True)
idx = {c: i for i, c in enumerate(ok)}
with open(root + "/assets/dxcc.tsv", "w") as f:
    for r in rows:
        slot = idx.get(r[2], -1)
        f.write("\t".join(map(str, (r[0], r[1], r[2], slot, r[3], r[4], r[5]))) + "\n")
print(len(rows), "entités,", len(ok), "drapeaux")
