//! Éditeur d'un document : le texte à gauche, son rendu à droite. L'enregistrement est continu.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui::text::{CCursor, CCursorRange};
use eframe::egui::text_edit::TextEditState;
use eframe::egui::{self, Align, Key, Modifiers, Rect, RichText, Stroke, StrokeKind, pos2, vec2};
use hub_core::documents::{self, Saved, Source};
use hub_core::{Error, Result, paths, vcs};

use super::format::{self, Style};
use super::markdown::View;
use super::message;
use crate::app::Page;
use crate::jobs::{Job, Poll};
use crate::library::Library;
use crate::markdown::{self, Block, Link};
use crate::{icons, theme, widgets};

/// Pause dans la frappe avant d'enregistrer, et avant de refaire le rendu.
const SAVE: Duration = Duration::from_millis(800);
const DRAW: Duration = Duration::from_millis(150);
/// Entre deux lectures du fichier, qu'un autre programme a pu changer.
const LOOK: Duration = Duration::from_secs(2);

pub(in crate::library) struct Editing {
    project: PathBuf,
    file: PathBuf,
    /// Nom du document avant que ses deux versions soient séparées : la page suit.
    before: Option<PathBuf>,
    /// Le texte vient de changer de fichier alors que la page était quittée : à montrer.
    show: bool,
    /// Avec vrai si le document a changé sur le serveur.
    opening: Option<Job<Result<(Source, bool)>>>,
    source: Option<Source>,
    /// Changé sur le serveur : que faire ?
    asking: bool,
    text: String,
    /// Compte les changements du texte ; le dernier enregistré, le dernier rendu.
    version: u64,
    saved: u64,
    drawn: u64,
    edited: Instant,
    looked: Instant,
    saving: Option<(u64, Job<Result<Saved>>)>,
    drawing: Option<(u64, Job<Option<Vec<Block>>>)>,
    looking: Option<(u64, Job<Option<Source>>)>,
    images: Option<Job<Result<String>>>,
    /// Images déposées, pas encore copiées.
    dropped: Vec<PathBuf>,
    view: View,
    /// Trop long pour être rendu.
    long: bool,
    error: Option<Error>,
    /// L'erreur vient de l'enregistrement : il attend un nouvel essai.
    pub(in crate::library) failed: bool,
    /// Fenêtre étroite : le rendu à la place du texte.
    preview: bool,
    focus: bool,
    scroll: f32,
    /// Page quittée : disparaît une fois tout enregistré.
    closed: bool,
    pub(in crate::library) quitting: bool,
    /// La fermeture du Hub a échoué faute d'enregistrer.
    pub(in crate::library) refused: bool,
}

enum Do {
    Leave { keyboard: bool },
    Finish,
    Receive,
    Go(PathBuf),
    Lose,
}

impl Editing {
    fn new(ctx: &egui::Context, project: &Path, file: &Path) -> Editing {
        let (p, f) = (project.to_path_buf(), file.to_path_buf());
        let opening = Job::start(ctx, move || {
            let source = documents::load(&p, &f)?;
            // Sans réponse de Git, rien ne dit que le document a changé.
            let changed = p.parent().is_some_and(|dir| vcs::changed_on_server(dir, &f).unwrap_or(false));
            Ok((source, changed))
        });
        Editing {
            project: project.to_path_buf(),
            file: file.to_path_buf(),
            before: None,
            show: false,
            opening: Some(opening),
            source: None,
            asking: false,
            text: String::new(),
            version: 1,
            saved: 1,
            drawn: 0,
            edited: Instant::now(),
            looked: Instant::now(),
            saving: None,
            drawing: None,
            looking: None,
            images: None,
            dropped: Vec::new(),
            view: View::new(Vec::new(), project.parent().unwrap_or(project).to_path_buf()),
            long: false,
            error: None,
            failed: false,
            preview: false,
            focus: true,
            scroll: 0.0,
            closed: false,
            quitting: false,
            refused: false,
        }
    }

    fn id(&self) -> egui::Id {
        egui::Id::unique(("texte du document", &self.file))
    }

    fn dirty(&self) -> bool {
        self.version != self.saved || self.saving.is_some() || self.images.is_some() || !self.dropped.is_empty()
    }

