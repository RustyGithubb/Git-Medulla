//! Page d'un projet : bande avec l'image, le nom, l'état et le bouton d'ouverture.
//! Les documents, les post-its puis les dernières versions sont dessous.

use std::path::Path;
use std::sync::Arc;
use std::time::SystemTime;

use eframe::egui::{self, Color32, CornerRadius, Galley, Pos2, Rect, RichText, Shape, Stroke, StrokeKind, Vec2, pos2, vec2};
use hub_core::projects::Kind;
use hub_core::projects::engines::{self, Engine};
use hub_core::projects::launch;
use hub_core::vcs;

use super::{
    Info, Library, Pick, Row, ago, already_open,
    branching::{self, Ask},
    documents::Chosen,
    engine_name, reserving,
    server::Server,
    size, versions,
};
use crate::app::Page;
use crate::icons::{self, Icon};
use crate::{theme, widgets};

/// Mesures de la bande, selon la largeur de la page.
pub(super) struct Band {
    /// Hauteur de l'image.
    pub image: f32,
    fade: f32,
    /// Récupérer et Envoyer empilés.
    exchange: Vec2,
    /// Largeur du bouton « Ouvrir ».
    pub open: f32,
    /// Boutons sur leur propre ligne, sous l'image.
    pub below: bool,
}

/// Autour des boutons : le même espace qu'entre la bande et le champ de recherche.
const GAP: f32 = theme::EDGE;
/// Entre les trois boutons.
const BUTTONS_GAP: f32 = theme::GAP_INSET;

impl Band {
    pub fn new(width: f32) -> Band {
        if width < theme::NARROW_W - 2.0 * theme::EDGE {
            let inner = width - 2.0 - 2.0 * GAP;
            let height = 2.0 * theme::ROW_TALL + BUTTONS_GAP;
            let exchange = ((inner - BUTTONS_GAP) * theme::GOLDEN).round();
            Band { image: (width / 2.618).round(), fade: theme::GAP_BLOCK, exchange: vec2(exchange, height), open: inner - BUTTONS_GAP - exchange, below: true }
        } else {
            const SIDE: f32 = 152.0;
            Band { image: SIDE + 2.0 * GAP, fade: theme::GAP_PART, exchange: vec2((SIDE / theme::GOLDEN).round(), SIDE), open: SIDE, below: false }
        }
    }
}

/// Marges du nom dans son voile : côtés, haut, bas.
const TITLE_PAD: (f32, f32, f32) = (theme::GAP_BLOCK, theme::GAP_ICON, theme::GAP_INSET);
/// Retour, état et menu : écart avec les bords de l'image.
const CORNER: f32 = theme::GAP_INSET;

enum Action {
    Back {
        keyboard: bool,
    },
    Open,
    /// Utiliser ce moteur pour le projet, dès maintenant.
    With(Engine),
    /// Revenir au moteur que le projet demande.
    WithCancel,
    WithDone,
    /// Chercher le dossier d'un autre moteur.
    WithPick,
    Branch(Ask),
    /// Plugin du Hub dans Unreal.
    Plugin,
    /// Voir et changer les réservations.
    Reservations,
    BranchDone,
    DocsFolder,
    EditDocument(std::path::PathBuf),
    FileDocument(hub_core::documents::Document, super::filing::Ask),
    Folder,
    Engine,
    /// Vérifier le serveur, ou relire le dépôt illisible.
    Check,
    CancelCheck,
    Receive,
    Send,
    /// Mettre sous Git, ou vérifier la configuration.
    Setup,
    /// Ouvrir le panneau Compte.
    Account,
    Document(std::path::PathBuf),
    NewDocument,
    /// Versions en grand, sur celle-ci ; vide pour les changements en cours.
    Versions(String),
}

/// Fond posé sur l'image : `BG` à 72 %.
pub(super) fn veil_color() -> Color32 {
    let c = theme::BG();
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 184)
}

impl Library {
    /// Renvoie la page suivante si l'utilisateur la quitte.
    pub fn project_page(&mut self, ui: &mut egui::Ui, file: &Path) -> Option<Page> {
        let ctx = ui.ctx().clone();
        self.tab = Kind::of(file);
        self.reader = None;
        self.leave_hover(&ctx);
        self.cloning.seen(file);
        if self.scene.as_ref().is_some_and(|s| s.file == file && s.texture.is_some()) {
            // Ce fondu peindrait la couleur unie du fond par-dessus l'image.
            ui.spacing_mut().scroll.fade.strength = 0.0;
        }
        let mut branch_name = std::mem::take(self.branching.name());
        let action = super::scrolled(ui, "projet", |ui| {
            ui.spacing_mut().item_spacing.y = theme::GAP_BLOCK;
            let mut action = match self.rows.iter().find(|r| r.project.file == file) {
                Some(row) => {
                    let texture = self.cover.as_ref().filter(|c| c.file == file).and_then(|c| c.texture.as_ref());
                    let ours = |e: &Engine| row.engine.as_ref().is_ok_and(|o| o.dir == e.dir);
                    let state = State {
                        others: self.installed.iter().filter(|e| e.kind == row.project.kind() && !ours(e)).cloned().collect(),
                        chosen: self.engine_chosen.as_deref() == Some(file),
                        branching: self.branching.busy(file),
                        branch_error: self.branching.error(file),
                        info: self.infos.get(file),
                        cover: texture,
                        opening: self.opening.iter().any(|(f, _)| f == file),
                        server: self.servers.get(file),
                        receiving: self.receiving.running(file),
                        sending: self.sending.running(file),
                        send_pending: self.sending.pending(file),
                        preparing: self.configuring.busy(file) || self.plugging.busy(file),
                        pending: self.receiving.pending(file),
                        outcome: self.receiving.outcome(file),
                        picking: self.pick.is_some(),
                        booked: self.reserving.list(file),
                        plugin: self.plugin_state(file),
                    };
                    band(ui, row, &state, &mut branch_name)
                }
                None => missing(ui),
            };
            if let Some((_, e)) = self.engine_error.as_ref().filter(|(f, _)| f == file) {
                widgets::error(ui, e);
            }
            self.notices(ui, Some(file));
            if let Some(docs) = self.docs.as_mut().filter(|d| d.project == file)
                && let Some(chosen) = ui
                    .scope(|ui| {
                        ui.spacing_mut().item_spacing.y = theme::GAP_INSET;
                        docs.show(ui)
                    })
                    .inner
            {
                action = Some(match chosen {
                    Chosen::Document(d) => Action::Document(d.path),
                    Chosen::New => Action::NewDocument,
                    Chosen::Folder => Action::DocsFolder,
                    Chosen::Edit(d) => Action::EditDocument(d.path),
                    Chosen::File(d, ask) => Action::FileDocument(d, ask),
                });
            }
            self.show_notes(ui, file);
            self.show_tasks(ui, file);
            match self.servers.get(file).and_then(|s| s.state.as_ref()) {
                // Dépôt illisible : la bande donne l'erreur.
                Some(Err(_)) => {}
                state => {
                    if let Some(chosen) = versions::show(ui, state.and_then(|s| s.as_ref().ok()).map(Option::as_ref)) {
                        action = Some(Action::Versions(chosen));
                    }
                }
            }
            action
        });
        *self.branching.name() = branch_name;
        match action? {
            Action::Back { keyboard } => return Some(self.leave(file, keyboard)),
            Action::Check => self.check_server(&ctx, file),
            Action::Receive => self.open_receiving(&ctx, file),
            Action::Send => self.open_sending(&ctx, file),
            Action::Setup => self.open_setup(&ctx, file),
            Action::Plugin => self.open_plugging(&ctx, file),
            Action::Reservations => self.open_reserving(&ctx, file),
            Action::Versions(chosen) => self.open_history(&ctx, file, chosen),
            Action::Account => self.wants_account = true,
            Action::CancelCheck => {
                self.servers.get(file).into_iter().for_each(Server::cancel);
                self.branching.stop(file);
            }
            Action::Document(path) => return self.open_document(file, &path),
            Action::NewDocument => self.open_writing(file),
            Action::EditDocument(path) => {
                self.edit(&ctx, file, &path);
                return self.open_document(file, &path);
            }
            Action::FileDocument(document, ask) => self.open_filing(file, document, ask),
            Action::DocsFolder => self.launched(file, hub_core::documents::folder(file).and_then(|d| launch::open_folder(&d))),
            Action::Branch(ask) => self.change_branch(&ctx, file, ask),
            Action::BranchDone => self.branching.dismiss(),
            Action::With(engine) => self.always_with(&ctx, file, &engine),
            Action::WithCancel => self.own_engine(&ctx, file),
            Action::WithDone => self.engine_chosen = None,
            Action::WithPick => {
                let editor = Kind::of(file).editor();
                let title = t!(format!("Dossier d'un autre moteur {editor}"), format!("Folder of another {editor} engine"));
                self.want = Some((Pick::OpenWith(file.to_path_buf()), title));
                ctx.request_repaint();
            }
            action => {
                let i = self.rows.iter().position(|r| r.project.file == file)?;
                match action {
                    Action::Open => self.open(&ctx, i),
                    Action::Folder => self.open_folder(i),
                    _ => self.pick_engine(&ctx, i),
                }
            }
        }
        None
    }

