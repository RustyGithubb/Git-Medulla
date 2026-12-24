# Inventaire de WorkTable

Relevé le 24 décembre 2026 sur WorkTable 0.7.6, sans rien y modifier. Chemins relatifs au dépôt WorkTable. Lecture partielle des gros fichiers ; `data/` et le contenu d'`installer/` n'ont pas été lus.

## Framework

- eframe / egui **0.37.0**, édition 2024, Rust 1.95 minimum, rendu `wgpu` (`src/main.rs:146`).
- `rustfmt.toml` : `max_width = 180`, `use_small_heuristics = "Max"`.
- Arrière-plan : `std::thread` + `mpsc`, lecture par `try_recv` à chaque image, puis `request_repaint()`. Pas de tokio.
- Release : cargo-dist 0.32.0, cibles Windows x64 (.zip) et Linux x64 (.tar.gz). L'installeur Windows (Inno Setup) est séparé.
- CI : fmt, clippy `-D warnings` et tests, sous Windows et Ubuntu 22.04.
- Crates utiles au Hub : `image`, `open`, `directories`, `keyring`, `ureq`, `serde`, `serde_json`, `chrono`.

## Réutilisable tel quel

| Fichier | Rôle | Lignes | Dépend de |
|---|---|---|---|
| `src/i18n.rs` | Macros `t!` / `tf!`, langue | 111 | rien |
| `src/scope.rs` | Identifiants egui par fenêtre | 31 | rien |
| `src/tabs/notes/inline.rs` | Mise en forme Markdown dans une ligne | 278 | `theme` |

`src/sound.rs` et `src/spell.rs` sont autonomes aussi, mais rien ne les demande dans le cahier des charges.

## À adapter

| Fichier | Rôle | Lignes | À changer | Étape |
|---|---|---|---|---|
| `src/main.rs` | Démarrage, X11 forcé sous Linux, DX12 | 168 | Retirer notifications et NAS | 1 |
| `src/theme.rs` | Palettes, polices | 421 | Reprendre les couleurs de `design/tokens.rs` ; ajouter `DANGER`, `CONTROL_BORDER`, `TEXT_DISABLED` et l'anneau de focus ; choisir les thèmes à garder | 1 |
| `src/titlebar.rs` | Barre de titre, « Fusionner avec le système » | 371 | Retirer détacher et épingle | 1 |
| `src/matiere.rs` | Matière de fenêtre | 834 | Presque rien : la synchro Entraille reste, optionnelle (règle 13 du Gardien DA) | 1 |
| `src/widgets.rs` | Cartes, champs, en-têtes | 593 | Retirer horloge, « ne pas déranger », raton, vague et secousses | 1 |
| `src/liquid.rs` | Animations | 227 | Dépend de `prefs` | 1 |
| `src/prefs.rs` | Préférences JSON | 444 | Ne garder que l'apparence et la fenêtre | 1 |
| `src/paths.rs` | Dossiers, écriture atomique (`:239`) | 402 | Retirer profils, NAS et Google ; changer le nom | 1 |
| `src/search.rs` | `Backdrop` (`:273`), `overlay_frame` (`:374`) | 1381 | N'extraire que ces deux éléments, et corriger le fond en couleur fixe (`:376`) et le voile à coins carrés (`:366`) | 1 |
| `src/lightbox.rs` | Visionneuse d'images en superposition | 159 | Garder le zoom et le déplacement, passer de la superposition au lecteur pleine page de la maquette | 1 |
| `src/sidebar.rs` | Barre latérale | 911 | Nouveaux onglets, retirer logo, galerie et compte Google | 1 |
| `src/tabs/settings.rs` | `SettingsPanel` (`:14`), `group` (`:141`) | 1107 | Ne reprendre que la structure | 1 |
| `src/update.rs` | Mise à jour depuis GitHub | 382 | Non demandé ; à voir à la publication | 7 |
| `src/notes_store.rs` | Notes `.md` par blocs | 740 | Retirer le lien Google | 4 |
| `src/tabs/notes.rs`, `notes/editor.rs` | Onglet et éditeur de notes | 1155 + 1286 | Retirer liens Google et émojis de messagerie | 4 |
| `src/tasks.rs` | Tâches dans un seul `tasks.json` | 536 | Changer le stockage : un fichier Markdown par tâche | 4 |

`src/app.rs` (1365 lignes) est trop lié aux onglets : écrire un squelette neuf.

## À ne pas copier

| Élément | Raison |
|---|---|
| `src/google/`, `src/people.rs`, onglets mail, calendrier, messages | Hors périmètre, liés au compte Google |
| `src/hyperplanning/`, `src/tabs/plannings*`, `src/tabs/blueprint*` | Hors périmètre |
| `src/sync/`, `src/login_screen.rs`, crates `nas-*` | Liés au NAS, sans licence déclarée |
| `src/ai.rs`, `src/ai_view.rs` | IA payante, hors périmètre |
| `protect` / `unprotect` (`src/tabs/messages/store.rs:177-221`) | **Sous Linux, copie en clair**, sans chiffrement |
| `data/`, `installer/google.json`, historique Git | Données personnelles et identifiants |
| Logos et icônes de WorkTable | Le Hub a sa propre identité |

## Ce qui manque dans WorkTable

- **PDF** : aucun rendu. Il faut choisir une bibliothèque ; c'est le principal inconnu de l'étape 1.
- **Markdown** : pas de vrai parseur, seulement une lecture ligne à ligne et la mise en forme dans la ligne. Suffisant pour ses propres notes, pas forcément pour les documents d'un projet (tableaux, images, listes imbriquées).
- **Secrets** : `keyring` est déjà utilisé et couvre Windows et Linux ; à reprendre pour les jetons à l'étape 2.

## Licences

- WorkTable n'a **pas de fichier LICENSE** ni de champ `license`. Dorian, seul auteur, a accepté le 24 décembre 2026 que le code repris soit republié en MIT.
- Aucune dépendance sous GPL seule d'après `cargo metadata`. `spellbook`, `cssparser`, `selectors` et `option-ext` sont en MPL-2.0 : compatible, avec obligation de partager les modifications de ces crates.
- Polices : la DA n'utilise qu'Inter (OFL 1.1, licence à joindre) et celles intégrées à egui. IBM Plex et Lato deviennent inutiles.
