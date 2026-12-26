//! Accueil : dernières versions, projets récents, puis tous les projets, en étagères.

use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use eframe::egui::{self, Color32, CornerRadius, FontId, Rect, RichText, Sense, Stroke, StrokeKind, Vec2, pos2, vec2};
use hub_core::vcs::Version;
use hub_core::{Result, vcs};

use super::project::{cover_uv, since};
use super::{Info, Library, Row, ago, count, size, versions};
use crate::app::Page;
use crate::icons::{self, Icon};
use crate::{theme, widgets};

/// Largeur visée d'une jaquette : les colonnes s'élargissent pour remplir la page.
const COVER_W: f32 = 176.0;
const COVER_H: f32 = 256.0;
/// Largeur visée d'une carte de version, et sa hauteur : l'auteur et la date, puis le message et le projet.
const VERSION_W: f32 = 233.0;
const VERSION_H: f32 = theme::ROW + 2.0 * theme::GAP;
/// Bas d'une carte : nom, puis états.
const BAND: f32 = theme::ROW_TALL;
/// Hauteur de la ligne du titre.
const TITLE: f32 = theme::PAGE + theme::GAP;
/// Au-delà, les projets ne sont plus vraiment récents.
const RECENT: usize = 10;
const LATEST: usize = 12;
/// Entre deux cartes, dans les deux sens.
const GAP: f32 = theme::GAP_INSET;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Filter {
    #[default]
    All,
    Pinned,
    Changes,
    NoGit,
    Hidden,
}

#[derive(Default)]
pub(super) struct Home {
    pub filter: Filter,
    pub query: String,
}

enum Action {
    /// Aller à la page du projet.
    Show,
    Open,
    Folder,
    Pin,
    Hide,
}

struct State<'a> {
    /// Dernière activité.
    used: Option<SystemTime>,
    opening: bool,
    pinned: bool,
    hidden: bool,
    /// Reprend le focus.
    returning: bool,
    info: Option<&'a Info>,
}

impl Library {
    fn matches(&self, i: usize, filter: Filter) -> bool {
        let file = &self.rows[i].project.file;
        let hidden = self.config.hidden.contains(file);
        let git = || self.infos.get(file).and_then(|i| i.git.as_ref()).and_then(|g| g.as_ref().ok());
        match filter {
            Filter::Hidden => hidden,
            _ if hidden => false,
            Filter::All => true,
            Filter::Pinned => self.config.pinned.contains(file),
            Filter::Changes => git().and_then(Option::as_ref).is_some_and(|s| s.changed || s.unsent || s.incoming),
            Filter::NoGit => git().is_some_and(Option::is_none),
        }
    }

    /// Projets affichés, les épinglés en tête.
    pub(super) fn visible(&self) -> Vec<usize> {
        let found = |i: &usize| hub_core::documents::matches(&self.rows[*i].project.name, &self.home.query);
        let mut list: Vec<usize> = (0..self.rows.len()).filter(|&i| self.matches(i, self.home.filter)).filter(found).collect();
        list.sort_by_key(|&i| !self.config.pinned.contains(&self.rows[i].project.file));
        list
    }

    /// Dernières versions de tous les projets, les plus récentes devant.
    fn latest(&self) -> Vec<(usize, Version)> {
        let mut all: Vec<(usize, Version)> = Vec::new();
        for i in (0..self.rows.len()).filter(|&i| self.matches(i, Filter::All)) {
            let file = &self.rows[i].project.file;
            // La page du projet en sait plus, si elle a été ouverte.
            let list = match self.servers.get(file).and_then(|s| s.state.as_ref()) {
                Some(Ok(Some(o))) => &o.versions,
                _ => match self.infos.get(file) {
                    Some(info) => &info.versions,
                    None => continue,
                },
            };
            all.extend(list.iter().map(|v| (i, v.clone())));
        }
        all.sort_by_key(|(_, v)| std::cmp::Reverse(v.date));
        all.truncate(LATEST);
        all
    }