    /// Retour à la bibliothèque ; au clavier, le focus revient sur le projet quitté.
    pub fn leave(&mut self, file: &Path, keyboard: bool) -> Page {
        self.engine_error = None;
        self.returning = keyboard.then(|| file.to_path_buf());
        // Son onglet a pu être retiré entre-temps.
        Page::Library(if self.tab == Kind::Unity && !self.config.unity { Kind::Unreal } else { self.tab })
    }

    pub(super) fn pick_engine(&mut self, ctx: &egui::Context, i: usize) {
        let project = self.rows[i].project.clone();
        let name = engine_label(&project);
        self.engine_error = None;
        self.want = Some((Pick::Engine(project), t!(format!("Dossier du moteur : {name}"), format!("Engine folder: {name}"))));
        ctx.request_repaint();
    }
}

/// Moteur demandé par un projet, ou le projet lui-même s'il n'en indique aucun.
pub(super) fn engine_label(project: &hub_core::projects::Project) -> String {
    match &project.engine_association {
        Some(id) if !engines::unspecified(project) => engine_name(project.kind(), id),
        _ => t!(format!("{} (version non indiquée)", project.name), format!("{} (version not given)", project.name)),
    }
}

/// La même page pour un projet en ligne : le retour demandé, au clavier ou non.
pub(super) fn missing_page(ui: &mut egui::Ui) -> Option<bool> {
    match missing(ui) {
        Some(Action::Back { keyboard }) => Some(keyboard),
        _ => None,
    }
}

/// Projet disparu depuis la dernière recherche.
fn missing(ui: &mut egui::Ui) -> Option<Action> {
    let mut action = None;
    ui.vertical_centered(|ui| {
        ui.add_space(theme::GAP_VOID);
        ui.label(RichText::new(t!("Ce projet n'est plus dans tes dossiers", "This project is no longer in your folders")).color(theme::TEXT_MUTED()));
        let resp = ui.button(t!("Retour à la bibliothèque", "Back to the library"));
        if resp.clicked() {
            action = Some(Action::Back { keyboard: resp.has_focus() });
        }
    });
    action
}

struct State<'a> {
    /// Autres moteurs de la machine.
    others: Vec<Engine>,
    /// La version vient d'être choisie.
    chosen: bool,
    /// Changement de branche en cours.
    branching: bool,
    branch_error: Option<&'a vcs::Failure>,
    info: Option<&'a Info>,
    /// Image en grand ; en attendant, la vignette.
    cover: Option<&'a egui::TextureHandle>,
    opening: bool,
    server: Option<&'a Server>,
    /// Récupération en cours.
    receiving: bool,
    /// Envoi en cours.
    sending: bool,
    /// Le panneau « Envoyer » a quelque chose à montrer.
    send_pending: bool,
    /// Mise sous Git en cours.
    preparing: bool,
    /// Le panneau « Récupérer » a un résultat à montrer.
    pending: bool,
    /// Récupération finie (vrai) ou arrêtée (faux), panneau fermé.
    outcome: Option<bool>,
    picking: bool,
    /// Réservations connues, pour un projet en équipe.
    booked: Option<&'a [vcs::Reservation]>,
    /// `None` : aucun moteur pour le compiler.
    plugin: Option<vcs::Plugin>,
}

