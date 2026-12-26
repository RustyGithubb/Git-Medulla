//! Git Medulla : jetons de la direction artistique.
//!
//! Même format que WorkTable (`src/theme.rs` : `Palette` en `u32` hexadécimal, lue par `BG()`,
//! `TEXT()`…). Les sources sont relatives à `WorkTable/src/`. `REPRIS` : valeur identique ;
//! `NOUVEAU` : propre à Git Medulla. Contrastes calculés par `design/contraste.py` (WCAG 2.x).

// --- Couleurs -------------------------------------------------------------------------------

pub struct Palette {
    pub bg: u32,
    pub surface: u32,
    pub surface_hi: u32,
    pub border: u32,
    pub text: u32,
    pub muted: u32,
    pub faint: u32,
    pub link: u32,
    pub accent: u32,
}

/// Thème par défaut de Git Medulla.
pub const MONOCHROME: Palette = Palette {
    bg: 0x0E0E0E,         // REPRIS theme.rs:83
    surface: 0x161616,    // REPRIS theme.rs:83
    surface_hi: 0x1F1F1F, // REPRIS theme.rs:83
    border: 0x2A2A2A,     // REPRIS theme.rs:83 (filet décoratif seulement : 1,34:1 sur BG)
    text: 0xEDEDED,       // REPRIS theme.rs:83 (16,49 sur BG ; 14,08 sur SURFACE_HI)
    muted: 0xB0B0B0,      // NOUVEAU (WorkTable 0x8C8C8C : 4,21 au survol, 3,70 à l'appui)
    faint: 0x9C9C9C,      // NOUVEAU (WorkTable 0x555555 : 2,21 à 2,59, échec)
    link: 0x4C9AFF,       // REPRIS theme.rs:83 (jamais sur un fond « appui » : 4,37)
    accent: 0xC9B27C,     // NOUVEAU « laiton » (WorkTable terracotta 0xD06A4E)
};

/// NOUVEAU : action destructive et erreur, toujours avec une icône et un mot.
pub const DANGER: u32 = 0xF08278; // 7,51 sur BG ; BG sur DANGER : 7,51
pub const UNSENT: u32 = 0xE5484D; // NOUVEAU, bulle « à envoyer » : BG dessus
pub const BEHIND: u32 = 0x9B72F2; // NOUVEAU, bulle « à récupérer » : BG dessus
/// NOUVEAU : liseré des champs et contrôles (au moins 3:1, ce que BORDER n'atteint pas).
pub const CONTROL_BORDER: u32 = 0x787878;
/// NOUVEAU : texte d'un contrôle désactivé (accompagné d'une bulle qui dit pourquoi).
pub const TEXT_DISABLED: u32 = 0x666666;

/// NOUVEAU : voies du graphe d'historique (voie 1, 2, 3). Toujours doublées par la position,
/// le trait et les étiquettes. Au moins 5,12:1 sur tous les fonds.
pub const GRAPH_LANES: [u32; 3] = [0xB0B0B0, 0x8FA9C4, 0x9DB58C];

/// NOUVEAU : teintes des post-its de la page projet (nom affiché, fond). Exception voulue à
/// « seules les vignettes sont colorées ». Texte `TEXT`, auteur et date `POSTIT_META`.
pub const POSTITS: [(&str, u32); 6] = [
    ("Sable", 0x4A4022),
    ("Sauge", 0x2F4631),
    ("Ardoise", 0x2C4258),
    ("Prune", 0x4A3152),
    ("Brique", 0x5A322B),
    ("Graphite", 0x3A3A3A),
];
pub const POSTIT_META: u32 = 0xD4D4D4;

// Dérivées, calculées comme dans WorkTable (`blend(SURFACE_HI, TEXT, t)`).
pub const HOVER_BLEND: f32 = 0.06; // REPRIS theme.rs:405
pub const HOVER_BORDER_BLEND: f32 = 0.15; // REPRIS theme.rs:407 (BORDER vers TEXT)
pub const ACTIVE_BLEND: f32 = 0.10; // REPRIS theme.rs:408
pub const SELECTION_BLEND: f32 = 0.18; // REPRIS theme.rs:392
pub const ROW_HOVER_ALPHA: u8 = 7; // REPRIS tabs/tasks.rs:207 (`overlay(7)`)
pub const OVERLAY_STROKE_ALPHA: u8 = 28; // REPRIS search.rs:377
pub const BACKDROP_VEIL_ALPHA: u8 = 80; // REPRIS search.rs:366
pub const OVERLAY_SHADOW_ALPHA: u8 = 170; // REPRIS search.rs:379
pub const PILL_SHADOW_ALPHA: u8 = 140; // REPRIS sidebar.rs:720
pub const POPUP_SHADOW_ALPHA: u8 = 96; // REPRIS theme.rs:418