    pub(super) fn home_page(&mut self, ui: &mut egui::Ui) -> Option<Page> {
        let ctx = ui.ctx().clone();
        ui.spacing_mut().item_spacing.y = theme::GAP_BLOCK;
        // Un filtre devenu vide laisserait une page blanche.
        if !(0..self.rows.len()).any(|i| self.matches(i, self.home.filter)) {
            self.home.filter = Filter::All;
        }
        self.header(ui);
        self.notices(ui, None);
        let shown = self.visible();
        if shown.is_empty() {
            self.nothing(ui);
            return None;
        }
        let mut next = None;
        let mut asked = None;
        if self.home.filter == Filter::All && self.home.query.trim().is_empty() {
            let latest = self.latest();
            if !latest.is_empty() {
                next = self.latest_versions(ui, &latest);
            }
            asked = self.recent(ui, &shown);
        }
        asked = ui.push_id("tous", |ui| self.all(ui, &shown)).inner.or(asked);
        self.returning = None;
        if let Some((i, id)) = next {
            let file = self.rows[i].project.file.clone();
            self.open_history(&ctx, &file, id);
            return Some(Page::Project(file));
        }
        let (i, action) = asked?;
        // La carte change de rangée ou de bouton : au clavier, elle reprend le focus.
        if matches!(action, Action::Pin | Action::Hide) && ctx.memory(|m| m.focused().is_some()) {
            self.returning = Some(self.rows[i].project.file.clone());
        }
        match action {
            Action::Show => return Some(Page::Project(self.rows[i].project.file.clone())),
            Action::Open => self.open(&ctx, i),
            Action::Folder => self.open_folder(i),
            Action::Pin => self.toggle(i, |c| &mut c.pinned),
            Action::Hide => self.toggle(i, |c| &mut c.hidden),
        }
        None
    }