fn band(ui: &mut egui::Ui, row: &Row, state: &State, branch: &mut String) -> Option<Action> {
    let mut action = None;
    let width = ui.available_width();
    let m = Band::new(width);
    let height = m.image + 2.0 + if m.below { m.exchange.y + 2.0 * GAP } else { 0.0 };
    let rect = Rect::from_min_size(ui.cursor().min, vec2(width, height));
    // Sans Git, rien à échanger : « Mettre sous Git » prend la place.
    let known_state = state.server.and_then(|s| s.state.as_ref().and_then(|s| s.as_ref().ok()).map(Option::is_some));
    let git = known_state.or_else(|| state.info?.git.as_ref()?.as_ref().ok().map(Option::is_some)).unwrap_or(true);
    let buttons = m.open + m.exchange.x + BUTTONS_GAP + 2.0 * GAP;
    let image = Rect::from_min_size(rect.min + vec2(1.0, 1.0), vec2(width - 2.0 - if m.below { 0.0 } else { buttons }, m.image));

    ui.painter().rect(rect, CornerRadius::same(theme::RADIUS_BLOCK), theme::SURFACE(), Stroke::new(1.0, theme::BORDER()), StrokeKind::Inside);
    cover(ui, image, state.cover.or_else(|| state.info.and_then(|i| i.thumbnail.as_ref())), &row.project.name, &m);
    let square = Vec2::splat(theme::ROW);
    let back = Rect::from_min_size(image.min + Vec2::splat(CORNER), square);
    let resp = icons::button(ui, back, &icons::BACK, t!("Retour à la bibliothèque (Échap)", "Back to the library (Esc)"), veil_color());
    if resp.clicked() {
        action = Some(Action::Back { keyboard: resp.has_focus() });
    }
    let more = Rect::from_min_size(pos2(image.right() - CORNER - theme::ROW, back.top()), square);
    let mut place = Rect::from_min_max(back.right_top() + vec2(theme::GAP, 0.0), more.left_bottom() - vec2(theme::GAP, 0.0));
    if let Some(list) = state.booked {
        let pill = Rect::from_min_max(pos2(place.right() - reserving::pill_width(ui, list.len()), place.top()), place.max);
        place.max.x = pill.left() - theme::GAP;
        action = reserving::pill(ui, pill, list, veil_color()).then_some(Action::Reservations).or(action);
    }
    let (asked, used) = facts(ui, place, state);
    action = asked.or(action);
    if let Some(Ok(Some(o))) = state.server.and_then(|s| s.state.as_ref()) {
        let busy = working(state).is_some_and(|w| !w.1) || state.preparing || state.receiving || state.sending || state.branching;
        let place = place.with_min_x(used + if used > place.left() { theme::GAP } else { 0.0 });
        action = branching::button(ui, place, o, veil_color(), branch, busy).map(Action::Branch).or(action);
    }
    action = menu(ui, more, row, state, git).or(action);

    let problem = row.problem();
    // Boutons calés en bas à droite, avec la même marge partout.
    let corner = rect.max - Vec2::splat(1.0 + GAP);
    let button = Rect::from_min_max(corner - vec2(m.open, m.exchange.y), corner);
    let place = Rect::from_min_size(pos2(button.left() - BUTTONS_GAP - m.exchange.x, button.top()), m.exchange);

    let asked = if git {
        exchange(ui, place, state)
    } else {
        let label = if state.preparing { t!("En cours…", "In progress…") } else { t!("Mettre sous Git", "Put under Git") };
        ui.scope_builder(egui::UiBuilder::new().max_rect(place), |ui| widgets::wide_button(ui, Some(&icons::PLUS), label, false, place.size()))
            .inner
            .clicked()
            .then_some(Action::Setup)
    };
    action = asked.or(action);
    action = open_button(ui, button, row, state, problem).or(action);
    // Le contenu a été placé à la main : la place est prise ici.
    ui.advance_cursor_after_rect(rect);
    alerts(ui, row, state).or(action)
}

/// « Ouvrir », en grand, et dessous la version du moteur, qui propose les autres. Sans moteur : ouvre le dossier.
fn open_button(ui: &mut egui::Ui, all: Rect, row: &Row, state: &State, problem: Option<&hub_core::Error>) -> Option<Action> {
    let kind = row.project.kind();
    let plain = kind == Kind::Plain;
    let (rect, below) = all.split_top_bottom_at_y(all.bottom() - if plain { 0.0 } else { theme::ROW });
    let (nw, sw) = (theme::RADIUS, if plain { theme::RADIUS } else { 0 });
    let top = CornerRadius { nw, ne: nw, sw, se: sw };
    let other = if plain { None } else { engine_choice(ui, below, row, state) };
    let opening = state.opening;
    let interrupted = matches!(state.server.and_then(|s| s.state.as_ref()), Some(Ok(Some(o))) if o.interrupted);
    let label = if opening { t!("Ouvert", "Opened") } else { t!("Ouvrir", "Open") };
    let enabled = plain || (problem.is_none() && !opening && !state.receiving && !state.sending && !state.preparing && !state.branching && !interrupted);
    let resp = ui.interact(rect, ui.scope_id().with("ouvrir"), if enabled { egui::Sense::click() } else { egui::Sense::hover() });
    let tip = if plain { t!("Ouvrir le dossier", "Open the folder").to_owned() } else { t!(format!("Ouvrir dans {}", kind.editor()), format!("Open in {}", kind.editor())) };
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, &tip));
    let mix = if resp.is_pointer_button_down_on() {
        0.10
    } else if resp.hovered() && enabled {
        0.06
    } else {
        0.0
    };
    let ink = if enabled { theme::BG() } else { theme::TEXT_DISABLED() };
    let p = ui.painter();
    if enabled {
        p.rect_filled(rect, top, theme::blend(theme::ACCENT(), theme::BG(), mix));
    } else {
        widgets::disabled_border(p, rect);
    }
    let (side, gap) = (theme::ICON_HUGE, theme::GAP);
    let text = p.layout_no_wrap(label.to_owned(), theme::title_font(theme::SECTION), ink);
    let top = rect.center().y - (side + gap + text.size().y) / 2.0;
    icons::paint(p, Rect::from_center_size(pos2(rect.center().x, top + side / 2.0), Vec2::splat(side)), if plain { &icons::FOLDER } else { &icons::PLAY }, ink);
    p.galley(pos2(rect.center().x - text.size().x / 2.0, top + side + gap), text, ink);
    theme::focus_ring(p, &resp, rect, theme::RADIUS);
    if !enabled {
        resp.on_hover_text(match problem {
            Some(e) => e.message.clone(),
            None if interrupted => t!("Récupération interrompue : clique d'abord sur Récupérer", "Interrupted update: click Get first").to_owned(),
            None if state.sending || state.preparing || state.branching => t!("Opération en cours : attends la fin", "Operation in progress: wait for the end").to_owned(),
            None if state.receiving => t!("Récupération en cours : attends la fin", "Update in progress: wait for the end").to_owned(),
            None => already_open(kind),
        });
        return other;
    }
    resp.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand).clicked().then_some(Action::Open).or(other)
}