    /// Le texte vient de changer.
    fn touch(&mut self) {
        self.version += 1;
        self.edited = Instant::now();
        self.failed = false;
        self.error = None;
    }

    /// Change le texte sans passer par le champ, avec retour possible par Annuler.
    fn change(&mut self, ctx: &egui::Context, by: impl FnOnce(&str, Range<usize>) -> (String, Range<usize>)) {
        let mut state = TextEditState::load(ctx, self.id()).unwrap_or_default();
        let end = CCursorRange::one(CCursor::new(self.text.chars().count()));
        let range = state.cursor.char_range().unwrap_or(end);
        let chosen = range.as_sorted_char_range();
        let (text, chosen) = by(&self.text, chosen.start.0..chosen.end.0);
        let mut undoer = state.undoer();
        undoer.add_undo(&(range, std::mem::replace(&mut self.text, text)));
        state.set_undoer(undoer);
        state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(chosen.start), CCursor::new(chosen.end))));
        state.store(ctx, self.id());
        self.focus = true;
        self.touch();
    }

    fn undo(&mut self, ctx: &egui::Context, back: bool) {
        self.focus = true;
        let Some(mut state) = TextEditState::load(ctx, self.id()) else { return };
        let mut undoer = state.undoer();
        let now = (state.cursor.char_range().unwrap_or_default(), self.text.clone());
        let Some((range, text)) = (if back { undoer.undo(&now) } else { undoer.redo(&now) }).cloned() else { return };
        self.text = text;
        state.cursor.set_char_range(Some(range));
        state.set_undoer(undoer);
        state.store(ctx, self.id());
        self.touch();
    }

    /// Relève et lance les travaux. `held` : Git remplace les fichiers du projet, rien n'est écrit en même temps.
    fn update(&mut self, ctx: &egui::Context, held: bool) {
        let stopped = || Error::new(t!("L'enregistrement s'est arrêté. Réessaie.", "Saving stopped. Try again."), "fil interrompu");
        match self.opening.as_ref().map(Job::poll) {
            Some(Poll::Waiting) => return,
            Some(Poll::Done(Ok((source, changed)))) => {
                (self.text, self.asking) = (source.text.clone(), changed);
                self.source = Some(source);
                self.opening = None;
            }
            Some(Poll::Done(Err(e))) => (self.error, self.opening) = (Some(e), None),
            Some(Poll::Lost) => (self.error, self.opening) = (Some(stopped()), None),
            None => {}
        }
        let Some(source) = self.source.clone() else { return };
        if let Some((version, job)) = &self.saving {
            let done = match job.poll() {
                Poll::Waiting => None,
                Poll::Done(done) => Some(done),
                Poll::Lost => Some(Err(stopped())),
            };
            if let Some(done) = done {
                match done {
                    Ok(Saved::Done(source)) => (self.saved, self.source) = (*version, Some(source)),
                    Ok(Saved::Both(file, source)) => {
                        // Le champ est celui du même texte : ses annulations le suivent.
                        let state = TextEditState::load(ctx, self.id());
                        (self.saved, self.source) = (*version, Some(source));
                        self.before = Some(std::mem::replace(&mut self.file, file));
                        // L'utilisateur doit voir où est son texte.
                        self.show = self.closed || self.quitting;
                        (self.closed, self.quitting) = (false, false);
                        if let Some(state) = state {
                            state.store(ctx, self.id());
                        }
                        self.focus = true;
                    }
                    Err(e) => (self.error, self.failed) = (Some(e), true),
                }
                self.saving = None;
                self.looked = Instant::now();
            }
        } else if self.version != self.saved && !held && !self.failed {
            let wait = SAVE.saturating_sub(self.edited.elapsed());
            if wait.is_zero() || self.closed || self.quitting {
                let (project, file, text) = (self.project.clone(), self.file.clone(), self.text.clone());
                self.looking = None;
                // Les essais n'écrivent pas dans les vraies copies de secours.
                let backups = if cfg!(test) { Ok(project.with_file_name("secours")) } else { paths::backups_dir() };
                self.saving = Some((self.version, Job::start(ctx, move || documents::save(&project, &file, &source, &text, &backups?))));
            } else {
                ctx.request_repaint_after(wait);
            }
        } else if self.version == self.saved && !self.closed && !held {
            self.look(ctx, &source);
        }
        self.draw(ctx);
        if !held {
            self.copy_images(ctx);
        }
        match self.images.as_ref().map(Job::poll) {
            Some(Poll::Done(Ok(links))) => {
                self.images = None;
                self.change(ctx, |text, chosen| format::insert(text, chosen, &links));
            }
            Some(Poll::Done(Err(e))) => (self.images, self.error) = (None, Some(e)),
            Some(Poll::Lost) => (self.images, self.error) = (None, Some(stopped())),
            _ => {}
        }
    }

    /// Rien en attente ici : reprend ce qu'un autre programme a écrit.
    fn look(&mut self, ctx: &egui::Context, source: &Source) {
        match self.looking.as_ref().map(|l| (l.0, l.1.poll())) {
            None => {
                let wait = LOOK.saturating_sub(self.looked.elapsed());
                if wait.is_zero() {
                    let (project, file) = (self.project.clone(), self.file.clone());
                    self.looking = Some((self.version, Job::start(ctx, move || documents::load(&project, &file).ok())));
                } else {
                    ctx.request_repaint_after(wait);
                }
            }
            Some((_, Poll::Waiting)) => {}
            Some((version, done)) => {
                (self.looking, self.looked) = (None, Instant::now());
                if let Poll::Done(Some(new)) = done
                    && version == self.version
                    && !new.same_file(source)
                {
                    self.text = new.text.clone();
                    self.source = Some(new);
                    self.version += 1;
                    self.saved = self.version;
                }
                ctx.request_repaint_after(LOOK);
            }
        }
    }

    fn draw(&mut self, ctx: &egui::Context) {
        if let Some((version, job)) = &self.drawing {
            match job.poll() {
                Poll::Waiting => return,
                Poll::Done(Some(blocks)) => {
                    self.view.replace(blocks);
                    self.long = false;
                }
                Poll::Done(None) | Poll::Lost => self.long = true,
            }
            self.drawn = *version;
            self.drawing = None;
        }
        if self.drawn == self.version {
            return;
        }
        let wait = DRAW.saturating_sub(self.edited.elapsed());
        if self.drawn > 0 && !wait.is_zero() {
            ctx.request_repaint_after(wait);
            return;
        }
        let (text, file, root) = (self.text.clone(), self.file.clone(), self.project.parent().unwrap_or(&self.project).to_path_buf());
        self.drawing = Some((self.version, Job::start(ctx, move || markdown::parse(&text, file.parent().unwrap_or(&root), &root))));
    }

    fn drop_images(&mut self, ctx: &egui::Context) {
        self.dropped.extend(ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect::<Vec<_>>()));
        if !self.dropped.is_empty() {
            ctx.request_repaint();
        }
    }

    fn copy_images(&mut self, ctx: &egui::Context) {
        if self.dropped.is_empty() || self.images.is_some() {
            return;
        }
        let files = std::mem::take(&mut self.dropped);
        let (project, file) = (self.project.clone(), self.file.clone());
        self.images = Some(Job::start(ctx, move || {
            let dir = file.parent().unwrap_or(&project);
            let mut links = String::new();
            for f in files {
                let image = documents::import_image(&project, &f)?;
                let name = image.file_stem().unwrap_or_default().to_string_lossy().replace(['[', ']'], "");
                links += &format!("![{name}]({})\n", documents::relative(dir, &image));
            }
            Ok(links)
        }));
    }

    fn show(&mut self, ui: &mut egui::Ui, held: bool) -> Option<Do> {
        let ctx = ui.ctx().clone();
        let narrow = ctx.content_rect().width() < theme::NARROW_W;
        let mut action = None;
        let below = self.bar(ui, narrow, held, &mut action);
        let ready = self.source.is_some() && !self.asking;
        if self.before.is_some() {
            let name = self.file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            let text = t!(format!("Ton texte continue dans « {name} »."), format!("Your text continues in \"{name}\"."));
            widgets::banner(
                ui,
                &icons::COPY,
                theme::ACCENT(),
                t!("Document changé ailleurs : les deux versions sont gardées", "Changed elsewhere: both versions are kept"),
                &text,
                |_| {},
            );
        }
        if let Some(e) = self.error.clone() {
            widgets::banner(ui, &icons::WARNING, theme::DANGER(), &e.message, "", |ui| {
                widgets::error_detail(ui, &e);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = theme::GAP_INSET;
                    if self.failed && widgets::plain(ui, t!("Réessayer", "Try again")).clicked() {
                        (self.failed, self.error) = (false, None);
                        self.edited = Instant::now() - SAVE;
                    }
                    if self.failed && widgets::plain(ui, t!("Copier le texte", "Copy the text")).clicked() {
                        ctx.copy_text(self.text.clone());
                    }
                });
                if self.failed {
                    let (question, label) = if self.refused {
                        (
                            t!("Quitter Git Medulla sans enregistrer ce document ?", "Quit Git Medulla without saving this document?"),
                            t!("Quitter sans enregistrer", "Quit without saving"),
                        )
                    } else {
                        (t!("Abandonner ce qui n'est pas enregistré ?", "Discard what is not saved?"), t!("Abandonner", "Discard"))
                    };
                    ui.label(question);
                    if widgets::danger(ui, &icons::TRASH, label, true).clicked() {
                        action = Some(Do::Lose);
                    }
                }
            });
        }
        let area = ui.available_rect_before_wrap();
        let area = Rect::from_min_max(pos2(area.left(), area.top().max(below)), area.max);
        if self.asking {
            message(ui, area, |ui| {
                ui.label(RichText::new(t!("Ce document a changé sur le serveur", "This document changed on the server")).font(theme::title_font(theme::SECTION)));
                ui.label(
                    RichText::new(t!("Récupère d'abord, pour ne pas écrire sur une ancienne version.", "Get it first, to avoid writing on an old version."))
                        .color(theme::TEXT_MUTED()),
                );
                ui.spacing_mut().item_spacing.y = theme::GAP_INSET;
                let get = widgets::primary(ui, t!("Récupérer", "Get"), true);
                if ui.memory(|m| m.focused().is_none()) {
                    get.request_focus();
                }
                if get.clicked() {
                    action = Some(Do::Receive);
                }
                self.asking = !widgets::plain(ui, t!("Modifier quand même", "Edit anyway")).clicked();
            });
            return action;
        }
        if !ready {
            if self.error.is_none() {
                message(ui, area, |ui| {
                    ui.spinner();
                });
            }
            return action;
        }
        self.keys(&ctx);
        self.drop_images(&ctx);
        let (left, right) = if narrow {
            (area, area)
        } else {
            let half = ((area.width() - theme::EDGE) / 2.0).floor();
            (area.with_max_x(area.left() + half), area.with_min_x(area.right() - half))
        };
        if !narrow || !self.preview {
            self.field(ui, left);
        }
        if !narrow || self.preview {
            if self.long {
                message(ui, right, |ui| {
                    ui.label(RichText::new(t!("Trop long pour l'aperçu", "Too long to preview")).color(theme::TEXT_MUTED()));
                });
            } else {
                match self.view.show(ui, right, 1.0) {
                    Some(Link::Web(url)) => ctx.open_url(egui::OpenUrl::new_tab(url)),
                    Some(Link::File(file)) => action = Some(Do::Go(file)),
                    None => {}
                }
            }
        }
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let p = ui.painter();
            p.rect(area, theme::RADIUS_BLOCK, theme::BG().gamma_multiply(0.8), Stroke::new(2.0, theme::ACCENT()), StrokeKind::Inside);
            p.text(area.center(), egui::Align2::CENTER_CENTER, t!("Déposer l'image ici", "Drop the image here"), theme::title_font(theme::SECTION), theme::TEXT());
        }
        action
    }

    fn keys(&mut self, ctx: &egui::Context) {
        if ctx.memory(|m| m.top_modal_layer().is_some()) {
            return;
        }
        for (key, style) in [(Key::B, Style::Bold), (Key::K, Style::Link)] {
            if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, key)) {
                self.change(ctx, |text, chosen| format::apply(text, chosen, style));
            }
        }
    }

    fn field(&mut self, ui: &mut egui::Ui, area: Rect) {
        let p = ui.painter();
        p.rect(area, theme::RADIUS, theme::SURFACE(), Stroke::new(1.0, theme::BORDER()), StrokeKind::Inside);
        let inner = area.shrink(1.0);
        let id = self.id();
        let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(inner).id_salt("texte a modifier"));
        let out = egui::ScrollArea::vertical().id_salt("texte a modifier").auto_shrink(false).show(&mut inside, |ui| {
            egui::TextEdit::multiline(&mut self.text)
                .id(id)
                .frame(egui::Frame::new().inner_margin(theme::GAP_BLOCK))
                .desired_width(f32::INFINITY)
                .min_size(vec2(0.0, inner.height()))
                .hint_text(t!("Écris ici", "Write here"))
                .show(ui)
        });
        let field = out.inner.response.response;
        field.widget_info(|| egui::WidgetInfo::labeled(egui::Role::MultilineTextInput, true, t!("Texte du document", "Document text")));
        if std::mem::take(&mut self.focus) {
            field.request_focus();
        }
        if field.changed() {
            self.touch();
        }
        // Le rendu suit le texte.
        let at = out.state.clamped_offset().y;
        if (at - self.scroll).abs() > 0.5 {
            self.scroll = at;
            self.view.follow(at / (out.content_size.y - out.inner_rect.height()).max(1.0));
        }
        // Le curseur dit déjà où l'on écrit : un simple bord plus clair.
        if field.has_focus() {
            ui.painter().rect_stroke(area, theme::RADIUS, Stroke::new(1.0, theme::CONTROL_BORDER()), StrokeKind::Inside);
        }
    }

    /// Ligne d'outils. Renvoie son bord bas.
    fn bar(&mut self, ui: &mut egui::Ui, narrow: bool, held: bool, action: &mut Option<Do>) -> f32 {
        let ctx = ui.ctx().clone();
        let ready = self.source.is_some() && !self.asking;
        let left = |me: &mut Editing, ui: &mut egui::Ui| {
            let tip = t!("Retour au projet", "Back to the project");
            let back = if narrow { icons::small_button(ui, &icons::BACK, tip, true) } else { ui.button(t!("‹  Retour", "‹  Back")).on_hover_text(tip) };
            if back.clicked() {
                *action = Some(Do::Leave { keyboard: back.has_focus() });
            }
            let name = me.file.file_name().unwrap_or_default().to_string_lossy().into_owned();
            ui.add(egui::Label::new(RichText::new(name).font(theme::title_font(theme::BODY))).truncate()).on_hover_text(me.file.display().to_string());
        };
        let mut finish = false;
        let right = |me: &mut Editing, ui: &mut egui::Ui| {
            ui.spacing_mut().item_spacing.x = theme::GAP_TIGHT;
            let write = ready && !(narrow && me.preview);
            for (icon, tip, back) in [(&icons::UNDO, t!("Annuler (Ctrl+Z)", "Undo (Ctrl+Z)"), true), (&icons::REDO, t!("Rétablir (Ctrl+Maj+Z)", "Redo (Ctrl+Shift+Z)"), false)] {
                if icons::small_button(ui, icon, tip, write).clicked() {
                    me.undo(&ctx, back);
                }
            }
            ui.add_space(theme::GAP);
            let styles = [
                (&icons::HEADING, t!("Titre", "Heading"), Style::Heading),
                (&icons::BOLD, t!("Gras (Ctrl+B)", "Bold (Ctrl+B)"), Style::Bold),
                (&icons::LIST, t!("Liste", "List"), Style::List),
                (&icons::CHECKBOX, t!("Case à cocher", "Checkbox"), Style::Check),
                (&icons::LINK, t!("Lien (Ctrl+K)", "Link (Ctrl+K)"), Style::Link),
            ];
            for (icon, tip, style) in styles {
                if icons::small_button(ui, icon, tip, write).clicked() {
                    me.change(&ctx, |text, chosen| format::apply(text, chosen, style));
                }
            }
            ui.add_space(theme::GAP);
            if ready {
                me.state(ui, narrow, held);
            }
            ui.spacing_mut().item_spacing.x = theme::GAP;
            if narrow {
                let (icon, tip) = if me.preview { (&icons::PENCIL, t!("Texte", "Text")) } else { (&icons::DOCUMENT, t!("Aperçu", "Preview")) };
                if icons::small_button(ui, icon, tip, ready).clicked() {
                    me.preview = !me.preview;
                    me.focus = !me.preview;
                }
            }
            // Une seule action principale : la question du serveur a la sienne.
            let label = t!("Terminé", "Done");
            let done = if me.asking { widgets::plain(ui, label) } else { widgets::primary(ui, label, true) };
            finish = done.on_hover_text(t!("Échap", "Esc")).clicked();
        };
        let row = ui.scope(|ui| widgets::ends(ui, "outils de texte", theme::ROW, self, left, right)).response.rect;
        // Un panneau, un menu ou un champ plus haut répond d'abord à Échap.
        let free = ui.memory(|m| m.top_modal_layer().is_none()) && !egui::Popup::is_any_open(ui.ctx());
        if finish || (free && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))) {
            *action = Some(Do::Finish);
        }
        row.bottom() + theme::GAP
    }

    /// Où en est l'enregistrement.
    fn state(&self, ui: &mut egui::Ui, narrow: bool, held: bool) {
        let (icon, color, words) = if self.failed {
            (Some(&icons::WARNING), theme::DANGER(), t!("Non enregistré", "Not saved"))
        } else if !self.dirty() {
            (Some(&icons::CHECK), theme::TEXT_MUTED(), t!("Enregistré", "Saved"))
        } else if held {
            (Some(&icons::CLOCK), theme::TEXT_MUTED(), t!("En attente", "Waiting"))
        } else {
            (None, theme::TEXT_MUTED(), t!("Enregistrement…", "Saving…"))
        };
        // Place fixe : les boutons ne bougent pas pendant la frappe.
        let width = if narrow { theme::ICON_BIG } else { 122.0 };
        ui.allocate_ui_with_layout(vec2(width, theme::ROW), egui::Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_width(width);
            ui.spacing_mut().item_spacing.x = theme::GAP_ICON;
            match icon {
                Some(icon) => icons::show(ui, icon, theme::ICON, color),
                None => {
                    ui.add(egui::Spinner::new().size(theme::ICON));
                }
            }
            if !narrow {
                ui.label(RichText::new(words).size(theme::DETAIL).color(color));
            }
        })
        .response
        .on_hover_text(words);
    }
}

