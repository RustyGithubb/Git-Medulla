//! Post-its de l'équipe, sous les documents : cinq au plus, un papier légèrement incliné, le texte droit.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui::text::{CCursor, LayoutJob, TextWrapping};
use eframe::egui::{self, Color32, FontId, Galley, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Vec2, pos2, vec2};
use hub_core::Result;
use hub_core::notes::{self, Entry, Note, Piece};

use super::{Library, ago};
use crate::jobs::{Job, Poll};
use crate::{icons, theme, widgets};

const ANGLES: [f32; 6] = [-1.0, -0.7, -0.5, 0.5, 0.7, 1.0];
/// Coin bas droit replié.
const FOLD: f32 = theme::GAP_INSET;
const DIALOG: f32 = 360.0;

/// Mesures d'une note, selon la largeur de la fenêtre.
struct Paper {
    side: f32,
    gap: f32,
    text: f32,
    link: f32,
    line: f32,
    top: f32,
    add: f32,
}

const WIDE: Paper = Paper { side: 128.0, gap: theme::GAP_INSET, text: theme::BODY, link: theme::SECTION, line: 19.0, top: theme::GAP, add: 40.0 };
const NARROW: Paper = Paper { side: 100.0, gap: theme::GAP, text: theme::DETAIL, link: theme::BODY, line: 15.0, top: theme::GAP_ICON, add: 32.0 };
const ROWS: usize = 5;

pub(super) struct Notes {
    project: PathBuf,
    reading: Option<Job<Result<Vec<Entry>>>>,
    list: Option<Result<Vec<Entry>>>,
    edit: Option<Edit>,
}

struct Edit {
    /// `None` : note neuve.
    old: Option<Entry>,
    text: String,
    color: u8,
    /// Dernier mot sélectionné, en caractères : le bouton « Lien » prend le focus.
    selection: Option<Range<usize>>,
    /// Adresse en cours de saisie, pour ce mot.
    link: Option<(Range<usize>, String)>,
    deleting: bool,
    saving: Option<Job<Result<()>>>,
    error: Option<hub_core::Error>,
    /// Première image : le texte prend le focus.
    opening: bool,
}

enum Do {
    Save,
    Delete,
    Close,
}

impl Edit {
    fn new(old: Option<Entry>, color: u8) -> Edit {
        let note = old.as_ref().and_then(|e| e.note.as_ref().ok());
        Edit {
            text: note.map(|n| n.text.clone()).unwrap_or_default(),
            color: note.map_or(color, |n| n.color),
            old,
            selection: None,
            link: None,
            deleting: false,
            saving: None,
            error: None,
            opening: true,
        }
    }

    fn changed(&self) -> bool {
        match self.old.as_ref().and_then(|e| e.note.as_ref().ok()) {
            Some(n) => n.text != self.text || n.color != self.color,
            None => !self.text.trim().is_empty(),
        }
    }
}

impl Library {
    /// Une fenêtre de question ou de saisie est ouverte.
    pub fn dialog_open(&self) -> bool {
        self.writing.is_some() || self.filing.is_some() || self.task_dialog_open() || self.notes.as_ref().is_some_and(|n| n.edit.is_some())
    }

    /// Notes du projet qui s'ouvre.
    pub(super) fn enter_notes(&mut self, ctx: &egui::Context, file: &Path) {
        if self.notes.as_ref().is_none_or(|n| n.project != file) {
            self.notes = Some(Notes { project: file.to_path_buf(), reading: None, list: None, edit: None });
        }
        self.refresh_notes(ctx, file);
    }

    /// Relit les notes, si ce projet est celui de la page.
    pub(super) fn refresh_notes(&mut self, ctx: &egui::Context, file: &Path) {
        if let Some(n) = self.notes.as_mut().filter(|n| n.project == file)
            && let Some(dir) = file.parent().map(Path::to_path_buf)
        {
            n.reading = Some(Job::start(ctx, move || notes::read(&dir)));
        }
    }