/// Version du moteur du projet ; dépliée, elle propose d'ouvrir avec une autre.
fn engine_choice(ui: &mut egui::Ui, rect: Rect, row: &Row, state: &State) -> Option<Action> {
    let mut action = None;
    let version = match &row.engine {
        Ok(e) => e.version.to_string(),
        Err(_) => row.project.engine_association.as_deref().map_or_else(|| "?".to_owned(), |id| engine_name(row.project.kind(), id)),
    };
    let enabled = row.project.problem.is_none() && !state.opening && !state.branching && !state.receiving && !state.sending && !state.preparing && !state.picking;
    let resp = ui.interact(rect, ui.scope_id().with("autre moteur"), if enabled { egui::Sense::click() } else { egui::Sense::hover() });
    let editor = row.project.kind().editor();
    let tip = t!(format!("Choisir la version d'{editor}"), format!("Choose the {editor} version"));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, format!("{tip} ({version})")));
    let sw = theme::RADIUS;
    let bottom = CornerRadius { nw: 0, ne: 0, sw, se: sw };
    let ink = if enabled { theme::ACCENT() } else { theme::TEXT_DISABLED() };
    let p = ui.painter();
    p.rect(rect, bottom, if resp.hovered() && enabled { theme::SURFACE_HI() } else { theme::BG() }, Stroke::new(1.0, ink), StrokeKind::Inside);
    let text = p.layout_no_wrap(version, theme::title_font(theme::BODY), ink);
    let x = rect.center().x - (text.size().x + theme::GAP + theme::ICON) / 2.0;
    let end = x + text.size().x + theme::GAP;
    p.galley(pos2(x, rect.center().y - text.size().y / 2.0), text, ink);
    icons::paint(p, Rect::from_center_size(pos2(end + theme::ICON / 2.0, rect.center().y), Vec2::splat(theme::ICON)), &icons::UNFOLD, ink);
    theme::focus_ring(p, &resp, rect, theme::RADIUS);
    let resp = resp.on_hover_text(tip);
    if !enabled {
        return None;
    }
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    egui::Popup::menu(&resp).align(egui::RectAlign::BOTTOM_END).gap(theme::GAP_ICON).show(|ui| {
        ui.spacing_mut().item_spacing.y = theme::GAP_TIGHT;
        if let Ok(e) = &row.engine
            && widgets::item(ui, &icons::CHECK, &e.name(), &e.dir.display().to_string())
        {
            ui.close();
        }
        if state.others.is_empty() {
            ui.label(RichText::new(t!("Aucune autre version trouvée", "No other version found")).color(theme::TEXT_MUTED()));
        }
        for e in &state.others {
            if ui.push_id(&e.dir, |ui| widgets::item(ui, &icons::CUBE, &e.name(), &e.dir.display().to_string())).inner {
                action = Some(Action::With(e.clone()));
                ui.close();
            }
        }
        if widgets::item(ui, &icons::FOLDER, t!("Choisir un dossier…", "Choose a folder…"), "") {
            action = Some(Action::WithPick);
            ui.close();
        }
    });
    action
}

/// Image du projet, voile et nom par-dessus.
pub(super) fn cover(ui: &egui::Ui, rect: Rect, texture: Option<&egui::TextureHandle>, name: &str, m: &Band) {
    let p = ui.painter();
    let radius = CornerRadius { nw: theme::RADIUS_BLOCK - 1, sw: if m.below { 0 } else { theme::RADIUS_BLOCK - 1 }, ne: if m.below { theme::RADIUS_BLOCK - 1 } else { 0 }, se: 0 };
    let (side, top, bottom) = TITLE_PAD;
    // Le nom ne monte jamais sous la ligne de l'état.
    let title = title(ui, name, vec2(rect.width() - 2.0 * side, m.image - CORNER - theme::ROW - theme::GAP - top - bottom));
    let veil = Rect::from_min_max(pos2(rect.left(), rect.bottom() - title.size().y - top - bottom), rect.max);
    if let Some(t) = texture {
        p.add(egui::epaint::RectShape::filled(rect, radius, Color32::WHITE).with_texture(t.id(), cover_uv(t.size_vec2(), rect.size())));
        p.rect_filled(veil, CornerRadius { nw: 0, ne: 0, ..radius }, veil_color());
        let fade = Rect::from_min_max(pos2(rect.left(), (veil.top() - m.fade).max(rect.top())), pos2(rect.right(), veil.top()));
        let mut mesh = egui::Mesh::default();
        for (corner, color) in
            [(fade.left_top(), Color32::TRANSPARENT), (fade.right_top(), Color32::TRANSPARENT), (fade.right_bottom(), veil_color()), (fade.left_bottom(), veil_color())]
        {
            mesh.colored_vertex(corner, color);
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        p.add(Shape::mesh(mesh));
    } else {
        p.rect_filled(rect, radius, theme::SURFACE_HI());
    }
    let elided = title.elided;
    let at = Rect::from_min_size(pos2(rect.left() + side, veil.top() + top), title.size());
    p.galley(at.min, title, theme::TEXT());
    let resp = ui.interact(at, ui.scope_id().with("nom"), egui::Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Heading, true, name));
    if elided {
        resp.on_hover_text(name);
    }
}

/// Nom en deux lignes au plus, dans la plus grande taille qui ne coupe aucun mot.
fn title(ui: &egui::Ui, name: &str, space: Vec2) -> Arc<Galley> {
    let layout = |size: f32, cut: bool| {
        let format = egui::TextFormat { font_id: theme::title_font(size), color: theme::TEXT(), line_height: Some((size * 1.1).round()), ..Default::default() };
        let mut job = egui::text::LayoutJob::single_section(name.to_owned(), format);
        job.wrap = egui::text::TextWrapping { max_width: space.x, max_rows: 2, break_anywhere: cut, overflow_character: Some('…') };
        ui.painter().layout_job(job)
    };
    // Recherche faite une fois par nom, largeur et densité d'écran.
    let key = egui::Id::unique(("taille_du_nom", name, space.x.to_bits(), ui.pixels_per_point().to_bits()));
    let size = ui.data(|d| d.get_temp::<f32>(key)).unwrap_or_else(|| {
        let min = theme::NAMES[theme::NAMES.len() - 1];
        let size = theme::NAMES.into_iter().find(|s| fits(&layout(*s, false), space.y)).unwrap_or(min);
        ui.data_mut(|d| d.insert_temp(key, size));
        size
    });
    let galley = layout(size, false);
    if fits(&galley, space.y) { galley } else { layout(size, true) }
}

fn fits(galley: &Galley, height: f32) -> bool {
    let inside = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    let cut = galley.rows.windows(2).any(|w| inside(w[0].glyphs.last().map(|g| g.chr)) && inside(w[1].glyphs.first().map(|g| g.chr)));
    !galley.elided && !cut && galley.size().y <= height
}

/// Partie centrale d'une image qui remplit `rect` sans la déformer.
pub(super) fn cover_uv(image: Vec2, rect: Vec2) -> Rect {
    let scale = (rect.x / image.x).max(rect.y / image.y);
    Rect::from_center_size(Pos2::new(0.5, 0.5), rect / (image * scale))
}

/// Un fait de l'état : icône et texte court, la bulle dit le reste.
struct Fact {
    icon: &'static Icon,
    text: String,
    tip: String,
    color: Color32,
}

/// Travail en cours : texte court, et vrai s'il s'agit de la vérification, qui s'annule.
fn working(state: &State) -> Option<(&'static str, bool)> {
    if state.branching {
        Some((t!("Changement de branche…", "Changing branch…"), true))
    } else if state.server.is_none_or(|s| s.state.is_none()) {
        Some((t!("Lecture…", "Reading…"), false))
    } else if state.server.is_some_and(Server::checking) {
        Some((t!("Vérification…", "Checking…"), true))
    } else if state.receiving {
        Some((t!("Récupération…", "Getting…"), false))
    } else if state.sending {
        Some((t!("Envoi…", "Sending…"), false))
    } else {
        None
    }
}