// --- Typographie ----------------------------------------------------------------------------

// Polices par groupe, REPRIS theme.rs:297-300.
pub const FONT_TITLES: &str = "Inter Bold";
pub const FONT_INTERFACE: &str = "Ubuntu"; // police « Ubuntu-Light » intégrée à egui
pub const FONT_CONTENT: &str = "Inter"; // lecteur Markdown
pub const FONT_CODE: &str = "Hack";

pub const SIZE_HEADING: f32 = 28.0; // REPRIS theme.rs:367
pub const SIZE_BODY: f32 = 14.0; // REPRIS theme.rs:368
pub const SIZE_BUTTON: f32 = 14.0; // REPRIS theme.rs:369
pub const SIZE_SMALL: f32 = 11.0; // REPRIS theme.rs:370
pub const SIZE_MONO: f32 = 13.0; // REPRIS theme.rs:371
pub const SIZE_PAGE_TITLE: f32 = 32.0; // REPRIS widgets.rs:18
pub const SIZE_SECTION_TITLE: f32 = 15.0; // REPRIS widgets.rs:322
pub const SIZE_PANEL_TITLE: f32 = 18.0; // REPRIS tabs/settings.rs (en-tête « Réglages »)
pub const SIZE_DIALOG_TITLE: f32 = 16.0; // REPRIS tabs/notes.rs:1013
pub const SIZE_SEGMENT: f32 = 13.0; // REPRIS widgets.rs (`segmented`)
pub const SIZE_BADGE: f32 = 12.0; // NOUVEAU (compteurs WorkTable : 12.0, tabs/tasks.rs:220)

// --- Espacements ----------------------------------------------------------------------------

pub const ITEM_SPACING: f32 = 8.0; // REPRIS theme.rs:375
pub const BUTTON_PADDING: (f32, f32) = (12.0, 6.0); // REPRIS theme.rs:376
pub const CONTENT_LEFT: f32 = 97.0; // 21 + 55 + 21 : même marge de chaque côté des pilules
pub const CONTENT_TOP: f32 = 36.0; // REPRIS widgets.rs:33
pub const CONTENT_RIGHT: f32 = 32.0; // REPRIS widgets.rs:34
pub const CONTENT_BOTTOM: f32 = 32.0; // REPRIS app.rs (marge du CentralPanel)
pub const HEADER_TITLE_H: f32 = 40.0; // REPRIS widgets.rs:31
pub const HEADER_GAP_AFTER: f32 = 18.0; // REPRIS widgets.rs (`page_header_with`)
pub const CARD_PADDING: f32 = 20.0; // REPRIS widgets.rs:336
pub const PANE_PADDING: f32 = 16.0; // REPRIS widgets.rs:360
pub const OVERLAY_PADDING: f32 = 14.0; // REPRIS search.rs:380
pub const DIALOG_W: f32 = 360.0; // REPRIS tabs/notes.rs:1012
pub const SCREEN_MARGIN: f32 = 16.0; // REPRIS sidebar.rs:57
pub const SIDE_W: f32 = 260.0; // REPRIS widgets.rs:386
pub const PILL_W: f32 = 56.0; // REPRIS sidebar.rs:55
pub const NAV_BUTTON: f32 = 40.0; // REPRIS sidebar.rs:56
pub const ROW_H: f32 = 32.0; // REPRIS tabs/tasks.rs:201
pub const PRIMARY_BUTTON_H: f32 = 34.0; // REPRIS widgets.rs:564
pub const SEGMENT_H: f32 = 26.0; // REPRIS widgets.rs:511
pub const TITLEBAR_H: f32 = 32.0; // REPRIS titlebar.rs:92
pub const OVERLAY_W: f32 = 640.0; // REPRIS search.rs:536
pub const OVERLAY_EDGE: f32 = 0.16; // REPRIS search.rs:537
pub const FADE_S: f32 = 0.14; // REPRIS search.rs:267
pub const PAGE_TRANSITION_S: f32 = 0.30; // NOUVEAU : ease-in-out avec flou, changement de page uniquement ; les panneaux superposés restent à FADE_S