    fn header(&mut self, ui: &mut egui::Ui) {
        let title = |ui: &mut egui::Ui| ui.label(RichText::new(t!("Projets", "Projects")).font(theme::title_font(theme::PAGE)));
        // Le titre et les outils d'abord ; sans la place, les filtres passent dessous.
        if ui.available_width() < theme::NARROW_W - 2.0 * theme::EDGE {
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing.y = GAP;
                widgets::ends(ui, "outils", TITLE, self, |_, ui| _ = title(ui), Library::tools);
                ui.horizontal(|ui| self.filters(ui));
            });
        } else {
            let left = |l: &mut Library, ui: &mut egui::Ui| {
                title(ui);
                ui.add_space(theme::GAP_INSET);
                l.filters(ui);
            };
            widgets::ends(ui, "outils", TITLE, self, left, Library::tools);
        }
    }

    fn filters(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.x = GAP;
        let all = [
            (Filter::All, &icons::GRID, t!("Tous les projets", "All projects")),
            (Filter::Pinned, &icons::PIN, t!("Épinglés", "Pinned")),
            (Filter::Changes, &icons::PENCIL, t!("Changements repérés", "Changes found")),
            (Filter::NoGit, &icons::NO_GIT, t!("Sans Git", "No Git")),
            (Filter::Hidden, &icons::EYE_OFF, t!("Masqués", "Hidden")),
        ];
        for (filter, icon, label) in all {
            let n = (0..self.rows.len()).filter(|&i| self.matches(i, filter)).count();
            if (n > 0 || filter == Filter::All) && widgets::chip(ui, icon, n, label, self.home.filter == filter).clicked() {
                self.home.filter = filter;
            }
        }
    }

    fn tools(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        const FIELD: f32 = 144.0;
        ui.spacing_mut().item_spacing.x = GAP;
        widgets::search_field(ui, &mut self.home.query, FIELD, t!("Rechercher un projet (Ctrl+F)", "Search a project (Ctrl+F)"));
        let folders = widgets::count_button(ui, &icons::FOLDER, self.config.scan_dirs.len(), t!("Dossiers scannés", "Scanned folders"));
        egui::Popup::menu(&folders).show(|ui| {
            for dir in &self.config.scan_dirs {
                ui.label(RichText::new(dir.display().to_string()).color(theme::TEXT_MUTED()));
            }
            if ui.add_enabled(self.pick.is_none(), egui::Button::new(t!("+  Ajouter un dossier", "+  Add a folder"))).clicked() {
                self.pick_dir(ui.ctx());
            }
        });
        if self.cloning.at_rest() {
            if icons::small_button(ui, &icons::GET, t!("Cloner un projet", "Clone a project"), true).clicked() {
                self.toggle_cloning(&ctx);
            }
        } else if ui.add(egui::Button::new(self.cloning.label()).min_size(vec2(0.0, theme::ROW))).clicked() {
            self.toggle_cloning(&ctx);
        }
        let mut again = false;
        match &mut self.scanning {
            Some(s) => {
                let (rect, resp) = ui.allocate_exact_size(Vec2::splat(theme::ROW), Sense::click());
                let label = t!(format!("Recherche : {}. Cliquer pour arrêter", count(s.found())), format!("Searching: {}. Click to stop", count(s.found())));
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
                egui::Spinner::new().paint_at(ui, Rect::from_center_size(rect.center(), Vec2::splat(theme::ICON_BIG)));
                theme::focus_ring(ui.painter(), &resp, rect, theme::RADIUS);
                if resp.on_hover_text(label).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    s.cancel();
                }
            }
            None => again = icons::small_button(ui, &icons::REFRESH, t!("Scanner les dossiers", "Scan the folders"), true).clicked(),
        }
        if again {
            self.scan(&ctx);
        }
    }

    fn nothing(&mut self, ui: &mut egui::Ui) {
        let searching = self.scanning.is_some();
        let text = match () {
            () if searching => t!("Recherche des projets…", "Looking for projects…"),
            () if !self.home.query.trim().is_empty() => t!("Aucun projet ne porte ce nom", "No project has this name"),
            () if self.rows.is_empty() => t!("Aucun projet Unreal dans tes dossiers", "No Unreal project in your folders"),
            () => t!("Tous tes projets sont masqués", "All your projects are hidden"),
        };
        let mut add = false;
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * (1.0 - theme::GOLDEN) - theme::GAP_BLOCK).max(theme::GAP_INSET));
            ui.label(RichText::new(text).font(theme::title_font(theme::SECTION)).color(theme::TEXT_MUTED()));
            if self.rows.is_empty() && !searching {
                add = self.add_button(ui, true);
            }
        });
        if add {
            self.pick_dir(ui.ctx());
        }
    }

    /// Encadrées, en haut de la page. Rend le projet et la version à voir en grand.
    fn latest_versions(&self, ui: &mut egui::Ui, list: &[(usize, Version)]) -> Option<(usize, String)> {
        let mut chosen = None;
        let stroke = Stroke::new(1.0, theme::CONTROL_BORDER());
        egui::Frame::new()
            .fill(theme::SURFACE())
            .stroke(stroke)
            .corner_radius(theme::RADIUS_BLOCK)
            .inner_margin(egui::Margin::symmetric(theme::GAP_INSET as i8, theme::GAP as i8))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = theme::GAP_TIGHT;
                let (width, _) = columns(ui.available_width(), VERSION_W);
                shelf(ui, "dernieres", Some(&icons::CLOCK), t!("Dernières versions", "Latest versions"), |ui| {
                    for (n, (i, v)) in list.iter().enumerate() {
                        let row = &self.rows[*i];
                        if ui.push_id(n, |ui| version(ui, width, &row.project.name, v)).inner {
                            chosen = Some((*i, v.id.clone()));
                        }
                    }
                });
            });
        chosen
    }

    /// Le dernier utilisé en grand, puis les suivants, avec un repère à chaque changement de période.
    fn recent(&self, ui: &mut egui::Ui, shown: &[usize]) -> Option<(usize, Action)> {
        let date = |i: &usize| self.used(&self.rows[*i].project.file);
        let mut list: Vec<usize> = shown.to_vec();
        list.sort_by_key(|i| std::cmp::Reverse(date(i)));
        list.truncate(RECENT);
        // L'image passe sous la rangée, dont la place n'est connue qu'après.
        let mut under = ui.painter().clone();
        // Au bord de la zone défilante, elle serait coupée net.
        under.set_clip_rect(ui.ctx().content_rect());
        let slot = under.add(egui::Shape::Noop);
        let list_at = ui.cursor().min;
        let room = ui.available_width();
        let mut asked = None;
        let mut right = list_at.x;
        let (width, n) = columns(room, COVER_W);
        // Le grand format occupe deux colonnes, comme les autres étagères.
        let hero = if n > 1 { 2.0 * width + GAP } else { width };
        let mut last = "";
        shelf(ui, "recents", None, t!("Projets récents", "Recent projects"), |ui| {
            for (n, i) in list.iter().enumerate() {
                let mark = date(i).map(|d| period(since(d))).unwrap_or_default();
                let text = if mark == last { "" } else { mark };
                last = mark;
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = theme::GAP_ICON;
                    let (rect, _) = ui.allocate_exact_size(vec2(1.0, theme::ICON), Sense::hover());
                    ui.painter().text(rect.left_center(), egui::Align2::LEFT_CENTER, text, FontId::proportional(theme::DETAIL), theme::TEXT_MUTED());
                    if let Some(a) = self.card(ui, *i, if n == 0 { hero } else { width }, n == 0, false) {
                        asked = Some((*i, a));
                    }
                    right = right.max(ui.min_rect().right());
                });
            }
        });
        // Du haut du titre, plus bas que sa ligne, au bas des cartes ; et pas plus large qu'elles.
        let top = list_at.y + (theme::ROW - theme::SECTION) / 2.0;
        let place = Rect::from_min_max(pos2(list_at.x, top), pos2(right.min(list_at.x + room), ui.min_rect().bottom()));
        under.set(slot, self.glass_under(ui.ctx(), place));
        asked
    }

    fn all(&self, ui: &mut egui::Ui, shown: &[usize]) -> Option<(usize, Action)> {
        let mut asked = None;
        ui.spacing_mut().item_spacing = Vec2::splat(GAP);
        let title = match self.home.filter {
            Filter::All => t!("Tous les projets", "All projects"),
            Filter::Pinned => t!("Épinglés", "Pinned"),
            Filter::Changes => t!("Changements repérés", "Changes found"),
            Filter::NoGit => t!("Sans Git", "No Git"),
            Filter::Hidden => t!("Masqués", "Hidden"),
        };
        shelf_title(ui, None, title, 0.0);
        let (width, n) = columns(ui.available_width(), COVER_W);
        for line in shown.chunks(n) {
            ui.horizontal(|ui| {
                for i in line {
                    if let Some(a) = self.card(ui, *i, width, false, true) {
                        asked = Some((*i, a));
                    }
                }
            });
        }
        asked
    }

    /// `focus` : c'est cette carte, et non celle des récents, qui reprend le focus.
    fn card(&self, ui: &mut egui::Ui, i: usize, width: f32, hero: bool, focus: bool) -> Option<Action> {
        let row = &self.rows[i];
        let file: &PathBuf = &row.project.file;
        let state = State {
            opening: self.opening.iter().any(|(f, _)| f == file),
            used: self.used(file),
            pinned: self.config.pinned.contains(file),
            hidden: self.config.hidden.contains(file),
            returning: focus && self.returning.as_ref() == Some(file),
            info: self.infos.get(file),
        };
        ui.push_id(file, |ui| card(ui, row, &state, width, hero)).inner
    }
}