/// État Git, en icônes et en nombres.
fn signs(state: &State) -> Vec<Fact> {
    let fact = |icon, text: String, tip: &str, color| Fact { icon, text, tip: tip.to_owned(), color };
    let server = state.server;
    let git = match server.and_then(|s| s.state.as_ref()) {
        Some(Ok(Some(o))) => o,
        Some(Ok(None)) => return vec![fact(&icons::NO_GIT, String::new(), t!("Sans Git", "No Git"), theme::TEXT_MUTED())],
        // Illisible : un bandeau le dit.
        _ => return Vec::new(),
    };
    let failure = server.and_then(|s| s.failure.as_ref());
    let mut all = Vec::new();
    if let Some(origin) = &git.origin {
        let host = origin.trim_start_matches("https://");
        let github = host == "github.com";
        all.push(fact(if github { &icons::GITHUB } else { &icons::SERVER }, String::new(), if github { "GitHub" } else { host }, theme::TEXT()));
    }
    if state.outcome == Some(true) {
        all.push(fact(&icons::CHECK, t!("Récupéré", "Updated").to_owned(), t!("Récupération terminée", "Update done"), theme::TEXT()));
    }
    if failure.is_some_and(|f| f.kind == vcs::Kind::Offline) {
        all.push(fact(&icons::CLOUD, t!("Hors ligne", "Offline").to_owned(), t!("Hors ligne", "Offline"), theme::TEXT()));
    }
    if git.changed > 0 {
        let tip = if git.changed == 1 { t!("1 changement", "1 change").to_owned() } else { t!(format!("{} changements", git.changed), format!("{} changes", git.changed)) };
        all.push(fact(&icons::PENCIL, short(git.changed), &tip, theme::TEXT()));
    }
    if git.unsent > 0 {
        all.push(fact(&icons::UP, short(git.unsent), &versions::to_send(git.unsent), theme::TEXT()));
    }
    if git.incoming > 0 {
        let tip =
            if git.incoming == 1 { t!("1 nouveauté", "1 new version").to_owned() } else { t!(format!("{} nouveautés", git.incoming), format!("{} new versions", git.incoming)) };
        all.push(fact(&icons::DOWN, short(git.incoming), &tip, theme::ACCENT()));
    }
    if git.changed + git.unsent + git.incoming == 0 && state.outcome.is_none() {
        let checked = failure.is_none() && server.is_some_and(|s| s.checked);
        let tip = match git.remote && checked {
            true if git.empty_server => t!("Rien sur le serveur", "Nothing on the server"),
            true if git.compared => t!("À jour", "Up to date"),
            _ => t!("Aucun changement local", "No local change"),
        };
        all.push(fact(&icons::CHECK, String::new(), tip, theme::TEXT()));
    }
    all
}

/// Taille et date du projet, pour une bulle.
fn weight(state: &State) -> String {
    let Some(m) = state.info.and_then(|i| i.metadata) else { return String::new() };
    let weight = if m.partial { t!(format!("au moins {}", size(m.size)), format!("at least {}", size(m.size))) } else { size(m.size) };
    let date = m.modified.map(|d| ago(since(d))).map(|d| t!(format!("\nModifié {d}"), format!("\nModified {d}"))).unwrap_or_default();
    t!(format!("\nTaille : {weight}{date}"), format!("\nSize: {weight}{date}"))
}

/// État sur l'image, dans une seule pastille à la suite du bouton de retour. Rend aussi son bord droit.
fn facts(ui: &mut egui::Ui, place: Rect, state: &State) -> (Option<Action>, f32) {
    let mut action = None;
    let mut all = Vec::new();
    let work = working(state);
    if work.is_none() {
        all = signs(state);
    }
    if work.is_none() && all.is_empty() {
        return (None, place.left());
    }
    let ink = theme::TEXT();
    let layout = |text: &str| (!text.is_empty()).then(|| ui.painter().layout_no_wrap(text.to_owned(), theme::title_font(theme::BODY), Color32::PLACEHOLDER));
    let wide = |g: &Option<Arc<Galley>>| theme::ICON + g.as_ref().map_or(0.0, |g| theme::GAP_ICON + g.size().x);
    let busy = work.map(|(text, stop)| (layout(text), stop));
    let texts: Vec<_> = all.iter().map(|f| layout(&f.text)).collect();
    let gap = theme::GAP_INSET;
    let mut width = 2.0 * gap + texts.iter().map(wide).sum::<f32>() + texts.len().saturating_sub(1) as f32 * gap;
    if let Some((text, stop)) = &busy {
        width += wide(text) + if *stop { theme::ROW } else { 0.0 };
    }
    let rect = place.with_max_x((place.left() + width).min(place.right()));
    ui.painter().rect_filled(rect, theme::RADIUS, veil_color());
    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let write = |x: f32, text: &Option<Arc<Galley>>, color: Color32| {
        if let Some(g) = text {
            p.galley(pos2(x + theme::ICON + theme::GAP_ICON, rect.center().y - g.size().y / 2.0), g.clone(), color);
        }
    };
    let square = |x: f32| Rect::from_center_size(pos2(x + theme::ICON / 2.0, rect.center().y), Vec2::splat(theme::ICON));
    let mut x = rect.left() + gap;
    if let Some((text, stop)) = &busy {
        egui::Spinner::new().paint_at(ui, square(x));
        write(x, text, ink);
        x += wide(text);
        if *stop {
            let place = Rect::from_min_size(pos2(x, rect.top()), Vec2::splat(theme::ROW));
            if icons::button(ui, place, &icons::CLOSE, t!("Annuler", "Cancel"), Color32::TRANSPARENT).clicked() {
                action = Some(Action::CancelCheck);
            }
            x += theme::ROW;
        }
        x += gap;
    }
    for (i, (f, text)) in all.iter().zip(&texts).enumerate() {
        icons::paint(&p, square(x), f.icon, f.color);
        write(x, text, f.color);
        let area = Rect::from_min_max(pos2(x - gap / 2.0, rect.top()), pos2(x + wide(text) + gap / 2.0, rect.bottom())).intersect(rect);
        let resp = ui.interact(area, ui.scope_id().with(("fait", i)), egui::Sense::hover());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, format!("{} {}", f.tip, f.text)));
        resp.on_hover_text(&f.tip);
        x += wide(text) + gap;
    }
    (action, rect.right())
}