// Lecteur PDF : livre ouvert.
pub const PAGE_TURN_S: f32 = 0.45; // ease-in-out, sans flou
pub const PAGE_TURN_REPEAT_S: f32 = 0.15; // appuis plus rapprochés : sans animation
pub const PAGE_TURN_BEND: f32 = 0.35; // retard du bord extérieur, en radians
pub const PAGE_TURN_LIFT: f32 = 0.06; // agrandissement du bord en relief
pub const PAGE_TURN_STRIPS: (usize, usize) = (24, 4); // bandes, rangées du maillage
pub const PAGE_TURN_SHADE_ALPHA: u8 = 56; // assombrissement de la page en l'air
pub const PAGE_CAST_ALPHA: u8 = 69; // ombre portée par la page qui tourne
pub const PAGE_CAST_W: f32 = 0.15; // en largeurs de page
pub const PAGE_EDGE_ALPHA: u8 = 90; // contour lissé de la page en l'air
pub const BOOK_SHADOW: ([i8; 2], u8) = ([0, 8], 24); // (décalage, flou)
pub const BOOK_SHADOW_ALPHA: u8 = 140;
pub const FOLD_W: f32 = 0.07; // en largeurs de page, de chaque côté du pli
pub const FOLD_ALPHA: u8 = 56;
pub const FOLD_LINE_ALPHA: u8 = 72; // filet de 1 point au pli
pub const READER_MARGIN: f32 = 16.0; // autour du livre
pub const BOOK_MIN_PAGE_W: f32 = 300.0; // en dessous : une seule page
pub const SINGLE_PAGE_MAX_W: f32 = 560.0; // une page en fenêtre étroite, à 100 %
pub const PAGE_TEXTURE_MAX: u32 = 4096; // pixels par côté
pub const PAGE_SPINNER_DELAY_S: f32 = 0.2;
pub const READER_PAPER_META: u32 = 0x555555; // texte sur DOC_PAPER, 6,7:1
pub const READER_ZOOM: (f32, f32, f32) = (0.5, 4.0, 0.25); // (min, max, pas)

// NOUVEAU, propres à Git Medulla.
// Bibliothèque en étagères.
pub const SHELF_GAP: f32 = 6.0; // entre deux étagères
pub const SHELF_HEADER_H: f32 = 28.0;
pub const SHELF_ITEM_GAP: f32 = 10.0;
pub const SHELF_MARK_H: f32 = 16.0; // repère de date
pub const WIDE_CARD_W: f32 = 248.0; // « Dernières versions »
pub const WIDE_CARD_W_NARROW: f32 = 200.0;
pub const WIDE_THUMB_H: f32 = 128.0;
pub const WIDE_THUMB_H_NARROW: f32 = 100.0;
pub const JACKET_W: f32 = 176.0;
pub const JACKET_H: f32 = 256.0; // 2:3
pub const HERO_W: f32 = 420.0;
pub const HERO_W_NARROW: f32 = 320.0;
pub const HERO_PLAY: f32 = 44.0; // en haut à gauche du grand format, à 8 du bord
pub const JACKET_H_NARROW: f32 = 208.0;
pub const JACKET_W_NARROW: f32 = 144.0;
pub const LIB_TITLE_SIZE: f32 = 24.0; // « Projets », en-tête sur une ligne (18.0 en étroit)
pub const LIB_HEADER_H: f32 = 48.0;
// Bande du projet (page projet) : image, faits, bouton principal.
pub const PROJECT_HERO_H: f32 = 182.0;
pub const PROJECT_HERO_H_NARROW: f32 = 119.0;
pub const PROJECT_THUMB: (f32, f32) = (480.0, 180.0);
pub const PROJECT_THUMB_NARROW: (f32, f32) = (312.0, 117.0);
/// Nom sur l'image : (max, min), pas de 2, 2 lignes au plus.
pub const PROJECT_TITLE_SIZE: (f32, f32) = (56.0, 24.0);
pub const PROJECT_TITLE_SIZE_NARROW: (f32, f32) = (36.0, 18.0);
pub const PROJECT_TITLE_VEIL_ALPHA: u8 = 184; // BG ; TEXT à 6,8:1 sur une image blanche
pub const PROJECT_TITLE_FADE_H: f32 = 32.0; // 20.0 en étroit
pub const PROJECT_BACK_SIZE: f32 = 28.0; // 24.0 en étroit

