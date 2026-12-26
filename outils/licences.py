#!/usr/bin/env python3
"""Rassemble les licences des bibliothèques livrées dans l'app : docs/licences/bibliotheques.txt.
À relancer après un changement de Cargo.lock, depuis la racine du dépôt."""
import json, pathlib, subprocess, sys

CIBLES = ["x86_64-unknown-linux-gnu", "x86_64-pc-windows-msvc"]
SORTIE = pathlib.Path("docs/licences/bibliotheques.txt")
NOMS = ("license", "licence", "copying", "notice", "copyright", "unlicense", "ofl", "ufl")

paquets, gardes = {}, set()
for cible in CIBLES:
    m = json.loads(subprocess.check_output(["cargo", "metadata", "--locked", "--format-version=1", "--filter-platform", cible]))
    paquets |= {p["id"]: p for p in m["packages"]}
    noeuds = {n["id"]: n for n in m["resolve"]["nodes"]}
    pile = [p["id"] for p in m["packages"] if p["name"] == "hub-app"]
    vus = set()
    while pile:
        i = pile.pop()
        if i in vus:
            continue
        vus.add(i)
        # Ni les outils de compilation ni ceux des tests ne sont dans l'app.
        pile += [d["pkg"] for d in noeuds[i]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
    gardes |= vus

textes, sans = {}, []
libs = sorted((p for i, p in paquets.items() if i in gardes and p["source"]), key=lambda p: (p["name"], p["version"]))
for p in libs:
    dossier = pathlib.Path(p["manifest_path"]).parent
    fichiers = [f for f in sorted(dossier.rglob("*")) if f.is_file() and f.name.lower().startswith(NOMS) and f.suffix.lower() in ("", ".txt", ".md", ".mit", ".apache", ".html") or f.is_file() and f.name.lower().startswith("license-")]
    # Polices : le texte porte le nom de chacune.
    if p["name"] == "epaint_default_fonts":
        fichiers = sorted(dossier.glob("fonts/*.txt"))
    nom = f"{p['name']} {p['version']}"
    if not fichiers:
        sans.append(nom)
    for f in fichiers:
        t = f.read_text(errors="replace").replace("\r\n", "\n").strip()
        textes.setdefault(t, set()).add(nom)

out = ["Bibliothèques libres utilisées par Git Medulla", "", "Pour chacune : version, licence, auteurs et code source.", ""]
for p in libs:
    out.append(f"{p['name']} {p['version']} | {p['license'] or 'voir le texte'} | {', '.join(p['authors']) or '-'} | {p['repository'] or 'https://crates.io/crates/' + p['name']}")
if sans:
    out += ["", "Sans texte joint par leurs auteurs ; quand le choix existe, Git Medulla les utilise sous Apache-2.0 (texte plus bas) :", ", ".join(sans)]
for t, noms in sorted(textes.items(), key=lambda x: min(x[1])):
    out += ["", "=" * 80, ", ".join(sorted(noms)), "=" * 80, "", t]
SORTIE.write_text("\n".join(out) + "\n")
print(len(libs), "bibliothèques,", len(textes), "textes,", SORTIE.stat().st_size // 1024, "ko")
print("Sans texte joint :", ", ".join(sans) or "aucune", file=sys.stderr)