/// Trois petits points : dossier, serveur et configuration.
fn menu(ui: &mut egui::Ui, rect: Rect, row: &Row, state: &State, git: bool) -> Option<Action> {
    let mut action = None;
    let server = state.server.and_then(|s| s.state.as_ref()).and_then(|s| s.as_ref().ok()).and_then(Option::as_ref);
    let check = match server.and_then(|o| o.fetched).map(|d| ago(since(d))) {
        Some(d) => t!(format!("Vérifié {d}"), format!("Checked {d}")),
        None => t!("Pas encore vérifié", "Not checked yet").to_owned(),
    };
    let dir = row.project.file.parent().unwrap_or(&row.project.file).display().to_string() + &weight(state);
    let idle = !state.receiving && !state.sending && !state.branching && !state.server.is_some_and(Server::checking);
    let all = [
        // Sans moteur, c'est déjà le grand bouton.
        (row.project.kind() != Kind::Plain, &icons::FOLDER, t!("Ouvrir le dossier", "Open the folder"), dir, Action::Folder),
        (idle && server.is_some_and(|o| o.remote), &icons::REFRESH, t!("Vérifier le serveur", "Check the server"), check, Action::Check),
        (server.is_some_and(|o| o.remote) && !state.branching, &icons::BOOKMARK, t!("Réservations", "Reservations"), String::new(), Action::Reservations),
        (git && server.is_some() && !state.branching, &icons::SLIDERS, t!("Vérifier la configuration", "Check the setup"), String::new(), Action::Setup),
    ];
    let plugin = match state.plugin {
        Some(vcs::Plugin::Missing) => t!("Installer le plugin Unreal", "Install the Unreal plugin"),
        Some(vcs::Plugin::Outdated) => t!("Mettre à jour le plugin Unreal", "Update the Unreal plugin"),
        _ => t!("Plugin Unreal", "Unreal plugin"),
    };
    let last = (state.plugin.is_some(), &icons::CUBE, plugin, String::new(), Action::Plugin);
    let resp = icons::button(ui, rect, &icons::MORE, t!("Autres actions", "More actions"), veil_color());
    egui::Popup::menu(&resp).align(egui::RectAlign::BOTTOM_END).gap(theme::GAP_ICON).show(|ui| {
        ui.spacing_mut().item_spacing.y = theme::GAP_TIGHT;
        for (_, icon, label, more, a) in all.into_iter().chain([last]).filter(|t| t.0) {
            if widgets::item(ui, icon, label, &more) {
                action = Some(a);
                ui.close();
            }
        }
    });
    action
}

/// Ce qui demande une action, en bandeaux sous la bande.
fn alerts(ui: &mut egui::Ui, row: &Row, state: &State) -> Option<Action> {
    let mut action = None;
    let bad = theme::DANGER();
    // Le choix est déjà fait, et Ouvrir disponible : ce n'est qu'un avertissement.
    if let Ok(e) = &row.engine
        && let Some((from, newer)) = engines::differs(&row.project, e).filter(|_| state.chosen)
    {
        let text = if newer {
            t!(
                format!("Ce projet vient de la {from} : les assets enregistrés avec {} ne s'ouvriront plus dedans. Garde une copie, ou crée une branche.", e.version),
                format!("This project comes from {from}: assets saved with {} will no longer open in it. Keep a copy, or create a branch.", e.version)
            )
        } else {
            t!(
                format!("Ce projet vient de la {from}, plus récente : certains assets risquent de manquer dans l'éditeur."),
                format!("This project comes from {from}, which is newer: some assets may be missing in the editor.")
            )
        };
        let title = t!(format!("Ce projet utilise maintenant {}", e.name()), format!("This project now uses {}", e.name()));
        widgets::banner(ui, &icons::CUBE, theme::ACCENT(), &title, &text, |ui| {
            ui.horizontal(|ui| {
                if ui.button(t!("Compris", "Got it")).clicked() {
                    action = Some(Action::WithDone);
                }
                if ui.button(t!("Annuler ce choix", "Undo this choice")).clicked() {
                    action = Some(Action::WithCancel);
                }
            });
        });
    }
    if let Some(f) = state.branch_error {
        widgets::banner(ui, &icons::WARNING, bad, t!("Branche inchangée", "Branch not changed"), &f.error.message, |ui| {
            if ui.button(t!("Fermer", "Close")).clicked() {
                action = Some(Action::BranchDone);
            }
            widgets::error_detail(ui, &f.error);
        });
    }
    if let Some(e) = row.problem() {
        widgets::banner(ui, &icons::WARNING, bad, &e.message, "", |ui| {
            if row.project.problem.is_none() && ui.add_enabled(!state.picking, egui::Button::new(t!("Choisir un dossier…", "Choose a folder…"))).clicked() {
                action = Some(Action::Engine);
            }
            for e in state.others.iter().filter(|_| row.project.problem.is_none()) {
                if ui.button(t!(format!("Utiliser {}", e.name()), format!("Use {}", e.name()))).clicked() {
                    action = Some(Action::With(e.clone()));
                }
            }
            widgets::error_detail(ui, e);
        });
    }
    let retry = |ui: &mut egui::Ui| ui.button(t!("Réessayer", "Try again")).clicked().then_some(Action::Check);
    let Some(server) = state.server else { return action };
    let git = match server.state.as_ref() {
        Some(Ok(Some(o))) => o,
        Some(Err(e)) => {
            widgets::banner(ui, &icons::WARNING, bad, t!("État Git indisponible", "Git state unavailable"), &e.message, |ui| {
                action = retry(ui).or(action.take());
                widgets::error_detail(ui, e);
            });
            return action;
        }
        _ => return action,
    };
    if working(state).is_some() {
        return action;
    }
    if git.interrupted {
        let text = t!("Clique sur Récupérer pour tout remettre en ordre.", "Click Get to put everything back in order.");
        widgets::banner(ui, &icons::WARNING, bad, t!("Récupération interrompue", "Interrupted update"), text, |_| {});
    } else if state.outcome == Some(false) {
        widgets::banner(ui, &icons::WARNING, bad, t!("Récupération arrêtée", "Update stopped"), t!("Clique sur Récupérer.", "Click Get."), |_| {});
    }
    // Hors ligne : l'icône sur l'image suffit.
    if let Some(f) = server.failure.as_ref().filter(|f| f.kind != vcs::Kind::Offline) {
        let account = matches!(f.kind, vcs::Kind::Denied | vcs::Kind::Account);
        let (title, text) = match f.kind {
            vcs::Kind::Denied => (t!("Serveur : accès refusé", "Server: access denied"), f.error.message.as_str()),
            vcs::Kind::Account => (t!("Compte à vérifier", "Check your account"), f.error.message.as_str()),
            _ => (f.error.message.as_str(), ""),
        };
        widgets::banner(ui, &icons::WARNING, bad, title, text, |ui| {
            ui.horizontal_wrapped(|ui| {
                action = retry(ui).or(action.take());
                if account && ui.button(t!("Ouvrir le Compte", "Open Account")).clicked() {
                    action = Some(Action::Account);
                }
            });
            widgets::error_detail(ui, &f.error);
        });
    }
    action
}