    pub(super) fn update_notes(&mut self, ctx: &egui::Context) {
        let Some(n) = &mut self.notes else { return };
        match n.reading.as_ref().map(Job::poll) {
            Some(Poll::Done(list)) => (n.list, n.reading) = (Some(list), None),
            Some(Poll::Lost) => n.reading = None,
            _ => {}
        }
        let Some(edit) = &mut n.edit else { return };
        let done = match edit.saving.as_ref().map(Job::poll) {
            Some(Poll::Done(done)) => done,
            Some(Poll::Lost) => Err(hub_core::Error::new(t!("L'enregistrement s'est arrêté. Réessaie.", "Saving stopped. Try again."), "fil interrompu")),
            _ => return,
        };
        edit.saving = None;
        match done {
            Ok(()) => {
                n.edit = None;
                let file = n.project.clone();
                self.enter_server(ctx, &file);
                self.refresh_notes(ctx, &file);
            }
            Err(e) => edit.error = Some(e),
        }
    }

    /// Rangée de notes, et la fenêtre de celle qu'on modifie.
    pub(super) fn show_notes(&mut self, ui: &mut egui::Ui, file: &Path) {
        let git = matches!(self.servers.get(file).and_then(|s| s.state.as_ref()), Some(Ok(Some(_))));
        // Fichiers en cours de remplacement : on ne les modifie pas en même temps.
        let busy = self.receiving.busy(file) || self.sending.busy(file) || self.configuring.busy(file) || self.branching.busy(file);
        let author = self.config.signature.name.trim().to_owned();
        let Some(n) = self.notes.as_mut().filter(|n| n.project == file) else { return };
        match &n.list {
            None => return,
            Some(Err(e)) => return widgets::error(ui, e),
            Some(Ok(list)) => {
                if let Some(edit) = band(ui, list, busy) {
                    n.edit = Some(edit);
                }
            }
        }
        let Some(edit) = &mut n.edit else { return };
        let Some(dir) = file.parent().map(Path::to_path_buf) else { return };
        let ctx = ui.ctx().clone();
        match dialog(&ctx, edit, git, busy, &dir) {
            Some(Do::Close) => n.edit = None,
            Some(Do::Save) => {
                let old = edit.old.clone();
                // La note reste à la personne qui l'a créée.
                let author = old.as_ref().and_then(|e| e.note.as_ref().ok()).map_or(author, |n| n.author.clone());
                let note = Note { text: edit.text.clone(), color: edit.color, author, date: 0 };
                edit.error = None;
                edit.saving = Some(Job::start(&ctx, move || notes::save(&dir, old.as_ref(), note)));
            }
            Some(Do::Delete) => {
                if let Some(old) = edit.old.clone() {
                    edit.error = None;
                    edit.saving = Some(Job::start(&ctx, move || notes::delete(&dir, &old, &hub_core::paths::backups_dir()?)));
                }
            }
            None => {}
        }
    }
}

fn paper(ui: &egui::Ui) -> &'static Paper {
    if ui.ctx().content_rect().width() < theme::NARROW_W { &NARROW } else { &WIDE }
}

/// Note à ouvrir, au clic.
fn band(ui: &mut egui::Ui, list: &[Entry], busy: bool) -> Option<Edit> {
    let m = paper(ui);
    let mut edit = None;
    // La première teinte que personne n'utilise.
    let used: Vec<u8> = list.iter().filter_map(|e| Some(e.note.as_ref().ok()?.color)).collect();
    let color = (0..notes::COLORS).find(|c| !used.contains(c)).unwrap_or_default();
    if list.is_empty() {
        let resp = ui.add_enabled(!busy, egui::Button::new(t!("+  Note d'équipe", "+  Team note")).min_size(vec2(0.0, theme::ROW)));
        return resp.clicked().then(|| Edit::new(None, color));
    }
    // Place en haut pour l'inclinaison, en bas pour l'ombre.
    let height = m.side + theme::GAP_ICON + theme::GAP;
    egui::ScrollArea::horizontal().id_salt("notes").auto_shrink([false, true]).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = m.gap;
            ui.set_min_height(height);
            for e in list {
                let (space, resp) = ui.allocate_exact_size(vec2(m.side, height), Sense::click());
                let rect = Rect::from_min_size(space.min + vec2(0.0, theme::GAP_ICON), Vec2::splat(m.side));
                if draw(ui, e, rect, resp, m) && !busy {
                    edit = Some(Edit::new(Some(e.clone()), color));
                }
            }
            let (space, resp) = ui.allocate_exact_size(vec2(m.add, height), Sense::click());
            let rect = Rect::from_min_size(space.min + vec2(0.0, theme::GAP_ICON), vec2(m.add, m.side));
            if add(ui, rect, &resp, list.len(), busy) {
                edit = Some(Edit::new(None, color));
            }
        });
    });
    edit
}

