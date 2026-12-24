"""Écrit tests/fixtures/docs/50-pages.pdf : texte accentué, tableau, dessin, image, lien."""
import sys, zlib

PAGES = 50
objs = {}
def add(n, body): objs[n] = body
def stream(d, data):
    z = zlib.compress(data, 9)
    return b"<< %s /Filter /FlateDecode /Length %d >>\nstream\n" % (d, len(z)) + z + b"\nendstream"

add(1, b"<< /Type /Catalog /Pages 2 0 R >>")
add(2, b"<< /Type /Pages /Count %d /Kids [%s] >>" % (PAGES, b" ".join(b"%d 0 R" % (10 + 2 * i) for i in range(PAGES))))
add(3, b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>")
add(4, b"<< /Type /Font /Subtype /Type1 /BaseFont /Times-Bold /Encoding /WinAnsiEncoding >>")
w = h = 128
add(5, stream(b"/Type /XObject /Subtype /Image /Width %d /Height %d /ColorSpace /DeviceRGB /BitsPerComponent 8" % (w, h),
              bytes(v for y in range(h) for x in range(w) for v in (x * 2, y * 2, 160))))
text = lambda f, s, x, y, t: b"BT /%s %d Tf %d %d Td (%s) Tj ET\n" % (f, s, x, y, t.encode("cp1252").replace(b"(", b"\\(").replace(b")", b"\\)"))
for i in range(PAGES):
    c = text(b"T", 26, 60, 770, f"Page {i + 1} : forêt d'hiver")
    for l in range(22):
        c += text(b"H", 10, 60, 735 - 14 * l, f"Ligne {l + 1} : le Hub réunit les projets Unreal, leurs documents et leurs tâches (été, œuvre, 12 €).")
    c += b"0.8 w 0.5 G\n"
    for r in range(7):
        c += b"60 %d m 535 %d l S\n" % (400 - 20 * r, 400 - 20 * r)
        if r < 6:
            for k in range(4):
                c += text(b"H", 9, 66 + 119 * k, 386 - 20 * r, f"Case {r + 1}.{k + 1}")
    for k in range(5):
        c += b"%d 400 m %d 280 l S\n" % (60 + 119 * k, 60 + 119 * k)
    c += b"0.79 0.70 0.49 rg 300 100 m 340 220 460 220 500 100 c f\nq 160 0 0 160 60 90 cm /I Do Q\n"
    add(10 + 2 * i, b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents %d 0 R /Resources << /Font << /H 3 0 R /T 4 0 R >> /XObject << /I 5 0 R >> >>"
        b" /Annots [<< /Type /Annot /Subtype /Link /Rect [60 730 300 745] /Border [0 0 1] /C [0 0 1] /A << /S /URI /URI (https://example.org) >> >>] >>" % (11 + 2 * i))
    add(11 + 2 * i, stream(b"", c))
out, pos = bytearray(b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n"), {}
for n in sorted(objs):
    pos[n] = len(out)
    out += b"%d 0 obj\n" % n + objs[n] + b"\nendobj\n"
x, top = len(out), max(objs) + 1
out += b"xref\n0 %d\n" % top + b"".join(b"%010d 00000 n \n" % pos[n] if n in pos else b"0000000000 65535 f \n" for n in range(top))
out += b"trailer\n<< /Size %d /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n" % (top, x)
open(sys.argv[1], "wb").write(out)