// Documents : aperçus en pages A4 portrait (1:1,414).
pub const DOC_PAGE: (f32, f32) = (144.0, 204.0);
pub const DOC_PAGE_NARROW: (f32, f32) = (100.0, 141.0);
pub const DOC_GAP: f32 = 12.0;
pub const DOC_RADIUS: u8 = 3;
pub const DOC_PAPER: u32 = 0xF4F4F1; // fond des aperçus Markdown et image
pub const STATE_ICON: f32 = 14.0;
pub const META_ICON: f32 = 12.0;
pub const CHIP_H: f32 = 28.0; // filtres
pub const SHELF_ARROW_STEP: f32 = 420.0;
/// Format conseillé des vignettes ; elles sont recadrées au centre (« cover »).
pub const THUMB_RATIO: f32 = 16.0 / 9.0;

// Historique d'un projet.
pub const VERSION_ROW_H: f32 = 32.0; // = ROW_H
pub const GRAPH_W: f32 = 64.0;
pub const GRAPH_LANE_X: [f32; 3] = [14.0, 32.0, 50.0];
pub const GRAPH_STROKE_W: f32 = 2.0;
pub const GRAPH_DOT_R: f32 = 4.5;
pub const GRAPH_SELECT_R: f32 = 8.0;
/// (trait, vide) par voie ; (0, 0) = plein. Les changements en cours : (3, 3).
pub const GRAPH_DASH: [(f32, f32); 3] = [(0.0, 0.0), (6.0, 3.0), (2.0, 3.0)];
pub const DETAIL_W: f32 = 260.0;
pub const COPY_TAG_H: f32 = 20.0;
pub const COMPACT_ROW_H: f32 = 28.0; // panneau « Dernières versions » de la page projet
pub const COMPACT_ROWS: usize = 5; // changements en cours compris

// Post-its.
pub const NOTE_MAX: usize = 5;
pub const NOTE_MAX_CHARS: usize = 70; // texte affiché, sans les adresses
pub const NOTE_MAX_WORDS: usize = 12;
pub const NOTE_W: f32 = 128.0;
pub const NOTE_H: f32 = 128.0;
pub const NOTE_W_NARROW: f32 = 100.0;
pub const NOTE_H_NARROW: f32 = 100.0;
pub const NOTE_GAP: f32 = 13.0;
pub const NOTE_GAP_NARROW: f32 = 8.0;
pub const NOTE_BAND_H: f32 = 141.0;
pub const NOTE_BAND_H_NARROW: f32 = 113.0;
pub const NOTE_TOP: f32 = 5.0; // haut de la note dans le bandeau ; le reste en bas pour l'ombre
/// Degrés, papier seul (le texte reste droit) ; FNV-1a de l'identifiant de la note, modulo 6.
pub const NOTE_ANGLES_DEG: [f32; 6] = [-1.0, -0.7, -0.5, 0.5, 0.7, 1.0];
pub const NOTE_FOLD: f32 = 13.0; // coin bas droit replié
pub const NOTE_FOLD_BLEND: f32 = 0.18; // blend(teinte, TEXT, …)
pub const NOTE_SHADOW: ([i8; 2], u8) = ([1, 7], 12); // (décalage, flou)
pub const NOTE_SHADOW_LIFTED: ([i8; 2], u8) = ([1, 10], 18);
pub const NOTE_SHADOW_ALPHA: u8 = 150;
pub const NOTE_ADD_W: f32 = 40.0; // « + » ou « 5/5 » (32.0 en étroit)
pub const NOTE_EMPTY_H: f32 = 34.0; // bandeau sans note
pub const NOTE_TEXT_SIZE: f32 = 14.0; // 11.0 en étroit
pub const NOTE_LINE_H: f32 = 19.0; // 15.0 en étroit
pub const NOTE_ROWS: usize = 5;
pub const NOTE_ROWS_NARROW: usize = 5;
pub const NOTE_LINK_SIZE: f32 = 18.0; // Inter Bold, souligné ; 14.0 en étroit
pub const NOTE_LINK_HIT_H: f32 = 24.0;
pub const NOTE_URL_MAX: usize = 500; // l'adresse ne compte pas dans NOTE_MAX_CHARS
pub const SWATCH: f32 = 28.0;

pub const BADGE_H: f32 = 22.0; // page d'un projet
pub const FOCUS_W: f32 = 2.0;
pub const FOCUS_GAP: f32 = 2.0;
/// Sous cette largeur logique, la page projet s'empile et les cartes rétrécissent.
pub const NARROW_W: f32 = 900.0;

// --- Rayons ---------------------------------------------------------------------------------