fn add(ui: &egui::Ui, rect: Rect, resp: &egui::Response, n: usize, busy: bool) -> bool {
    let enabled = n < notes::MAX && !busy;
    let label = if n >= notes::MAX { t!("5 notes au plus", "5 notes at most") } else { t!("Ajouter une note", "Add a note") };
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    let p = ui.painter();
    let border = if enabled { theme::CONTROL_BORDER() } else { theme::BORDER() };
    let fill = if enabled && resp.hovered() { theme::SURFACE_HI() } else { Color32::TRANSPARENT };
    p.rect(rect, theme::RADIUS, fill, Stroke::new(1.0, border), StrokeKind::Inside);
    if n >= notes::MAX {
        p.text(rect.center(), egui::Align2::CENTER_CENTER, format!("{n}/{}", notes::MAX), FontId::proportional(theme::DETAIL), theme::TEXT_MUTED());
    } else {
        icons::paint(p, Rect::from_center_size(rect.center(), Vec2::splat(theme::ICON_BIG)), &icons::PLUS, if enabled { theme::TEXT() } else { theme::TEXT_DISABLED() });
    }
    theme::focus_ring(p, resp, rect, theme::RADIUS);
    resp.clone().on_hover_text(label);
    enabled && resp.clicked()
}

/// Inclinaison d'une note, toujours la même : elle vient de son nom.
fn angle(id: &str) -> f32 {
    let hash = id.bytes().fold(0x811c_9dc5_u32, |h, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193));
    ANGLES[hash as usize % ANGLES.len()].to_radians()
}

/// Texte mis en forme, et la place de chaque lien en caractères.
fn layout(p: &egui::Painter, text: &str, m: &Paper) -> (Arc<Galley>, Vec<(Range<usize>, String)>) {
    let mut job = LayoutJob::default();
    let mut links = Vec::new();
    let mut at = 0;
    for piece in notes::pieces(text) {
        let (word, font, underline) = match &piece {
            Piece::Text(t) => (t, FontId::proportional(m.text), Stroke::NONE),
            Piece::Link { word, .. } => (word, theme::title_font(m.link), Stroke::new(1.0, theme::TEXT())),
        };
        let end = at + word.chars().count();
        job.append(word, 0.0, egui::TextFormat { font_id: font, color: theme::TEXT(), underline, line_height: Some(m.line), ..Default::default() });
        if let Piece::Link { address, .. } = piece {
            links.push((at..end, address));
        }
        at = end;
    }
    job.wrap = TextWrapping { max_width: m.side - 2.0 * theme::GAP, max_rows: ROWS, break_anywhere: false, overflow_character: Some('…') };
    (p.layout_job(job), links)
}

/// Vrai si le texte tient entier dans la plus petite note.
fn fits(p: &egui::Painter, text: &str) -> bool {
    [&WIDE, &NARROW].iter().all(|m| !layout(p, text, m).0.elided)
}