/// Largeur d'une colonne et leur nombre, pour remplir `width` exactement.
fn columns(width: f32, wanted: f32) -> (f32, usize) {
    let n = ((width + GAP) / (wanted + GAP)).floor().max(1.0);
    (((width + GAP) / n - GAP).floor(), n as usize)
}

/// Repère de temps d'un projet récent.
fn period(d: Duration) -> &'static str {
    match d.as_secs() / 86_400 {
        0 => t!("Dernières 24 h", "Last 24 hours"),
        1..7 => t!("7 derniers jours", "Last 7 days"),
        7..30 => t!("30 derniers jours", "Last 30 days"),
        _ => t!("Plus ancien", "Older"),
    }
}

/// Titre d'une étagère et son filet, qui laisse `right` libre à droite.
fn shelf_title(ui: &mut egui::Ui, icon: Option<&Icon>, title: &str, right: f32) {
    ui.horizontal(|ui| {
        ui.set_min_height(theme::ROW);
        ui.spacing_mut().item_spacing.x = theme::GAP;
        if let Some(icon) = icon {
            icons::show(ui, icon, theme::ICON_BIG, theme::ACCENT());
        }
        ui.label(RichText::new(title).font(theme::title_font(theme::SECTION)));
        let end = ui.max_rect().right() - right;
        // Encadrée, l'étagère n'a pas besoin de filet.
        if icon.is_none() {
            ui.painter().hline(ui.cursor().left() + theme::GAP_ICON..=end, ui.max_rect().center().y, Stroke::new(1.0, theme::TEXT().gamma_multiply(0.12)));
        }
    });
}

/// Rangée qui défile de côté, avec ses flèches quand elle dépasse.
fn shelf(ui: &mut egui::Ui, id: &str, icon: Option<&Icon>, title: &str, body: impl FnOnce(&mut egui::Ui)) {
    ui.scope(|ui| {
        // Encadrée, elle reste compacte.
        ui.spacing_mut().item_spacing.y = if icon.is_some() { theme::GAP_TIGHT } else { GAP };
        let key = ui.scope_id().with((id, "place"));
        let (before, after): (bool, bool) = ui.data(|d| d.get_temp(key)).unwrap_or_default();
        let arrows = before || after;
        let top = ui.cursor().min;
        let width = ui.available_width();
        shelf_title(ui, icon, title, if arrows { 2.0 * theme::ROW + 2.0 * theme::GAP } else { 0.0 });
        let mut scroll = 0.0;
        if arrows {
            for (n, (icon, label, room)) in [(&icons::BACK, t!("Précédents", "Previous"), before), (&icons::NEXT, t!("Suivants", "Next"), after)].into_iter().enumerate() {
                let at = pos2(top.x + width - (2 - n) as f32 * theme::ROW - (1 - n) as f32 * theme::GAP, top.y);
                let place = egui::UiBuilder::new().id_salt((id, n)).max_rect(Rect::from_min_size(at, Vec2::splat(theme::ROW)));
                if icons::small_button(&mut ui.new_child(place), icon, label, room).clicked() {
                    scroll = if n == 0 { 1.0 } else { -1.0 };
                }
            }
        }
        // Plus large que la page de la place de l'anneau de focus, que la zone couperait.
        const RING: f32 = 4.0;
        let area = Rect::from_min_size(ui.cursor().min, vec2(width, ui.available_height())).expand2(vec2(RING, 0.0));
        let mut wide = ui.new_child(egui::UiBuilder::new().max_rect(area).id_salt((id, "rangee")));
        let out = egui::ScrollArea::horizontal().id_salt(id).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(&mut wide, |ui| {
            if scroll != 0.0 {
                ui.scroll_with_delta(vec2(scroll * width * theme::GOLDEN, 0.0));
            }
            egui::Frame::new().inner_margin(egui::Margin::symmetric(RING as i8, 0)).show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = GAP;
                    body(ui);
                });
            });
        });
        let used = Rect::from_min_size(ui.cursor().min, vec2(width, out.content_size.y));
        ui.advance_cursor_after_rect(used);
        let at = out.state.clamped_offset().x;
        let room = (at > 0.5, at + out.inner_rect.width() < out.content_size.x - 0.5);
        if room != (before, after) {
            ui.data_mut(|d| d.insert_temp(key, room));
            ui.ctx().request_repaint();
        }
    });
}

