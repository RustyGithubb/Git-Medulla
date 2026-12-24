# Choix de la bibliothèque PDF (tâche 4)

Essai du 24 décembre 2026, sous Linux, en compilation optimisée. Code jetable dans `essais/pdf/`.

**Choix : `hayro` 0.10.0**, validé par Dorian.

## Comparaison

| Critère | `hayro` 0.10.0 | `pdfium-render` 0.9.8 + PDFium 8230 |
|---|---|---|
| Langage | Tout en Rust | Liaison Rust vers une bibliothèque C++ |
| Licence de la bibliothèque | Apache-2.0 ou MIT | MIT ou Apache-2.0, plus celles de PDFium et de ses composants |
| À livrer avec l'app | Rien de plus | Une bibliothèque native par système (8,3 Mo sous Linux) |
| Taille du programme d'essai | 7,7 Mo | 3,0 Mo, plus les 8,3 Mo |
| Cahier des charges, première page | 5 à 8 ms | 6 ms |
| Cahier des charges, page la plus lente | 7 ms | 20 ms |
| 50 pages, total | 131 à 141 ms | 137 à 170 ms |
| 50 pages en petit aperçu (échelle 0,25) | 48 ms | 35 ms |
| Mémoire maximale du programme | 23 Mo | 24 Mo |
| Fichier qui n'est pas un PDF, ou très abîmé | Refusé sans plantage | Refusé sans plantage |
| PDF coupé en route | Accepté, avec 0 page | Refusé |
| Windows | Code vérifié, jamais exécuté | Non essayé |

Mesures à l'échelle 1,5 (page A4 de 893 × 1264), sauf l'aperçu. Le seuil prévu était d'une seconde pour la première page.

**Fidélité :** sur 4 pages comparées (3 du cahier des charges, 1 du PDF de 50 pages), textes, accents, tableaux, image et dessin sont les mêmes à l'œil. Sur ces pages et une cinquième, 0,14 à 0,32 % des pixels diffèrent nettement, au bord des lettres et des traits.

## Écartés

- `pdf_render` (pdf-rs) : non essayé. Absent de crates.io ; il se construit depuis plusieurs dépôts Git liés entre eux. Le paquet `pdf-render` de crates.io est un autre projet.
- MuPDF (AGPL) et Poppler (GPL) : incompatibles avec une app distribuée sous MIT.

## Pourquoi `hayro`

Le rendu et la vitesse sont équivalents. `hayro` évite de livrer et de mettre à jour une bibliothèque native pour chaque système, et le Rust limite les risques avec un PDF piégé.

## À prévoir dans le lecteur (T10)

- Un PDF à 0 page affiche une erreur, pas un document vide.
- Rendu hors du fil d'interface. Un plantage du moteur sur un fichier devient une erreur pour ce fichier.
- Joindre à l'app distribuée les licences BSD de `docs/licences/` : polices de remplacement (Foxit, PDFium) et tables de caractères (Adobe) embarquées par `hayro`. Ses profils de couleurs sont en CC0.
- Taille de page et d'image plafonnées avant le rendu.
- Version figée : le projet est jeune et change souvent (99 tickets ouverts le jour de l'essai).

## Non vérifié

Formulaires, PDF scannés, gros fichiers, exports de Word, Figma ou Canva, exécution sous Windows. Si un vrai document de Dorian s'affiche mal, `pdfium-render` reste la solution de repli.