/// Vrai si la note est à ouvrir.
fn draw(ui: &egui::Ui, e: &Entry, rect: Rect, resp: egui::Response, m: &Paper) -> bool {
    let p = ui.painter();
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let note = match &e.note {
        Ok(note) => note,
        Err(error) => {
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t!("Note illisible", "Unreadable note")));
            let path = [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom(), rect.left_top()];
            p.extend(Shape::dashed_line(&path, Stroke::new(1.0, theme::DANGER()), 4.0, 3.0));
            icons::paint(p, Rect::from_center_size(rect.center() - vec2(0.0, theme::GAP), Vec2::splat(theme::ICON_BIG)), &icons::WARNING, theme::DANGER());
            p.text(
                rect.center() + vec2(0.0, theme::GAP_INSET),
                egui::Align2::CENTER_CENTER,
                t!("Note illisible", "Unreadable note"),
                FontId::proportional(theme::DETAIL),
                theme::TEXT_MUTED(),
            );
            theme::focus_ring(p, &resp, rect, 0);
            return resp.on_hover_text(&error.message).clicked();
        }
    };
    let color = theme::POSTITS[usize::from(note.color) % theme::POSTITS.len()];
    let turn = egui::emath::Rot2::from_angle(angle(&e.id));
    let at = |x: f32, y: f32| rect.center() + turn * (pos2(rect.left() + x, rect.top() + y) - rect.center());
    let (drop, blur) = if resp.hovered() { (10, 18) } else { (7, 12) };
    let shadow = egui::Shadow { offset: [1, drop], blur, spread: 0, color: Color32::from_black_alpha(150) };
    p.add(shadow.as_shape(rect, 0).with_angle(angle(&e.id)));
    let s = m.side;
    p.add(Shape::convex_polygon(vec![at(0.0, 0.0), at(s, 0.0), at(s, s - FOLD), at(s - FOLD, s), at(0.0, s)], color, Stroke::NONE));
    p.add(Shape::convex_polygon(vec![at(s, s - FOLD), at(s - FOLD, s), at(s - FOLD, s - FOLD)], theme::blend(color, theme::TEXT(), 0.18), Stroke::NONE));

    let (galley, links) = layout(p, &note.text, m);
    let origin = rect.min + vec2(theme::GAP, m.top);
    let when = ago(super::project::since(std::time::UNIX_EPOCH + std::time::Duration::from_secs(note.date)));
    let foot = if note.author.is_empty() { when.clone() } else { format!("{} · {when}", note.author) };
    let arrow = if e.unsent { theme::ICON + theme::GAP_TIGHT } else { 0.0 };
    let mut job = LayoutJob::simple_singleline(foot, FontId::proportional(theme::DETAIL), theme::POSTIT_META);
    job.wrap = TextWrapping::truncate_at_width(s - theme::GAP - 16.0 - arrow);
    let foot = p.layout_job(job);
    let y = rect.bottom() - theme::GAP_ICON - foot.size().y;
    if e.unsent {
        icons::paint(
            p,
            Rect::from_center_size(pos2(rect.left() + theme::GAP + theme::ICON / 2.0, y + foot.size().y / 2.0), Vec2::splat(theme::ICON)),
            &icons::UP,
            theme::POSTIT_META,
        );
    }
    p.galley(pos2(rect.left() + theme::GAP + arrow, y), foot, theme::POSTIT_META);
    let shown = notes::shown(&note.text);
    let state = if e.unsent { t!(", pas encore envoyée", ", not sent yet") } else { "" };
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Button,
            true,
            t!(format!("Note de {}, {when}{state} : {shown}", note.author), format!("Note by {}, {when}{state}: {shown}", note.author)),
        )
    });
    theme::focus_ring(p, &resp, rect, 0);

    // Après la note, pour passer devant elle.
    for (i, (range, address)) in links.iter().enumerate() {
        for (j, area) in areas(&galley, range, origin).into_iter().enumerate() {
            let hit = Rect::from_center_size(area.center(), vec2(area.width(), area.height().max(24.0)));
            let link = ui.interact(hit, resp.id.with(("lien", i, j)), Sense::click());
            link.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, format!("{} : {address}", notes::domain(address))));
            if link.hovered() || link.has_focus() {
                p.rect_filled(area, 3, theme::blend(color, theme::TEXT(), 0.14));
                link.show_tooltip_ui(|ui| {
                    ui.set_max_width(260.0);
                    ui.label(RichText::new(notes::domain(address)).font(theme::title_font(theme::BODY)));
                    ui.label(RichText::new(address).size(theme::DETAIL).color(theme::TEXT_MUTED()));
                });
            }
            theme::focus_ring(p, &link, area, 3);
            // Vérifiée une dernière fois : le fichier vient d'une autre personne.
            if link.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && notes::is_safe(address) {
                ui.ctx().open_url(egui::OpenUrl::new_tab(address));
            }
        }
    }
    p.galley(origin, galley, theme::TEXT());
    resp.clicked()
}

