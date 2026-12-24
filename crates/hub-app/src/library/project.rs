//! Page d'un projet : bande avec l'image, le nom, l'état et le bouton d'ouverture.
//! Les documents sont dessous ; post-its et versions viendront ensuite.

use std::path::Path;
use std::sync::Arc;
use std::time::SystemTime;

use eframe::egui::{self, Color32, CornerRadius, Galley, Pos2, Rect, RichText, Shape, Stroke, StrokeKind, Vec2, pos2, vec2};
use hub_core::projects::engines;

use super::{Info, Library, Pick, Row, ago, documents::Chosen, engine_name, size};
use crate::app::Page;
use crate::icons::{self, Icon};
use crate::{theme, widgets};

/// Mesures de la bande.
struct Band {
    image: Vec2,
    /// Taille du nom : la plus grande possible, de `max` à `min`.
    title: (f32, f32),
    fade: f32,
    back: f32,
    gap: f32,
}

const WIDE: Band = Band { image: vec2(480.0, 180.0), title: (56.0, 24.0), fade: 32.0, back: 28.0, gap: 16.0 };
const NARROW: Band = Band { image: vec2(312.0, 117.0), title: (36.0, 18.0), fade: 20.0, back: 24.0, gap: 10.0 };

const VEIL: Color32 = Color32::from_rgba_premultiplied(10, 10, 10, 184); // BG à 72 %
/// Marges du nom dans son voile : côtés, haut, bas.
const TITLE_PAD: (f32, f32, f32) = (16.0, 4.0, 10.0);

enum Action {
    Back { keyboard: bool },
    Open,
    Folder,
    Engine,
    Scan,
    Document(Chosen),
}

impl Library {
    /// Renvoie la page suivante si l'utilisateur la quitte.
    pub fn project_page(&mut self, ui: &mut egui::Ui, file: &Path) -> Option<Page> {
        let ctx = ui.ctx().clone();
        self.reader = None;
        let action = super::scrolled(ui, "projet", |ui| {
            let mut action = match self.rows.iter().find(|r| r.project.file == file) {
                Some(row) => {
                    let texture = self.cover.as_ref().filter(|c| c.file == file).and_then(|c| c.texture.as_ref());
                    let state = State {
                        info: self.infos.get(file),
                        cover: texture,
                        opening: self.opening.iter().any(|(f, _)| f == file),
                        busy: self.scanning.is_some(),
                        picking: self.pick.is_some(),
                    };
                    band(ui, row, &state)
                }
                None => missing(ui),
            };
            if let Some((_, e)) = self.engine_error.as_ref().filter(|(f, _)| f == file) {
                widgets::error(ui, e);
            }
            self.notices(ui, Some(file));
            if let Some(docs) = self.docs.as_mut().filter(|d| d.project == file)
                && let Some(chosen) = docs.show(ui)
            {
                action = Some(Action::Document(chosen));
            }
            action
        });
        match action? {
            Action::Back { keyboard } => return Some(self.leave(file, keyboard)),
            Action::Scan => self.scan(&ctx),
            Action::Document(chosen) => return self.open_document(file, &chosen.document.path),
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
        Page::Library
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
        Some(id) if !engines::unspecified(project) => engine_name(id),
        _ => t!(format!("{} (version non indiquée)", project.name), format!("{} (version not given)", project.name)),
    }
}

/// Projet disparu depuis la dernière recherche.
fn missing(ui: &mut egui::Ui) -> Option<Action> {
    let mut action = None;
    ui.vertical_centered(|ui| {
        ui.add_space(48.0);
        ui.label(RichText::new(t!("Ce projet n'est plus dans tes dossiers", "This project is no longer in your folders")).color(theme::TEXT_MUTED()));
        let resp = ui.button(t!("Retour à la bibliothèque", "Back to the library"));
        if resp.clicked() {
            action = Some(Action::Back { keyboard: resp.has_focus() });
        }
    });
    action
}

struct State<'a> {
    info: Option<&'a Info>,
    /// Image en grand ; en attendant, la vignette.
    cover: Option<&'a egui::TextureHandle>,
    opening: bool,
    busy: bool,
    picking: bool,
}