/// Récupérer et Envoyer, l'un sur l'autre.
fn exchange(ui: &egui::Ui, rect: Rect, state: &State) -> Option<Action> {
    let mut action = None;
    let server = state.server;
    let git = server.and_then(|s| s.state.as_ref()).and_then(|s| s.as_ref().ok()).and_then(Option::as_ref);
    let offline = server.and_then(|s| s.failure.as_ref()).is_some_and(|f| f.kind == vcs::Kind::Offline);
    let (changed, unsent, incoming) = git.map(|g| (g.changed, g.unsent, g.incoming)).unwrap_or_default();
    let height = (rect.height() - BUTTONS_GAP) / 2.0;
    let interrupted = git.is_some_and(|g| g.interrupted);
    let get = (&icons::GET, t!("Récupérer", "Get"), vec![(None, incoming)], versions::to_get(incoming));
    let files = if changed == 1 { t!("1 fichier changé", "1 file changed").to_owned() } else { t!(format!("{changed} fichiers changés"), format!("{changed} files changed")) };
    let what = match (changed, unsent) {
        (0, n) => versions::to_send(n),
        (_, 0) => files,
        (_, n) => format!("{files}, {}", versions::to_send(n)),
    };
    let send = (&icons::SEND, t!("Envoyer", "Send"), vec![(Some(&icons::PENCIL), changed), (Some(&icons::UP), unsent)], what);
    for (i, (icon, label, counts, what)) in [get, send].into_iter().enumerate() {
        let r = Rect::from_min_size(rect.min + vec2(0.0, i as f32 * (height + BUTTONS_GAP)), vec2(rect.width(), height));
        // Pendant une récupération, le bouton rouvre son panneau.
        let enabled = if state.branching {
            false
        } else if i == 0 {
            state.pending || interrupted || (incoming > 0 && !offline)
        } else {
            // Hors ligne, le panneau s'ouvre quand même : le message se prépare. Sans serveur, il propose d'en ajouter un.
            state.send_pending || (!interrupted && !state.receiving && changed + unsent > 0)
        };
        let why = match git {
            _ if enabled => what,
            None => t!("État du projet pas encore lu", "Project state not read yet").to_owned(),
            Some(g) if !g.remote => t!("Aucun serveur relié à ce projet", "No server linked to this project").to_owned(),
            Some(_) if counts.iter().all(|c| c.1 == 0) => what,
            Some(_) if state.branching => t!("Changement de branche en cours : attends la fin", "Branch change in progress: wait for the end").to_owned(),
            Some(_) if state.receiving => t!("Récupération en cours : attends la fin", "Update in progress: wait for the end").to_owned(),
            Some(_) if interrupted => t!("Récupération interrompue : clique d'abord sur Récupérer", "Interrupted update: click Get first").to_owned(),
            Some(_) => t!("Hors ligne : le réseau est nécessaire", "Offline: the network is needed").to_owned(),
        };
        let resp = ui.interact(r, ui.scope_id().with(("serveur", i)), if enabled { egui::Sense::click() } else { egui::Sense::hover() });
        resp.widget_info(|| {
            let text = if enabled { format!("{label}, {why}") } else { t!(format!("{label}, indisponible : {why}"), format!("{label}, unavailable: {why}")) };
            egui::WidgetInfo::labeled(egui::Role::Button, enabled, text)
        });
        let p = ui.painter();
        let ink = if enabled { theme::TEXT() } else { theme::TEXT_DISABLED() };
        if enabled {
            let mix = if resp.is_pointer_button_down_on() {
                0.10
            } else if resp.hovered() {
                0.06
            } else {
                0.0
            };
            let fill = theme::blend(theme::SURFACE_HI(), theme::TEXT(), mix);
            p.rect(r, theme::RADIUS, fill, Stroke::new(1.0, theme::CONTROL_BORDER()), StrokeKind::Inside);
        } else {
            widgets::disabled_border(p, r);
        }
        let (side, pad, gap) = (theme::ICON_LARGE, theme::GAP_BLOCK, theme::GAP_INSET);
        let y = r.center().y;
        icons::paint(p, Rect::from_center_size(pos2(r.left() + pad + side / 2.0, y), Vec2::splat(side)), icon, ink);
        p.text(pos2(r.left() + pad + side + gap, y), egui::Align2::LEFT_CENTER, label, theme::title_font(theme::SECTION), ink);
        let mut x = r.right() - pad;
        for (icon, n) in counts.into_iter().rev().filter(|c| c.1 > 0) {
            // Les nombres restent lisibles : ils disent l'état, même sans action.
            let n = p.text(pos2(x, y), egui::Align2::RIGHT_CENTER, short(n), egui::FontId::proportional(theme::BODY), theme::TEXT_MUTED());
            x = n.left();
            if let Some(icon) = icon {
                icons::paint(p, Rect::from_center_size(pos2(x - theme::GAP_TIGHT - theme::ICON / 2.0, y), Vec2::splat(theme::ICON)), icon, theme::TEXT_MUTED());
                x -= theme::ICON + theme::GAP_TIGHT;
            }
            x -= theme::GAP;
        }
        theme::focus_ring(p, &resp, r, theme::RADIUS);
        let resp = resp.on_hover_text(why);
        if enabled && resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            action = Some(if i == 0 { Action::Receive } else { Action::Send });
        }
    }
    action
}

/// Au-delà de 99, le nombre exact est dans la bulle.
fn short(n: usize) -> String {
    if n > 99 { "99+".to_owned() } else { n.to_string() }
}