/// Rectangles d'un morceau de texte, un par ligne ; rien pour ce qui a été coupé.
fn areas(galley: &Galley, range: &Range<usize>, origin: Pos2) -> Vec<Rect> {
    let mut list: Vec<Rect> = Vec::new();
    for i in range.clone() {
        let (a, b) = (galley.pos_from_cursor(CCursor::new(i)), galley.pos_from_cursor(CCursor::new(i + 1)));
        // Fin de ligne, ou texte coupé.
        if b.left() <= a.left() || (b.top() - a.top()).abs() > 1.0 {
            continue;
        }
        let r = Rect::from_min_max(a.left_top(), pos2(b.left(), a.bottom())).translate(origin.to_vec2());
        match list.last_mut().filter(|l| (l.top() - r.top()).abs() < 1.0) {
            Some(l) => *l = l.union(r),
            None => list.push(r),
        }
    }
    list
}

fn slice(text: &str, r: &Range<usize>) -> String {
    text.chars().skip(r.start).take(r.len()).collect()
}

/// Un seul mot, hors d'un lien déjà posé.
fn word(text: &str, r: &Range<usize>) -> bool {
    let w = slice(text, r);
    let before: String = text.chars().take(r.start).collect();
    // Dans `[mot](adresse)`, la partie d'avant a un crochet ou une parenthèse de lien encore ouverts.
    let open = before.rfind('[').is_some_and(|i| !before[i..].contains(']')) || before.rfind("](").is_some_and(|i| !before[i..].contains(')'));
    !w.is_empty() && !open && !w.contains(|c: char| c.is_whitespace() || "[]()".contains(c))
}

fn with_link(text: &str, r: &Range<usize>, address: &str) -> String {
    let before: String = text.chars().take(r.start).collect();
    let after: String = text.chars().skip(r.end).collect();
    format!("{before}[{}]({address}){after}", slice(text, r))
}

fn dialog(ctx: &egui::Context, edit: &mut Edit, git: bool, busy: bool, dir: &Path) -> Option<Do> {
    let mut action = None;
    let modal = egui::Modal::new(egui::Id::unique("note"))
        .frame(egui::Frame::new().fill(theme::SURFACE()).stroke(Stroke::new(1.0, theme::BORDER())).corner_radius(theme::RADIUS_BLOCK).inner_margin(theme::GAP_BLOCK))
        .show(ctx, |ui| {
            ui.set_width(DIALOG - 2.0 * theme::GAP_BLOCK);
            ui.spacing_mut().item_spacing.y = theme::GAP_INSET;
            match edit.old.as_ref().and_then(|e| e.note.as_ref().err().map(|x| (e.id.clone(), x.clone()))) {
                Some((id, error)) => action = unreadable(ui, &error, &dir.join(".hub/notes").join(format!("{id}.toml"))),
                None if edit.deleting => action = confirm(ui, edit, git, busy),
                None => action = editor(ui, edit, git, busy),
            }
        });
    // Un clic à côté ne perd pas un texte en cours ; Échap, si.
    let aside = modal.backdrop_response.clicked();
    if action.is_none() && edit.saving.is_none() && modal.should_close() && (!aside || !edit.changed()) {
        // Échap ferme d'abord la saisie d'un lien, ou la question.
        if !aside && (edit.link.take().is_some() || std::mem::take(&mut edit.deleting)) {
            return None;
        }
        return Some(Do::Close);
    }
    action
}

fn title(ui: &mut egui::Ui, text: &str) -> egui::Id {
    ui.label(RichText::new(text).font(theme::title_font(theme::SECTION))).id
}