fn band(ui: &mut egui::Ui, row: &Row, state: &State) -> Option<Action> {
    let narrow = ui.ctx().content_rect().width() < theme::NARROW_W;
    let m = if narrow { NARROW } else { WIDE };
    let mut action = None;
    let origin = ui.cursor().min;
    let width = ui.available_width();
    // La hauteur suit le contenu, connu à l'image précédente.
    let key = ui.scope_id().with(("bande", &row.project.file, narrow));
    let known: f32 = ui.data(|d| d.get_temp(key)).unwrap_or_default();
    let height = m.image.y.max(known + 16.0) + 2.0;
    let rect = Rect::from_min_size(origin, vec2(width, height));
    let image = Rect::from_min_max(rect.min + vec2(1.0, 1.0), pos2(rect.left() + 1.0 + m.image.x, rect.bottom() - 1.0));

    ui.painter().rect(rect, CornerRadius::same(12), theme::SURFACE(), Stroke::new(1.0, theme::BORDER()), StrokeKind::Inside);
    cover(ui, image, state.cover.or_else(|| state.info.and_then(|i| i.thumbnail.as_ref())), &row.project.name, &m);
    let back = Rect::from_min_size(image.min + vec2(8.0, 8.0), Vec2::splat(m.back));
    let resp = icons::button(ui, back, &icons::BACK, t!("Retour à la bibliothèque (Échap)", "Back to the library (Esc)"), VEIL);
    if resp.clicked() {
        action = Some(Action::Back { keyboard: resp.has_focus() });
    }

    let problem = row.project.problem.as_ref().or(row.engine.as_ref().err());
    let button_w = if narrow { 76.0 } else { 104.0 };
    let button = Rect::from_center_size(pos2(rect.right() - m.gap - button_w / 2.0, rect.center().y), vec2(button_w, 34.0));
    let info = Rect::from_min_max(pos2(image.right() + m.gap, rect.center().y - known / 2.0), pos2(button.left() - m.gap, rect.bottom() - 8.0));
    let used = ui
        .scope_builder(egui::UiBuilder::new().max_rect(info).layout(egui::Layout::top_down(egui::Align::Min)), |ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
            if let Some(a) = status(ui, row, state) {
                action = Some(a);
            }
            ui.separator();
            if let Some(a) = facts(ui, row, state, narrow) {
                action = Some(a);
            }
        })
        .response
        .rect
        .height();
    if (used - known).abs() > 0.5 {
        ui.data_mut(|d| d.insert_temp(key, used));
        ui.ctx().request_repaint();
    }

    ui.scope_builder(egui::UiBuilder::new().max_rect(button).layout(egui::Layout::centered_and_justified(egui::Direction::LeftToRight)), |ui| {
        let label = if state.opening { t!("Ouvert", "Opened") } else { t!("Ouvrir", "Open") };
        let enabled = problem.is_none() && !state.opening;
        // Place de l'icône, peinte ensuite.
        let icon = !narrow && !state.opening;
        let resp = widgets::primary(ui, &if icon { format!("     {label}") } else { label.to_owned() }, enabled);
        if icon {
            let color = if enabled { theme::BG() } else { theme::BG().gamma_multiply(0.5) };
            icons::paint(ui.painter(), Rect::from_center_size(resp.rect.left_center() + vec2(24.0, 0.0), Vec2::splat(14.0)), &icons::PLAY, color);
        }
        let tip = t!("Ouvrir dans Unreal", "Open in Unreal");
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, tip));
        let resp = resp.on_hover_text(tip).on_disabled_hover_text(match problem {
            Some(e) => &e.message,
            None => t!("Déjà ouvert dans Unreal", "Already open in Unreal"),
        });
        if resp.clicked() {
            action = Some(Action::Open);
        }
    });
    // Le contenu a été placé à la main : la place est prise ici.
    ui.advance_cursor_after_rect(rect);
    action
}