pub const RADIUS_ROW: u8 = 6; // REPRIS tabs/tasks.rs:207
pub const RADIUS_WIDGET: u8 = 8; // REPRIS theme.rs:396
pub const RADIUS_BUTTON_MAIN: u8 = 10; // REPRIS widgets.rs:562
pub const RADIUS_CARD: u8 = 12; // REPRIS widgets.rs:335
pub const RADIUS_OVERLAY: u8 = 16; // REPRIS search.rs:378
pub const RADIUS_PILL: u8 = 255; // REPRIS widgets.rs:500
pub const RADIUS_WINDOW_MAC: u8 = 10; // REPRIS titlebar.rs:43

// --- Contrastes (sortie de `python3 design/contraste.py`) -------------------------------------
//
//
// Texte : WorkTable Monochrome (seuil 4.5:1)
// couleur                               BG     SURFACE  SURFACE_HI      survol       appui
// TEXT #EDEDED                    16.49 ok    15.46 ok    14.08 ok    12.09 ok    10.63 ok
// TEXT_MUTED #8C8C8C               5.74 ok     5.38 ok     4.90 ok     4.21 NO     3.70 NO
// TEXT_FAINT #555555               2.59 NO     2.43 NO     2.21 NO     1.90 NO     1.67 NO
// LINK #4C9AFF                     6.78 ok     6.35 ok     5.79 ok     4.97 ok     4.37 NO
// TODAY #D06A4E                    5.38 ok     5.04 ok     4.59 ok     3.95 NO     3.47 NO
//
// Texte : Hub (seuil 4.5:1)
// couleur                               BG     SURFACE  SURFACE_HI      survol       appui
// TEXT #EDEDED                    16.49 ok    15.46 ok    14.08 ok    12.09 ok    10.63 ok
// TEXT_MUTED #B0B0B0               8.90 ok     8.34 ok     7.60 ok     6.53 ok     5.74 ok
// TEXT_FAINT #9C9C9C               7.03 ok     6.59 ok     6.00 ok     5.16 ok     4.53 ok
// LINK #4C9AFF                     6.78 ok     6.35 ok     5.79 ok     4.97 ok     4.37 NO
// ACCENT #C9B27C                   9.32 ok     8.74 ok     7.96 ok     6.84 ok     6.01 ok
// DANGER #F08278                   7.51 ok     7.04 ok     6.41 ok     5.51 ok     4.84 ok
//
// Éléments non textuels (seuil 3.0:1)
// couleur                               BG     SURFACE  SURFACE_HI      survol       appui
// BORDER WorkTable #2A2A2A         1.34 NO     1.26 NO     1.15 NO     1.01 NO     1.15 NO
// CONTROL_BORDER Hub #787878       4.37 ok     4.10 ok     3.73 ok     3.21 ok     2.82 NO
// FOCUS = TEXT #EDEDED            16.49 ok    15.46 ok    14.08 ok    12.09 ok    10.63 ok
// TEXT_DISABLED #666666            3.36 ok     3.15 ok     2.87 NO     2.47 NO     2.17 NO
//
// Voies du graphe (seuil 3.0:1)
// couleur                               BG     SURFACE  SURFACE_HI      survol       appui
// GRAPH 1 #B0B0B0                  8.90 ok     8.34 ok     7.60 ok     6.53 ok     5.74 ok
// GRAPH 2 #8FA9C4                  7.94 ok     7.45 ok     6.78 ok     5.83 ok     5.12 ok
// GRAPH 3 #9DB58C                  8.66 ok     8.12 ok     7.40 ok     6.35 ok     5.59 ok
//
// Post-its (seuil 4.5:1 ; liseré des pastilles 3:1 sur SURFACE)
// Sable      #4A4022  texte  8.76  auteur et date  6.92
// Sauge      #2F4631  texte  8.79  auteur et date  6.94
// Ardoise    #2C4258  texte  8.85  auteur et date  6.99
// Prune      #4A3152  texte  9.68  auteur et date  7.65
// Brique     #5A322B  texte  9.31  auteur et date  7.36
// Graphite   #3A3A3A  texte  9.72  auteur et date  7.67
//
// Cas particuliers
// BG sur TEXT (bouton principal, pastille)       16.49
// BG sur DANGER (bouton destructif)               7.51
// TEXT sur sélection                              8.32
// Blanc sur TODAY (WorkTable, « Quitter »)        3.59
// Blanc sur rouge de fermeture                    5.66
// Blanc sur toast d'erreur WorkTable #5A2222     10.64