fn unreadable(ui: &mut egui::Ui, e: &hub_core::Error, path: &Path) -> Option<Do> {
    title(ui, t!("Note illisible", "Unreadable note"));
    ui.label(
        RichText::new(t!("Le fichier de cette note est abîmé. Git Medulla ne le modifie pas.", "This note's file is damaged. Git Medulla does not change it."))
            .color(theme::TEXT_MUTED()),
    );
    ui.label(RichText::new(path.display().to_string()).small().monospace());
    widgets::error_detail(ui, e);
    ui.button(t!("Fermer", "Close")).clicked().then_some(Do::Close)
}

fn confirm(ui: &mut egui::Ui, edit: &mut Edit, git: bool, busy: bool) -> Option<Do> {
    let mut action = None;
    title(ui, t!("Supprimer cette note ?", "Delete this note?"));
    let shown = edit.old.as_ref().and_then(|e| e.note.as_ref().ok()).map(|n| notes::shown(&n.text)).unwrap_or_default();
    let text = if git {
        t!(
            format!("« {shown} » disparaîtra pour l'équipe après Envoyer. Une copie reste dans les copies de secours."),
            format!("\"{shown}\" will disappear for the team after Send. A copy stays in the backups.")
        )
    } else {
        t!(
            format!("« {shown} » sera retirée de ce projet, sur cette machine. Une copie reste dans les copies de secours."),
            format!("\"{shown}\" will be removed from this project, on this computer. A copy stays in the backups.")
        )
    };
    ui.label(RichText::new(text).color(theme::TEXT_MUTED()));
    failure(ui, edit);
    ui.horizontal(|ui| {
        if widgets::danger(ui, &icons::TRASH, t!("Supprimer", "Delete"), edit.saving.is_none() && !busy).clicked() {
            action = Some(Do::Delete);
        }
        ui.add_space(theme::GAP_INSET);
        let cancel = ui.button(t!("Annuler", "Cancel"));
        if std::mem::take(&mut edit.opening) {
            cancel.request_focus();
        }
        if cancel.clicked() {
            edit.deleting = false;
        }
    });
    action
}

fn failure(ui: &mut egui::Ui, edit: &Edit) {
    if let Some(e) = &edit.error {
        widgets::banner(ui, &icons::WARNING, theme::DANGER(), t!("La note n'a pas pu être enregistrée", "The note could not be saved"), &e.message, |ui| {
            widgets::error_detail(ui, e)
        });
    }
}

