#!/usr/bin/env python3
"""Contraste WCAG 2.x des couples de couleurs de design/tokens.rs. Usage : python3 contraste.py"""

def lum(c):
    def f(v):
        v /= 255
        return v / 12.92 if v <= 0.04045 else ((v + 0.055) / 1.055) ** 2.4
    return 0.2126 * f(c >> 16) + 0.7152 * f(c >> 8 & 255) + 0.0722 * f(c & 255)

def ratio(a, b):
    x, y = sorted((lum(a), lum(b)), reverse=True)
    return (x + 0.05) / (y + 0.05)

def mix(a, b, t):
    return sum(round((a >> s & 255) + ((b >> s & 255) - (a >> s & 255)) * t) << s for s in (16, 8, 0))

BG, SURFACE, SURFACE_HI, BORDER, TEXT = 0x0E0E0E, 0x161616, 0x1F1F1F, 0x2A2A2A, 0xEDEDED
HOVER = mix(SURFACE_HI, TEXT, 0.06)      # theme.rs : widgets.hovered
ACTIF = mix(SURFACE_HI, TEXT, 0.10)      # theme.rs : widgets.active
SELECTION = mix(SURFACE_HI, TEXT, 0.18)  # theme.rs : selection.bg_fill
FONDS = [("BG", BG), ("SURFACE", SURFACE), ("SURFACE_HI", SURFACE_HI), ("survol", HOVER), ("appui", ACTIF)]

def table(titre, couleurs, seuil):
    print(f"\n{titre} (seuil {seuil}:1)")
    print(f"{'couleur':28}" + "".join(f"{n:>12}" for n, _ in FONDS))
    for nom, c in couleurs:
        cells = [ratio(c, f) for _, f in FONDS]
        print(f"{nom + ' #%06X' % c:28}" + "".join(f"{r:>9.2f} {'ok' if r >= seuil else 'NON'}"[:12].rjust(12) for r in cells))

table("Texte : WorkTable Monochrome", [("TEXT", TEXT), ("TEXT_MUTED", 0x8C8C8C), ("TEXT_FAINT", 0x555555),
      ("LINK", 0x4C9AFF), ("TODAY", 0xD06A4E)], 4.5)
table("Texte : Hub", [("TEXT", TEXT), ("TEXT_MUTED", 0xB0B0B0), ("TEXT_FAINT", 0x9C9C9C),
      ("LINK", 0x4C9AFF), ("ACCENT", 0xC9B27C), ("DANGER", 0xF08278)], 4.5)
table("Éléments non textuels", [("BORDER WorkTable", BORDER), ("CONTROL_BORDER Hub", 0x787878),
      ("FOCUS = TEXT", TEXT), ("TEXT_DISABLED", 0x666666)], 3.0)

table("Voies du graphe", [("GRAPH 1", 0xB0B0B0), ("GRAPH 2", 0x8FA9C4), ("GRAPH 3", 0x9DB58C)], 3.0)

print("\nPost-its (seuil 4.5:1 ; liseré des pastilles 3:1 sur SURFACE)")
for nom, c in [("Sable", 0x4A4022), ("Sauge", 0x2F4631), ("Ardoise", 0x2C4258), ("Prune", 0x4A3152), ("Brique", 0x5A322B), ("Graphite", 0x3A3A3A)]:
    print(f"{nom:10} #{c:06X}  texte {ratio(TEXT, c):5.2f}  auteur et date {ratio(0xD4D4D4, c):5.2f}")

print("\nCas particuliers")
for nom, a, b in [
    ("BG sur TEXT (bouton principal, pastille)", BG, TEXT),
    ("BG sur DANGER (bouton destructif)", BG, 0xF08278),
    ("BG sur UNSENT (bulle « à envoyer »)", BG, 0xE5484D),
    ("BG sur BEHIND (bulle « à récupérer »)", BG, 0x9B72F2),
    ("BG sur TEXT_FAINT (bulle « à jour »)", BG, 0x9C9C9C),
    ("TEXT sur sélection", TEXT, SELECTION),
    ("Blanc sur TODAY (WorkTable, « Quitter »)", 0xFFFFFF, 0xD06A4E),
    ("Blanc sur rouge de fermeture", 0xFFFFFF, 0xC42B1C),
    ("Blanc sur toast d'erreur WorkTable #5A2222", TEXT, 0x5A2222),
]:
    print(f"{nom:46}{ratio(a, b):6.2f}")