/// Texte d'une ligne, coupé à `width`.
fn line(ui: &egui::Ui, at: egui::Pos2, text: &str, font: FontId, color: Color32, width: f32) {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(0.0));
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(at - vec2(0.0, galley.size().y / 2.0), galley, color);
}

/// Image qui remplit `rect`, ou le paysage par défaut.
fn picture(p: &egui::Painter, rect: Rect, radius: CornerRadius, image: Option<&egui::TextureHandle>) {
    match image {
        Some(t) => _ = p.add(egui::epaint::RectShape::filled(rect, radius, Color32::WHITE).with_texture(t.id(), cover_uv(t.size_vec2(), rect.size()))),
        None => {
            p.rect_filled(rect, radius, theme::SURFACE_HI());
            let stroke = Stroke::new(1.5, theme::TEXT_FAINT());
            let at = |x: f32, y: f32| rect.center() + vec2(x, y);
            p.line(vec![at(-20.0, 12.0), at(-6.0, -6.0), at(3.0, 5.0), at(9.0, -1.0), at(20.0, 12.0), at(-20.0, 12.0)], stroke);
            p.circle_stroke(at(12.0, -11.0), 3.5, stroke);
        }
    }
}

const TOP: CornerRadius = CornerRadius { nw: theme::RADIUS - 1, ne: theme::RADIUS - 1, sw: 0, se: 0 };

/// Carte d'une version ; vrai au clic.
fn version(ui: &mut egui::Ui, width: f32, project: &str, v: &Version) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, VERSION_H), Sense::click());
    if resp.gained_focus() {
        ui.scroll_to_rect(rect.expand(4.0), None);
    }
    let date = ago(since(v.date));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, format!("{}, {}, {project}, {date}", v.author.trim(), v.message)));
    if ui.is_rect_visible(rect) {
        let on = resp.hovered() || resp.has_focus();
        let p = ui.painter();
        p.rect_filled(rect, theme::RADIUS, theme::BG());
        p.rect_stroke(rect, theme::RADIUS, Stroke::new(1.0, if on { theme::TEXT() } else { theme::BORDER() }), StrokeKind::Inside);
        theme::focus_ring(p, &resp, rect, theme::RADIUS);
        // La personne d'abord, en grand.
        let radius = theme::ROW / 2.0;
        let author = v.author.trim();
        let (left, right, top) = (rect.left() + theme::GAP, rect.right() - GAP, rect.top() + theme::GAP);
        versions::author_badge(p, pos2(left + radius, top + radius), radius, author, &v.email);
        let x = left + theme::ROW + theme::GAP;
        let (first, second) = (top + theme::ROW * 0.24, top + theme::ROW * 0.78);
        let small = FontId::proportional(theme::DETAIL);
        let mut end = p.text(pos2(right, first), egui::Align2::RIGHT_CENTER, &date, small.clone(), theme::TEXT_MUTED()).left() - theme::GAP_ICON;
        // D'où elle vient, si elle n'est pas des deux côtés.
        if let Some((icon, color, _)) = versions::place(v.place) {
            icons::paint(p, Rect::from_center_size(pos2(end - theme::ICON / 2.0, first), Vec2::splat(theme::ICON)), icon, color);
            end -= theme::ICON + theme::GAP_ICON;
        }
        line(ui, pos2(x, first), author, theme::title_font(theme::BODY), theme::TEXT(), end - x);
        // Le message garde la plus grande part.
        let mut job = egui::text::LayoutJob::simple_singleline(project.to_owned(), small, theme::TEXT_MUTED());
        job.wrap = egui::text::TextWrapping::truncate_at_width((right - x) * (1.0 - theme::GOLDEN));
        let name = p.layout_job(job);
        let end = right - name.size().x;
        p.galley(pos2(end, second - name.size().y / 2.0), name, theme::TEXT_MUTED());
        line(ui, pos2(x, second), &v.message, FontId::proportional(theme::BODY), theme::TEXT(), end - theme::GAP - x);
    }
    let mut tip = format!("{}\n{project}\n{} · {date}", v.message, v.author.trim());
    if let Some((_, _, words)) = versions::place(v.place) {
        tip += &format!("\n{words}");
    }
    resp.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// Milieu des deux lignes du bas d'une carte.