fn editor(ui: &mut egui::Ui, edit: &mut Edit, git: bool, busy: bool) -> Option<Do> {
    let mut action = None;
    let name = ui.horizontal(|ui| {
        let name = title(ui, if edit.old.is_some() { t!("Modifier la note", "Edit the note") } else { t!("Nouvelle note", "New note") });
        if edit.old.is_some() {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icons::small_button(ui, &icons::TRASH, t!("Supprimer la note", "Delete the note"), true).clicked() {
                    (edit.deleting, edit.opening) = (true, true);
                }
            });
        }
        name
    });
    // Avant le champ, qui prendrait ces touches.
    let ctrl = |ui: &egui::Ui, key| ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, key));
    let (save, link) = (ctrl(ui, egui::Key::Enter), ctrl(ui, egui::Key::K));
    let out = egui::TextEdit::multiline(&mut edit.text)
        .desired_rows(4)
        .desired_width(f32::INFINITY)
        .background_color(theme::POSTITS[usize::from(edit.color) % theme::POSTITS.len()])
        .margin(theme::GAP_INSET)
        .hint_text(t!("Une douzaine de mots", "A dozen words"))
        .show(ui);
    let field = out.response.response.labelled_by(name.inner);
    theme::focus_ring(ui.painter(), &field, field.rect, theme::RADIUS);
    if std::mem::take(&mut edit.opening) {
        field.request_focus();
    }
    if field.changed() {
        edit.link = None;
    }
    if field.has_focus() || field.changed() {
        edit.selection = out.cursor_range.map(|c| c.as_sorted_char_range()).map(|r| r.start.0..r.end.0).filter(|r| !r.is_empty());
    }

    let shown = notes::shown(&edit.text);
    let (words, chars) = (shown.split_whitespace().count(), shown.chars().count());
    let refused = notes::refuse(&edit.text).map(|why| match why {
        _ if shown.trim().is_empty() => t!("Écris au moins un mot", "Write at least one word"),
        _ => t!("Trop long : 12 mots et 70 caractères au plus", "Too long: 12 words and 70 characters at most"),
    });
    let refused = refused.or_else(|| (!fits(ui.painter(), &edit.text)).then_some(t!("Trop long pour la note", "Too long for the note")));
    ui.horizontal(|ui| {
        let ready = edit.selection.as_ref().is_some_and(|r| word(&edit.text, r));
        let resp = ui.add_enabled(ready, egui::Button::new(t!("Lien", "Link"))).on_hover_text("Ctrl+K");
        let resp = resp.on_disabled_hover_text(t!("Sélectionne un seul mot pour y cacher un lien", "Select a single word to hide a link in it"));
        if ready && (resp.clicked() || link) {
            edit.link = edit.selection.clone().map(|r| (r, String::new()));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let mut count = t!(format!("{words}/{} mots", notes::MAX_WORDS), format!("{words}/{} words", notes::MAX_WORDS));
            if chars >= 55 {
                count += &t!(format!(" · {chars}/{} car.", notes::MAX_CHARS), format!(" · {chars}/{} char.", notes::MAX_CHARS));
            }
            let long = refused.is_some() && !shown.trim().is_empty();
            ui.label(RichText::new(count).size(theme::DETAIL).color(if long { theme::DANGER() } else { theme::TEXT_MUTED() }));
            if long {
                icons::show(ui, &icons::WARNING, theme::ICON, theme::DANGER());
            }
        });
    });
    if let Some((range, address)) = &mut edit.link {
        let w = slice(&edit.text, range);
        let label = ui.label(t!(format!("Adresse cachée derrière « {w} »"), format!("Address hidden behind \"{w}\"")));
        let resp = ui.add(egui::TextEdit::singleline(address).hint_text("https://…").desired_width(f32::INFINITY).margin(theme::GAP)).labelled_by(label.id);
        let entered = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if address.is_empty() && !resp.has_focus() && !entered {
            resp.request_focus();
        }
        let safe = notes::is_safe(address.trim());
        if !safe && !address.trim().is_empty() {
            ui.label(
                RichText::new(t!("Seules les adresses http et https sont acceptées.", "Only http and https addresses are accepted.")).size(theme::DETAIL).color(theme::DANGER()),
            );
        }
        let clicked = ui.add_enabled(safe, egui::Button::new(t!("Ajouter le lien", "Add the link"))).clicked();
        if safe && (entered || clicked) {
            edit.text = with_link(&edit.text, range, address.trim());
            (edit.link, edit.selection) = (None, None);
            field.request_focus();
        }
    }
    let mut remove = None;
    for piece in notes::pieces(&edit.text) {
        let Piece::Link { word, address } = piece else { continue };
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icons::small_button(ui, &icons::CLOSE, &t!(format!("Retirer le lien de « {word} »"), format!("Remove the link from \"{word}\"")), true).clicked() {
                    remove = Some((format!("[{word}]({address})"), word.clone()));
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(RichText::new(format!("{word} · {address}")).size(theme::DETAIL).color(theme::TEXT_MUTED())).truncate()).on_hover_text(&address);
                });
            });
        });
    }
    if let Some((from, to)) = remove {
        edit.text = edit.text.replacen(&from, &to, 1);
        edit.link = None;
    }
    swatches(ui, &mut edit.color);
    let text = if git {
        t!("Visible par l'équipe après Envoyer.", "Visible to the team after Send.")
    } else {
        t!("Reste sur cette machine : le projet n'est pas sous Git.", "Stays on this computer: the project is not under Git.")
    };
    ui.label(RichText::new(text).size(theme::DETAIL).color(theme::TEXT_MUTED()));
    failure(ui, edit);
    ui.horizontal(|ui| {
        let why = refused.or(busy.then_some(t!("Attends la fin de l'opération en cours", "Wait for the current operation to end")));
        let ready = why.is_none() && edit.saving.is_none() && edit.changed();
        let resp = widgets::primary(ui, t!("Enregistrer", "Save"), ready).on_hover_text("Ctrl+Entrée");
        let resp = if let Some(why) = why { resp.on_disabled_hover_text(why) } else { resp };
        if ready && (resp.clicked() || save) {
            action = Some(Do::Save);
        }
        if ui.add_enabled(edit.saving.is_none(), egui::Button::new(t!("Annuler", "Cancel"))).clicked() {
            action = Some(Do::Close);
        }
    });
    action
}