impl Library {
    /// Git remplace les fichiers de ce projet : rien n'y est écrit en même temps.
    pub(in crate::library) fn replacing(&self, project: &Path) -> bool {
        self.receiving.busy(project) || self.sending.busy(project) || self.configuring.busy(project) || self.branching.busy(project)
    }

    pub(in crate::library) fn edit(&mut self, ctx: &egui::Context, project: &Path, file: &Path) {
        // Le document d'avant finit d'abord de s'enregistrer.
        if self.editing.as_ref().is_none_or(|e| !e.dirty()) {
            self.editing = Some(Editing::new(ctx, project, file));
        }
    }

    /// Vrai si ce document est en cours de modification.
    pub(in crate::library) fn is_edited(&self, file: &Path) -> bool {
        self.editing.as_ref().is_some_and(|e| e.file == file)
    }

    /// Page du document modifié. `Err` : celle du lecteur.
    pub(super) fn editing_page(&mut self, ui: &mut egui::Ui, project: &Path, file: &Path) -> std::result::Result<Option<Page>, ()> {
        let held = self.replacing(project);
        let e = self.editing.as_mut().filter(|e| e.project == project).ok_or(())?;
        if e.file != file {
            return if e.before.as_deref() == Some(file) && !e.closed { Ok(Some(Page::Document { project: project.to_path_buf(), file: e.file.clone() })) } else { Err(()) };
        }
        if e.closed {
            // Le temps du dernier enregistrement.
            ui.spinner();
            return Ok(None);
        }
        let ctx = ui.ctx().clone();
        let action = e.show(ui, held);
        Ok(match action {
            None => None,
            Some(Do::Leave { keyboard }) => Some(self.leave_document(project, file, keyboard)),
            Some(Do::Finish) => {
                e.closed = true;
                None
            }
            Some(Do::Receive) => {
                (self.editing, self.reader) = (None, None);
                self.open_receiving(&ctx, project);
                None
            }
            Some(Do::Go(to)) => {
                let page = self.open_document(project, &to);
                if let (Some(_), Some(e)) = (&page, &mut self.editing) {
                    e.closed = true;
                }
                page
            }
            Some(Do::Lose) => {
                let quit = e.refused;
                (self.editing, self.reader) = (None, None);
                if quit {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                None
            }
        })
    }

    pub(in crate::library) fn update_editing(&mut self, ctx: &egui::Context) {
        let Some(project) = self.editing.as_ref().map(|e| e.project.clone()) else { return };
        let held = self.replacing(&project);
        let Some(e) = &mut self.editing else { return };
        e.update(ctx, held);
        if std::mem::take(&mut e.show) {
            self.going = Some(Page::Document { project, file: e.file.clone() });
        } else if e.failed && (e.closed || e.quitting) {
            // Rien n'est perdu en silence : retour sur le document.
            e.refused |= e.quitting;
            (e.closed, e.quitting) = (false, false);
            self.going = Some(Page::Document { project, file: e.file.clone() });
        } else if !e.dirty() && e.quitting {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            e.quitting = false;
        } else if !e.dirty() && e.closed {
            self.editing = None;
            // À relire.
            self.reader = None;
            if let Some(docs) = self.docs.as_mut().filter(|d| d.project == project) {
                docs.refresh(ctx);
            }
            self.enter_server(ctx, &project);
        }
    }

    /// Fermeture du Hub : vrai s'il faut la retenir le temps d'enregistrer.
    pub(in crate::library) fn hold_edit(&mut self) -> bool {
        let Some(e) = self.editing.as_mut().filter(|e| e.dirty()) else { return false };
        (e.quitting, e.failed) = (true, false);
        true
    }

    /// Le lecteur se ferme : le texte finit de s'enregistrer seul.
    pub(super) fn close_editing(&mut self) {
        if let Some(e) = &mut self.editing {
            e.closed = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug)]
    struct Dropped(PathBuf);

    impl egui::DroppedFile for Dropped {
        fn path(&self) -> &Path {
            &self.0
        }

        fn bytes(&self) -> std::result::Result<Vec<u8>, String> {
            unreachable!()
        }
    }

    struct Here {
        tmp: tempfile::TempDir,
        l: Library,
        ctx: egui::Context,
        project: PathBuf,
        file: PathBuf,
    }

    fn here(text: &str) -> Here {
        let tmp = tempfile::tempdir().unwrap();
        let project = tmp.path().join("Jeu.uproject");
        let file = documents::create(&project, "", "GDD", text).unwrap();
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let mut l = Library::with(Default::default(), None, None);
        l.edit(&ctx, &project, &file);
        Here { tmp, l, ctx, project, file }
    }

    impl Here {
        fn frame(&mut self, events: Vec<egui::Event>) -> Option<Page> {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(1024.0, 640.0))), events, ..Default::default() };
            let (mut page, file) = (None, self.file.clone());
            self.l.update_editing(&self.ctx);
            self.ctx.run_ui(input, |ui| page = page.take().or(self.l.document_page(ui, &self.project, &file))).textures_delta.clear();
            page
        }

        fn until(&mut self, done: impl Fn(&Library) -> bool) {
            for _ in 0..500 {
                self.frame(vec![]);
                if done(&self.l) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            panic!("sans fin");
        }
    }

    fn e(l: &Library) -> &Editing {
        l.editing.as_ref().unwrap()
    }

    #[test]
    fn ecrire_annuler_quitter() {
        let mut h = here("un");
        h.until(|l| e(l).source.is_some() && e(l).drawn == 1);
        h.frame(vec![]);
        h.frame(vec![egui::Event::Text("deux ".into())]);
        assert!(e(&h.l).text.contains("deux ") && e(&h.l).dirty());
        // Fermer le Hub enregistre tout de suite.
        assert!(h.l.hold_edit());
        let typed = e(&h.l).text.clone();
        h.until(|l| !e(l).dirty());
        assert_eq!(std::fs::read_to_string(&h.file).unwrap(), typed);
        assert!(!h.l.hold_edit());
        let ctx = h.ctx.clone();
        h.l.editing.as_mut().unwrap().change(&ctx, |t, r| format::apply(t, r, Style::Heading));
        assert_eq!(e(&h.l).text, format!("# {typed}"));
        h.l.editing.as_mut().unwrap().undo(&ctx, true);
        assert_eq!(e(&h.l).text, typed);
        h.l.editing.as_mut().unwrap().undo(&ctx, false);
        assert_eq!(e(&h.l).text, format!("# {typed}"));
        // Échap termine, et tout est enregistré.
        let press = egui::Event::Key { key: Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
        assert!(h.frame(vec![press]).is_none());
        h.until(|l| l.editing.is_none());
        assert_eq!(std::fs::read_to_string(&h.file).unwrap(), format!("# {typed}"));
    }

    #[test]
    fn change_ailleurs() {
        let mut h = here("un");
        h.until(|l| e(l).source.is_some());
        // Rien d'écrit ici : le nouveau texte arrive.
        std::fs::write(&h.file, "ailleurs").unwrap();
        h.l.editing.as_mut().unwrap().looked = Instant::now() - LOOK;
        h.until(|l| e(l).text == "ailleurs");
        assert!(!e(&h.l).dirty());
        // Écrit des deux côtés : deux documents, et la page suit le mien.
        let ctx = h.ctx.clone();
        h.l.editing.as_mut().unwrap().change(&ctx, |_, _| ("ici".into(), 0..0));
        std::fs::write(&h.file, "encore ailleurs").unwrap();
        h.l.editing.as_mut().unwrap().quitting = true;
        h.until(|l| e(l).before.is_some());
        // Le Hub ne se ferme pas sans montrer où est passé le texte.
        assert!(!e(&h.l).quitting && h.l.going.take().is_some());
        let mine = h.tmp.path().join("Docs/GDD (ma version).md");
        assert!(matches!(h.frame(vec![]), Some(Page::Document { file, .. }) if file == mine));
        assert_eq!((std::fs::read_to_string(&mine).unwrap().as_str(), std::fs::read_to_string(&h.file).unwrap().as_str()), ("ici", "encore ailleurs"));
    }

    #[test]
    fn echec_ramene_au_document() {
        let mut h = here("un");
        h.until(|l| e(l).source.is_some());
        let ctx = h.ctx.clone();
        h.l.editing.as_mut().unwrap().change(&ctx, |_, _| ("deux".into(), 0..0));
        let mut rights = h.file.metadata().unwrap().permissions();
        rights.set_readonly(true);
        std::fs::set_permissions(&h.file, rights).unwrap();
        h.l.close_editing();
        for _ in 0..500 {
            h.l.update_editing(&h.ctx);
            if h.l.going.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(matches!(&h.l.going, Some(Page::Document { file, .. }) if *file == h.file));
        assert!(e(&h.l).error.is_some() && e(&h.l).text == "deux" && !e(&h.l).closed);
        // Changé ailleurs pendant ce temps : le texte pas enregistré reste.
        std::fs::remove_file(&h.file).unwrap();
        std::fs::write(&h.file, "ailleurs").unwrap();
        h.l.editing.as_mut().unwrap().looked = Instant::now() - LOOK;
        for _ in 0..20 {
            h.frame(vec![]);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(e(&h.l).text == "deux" && e(&h.l).dirty());
    }

    #[test]
    fn image_deposee() {
        let mut h = here("");
        h.until(|l| e(l).source.is_some());
        let image = h.tmp.path().join("carte du port.png");
        std::fs::write(&image, "x").unwrap();
        let input = egui::RawInput { dropped_files: vec![std::sync::Arc::new(Dropped(image))], ..Default::default() };
        let (project, file) = (h.project.clone(), h.file.clone());
        let ctx = h.ctx.clone();
        ctx.run_ui(input, |ui| {
            h.l.document_page(ui, &project, &file);
        })
        .textures_delta
        .clear();
        h.until(|l| !e(l).text.is_empty());
        assert_eq!(e(&h.l).text, "![carte du port](Images/carte%20du%20port.png)\n");
        assert!(h.tmp.path().join("Docs/Images/carte du port.png").exists());
    }
}
