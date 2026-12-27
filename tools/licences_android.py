#!/usr/bin/env python3
"""Régénère android/app/src/main/assets/licences.txt : licences de tout ce que contient l'APK.

Lit les dépendances réellement incluses (releaseRuntimeClasspath), puis la licence déclarée dans le POM
de chacune (ou de son POM parent) depuis le cache Gradle. À relancer après tout changement de dépendance :
    python3 tools/licences_android.py
"""
import glob, os, re, subprocess, sys, xml.etree.ElementTree as ET

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ANDROID = os.path.join(ROOT, "android")
CACHE = os.path.expanduser("~/.gradle/caches/modules-2/files-2.1")
OUT = os.path.join(ANDROID, "app/src/main/assets/licences.txt")

NORM = {
    "the apache software license, version 2.0": "Apache License 2.0",
    "the apache license, version 2.0": "Apache License 2.0",
    "apache license, version 2.0": "Apache License 2.0",
    "apache-2.0": "Apache License 2.0",
    "apache 2.0": "Apache License 2.0",
    "apache license 2.0": "Apache License 2.0",
}


def deps():
    out = subprocess.run(["./gradlew", ":app:dependencies", "--configuration", "releaseRuntimeClasspath",
                          "--console=plain", "-q"], cwd=ANDROID, capture_output=True, text=True, check=True).stdout
    found = set()
    for line in out.splitlines():
        m = re.search(r"--- ([\w.\-]+):([\w.\-]+):(\S+)(?: -> (\S+))?", line)
        if not m:
            continue
        g, a, v, v2 = m.groups()
        v = v2 or v
        if v.startswith("{"):
            continue
        found.add((g, a, v.rstrip("(*)c ").strip()))
    return sorted(found)


def pom(g, a, v):
    p = glob.glob(os.path.join(CACHE, g, a, v, "*", f"{a}-{v}.pom"))
    return p[0] if p else None


def licence(g, a, v, depth=0):
    p = pom(g, a, v)
    if not p or depth > 4:
        return None
    t = ET.parse(p).getroot()
    ns = {"m": t.tag.split("}")[0].strip("{")} if t.tag.startswith("{") else {"m": ""}
    q = (lambda x: f"m:{x}") if ns["m"] else (lambda x: x)
    names = [e.text.strip() for e in t.findall(f"{q('licenses')}/{q('license')}/{q('name')}", ns) if e.text]
    if names:
        return ", ".join(NORM.get(n.lower(), n) for n in names)
    par = t.find(q("parent"), ns)
    if par is not None:
        f = lambda k: (par.find(q(k), ns).text or "").strip()
        return licence(f("groupId"), f("artifactId"), f("version"), depth + 1)
    return None


def apache_text():
    t = open(os.path.join(ROOT, "THIRD_PARTY_LICENSES.md"), encoding="utf-8").read()
    i = t.index("Apache License\n                           Version 2.0")
    i = t.rindex("\n", 0, i - 10)
    j = t.index("END OF TERMS AND CONDITIONS", i) + len("END OF TERMS AND CONDITIONS")
    return t[i:j].strip("\n")


def main():
    ds = deps()
    by = {}
    missing = []
    for g, a, v in ds:
        lic = licence(g, a, v)
        if not lic:
            missing.append(f"{g}:{a}:{v}")
            continue
        by.setdefault(lic, []).append(f"{g}:{a} {v}")
    if missing:
        sys.exit("Licence introuvable pour : " + ", ".join(missing))
    unknown = [l for l in by if l != "Apache License 2.0"]
    s = []
    s.append("LICENCES D'ONDELOG ANDROID\n")
    s.append("OndeLog Android (© 2026 F4JCF) est un logiciel libre sous licence GNU GPL v3 ou ultérieure.")
    s.append("Code source : https://github.com/F4JCF/ondelog (dossier android/). Texte de la GPL : onglet « GPL ».\n")
    s.append("== Données et ressources ==\n")
    s.append("- Table des pays DXCC : dérivée de k0swe/dxcc-json, © 2021 Chris Keller, licence Apache-2.0 ;")
    s.append("  fichier modifié : seules les colonnes utiles sont gardées, au format TSV.")
    s.append("- Icône « Call Book » : © F4JCF.\n")
    s.append("== Données téléchargées à l'utilisation ==\n")
    s.append("- Spots POTA, SOTA et WWFF : chaque service garde ses propres conditions d'utilisation.\n")
    s.append(f"== Bibliothèques incluses ({len(ds)}) ==\n")
    for lic in sorted(by, key=lambda l: (-len(by[l]), l)):
        s.append(f"--- {lic} : {len(by[lic])} composant(s)\n")
        s.extend("  " + x for x in by[lic])
        s.append("")
    s.append("== Texte de la licence Apache 2.0 ==\n")
    s.append(apache_text())
    if unknown:
        s.append("\n== Autres licences ==\n")
        s.append("Textes : voir le site de chaque licence (" + ", ".join(sorted(unknown)) + ").")
    open(OUT, "w", encoding="utf-8").write("\n".join(s) + "\n")
    print(f"{OUT} : {len(ds)} composants, licences : " + ", ".join(f"{l} ({len(by[l])})" for l in by))


if __name__ == "__main__":
    main()