fn swatches(ui: &mut egui::Ui, color: &mut u8) {
    let names = [t!("Sable", "Sand"), t!("Sauge", "Sage"), t!("Ardoise", "Slate"), t!("Prune", "Plum"), t!("Brique", "Brick"), t!("Graphite", "Graphite")];
    // Flèches : la pastille voisine est choisie et prend le focus.
    let (mut moved, mut ids) = (None, Vec::new());
    ui.horizontal(|ui| {
        for (i, name) in (0..notes::COLORS).zip(names) {
            let (rect, resp) = ui.allocate_exact_size(Vec2::splat(theme::ROW), Sense::click());
            let on = *color == i;
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, name));
            let p = ui.painter();
            let ring = if on { Stroke::new(2.0, theme::TEXT()) } else { Stroke::new(1.0, theme::CONTROL_BORDER()) };
            p.circle(rect.center(), theme::ICON, theme::POSTITS[usize::from(i)], ring);
            if on {
                icons::paint(p, Rect::from_center_size(rect.center(), Vec2::splat(theme::ICON)), &icons::CHECK, theme::TEXT());
            }
            theme::focus_ring(p, &resp, rect, theme::RADIUS);
            if resp.has_focus() {
                ui.memory_mut(|m| m.set_focus_lock_filter(resp.id, egui::EventFilter { horizontal_arrows: true, ..Default::default() }));
                let pressed = |k| ui.input(|i| i.key_pressed(k));
                if pressed(egui::Key::ArrowRight) || pressed(egui::Key::ArrowLeft) {
                    let step = if pressed(egui::Key::ArrowRight) { 1 } else { notes::COLORS - 1 };
                    moved = Some((*color + step) % notes::COLORS);
                }
            }
            ids.push(resp.id);
            if resp.on_hover_text(name).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                *color = i;
            }
        }
    });
    if let Some(i) = moved {
        *color = i;
        ui.memory_mut(|m| m.request_focus(ids[usize::from(i)]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lien_pose_sur_un_seul_mot() {
        let text = "Lis la doc là";
        assert!(word(text, &(7..10)) && !word(text, &(4..10)) && !word(text, &(3..3)));
        let linked = with_link(text, &(7..10), "https://example.com");
        assert_eq!(linked, "Lis la [doc](https://example.com) là");
        // Ni dans le mot, ni dans l'adresse d'un lien ; après, oui.
        assert!(!word(&linked, &(8..10)) && !word(&linked, &(21..24)) && word(&linked, &(34..36)));
    }

    #[test]
    fn note_dessinee_droite_avec_son_lien() {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let mut out = ctx.run_ui(Default::default(), |ui| {
            let (galley, links) = layout(ui.painter(), "Voir [la-doc](https://example.com) avant le test", &WIDE);
            assert_eq!(links, [(5..11, "https://example.com".to_owned())]);
            assert!(!galley.elided && !areas(&galley, &links[0].0, Pos2::ZERO).is_empty());
            assert!(fits(ui.painter(), "Penser au son du port") && !fits(ui.painter(), &"interminable ".repeat(9)));
        });
        out.textures_delta.clear();
        assert!(angle("a").abs() <= 1.0_f32.to_radians() && angle("a") == angle("a"));
    }
}