pub(super) fn since(date: SystemTime) -> std::time::Duration {
    SystemTime::now().duration_since(date).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use hub_core::vcs::{Failure, Kind, Overview, Place, Version};
    use std::time::Duration;

    fn overview(changed: usize, incoming: usize, unsent: usize) -> Overview {
        let version = |message: &str, author: &str, days: u64, place| Version {
            id: message.into(),
            author: author.into(),
            email: String::new(),
            message: message.into(),
            date: SystemTime::now() - Duration::from_secs(days * 86_400 + 60),
            place,
        };
        let server = ["Réglage du brouillard", "Sons du port"].map(|m| version(m, "Camille", 1, Place::Server));
        let local = ["Lumière tournante du phare"].map(|m| version(m, "sacha", 0, Place::Local));
        let both = [("Premier port jouable", 9), ("Vagues près du quai", 12), ("Création du projet", 14)].map(|(m, d)| version(m, "Sacha", d, Place::Both));
        let branches = [("port-de-nuit", true, false), ("main", true, true), ("ambiance", false, true)].map(|(n, here, server)| vcs::Branch {
            name: n.into(),
            here,
            server,
            current: n == "port-de-nuit",
        });
        let versions = server.into_iter().take(incoming).chain(local.into_iter().take(unsent)).chain(both).collect();
        Overview {
            changed,
            incoming,
            unsent,
            remote: true,
            origin: Some("https://github.com".into()),
            compared: true,
            fetched: Some(SystemTime::now() - Duration::from_secs(180)),
            versions,
            branches: branches.into(),
            ..Default::default()
        }
    }

    fn page(size: Vec2, server: Server) -> String {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        ctx.enable_accesskit();
        let (mut library, file) = library();
        library.servers.insert(file.clone(), server);
        let mut text = String::new();
        for _ in 0..3 {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| assert!(library.project_page(ui, &file).is_none()));
            out.textures_delta.clear();
            text.clear();
            for s in &out.shapes {
                read(&s.shape, &mut text);
            }
            // Les icônes ne se lisent que par leur nom accessible.
            for (_, node) in out.platform_output.accesskit_update.iter().flat_map(|u| &u.nodes) {
                text += &format!("{}\n{}\n", node.label().unwrap_or_default(), node.value().unwrap_or_default());
            }
        }
        text
    }

    fn read(shape: &Shape, all: &mut String) {
        match shape {
            Shape::Text(t) => *all += &format!("{}\n", t.galley.text()),
            Shape::Vec(v) => v.iter().for_each(|s| read(s, all)),
            _ => {}
        }
    }

    fn library() -> (Library, std::path::PathBuf) {
        let mut l = Library::with(Default::default(), None, None);
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures");
        let scan = hub_core::projects::scan(&[dir.join("projets")], |_| false);
        let project = scan.projects.into_iter().find(|p| p.engine_association.as_deref() == Some("5.7") && p.problem.is_none()).unwrap();
        let file = project.file.clone();
        let mut config = hub_core::config::Config::default();
        let engine = engines::choose_for(&mut config, &project, &dir.join("moteurs/Unreal Engine 5.7.4"));
        l.rows.push(Row { project, engine });
        (l, file)
    }

    #[test]
    fn etat_du_serveur_en_toutes_lettres() {
        let failed = |kind| Some(Failure { kind, error: hub_core::Error::new("Le serveur refuse l'accès.", "détail") });
        for size in [vec2(1024.0, 1000.0), vec2(683.0, 1000.0)] {
            let show = |o: Overview, checked, failure| page(size, Server { state: Some(Ok(Some(o))), checked, failure, ..Default::default() });
            let has = |text: &str, words: &[&str]| words.iter().for_each(|w| assert!(text.contains(w), "« {w} » absent de :\n{text}"));

            has(&page(size, Server::default()), &["Lecture…", "Lecture des versions…"]);
            has(&show(overview(0, 0, 0), true, None), &["À jour", "Premier port jouable"]);
            has(&show(overview(3, 2, 1), true, None), &["3 changements", "2 nouveautés", "1 version à envoyer", "Changements en cours (3 fichiers)"]);
            has(&show(overview(0, 0, 0), false, failed(Kind::Offline)), &["Hors ligne", "Aucun changement local"]);
            has(&show(overview(0, 0, 0), true, failed(Kind::Denied)), &["Serveur : accès refusé", "Le serveur refuse l'accès.", "Ouvrir le Compte", "Réessayer"]);
            has(&show(Overview { empty_server: true, ..Default::default() }, false, None), &["Aucun changement local", "Aucune version"]);
            // « À jour » seulement si le serveur vient de répondre.
            for text in [show(overview(0, 0, 0), false, None), show(overview(0, 0, 0), true, failed(Kind::Offline)), show(overview(0, 0, 1), true, None)] {
                assert!(!text.contains("À jour"), "{text}");
            }
            let none = page(size, Server { state: Some(Ok(None)), ..Default::default() });
            has(&none, &["Sans Git", "Ouvrir", "Mettre sous Git"]);
            assert!(!none.contains("Récupérer"));
        }
    }

    #[test]
    fn image_recadree_au_centre_sans_deformation() {
        for (image, rect) in [(vec2(320.0, 180.0), vec2(480.0, 180.0)), (vec2(100.0, 400.0), vec2(480.0, 180.0)), (vec2(900.0, 100.0), vec2(312.0, 117.0))] {
            let uv = cover_uv(image, rect);
            assert!(uv.min.x >= -1e-6 && uv.min.y >= -1e-6 && uv.max.x <= 1.0 + 1e-6 && uv.max.y <= 1.0 + 1e-6);
            let shown = uv.size() * image;
            assert!((shown.x / shown.y - rect.x / rect.y).abs() < 1e-3);
        }
    }

    #[test]
    fn nom_le_plus_grand_possible_sans_couper_de_mot() {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let space = vec2(448.0, 130.0);
        let check = |name: &str| {
            let mut got = None;
            let mut out = ctx.run_ui(Default::default(), |ui| {
                let g = title(ui, name, space);
                got = Some((g.job.sections[0].format.font_id.size, g.elided, g.rows.len(), g.size()));
            });
            out.textures_delta.clear();
            got.unwrap()
        };
        assert_eq!(check("test").0, 59.0);
        let (size, elided, ..) = check("LeProjetAvecUnNomSansEspace");
        assert!(size < 59.0 && !elided);
        assert_eq!(check("Lanterne Creuse des Marais").2, 2);
        let (size, elided, rows, used) = check(&"Interminable".repeat(20));
        assert!(size == 23.0 && elided && rows == 2 && used.x <= space.x + 1.0);
    }

    #[test]
    fn branche_et_version_d_unreal() {
        let server = || Server { state: Some(Ok(Some(overview(0, 2, 1)))), checked: true, ..Default::default() };
        let text = page(vec2(1024.0, 1000.0), server());
        assert!(text.contains("Branche : port-de-nuit") && text.contains("Choisir la version d'Unreal (5.7.4)"), "{text}");
    }

    /// Le bouton Ouvrir est-il actif ?
    fn button(ctx: &egui::Context, l: &mut Library, file: &Path) -> Option<bool> {
        ctx.enable_accesskit();
        let mut found = None;
        for _ in 0..2 {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1024.0, 1000.0))), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| assert!(l.project_page(ui, file).is_none()));
            out.textures_delta.clear();
            let nodes = out.platform_output.accesskit_update.iter().flat_map(|u| &u.nodes);
            found = nodes.filter(|(_, n)| n.label() == Some("Ouvrir dans Unreal")).map(|(_, n)| !n.is_disabled()).next();
        }
        found
    }

    #[test]
    fn version_choisie_fait_disparaitre_le_message() {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let (mut l, file) = library();
        let engine = l.rows[0].engine.clone().unwrap();
        l.rows[0].project.engine_association = Some("5.4".into());
        l.resolve();
        let show = |l: &mut Library| {
            let mut text = String::new();
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1024.0, 1000.0))), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| assert!(l.project_page(ui, &file).is_none()));
            out.textures_delta.clear();
            out.shapes.iter().for_each(|s| read(&s.shape, &mut text));
            text
        };
        assert!(show(&mut l).contains("Unreal 5.4 est introuvable"));
        l.always_with(&ctx, &file, &engine);
        let text = show(&mut l);
        assert!(text.contains("utilise maintenant Unreal 5.7.4") && text.contains("vient de la 5.4"), "{text}");
        // Le bouton est actif tout de suite, sans autre étape.
        assert!(button(&ctx, &mut l, &file).is_some_and(|enabled| enabled));
        l.own_engine(&ctx, &file);
        assert!(show(&mut l).contains("introuvable") && button(&ctx, &mut l, &file) == Some(false));
        l.always_with(&ctx, &file, &engine);
        l.engine_chosen = None;
        let text = show(&mut l);
        assert!(l.rows[0].engine.as_ref().is_ok_and(|e| e.dir == engine.dir) && !text.contains("introuvable") && text.contains("5.7.4"), "{text}");
    }
}
