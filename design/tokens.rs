//! UE Hub (nom provisoire) : jetons de la direction artistique.
//!
//! Même format que WorkTable (`src/theme.rs` : `Palette` en `u32` hexadécimal, lue par `BG()`,
//! `TEXT()`…). Les sources sont relatives à `WorkTable/src/`. `REPRIS` : valeur identique ;
//! `NOUVEAU` : propre au Hub. Contrastes calculés par `design/contraste.py` (WCAG 2.x).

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

/// Thème par défaut du Hub.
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
/// NOUVEAU : liseré des champs et contrôles (au moins 3:1, ce que BORDER n'atteint pas).
pub const CONTROL_BORDER: u32 = 0x787878;
/// NOUVEAU : texte d'un contrôle désactivé (accompagné d'une bulle qui dit pourquoi).
pub const TEXT_DISABLED: u32 = 0x666666;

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
pub const CONTENT_LEFT_INSET: f32 = 104.0; // REPRIS theme.rs:209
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

// NOUVEAU, propres au Hub.
pub const PROJECT_CARD_MIN_W: f32 = 240.0;
pub const PROJECT_CARD_GAP: f32 = 12.0;
pub const THUMB_RATIO: f32 = 16.0 / 9.0;
pub const BADGE_H: f32 = 22.0;
pub const FOCUS_W: f32 = 2.0;
pub const FOCUS_GAP: f32 = 2.0;
/// Sous cette largeur logique, la colonne de gauche devient une rangée de filtres.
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
// Cas particuliers
// BG sur TEXT (bouton principal, pastille)       16.49
// BG sur DANGER (bouton destructif)               7.51
// TEXT sur sélection                              8.32
// Blanc sur TODAY (WorkTable, « Quitter »)        3.59
// Blanc sur rouge de fermeture                    5.66
// Blanc sur toast d'erreur WorkTable #5A2222     10.64