/// Image du projet, voile et nom par-dessus.
fn cover(ui: &egui::Ui, rect: Rect, texture: Option<&egui::TextureHandle>, name: &str, m: &Band) {
    let p = ui.painter();
    let radius = CornerRadius { nw: 11, sw: 11, ne: 0, se: 0 };
    let (side, top, bottom) = TITLE_PAD;
    // Le nom ne monte jamais sous le bouton de retour.
    let title = title(ui, name, vec2(rect.width() - 2.0 * side, m.image.y - 8.0 - m.back - top - bottom), m.title);
    let veil = Rect::from_min_max(pos2(rect.left(), rect.bottom() - title.size().y - top - bottom), rect.max);
    if let Some(t) = texture {
        p.add(egui::epaint::RectShape::filled(rect, radius, Color32::WHITE).with_texture(t.id(), cover_uv(t.size_vec2(), rect.size())));
        p.rect_filled(veil, CornerRadius { nw: 0, ..radius }, VEIL);
        let fade = Rect::from_min_max(pos2(rect.left(), (veil.top() - m.fade).max(rect.top())), pos2(rect.right(), veil.top()));
        let mut mesh = egui::Mesh::default();
        for (corner, color) in [(fade.left_top(), Color32::TRANSPARENT), (fade.right_top(), Color32::TRANSPARENT), (fade.right_bottom(), VEIL), (fade.left_bottom(), VEIL)] {
            mesh.colored_vertex(corner, color);
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        p.add(Shape::mesh(mesh));
    } else {
        p.rect_filled(rect, radius, theme::SURFACE_HI());
        let hint = t!("Aucune vignette", "No thumbnail");
        p.text(rect.right_top() + vec2(-12.0, 12.0), egui::Align2::RIGHT_TOP, hint, egui::FontId::proportional(11.0), theme::TEXT_MUTED());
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
fn title(ui: &egui::Ui, name: &str, space: Vec2, (max, min): (f32, f32)) -> Arc<Galley> {
    let layout = |size: f32, cut: bool| {
        let format = egui::TextFormat { font_id: theme::title_font(size), color: theme::TEXT(), line_height: Some((size * 1.1).round()), ..Default::default() };
        let mut job = egui::text::LayoutJob::single_section(name.to_owned(), format);
        job.wrap = egui::text::TextWrapping { max_width: space.x, max_rows: 2, break_anywhere: cut, overflow_character: Some('…') };
        ui.painter().layout_job(job)
    };
    // Recherche faite une fois par nom, largeur et densité d'écran.
    let key = egui::Id::unique(("taille_du_nom", name, space.x.to_bits(), ui.pixels_per_point().to_bits()));
    let size = ui.data(|d| d.get_temp::<f32>(key)).unwrap_or_else(|| {
        let mut size = max;
        while size > min && !fits(&layout(size, false), space.y) {
            size -= 2.0;
        }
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
fn cover_uv(image: Vec2, rect: Vec2) -> Rect {
    let scale = (rect.x / image.x).max(rect.y / image.y);
    Rect::from_center_size(Pos2::new(0.5, 0.5), rect / (image * scale))
}

/// Icône, puis texte sur la largeur restante.
fn line(ui: &mut egui::Ui, icon: &Icon, text: &str, color: Color32) {
    ui.horizontal_top(|ui| {
        icons::show(ui, icon, 14.0, color);
        ui.add(egui::Label::new(RichText::new(text).strong().color(color)).wrap());
    });
}

fn status(ui: &mut egui::Ui, row: &Row, state: &State) -> Option<Action> {
    let mut action = None;
    if let Some(e) = row.project.problem.as_ref().or(row.engine.as_ref().err()) {
        line(ui, &icons::WARNING, &e.message, theme::DANGER());
        if row.project.problem.is_none() && ui.add_enabled(!state.picking, egui::Button::new(t!("Choisir le moteur", "Choose the engine"))).clicked() {
            action = Some(Action::Engine);
        }
        widgets::error_detail(ui, e);
    }
    let git = match state.info.and_then(|i| i.git.as_ref()) {
        None => {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(14.0));
                ui.label(t!("Lecture de l'état du projet…", "Reading the project state…"));
            });
            return action;
        }
        Some(Ok(None)) => {
            line(ui, &icons::NO_GIT, t!("Sans Git", "No Git"), theme::TEXT_MUTED());
            return action;
        }
        Some(Ok(Some(s))) => s,
        Some(Err(e)) => {
            line(ui, &icons::WARNING, t!("État Git indisponible", "Git state unavailable"), theme::DANGER());
            ui.label(RichText::new(&e.message).small().color(theme::TEXT_MUTED()));
            if ui.add_enabled(!state.busy, egui::Button::new(t!("Réessayer", "Try again"))).clicked() {
                action = Some(Action::Scan);
            }
            widgets::error_detail(ui, e);
            return action;
        }
    };
    if git.changed {
        line(ui, &icons::PENCIL, t!("Changements locaux", "Local changes"), theme::TEXT());
    }
    if git.unsent {
        line(ui, &icons::UP, t!("Versions non envoyées", "Versions not sent"), theme::TEXT());
    }
    if git.incoming {
        line(ui, &icons::DOWN, t!("Nouveautés déjà repérées", "News already spotted"), theme::ACCENT());
    }
    if !(git.changed || git.unsent || git.incoming) {
        line(ui, &icons::CHECK, t!("Aucun changement local", "No local change"), theme::TEXT());
    }
    if git.remote {
        ui.horizontal_wrapped(|ui| {
            fact(ui, &icons::CLOUD, t!("Serveur non vérifié", "Server not checked"), t!("Le Hub ne contacte pas encore le serveur", "The Hub does not contact the server yet"));
            if let Some(date) = git.fetched {
                fact(ui, &icons::CLOCK, &ago(since(date)), t!("Dernière récupération, faite hors du Hub", "Last fetch, made outside the Hub"));
            }
        });
    }
    action
}

pub(super) fn since(date: SystemTime) -> std::time::Duration {
    SystemTime::now().duration_since(date).unwrap_or_default()
}

/// Petite icône et son texte ; la bulle dit ce que c'est. Jamais séparés par un retour à la ligne.
fn fact(ui: &mut egui::Ui, icon: &Icon, text: &str, tip: &str) {
    let galley = ui.painter().layout_no_wrap(text.to_owned(), egui::FontId::proportional(12.0), theme::TEXT_MUTED());
    let (rect, resp) = ui.allocate_exact_size(vec2(16.0 + galley.size().x + 4.0, 18.0), egui::Sense::hover());
    icons::paint(ui.painter(), Rect::from_center_size(rect.left_center() + vec2(6.0, 0.0), Vec2::splat(12.0)), icon, theme::TEXT_FAINT());
    ui.painter().galley(pos2(rect.left() + 16.0, rect.center().y - galley.size().y / 2.0), galley, theme::TEXT_MUTED());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, format!("{tip} : {text}")));
    resp.on_hover_text(tip);
}

fn facts(ui: &mut egui::Ui, row: &Row, state: &State, narrow: bool) -> Option<Action> {
    ui.horizontal_wrapped(|ui| {
        let version = match &row.engine {
            Ok(e) => e.version.to_string(),
            Err(_) => row.project.engine_association.as_deref().map_or_else(|| t!("non indiquée", "not given").to_owned(), engine_name),
        };
        fact(ui, &icons::CUBE, &version, t!("Version du moteur", "Engine version"));
        match state.info.and_then(|i| i.metadata) {
            Some(m) => {
                let text = if m.partial { t!(format!("au moins {}", size(m.size)), format!("at least {}", size(m.size))) } else { size(m.size) };
                fact(ui, &icons::DISK, &text, t!("Taille", "Size"));
                if let Some(date) = m.modified.filter(|_| !narrow) {
                    fact(ui, &icons::CLOCK, &ago(since(date)), t!("Modifié", "Modified"));
                }
            }
            None => fact(ui, &icons::DISK, t!("calcul…", "measuring…"), t!("Taille", "Size")),
        }
    });
    let dir = row.project.file.parent().unwrap_or(&row.project.file).display().to_string();
    let mut clicked = false;
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(28.0), egui::Sense::hover());
        let resp = icons::button(ui, rect, &icons::FOLDER, t!("Ouvrir le dossier", "Open the folder"), theme::SURFACE_HI());
        clicked = resp.clicked();
        if narrow {
            resp.on_hover_text(&dir);
        } else {
            ui.add(egui::Label::new(RichText::new(&dir).small().monospace().color(theme::TEXT_MUTED())).truncate());
        }
    });
    clicked.then_some(Action::Folder)
}

#[cfg(test)]
mod tests {
    use super::*;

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
                let g = title(ui, name, space, (56.0, 24.0));
                got = Some((g.job.sections[0].format.font_id.size, g.elided, g.rows.len(), g.size()));
            });
            out.textures_delta.clear();
            got.unwrap()
        };
        assert_eq!(check("test").0, 56.0);
        let (size, elided, ..) = check("LeProjetAvecUnNomSansEspace");
        assert!(size < 56.0 && !elided);
        assert_eq!(check("Lanterne Creuse des Marais").2, 2);
        let (size, elided, rows, used) = check(&"Interminable".repeat(20));
        assert!(size == 24.0 && elided && rows == 2 && used.x <= space.x + 1.0);
    }
}