fn lines(card: Rect) -> (f32, f32) {
    let top = card.bottom() - BAND;
    (top + BAND * (1.0 - theme::GOLDEN), top + BAND * 0.74)
}

type Sign = (&'static Icon, Color32, String);

/// États à montrer : icône, couleur, et les mots de la bulle.
fn signs(row: &Row, state: &State) -> Vec<Sign> {
    let mut list = Vec::new();
    if let Some(e) = row.project.problem.as_ref().or(row.engine.as_ref().err()) {
        list.push((&icons::WARNING, theme::DANGER(), e.message.clone()));
    }
    let git: Option<&Result<Option<vcs::Status>>> = state.info.and_then(|i| i.git.as_ref());
    match git {
        None => {}
        Some(Err(_)) => list.push((&icons::WARNING, theme::DANGER(), t!("État Git indisponible", "Git state unavailable").to_owned())),
        Some(Ok(None)) => list.push((&icons::NO_GIT, theme::TEXT_MUTED(), t!("Sans Git", "No Git").to_owned())),
        Some(Ok(Some(s))) => {
            if s.incoming {
                list.push((&icons::DOWN, theme::ACCENT(), t!("Nouveautés à récupérer", "News to get").to_owned()));
            }
            if s.changed {
                list.push((&icons::PENCIL, theme::TEXT(), t!("Changements locaux", "Local changes").to_owned()));
            }
            if s.unsent {
                list.push((&icons::UP, theme::TEXT(), t!("Versions non envoyées", "Versions not sent").to_owned()));
            }
            if !(s.incoming || s.changed || s.unsent) {
                // « À jour » seulement si le serveur a répondu depuis le lancement.
                let up = state.info.is_some_and(|i| i.checked) && s.compared;
                list.push((&icons::CHECK, theme::TEXT_MUTED(), if up { t!("À jour", "Up to date") } else { t!("Aucun changement local", "No local change") }.to_owned()));
            }
        }
    }
    list
}

/// Version du moteur, taille, date.
fn facts(row: &Row, state: &State) -> Vec<(&'static Icon, String)> {
    let mut list = Vec::new();
    if let Ok(engine) = &row.engine {
        list.push((&icons::CUBE, engine.version.to_string()));
    }
    if let Some(m) = state.info.and_then(|i| i.metadata) {
        list.push((&icons::DISK, if m.partial { format!("≥ {}", size(m.size)) } else { size(m.size) }));
    }
    list.extend(state.used.map(|d| (&icons::CLOCK, ago(since(d)))));
    list
}

/// Un projet. En grand, tout est visible ; en jaquette, le détail et les boutons viennent au survol.
fn card(ui: &mut egui::Ui, row: &Row, state: &State, width: f32, hero: bool) -> Option<Action> {
    let mut action = None;
    let (rect, resp) = ui.allocate_exact_size(vec2(width, COVER_H), Sense::click());
    if state.returning {
        resp.request_focus();
    }
    // Un focus demandé ici n'est pas annoncé par `gained_focus`.
    if state.returning || resp.gained_focus() {
        ui.scroll_to_rect(rect.expand(4.0), None);
    }
    if resp.clicked() {
        action = Some(Action::Show);
    }
    let signs = signs(row, state);
    let name = &row.project.name;
    let words: Vec<&str> = signs.iter().map(|s| s.2.as_str()).collect();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, format!("{name}, {}", words.join(", "))));
    if !ui.is_rect_visible(rect) {
        return action;
    }

    let problem = row.project.problem.as_ref().or(row.engine.as_ref().err());
    let open = t!("Ouvrir dans Unreal", "Open in Unreal");
    let pin = if state.pinned { t!("Ne plus épingler", "Unpin") } else { t!("Épingler", "Pin") };
    let hide = if state.hidden { t!("Réafficher", "Show again") } else { t!("Masquer", "Hide") };
    let tools = [(&icons::PIN, pin, Action::Pin), (&icons::FOLDER, t!("Ouvrir le dossier", "Open the folder"), Action::Folder), (&icons::EYE_OFF, hide, Action::Hide)];
    // Les boutons restent là tant que l'un d'eux a le focus.
    let focus = ui.memory(|m| m.focused());
    let inside = resp.has_focus() || focus.is_some_and(|f| tools.iter().map(|t| t.1).chain([open]).any(|l| ui.scope_id().with(l) == f));
    let on = inside || (ui.rect_contains_pointer(rect) && !egui::Popup::is_any_open(ui.ctx()));

    let p = ui.painter();
    p.rect_filled(rect, theme::RADIUS, theme::BG());
    let image = rect.with_max_y(rect.bottom() - BAND);
    picture(p, image.shrink2(vec2(1.0, 0.0)).with_min_y(image.top() + 1.0), TOP, state.info.and_then(|i| i.thumbnail.as_ref()));

    // Bas de la carte, toujours lisible.
    let pad = theme::GAP;
    let (one, two) = lines(rect);
    let mut x = rect.left() + pad;
    if state.pinned {
        icons::paint(p, Rect::from_center_size(pos2(x + theme::ICON / 2.0, one), Vec2::splat(theme::ICON)), &icons::PIN, theme::TEXT());
        x += theme::ICON + theme::GAP_ICON;
    }
    line(ui, pos2(x, one), name, theme::title_font(theme::BODY), theme::TEXT(), rect.right() - pad - x);
    let mut x = rect.left() + pad;
    for (n, (icon, color, tip)) in signs.iter().enumerate() {
        let at = Rect::from_center_size(pos2(x + theme::ICON / 2.0, two), Vec2::splat(theme::ICON));
        icons::paint(ui.painter(), at, icon, *color);
        ui.interact(at.expand(theme::GAP_TIGHT), ui.scope_id().with(("etat", n)), Sense::hover()).on_hover_text(tip);
        x += theme::ICON + theme::GAP;
    }
    if hero {
        // De droite à gauche ; ce qui ne tient pas n'est pas montré.
        let mut right = rect.right() - pad;
        for (icon, text) in facts(row, state).into_iter().rev() {
            let text = ui.painter().layout_no_wrap(text, FontId::proportional(theme::DETAIL), theme::TEXT_MUTED());
            let left = right - text.size().x - theme::GAP_ICON - theme::ICON;
            if left < x {
                break;
            }
            icons::paint(ui.painter(), Rect::from_center_size(pos2(left + theme::ICON / 2.0, two), Vec2::splat(theme::ICON)), icon, theme::TEXT_FAINT());
            ui.painter().galley(pos2(right - text.size().x, two - text.size().y / 2.0), text, theme::TEXT_MUTED());
            right = left - theme::GAP;
        }
    } else if on {
        let c = theme::BG();
        ui.painter().rect_filled(image.shrink2(vec2(1.0, 0.0)).with_min_y(image.top() + 1.0), TOP, Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 225));
        let words = signs.iter().map(|(icon, color, words)| (*icon, *color, words.clone()));
        let facts = facts(row, state).into_iter().map(|(icon, text)| (icon, theme::TEXT_MUTED(), text));
        let floor = image.bottom() - pad - 2.0 * theme::ROW - 2.0 * theme::GAP - theme::GAP_ICON;
        let mut y = image.top() + pad + theme::ICON / 2.0;
        for (icon, color, text) in facts.chain(words) {
            if y > floor {
                break;
            }
            let left = rect.left() + pad;
            icons::paint(ui.painter(), Rect::from_center_size(pos2(left + theme::ICON / 2.0, y), Vec2::splat(theme::ICON)), icon, color);
            let x = left + theme::ICON + theme::GAP_ICON;
            line(ui, pos2(x, y), &text, FontId::proportional(theme::DETAIL), color, rect.right() - pad - x);
            y += theme::ICON + theme::GAP_ICON;
        }
    }

    // Le gros bouton : toujours là en grand format, au survol sur une jaquette.
    let row_top = image.bottom() - pad - theme::ROW;
    let play = if hero {
        Rect::from_min_size(image.min + Vec2::splat(pad), Vec2::splat(theme::ROW_TALL))
    } else {
        Rect::from_min_max(pos2(rect.left() + pad, row_top - theme::GAP - theme::ROW), pos2(rect.right() - pad, row_top - theme::GAP))
    };
    if hero {
        // Détaché de l'image, claire ou sombre.
        ui.painter().rect_filled(play.expand(2.0), theme::RADIUS + 2, theme::BG());
    }
    if hero || on {
        let why = match problem {
            Some(e) => Some(e.message.as_str()),
            None => state.opening.then_some(t!("Déjà ouvert dans Unreal", "Already open in Unreal")),
        };
        if widgets::play(ui, play, open, why) {
            action = Some(Action::Open);
        }
    }
    if on {
        let side = theme::ROW;
        let n = tools.len() as f32;
        // En grand, à droite de l'image ; sinon sous le gros bouton, réparties sur sa largeur.
        let (start, step, y) = if hero {
            (rect.right() - pad - n * side - (n - 1.0) * theme::GAP, side + theme::GAP, image.top() + pad)
        } else {
            (play.left(), (play.width() - side) / (n - 1.0), row_top)
        };
        for (k, (icon, label, a)) in tools.into_iter().enumerate() {
            let at = Rect::from_min_size(pos2(start + k as f32 * step, y), Vec2::splat(side));
            if icons::button(ui, at, icon, label, theme::SURFACE_HI()).clicked() {
                action = Some(a);
            }
        }
    }
    let border = if on { theme::TEXT_MUTED() } else { theme::BORDER() };
    ui.painter().rect_stroke(rect, theme::RADIUS, Stroke::new(1.0, border), StrokeKind::Inside);
    theme::focus_ring(ui.painter(), &resp, rect, theme::RADIUS);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    action
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colonnes_remplissent_la_page() {
        for width in [120.0, 565.0, 906.0, 1162.0, 1800.0] {
            let (w, n) = columns(width, COVER_W);
            let used = w * n as f32 + GAP * (n - 1) as f32;
            assert!(used <= width && width - used < n as f32 + 1.0, "{width} : {n} × {w}");
        }
        assert_eq!(columns(565.0, COVER_W).1, 3);
    }

    #[test]
    fn un_projet_lance_redevient_le_plus_recent() {
        use hub_core::projects::metadata::Metadata;
        let mut l = Library::with(Default::default(), None, None);
        let [new, old, unread] = ["new", "old", "unread"].map(|n| PathBuf::from(format!("/p/{n}.uproject")));
        let at = |s: u64| SystemTime::UNIX_EPOCH + Duration::from_secs(s);
        for (file, s) in [(&new, 200), (&old, 100)] {
            l.infos.insert(file.clone(), Info { metadata: Some(Metadata { size: 1, modified: Some(at(s)), partial: false }), ..Default::default() });
        }
        assert!(l.used(&new) > l.used(&old));
        l.config.launches.extend([(old.clone(), 300), (unread.clone(), 400), (new.clone(), 50)]);
        assert_eq!((l.used(&old), l.used(&new), l.used(&unread)), (Some(at(300)), Some(at(200)), None));
    }

    #[test]
    fn fond_du_dernier_projet_ouvert() {
        use hub_core::projects::{Project, metadata::Metadata};
        let ctx = egui::Context::default();
        let mut l = Library::with(Default::default(), None, None);
        for (name, days) in [("Récent", 1), ("Ancien", 9)] {
            let file = PathBuf::from(format!("/p/{name}.uproject"));
            l.rows.push(Row { project: Project { name: name.into(), file: file.clone(), engine_association: None, problem: None }, engine: Err(hub_core::Error::new("", "")) });
            let modified = Some(std::time::SystemTime::now() - Duration::from_secs(days * 86_400));
            let image = ctx.load_texture(name, egui::ColorImage::filled([1, 1], Color32::RED), Default::default());
            l.infos.insert(file, Info { thumbnail: Some(image), metadata: Some(Metadata { size: 1, modified, partial: false }), ..Default::default() });
        }
        let name = |l: &Library| l.backdrop_project().map(|r| r.project.name.clone());
        assert_eq!(name(&l).as_deref(), Some("Récent"), "rien d'ouvert encore : le dernier modifié");
        let old = l.rows[1].project.file.clone();
        l.config.last_opened = Some(old.clone());
        assert_eq!(name(&l).as_deref(), Some("Ancien"));
        l.backdrop = Some(super::super::Cover { file: old.clone(), job: None, texture: None });
        assert!(!l.backdrop_gone());
        l.config.hidden.insert(old.clone());
        assert!(l.backdrop_gone(), "masqué, il quitte aussi le fond");
        assert_eq!(name(&l).as_deref(), Some("Récent"), "un projet masqué ne se montre pas");
        l.config.hidden.clear();
        l.infos.get_mut(&old).unwrap().thumbnail = None;
        assert_eq!(name(&l).as_deref(), Some("Récent"), "sans image");
        assert!(l.backdrop_gone(), "sans image");
        l.rows.clear();
        assert!(l.backdrop_gone() && name(&l).is_none(), "dossier retiré");
    }
}
