//! Accueil : dernières versions, projets récents, puis tous les projets, en étagères.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use eframe::egui::{self, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2, pos2, vec2};
use hub_core::projects::Kind;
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
const VERSION_W: f32 = 210.0;
const VERSION_H: f32 = 2.0 * theme::ROW + 2.0 * theme::GAP + theme::GAP_TIGHT;
/// Avatar d'une dernière version.
const AVATAR: f32 = 23.0;
/// Bas d'une carte : nom, puis états.
const BAND: f32 = theme::ROW_TALL;
/// Au-delà, les projets ne sont plus vraiment récents.
const RECENT: usize = 10;
const LATEST: usize = 12;
/// Lettres du titre : 30 % de vide en moins entre elles, en part de sa taille.
const TIGHT: f32 = -0.03;
/// Durée du repli de la rangée des versions, en secondes.
const FOLD: f32 = 0.3;
/// Hauteur dont une carte se soulève au survol, et durée, en secondes.
const LIFT: f32 = theme::GAP_ICON;
const LIFT_TIME: f32 = 0.2;
/// Bulle d'état d'une carte survolée.
const BUBBLE: f32 = theme::ICON_BIG;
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
    pub tab: Kind,
    /// Carte survolée à cette image.
    hovered: std::cell::RefCell<Option<PathBuf>>,
    /// Place du ⋯ dont le menu est ouvert, à cette image.
    pub anchor: std::cell::Cell<Option<Rect>>,
    pub filter: Filter,
    pub query: String,
}

impl Home {
    pub fn new(tab: Kind) -> Home {
        Home { tab, ..Default::default() }
    }
}

/// Demandé depuis la rangée des dernières versions.
enum Latest {
    /// Projet et version à voir en grand.
    Open(usize, String),
    Fold,
    /// Choisir ses projets.
    Choose,
}

enum Action {
    /// Aller à la page du projet.
    Show,
    /// Le reste, dans un menu : la place du ⋯, la carte, et la souris s'il vient d'un clic droit.
    More(Rect, egui::Id, Option<Pos2>),
}

/// Ce que montre une carte.
#[derive(Default)]
struct State<'a> {
    kind: Kind,
    name: &'a str,
    signs: Vec<Sign>,
    bubbles: Vec<Sign>,
    /// Version, taille et date, en grand format.
    facts: Vec<(&'static Icon, String)>,
    /// Son image, nette puis sous un verre dépoli.
    images: [Option<&'a egui::TextureHandle>; 2],
    /// Carte dont le menu ⋯ est ouvert.
    menu: Option<egui::Id>,
    /// Elle a un menu ⋯.
    more: bool,
    pinned: bool,
    /// Reprend le focus.
    returning: bool,
}

impl Library {
    fn matches(&self, i: usize, filter: Filter) -> bool {
        let file = &self.rows[i].project.file;
        if Kind::of(file) != self.tab {
            return false;
        }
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

    /// Projets qui ont des versions à montrer dans la rangée.
    pub(super) fn with_versions(&self) -> Vec<usize> {
        (0..self.rows.len()).filter(|&i| self.matches(i, Filter::All) && !self.versions_of(i).is_empty()).collect()
    }

    fn versions_of(&self, i: usize) -> &[Version] {
        let file = &self.rows[i].project.file;
        // La page du projet en sait plus, si elle a été ouverte.
        match self.servers.get(file).and_then(|s| s.state.as_ref()) {
            Some(Ok(Some(o))) => &o.versions,
            _ => self.infos.get(file).map_or(&[], |info| &info.versions),
        }
    }

    /// Dernières versions des projets de la rangée, les plus récentes devant.
    pub(super) fn latest(&self, projects: &[usize]) -> Vec<(usize, Version)> {
        let kept = projects.iter().filter(|&&i| !self.config.latest_hidden.contains(&self.rows[i].project.file));
        let mut all: Vec<(usize, Version)> = kept.flat_map(|&i| self.versions_of(i).iter().map(move |v| (i, v.clone()))).collect();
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
        let online = self.home.filter == Filter::All && !self.online_shown().is_empty();
        if shown.is_empty() && !online {
            self.nothing(ui);
            self.returning = None;
            self.hover(&ctx, None);
            return None;
        }
        let mut next = None;
        let mut asked = None;
        if self.home.filter == Filter::All && self.home.query.trim().is_empty() && !shown.is_empty() {
            let projects = self.with_versions();
            if !projects.is_empty() {
                next = self.latest_versions(ui, &self.latest(&projects));
            }
            asked = self.recent(ui, &shown);
        }
        if !shown.is_empty() {
            asked = ui.push_id("tous", |ui| self.all(ui, &shown)).inner.or(asked);
        }
        let distant = if online { ui.push_id("en ligne", |ui| self.on_github(ui)).inner } else { None };
        self.returning = None;
        let hovered = self.home.hovered.take();
        self.hover(&ctx, hovered);
        if let Some((address, action)) = distant {
            match action {
                Action::Show => return Some(Page::Online(address)),
                Action::More(button, card, at) => self.open_more(&ctx, address.into(), button, card, at),
            }
        }
        match next {
            Some(Latest::Open(i, id)) => {
                let file = self.rows[i].project.file.clone();
                self.open_history(&ctx, &file, id);
                return Some(Page::Project(file));
            }
            Some(Latest::Fold) => {
                let before = self.config.clone();
                self.config.latest_folded ^= true;
                self.save(before);
            }
            Some(Latest::Choose) => self.open_choosing(&ctx),
            None => {}
        }
        let (i, action) = asked?;
        match action {
            Action::Show => return Some(Page::Project(self.rows[i].project.file.clone())),
            Action::More(button, card, at) => {
                let file = self.rows[i].project.file.clone();
                self.open_more(&ctx, file, button, card, at);
            }
        }
        None
    }

    /// Le titre seul sur sa ligne, réduit s'il ne tient pas ; filtres et outils dessous.
    fn header(&mut self, ui: &mut egui::Ui) {
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = GAP;
            let text = match self.tab {
                Kind::Unreal => t!("PROJETS UNREAL ENGINE", "UNREAL ENGINE PROJECTS"),
                Kind::Unity => t!("PROJETS UNITY", "UNITY PROJECTS"),
                Kind::Plain => t!("PROJETS", "PROJECTS"),
            };
            let room = ui.available_width();
            let long = ui.painter().layout_no_wrap(text.to_owned(), theme::title_font(theme::PAGE), theme::TEXT()).size().x;
            let size = (theme::PAGE * (room / long).min(1.0)).floor();
            ui.add(egui::Label::new(RichText::new(text).font(theme::title_font(size)).extra_letter_spacing(TIGHT * size)).extend());
            // Sans la place, les filtres passent sous les outils.
            if room < theme::NARROW_W - 2.0 * theme::EDGE {
                widgets::ends(ui, "outils", theme::ROW, self, |_, _| {}, Library::tools);
                ui.horizontal(|ui| self.filters(ui));
            } else {
                widgets::ends(ui, "outils", theme::ROW, self, Library::filters, Library::tools);
            }
        });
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
        let none = !self.rows.iter().any(|r| r.project.kind() == self.tab);
        let text = match () {
            () if searching => t!("Recherche des projets…", "Looking for projects…").to_owned(),
            () if !self.home.query.trim().is_empty() => t!("Aucun projet ne porte ce nom", "No project has this name").to_owned(),
            () if none && self.tab == Kind::Plain => t!("Aucun autre projet sous Git dans tes dossiers", "No other project under Git in your folders").to_owned(),
            () if none => t!(format!("Aucun projet {} dans tes dossiers", self.tab.editor()), format!("No {} project in your folders", self.tab.editor())),
            () => t!("Tous tes projets sont masqués", "All your projects are hidden").to_owned(),
        };
        let mut add = false;
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * (1.0 - theme::GOLDEN) - theme::GAP_BLOCK).max(theme::GAP_INSET));
            ui.label(RichText::new(text).font(theme::title_font(theme::SECTION)).color(theme::TEXT_MUTED()));
            if none && !searching {
                add = self.add_button(ui, true);
            }
        });
        if add {
            self.pick_dir(ui.ctx());
        }
    }

    /// La rangée des dernières versions : les cartes à gauche, ses boutons à droite.
    fn latest_versions(&self, ui: &mut egui::Ui, list: &[(usize, Version)]) -> Option<Latest> {
        let (mut chosen, mut asked) = (None, None);
        let folded = self.config.latest_folded;
        let open = ui.ctx().animate_bool_with_time_and_easing(egui::Id::unique("dernieres_ouvertes"), !folded, FOLD, egui::emath::easing::cubic_in_out);
        let title = t!("Dernières versions", "Latest versions");
        ui.scope(|ui| {
            // Repliée, elle garde la hauteur d'un bouton.
            let height = egui::lerp(theme::ROW..=VERSION_H, open);
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
            let key = ui.scope_id().with("dernieres");
            let (before, after) = room(ui, key);
            let button = |ui: &mut egui::Ui, column: f32, row: f32, icon, label: &str, on: bool| {
                let at = pos2(rect.right() - theme::ROW - column * (theme::ROW + theme::GAP_ICON), rect.top() + row * (VERSION_H - theme::ROW));
                let place = egui::UiBuilder::new().id_salt(("bouton", column as u8, row as u8)).max_rect(Rect::from_min_size(at, Vec2::splat(theme::ROW)));
                icons::small_button(&mut ui.new_child(place), icon, label, on).clicked()
            };
            let (icon, label) = if folded {
                (&icons::NEXT, t!(format!("{title} : déplier"), format!("{title}: unfold")))
            } else {
                (&icons::UNFOLD, t!(format!("{title} : replier"), format!("{title}: fold")))
            };
            if button(ui, 1.0, 0.0, icon, &label, true) {
                asked = Some(Latest::Fold);
            }
            if button(ui, 0.0, 0.0, &icons::MORE, t!("Choisir les projets", "Choose the projects"), true) {
                asked = Some(Latest::Choose);
            }
            let mut scroll = 0.0;
            if !folded && open >= 1.0 && (before || after) {
                if button(ui, 1.0, 1.0, &icons::BACK, t!("Précédents", "Previous"), before) {
                    scroll = 1.0;
                }
                if button(ui, 0.0, 1.0, &icons::NEXT, t!("Suivants", "Next"), after) {
                    scroll = -1.0;
                }
            }
            let cards = rect.with_max_x(rect.right() - 2.0 * theme::ROW - theme::GAP_ICON - theme::GAP);
            if open < 1.0 {
                // Repliée, elle se déplie d'un clic n'importe où.
                let side = Vec2::splat(theme::ICON_BIG);
                let clock = Rect::from_center_size(pos2(cards.left() + side.x / 2.0, rect.top() + theme::ROW / 2.0), side);
                icons::paint(ui.painter(), clock, &icons::CLOCK, theme::ACCENT().gamma_multiply(1.0 - open));
                let strip = ui.interact(cards, ui.scope_id().with("repliee"), Sense::CLICK).on_hover_text(&label).on_hover_cursor(egui::CursorIcon::PointingHand);
                if folded && strip.clicked() {
                    asked = Some(Latest::Fold);
                }
            }
            if open <= 0.0 {
                return;
            }
            // Repli en cours : les cartes glissent sous le bas du cadre.
            let (width, _) = columns(cards.width(), VERSION_W);
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(cards).id_salt("cartes"));
            child.shrink_clip_rect(rect.expand(theme::GAP_ICON));
            child.multiply_opacity(open);
            strip(&mut child, key, cards.width(), scroll, |ui| {
                if list.is_empty() {
                    ui.label(RichText::new(t!("Aucun projet choisi", "No project chosen")).color(theme::TEXT_MUTED()));
                }
                for (n, (i, v)) in list.iter().enumerate() {
                    let row = &self.rows[*i];
                    if ui.push_id(n, |ui| version(ui, width, &row.project.name, v)).inner {
                        chosen = Some(Latest::Open(*i, v.id.clone()));
                    }
                }
            });
        });
        chosen.or(asked)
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
        shelf(ui, "recents", t!("Projets récents", "Recent projects"), |ui| {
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
        // Du filet de son titre à celui de l'étagère suivante, mesurés à l'écran ; et pas plus large que les cartes.
        let line = |top: f32| top + theme::ROW / 2.0;
        let place = Rect::from_min_max(pos2(list_at.x, line(list_at.y)), pos2(right.min(list_at.x + room), line(ui.cursor().top())));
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
        shelf_title(ui, title, 0.0);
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

    /// Projets du compte GitHub absents de cette machine. Renvoie l'adresse et l'action demandée.
    fn on_github(&self, ui: &mut egui::Ui) -> Option<(String, Action)> {
        let mut asked = None;
        ui.spacing_mut().item_spacing = Vec2::splat(GAP);
        shelf_title(ui, t!("Sur GitHub", "On GitHub"), 0.0);
        let (width, n) = columns(ui.available_width(), COVER_W);
        for line in self.online_shown().chunks(n) {
            ui.horizontal(|ui| {
                for e in line {
                    let owner = &e.project.repository.owner;
                    let place = t!(format!("Sur GitHub, chez {owner}"), format!("On GitHub, by {owner}"));
                    let state = State {
                        kind: self.tab,
                        name: &e.project.name,
                        signs: vec![(&icons::CLOUD, theme::TEXT_MUTED(), place)],
                        images: e.images.as_ref().map(|[sharp, frosted]| [sharp, frosted]).map_or([None; 2], |i| i.map(Some)),
                        menu: self.menu_card(ui.ctx()),
                        more: true,
                        returning: self.returning.as_deref() == Some(Path::new(e.address())),
                        ..Default::default()
                    };
                    let (action, hovered, anchor) = ui.push_id(e.address(), |ui| card(ui, &state, width, false)).inner;
                    if hovered {
                        *self.home.hovered.borrow_mut() = Some(e.address().into());
                    }
                    if anchor.is_some() {
                        self.home.anchor.set(anchor);
                    }
                    if let Some(a) = action {
                        asked = Some((e.address().to_owned(), a));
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
        let info = self.infos.get(file);
        let state = State {
            kind: row.project.kind(),
            name: &row.project.name,
            signs: signs(row, info),
            bubbles: bubbles(info),
            facts: if hero { facts(row, info, self.used(file)) } else { Vec::new() },
            images: [info.and_then(|i| i.thumbnail.as_ref()), info.and_then(|i| i.frosted.as_ref())],
            menu: self.menu_card(ui.ctx()),
            more: true,
            pinned: self.config.pinned.contains(file),
            returning: focus && self.returning.as_ref() == Some(file),
        };
        let (action, hovered, anchor) = ui.push_id(file, |ui| card(ui, &state, width, hero)).inner;
        if anchor.is_some() {
            self.home.anchor.set(anchor);
        }
        if hovered {
            *self.home.hovered.borrow_mut() = Some(file.clone());
        }
        action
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
fn shelf_title(ui: &mut egui::Ui, title: &str, right: f32) {
    ui.horizontal(|ui| {
        ui.set_min_height(theme::ROW);
        ui.spacing_mut().item_spacing.x = theme::GAP;
        ui.label(RichText::new(title).font(theme::title_font(theme::SECTION)));
        let end = ui.max_rect().right() - right;
        ui.painter().hline(ui.cursor().left() + theme::GAP_ICON..=end, ui.max_rect().center().y, Stroke::new(1.0, theme::TEXT().gamma_multiply(0.12)));
    });
}

/// Reste-t-il des cartes avant et après ce que montre la rangée ?
fn room(ui: &egui::Ui, key: egui::Id) -> (bool, bool) {
    ui.data(|d| d.get_temp(key)).unwrap_or_default()
}

/// Rangée de cartes qui défile sur le côté. `scroll` : 1 vers la gauche, -1 vers la droite. Renvoie sa hauteur.
fn strip(ui: &mut egui::Ui, key: egui::Id, width: f32, scroll: f32, body: impl FnOnce(&mut egui::Ui)) -> f32 {
    // Plus large que la page de la place de l'anneau de focus, que la zone couperait.
    const RING: f32 = 4.0;
    let area = Rect::from_min_size(ui.cursor().min, vec2(width, ui.available_height())).expand2(vec2(RING, 0.0));
    let mut wide = ui.new_child(egui::UiBuilder::new().max_rect(area).id_salt((key, "rangee")));
    let out = egui::ScrollArea::horizontal().id_salt(key).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(&mut wide, |ui| {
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
    let at = out.state.clamped_offset().x;
    let now = (at > 0.5, at + out.inner_rect.width() < out.content_size.x - 0.5);
    if now != room(ui, key) {
        ui.data_mut(|d| d.insert_temp(key, now));
        ui.ctx().request_repaint();
    }
    out.content_size.y
}

/// Étagère : titre, flèches s'il y a de quoi défiler, et cartes.
fn shelf(ui: &mut egui::Ui, id: &str, title: &str, body: impl FnOnce(&mut egui::Ui)) {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = GAP;
        let key = ui.scope_id().with((id, "place"));
        let (before, after) = room(ui, key);
        let arrows = before || after;
        let (top, width) = (ui.cursor().min, ui.available_width());
        shelf_title(ui, title, if arrows { 2.0 * theme::ROW + 2.0 * theme::GAP } else { 0.0 });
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
        let start = ui.cursor().min;
        let height = strip(ui, key, width, scroll, body);
        ui.advance_cursor_after_rect(Rect::from_min_size(start, vec2(width, height)));
    });
}

/// Texte d'une ligne, coupé à `width`.
fn line(ui: &egui::Ui, at: egui::Pos2, text: &str, font: FontId, color: Color32, width: f32) {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(0.0));
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(at - vec2(0.0, galley.size().y / 2.0), galley, color);
}

/// Logo du moteur, ou de Git sans moteur (Jason Long, CC BY 3.0). Marques d'Epic Games et d'Unity Technologies, ici pour
/// désigner leurs projets.
pub fn logo(p: &egui::Painter, rect: Rect, kind: Kind, color: Color32) {
    let file: &[u8] = match kind {
        Kind::Unreal => include_bytes!("../../assets/unreal.png"),
        Kind::Unity => include_bytes!("../../assets/unity.png"),
        Kind::Plain => include_bytes!("../../assets/git.png"),
    };
    let key = egui::Id::unique(("logo", kind));
    let texture = p.ctx().data(|d| d.get_temp::<egui::TextureHandle>(key)).unwrap_or_else(|| {
        // Blanc sur fond transparent : la couleur vient au dessin.
        let image = image::load_from_memory(file).expect("image livrée avec l'app").to_rgba8();
        let size = [image.width() as usize, image.height() as usize];
        let options = egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR };
        let texture = p.ctx().load_texture(kind.editor(), egui::ColorImage::from_rgba_unmultiplied(size, &image), options);
        p.ctx().data_mut(|d| d.insert_temp(key, texture.clone()));
        texture
    });
    p.image(texture.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), color);
}

/// Image qui remplit `rect`, ou le logo du moteur sur fond noir.
pub(super) fn picture(p: &egui::Painter, rect: Rect, radius: CornerRadius, image: Option<&egui::TextureHandle>, kind: Kind) {
    match image {
        Some(t) => _ = p.add(egui::epaint::RectShape::filled(rect, radius, Color32::WHITE).with_texture(t.id(), cover_uv(t.size_vec2(), rect.size()))),
        None => {
            p.rect_filled(rect, radius, Color32::BLACK);
            let side = (rect.size().min_elem() * (1.0 - theme::GOLDEN)).round();
            logo(p, Rect::from_center_size(rect.center(), Vec2::splat(side)), kind, theme::TEXT());
        }
    }
}

const TOP: CornerRadius = CornerRadius { nw: theme::RADIUS, ne: theme::RADIUS, sw: 0, se: 0 };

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
        p.rect_filled(rect, theme::RADIUS, theme::SURFACE());
        p.rect_stroke(rect, theme::RADIUS, Stroke::new(1.0, if on { theme::TEXT() } else { theme::BORDER() }), StrokeKind::Inside);
        theme::focus_ring(p, &resp, rect, theme::RADIUS);
        // Barre du haut : l'avatar, le projet, la provenance et la date.
        let bar = rect.shrink(1.0).with_max_y(rect.top() + 1.0 + AVATAR + 2.0 * theme::GAP_ICON);
        let author = v.author.trim();
        let (left, right, y) = (rect.left() + theme::GAP, rect.right() - theme::GAP, bar.center().y);
        versions::author_badge(p, pos2(left + AVATAR / 2.0, y), AVATAR / 2.0, author, &v.email);
        let small = FontId::proportional(theme::DETAIL);
        let mut end = p.text(pos2(right, y), egui::Align2::RIGHT_CENTER, &date, small, theme::TEXT_MUTED()).left() - theme::GAP_ICON;
        // D'où elle vient, si elle n'est pas des deux côtés.
        if let Some((icon, color, _)) = versions::place(v.place) {
            icons::paint(p, Rect::from_center_size(pos2(end - theme::ICON / 2.0, y), Vec2::splat(theme::ICON)), icon, color);
            end -= theme::ICON + theme::GAP_ICON;
        }
        let x = left + AVATAR + theme::GAP;
        line(ui, pos2(x, y), project, theme::title_font(theme::DETAIL), theme::TEXT(), end - x);
        // Dessous, le message seul, sur toute la place à la même marge des quatre côtés. La personne est dans la bulle.
        let place = rect.with_min_y(bar.bottom()).shrink(theme::GAP);
        let mut job = egui::text::LayoutJob::simple(v.message.trim().to_owned(), FontId::proportional(theme::DETAIL), theme::TEXT(), place.width());
        job.wrap.max_rows = 2;
        p.galley(place.min, p.layout_job(job), theme::TEXT());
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
fn signs(row: &Row, info: Option<&Info>) -> Vec<Sign> {
    let mut list = Vec::new();
    if let Some(e) = row.problem() {
        list.push((&icons::WARNING, theme::DANGER(), e.message.clone()));
    }
    let git: Option<&Result<Option<vcs::Status>>> = info.and_then(|i| i.git.as_ref());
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
                let up = info.is_some_and(|i| i.checked) && s.compared;
                list.push((&icons::CHECK, theme::TEXT_MUTED(), if up { t!("À jour", "Up to date") } else { t!("Aucun changement local", "No local change") }.to_owned()));
            }
        }
    }
    list
}

/// Bulles du survol : crayon rouge, il reste à envoyer ; coche violette, il y a à récupérer ; grise, rien des deux.
/// Une par état, avec ses mots. Vide sans Git.
fn bubbles(info: Option<&Info>) -> Vec<Sign> {
    let Some(Ok(Some(s))) = info.and_then(|i| i.git.as_ref()) else { return Vec::new() };
    let mut list = Vec::new();
    if s.changed || s.unsent {
        let words = match (s.changed, s.unsent) {
            (true, true) => t!("Changements et versions à envoyer", "Changes and versions to send"),
            (true, false) => t!("Changements à envoyer", "Changes to send"),
            _ => t!("Versions à envoyer", "Versions to send"),
        };
        list.push((&icons::PENCIL, theme::UNSENT(), words.to_owned()));
    }
    if s.incoming {
        list.push((&icons::CHECK, theme::BEHIND(), t!("Nouveautés à récupérer", "News to get").to_owned()));
    }
    if list.is_empty() {
        let up = info.is_some_and(|i| i.checked) && s.compared;
        list.push((&icons::CHECK, theme::TEXT_FAINT(), if up { t!("À jour", "Up to date") } else { t!("Rien à envoyer", "Nothing to send") }.to_owned()));
    }
    list
}

/// Version du moteur, taille, date.
pub(super) fn facts(row: &Row, info: Option<&Info>, used: Option<SystemTime>) -> Vec<(&'static Icon, String)> {
    let mut list = Vec::new();
    if let Ok(engine) = &row.engine {
        list.push((&icons::CUBE, engine.version.to_string()));
    }
    if let Some(m) = info.and_then(|i| i.metadata) {
        list.push((&icons::DISK, if m.partial { format!("≥ {}", size(m.size)) } else { size(m.size) }));
    }
    list.extend(used.map(|d| (&icons::CLOCK, ago(since(d)))));
    list
}

/// Un projet : l'action demandée, vrai s'il est survolé, et la place de son ⋯ si son menu est ouvert.
fn card(ui: &mut egui::Ui, state: &State, width: f32, hero: bool) -> (Option<Action>, bool, Option<Rect>) {
    let mut action = None;
    let (rect, resp) = ui.allocate_exact_size(vec2(width, COVER_H), Sense::click());
    if state.returning {
        resp.request_focus();
    }
    // Un focus demandé ici n'est pas annoncé par `gained_focus`.
    if state.returning || resp.gained_focus() {
        ui.scroll_to_rect(rect.expand(4.0), None);
    }
    // Un menu ouvert : ce clic ne fait que le fermer.
    if resp.clicked() && !egui::Popup::is_any_open(ui.ctx()) {
        action = Some(Action::Show);
    }
    let State { signs, name, .. } = state;
    let words: Vec<&str> = signs.iter().map(|s| s.2.as_str()).collect();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, format!("{name}, {}", words.join(", "))));
    if !ui.is_rect_visible(rect) {
        return (action, false, None);
    }

    let more = t!("Autres actions", "More actions");
    // Elle reste levée tant que son bouton a le focus ou que son menu est ouvert.
    let inside = resp.has_focus() || ui.memory(|m| m.focused()) == Some(ui.scope_id().with(more)) || state.menu == Some(resp.id);
    let on = inside || (ui.rect_contains_pointer(rect) && !egui::Popup::is_any_open(ui.ctx()));
    // Survolée, elle se soulève comme une carte à jouer. Sa place, elle, ne bouge pas : la souris ne la perd pas.
    let up = ui.ctx().animate_bool_with_time_and_easing(ui.scope_id().with("levee"), on, LIFT_TIME, egui::emath::easing::cubic_in_out);
    let rect = rect.translate(vec2(0.0, -LIFT * up));
    if up > 0.0 {
        let shadow = egui::Shadow { offset: [0, 8], blur: 21, spread: 0, color: Color32::from_black_alpha((160.0 * up) as u8) };
        // La rangée la couperait net sous la carte.
        let clip = ui.clip_rect();
        ui.painter().with_clip_rect(clip.with_max_y(clip.bottom() + theme::GAP_BLOCK)).add(shadow.as_shape(rect, theme::RADIUS));
    }

    let p = ui.painter();
    p.rect_filled(rect, theme::RADIUS, theme::SURFACE());
    let image = rect.with_max_y(rect.bottom() - BAND);
    match state.images {
        [Some(sharp), Some(frosted)] => {
            // L'image occupe toute la carte ; le bas la montre à travers un verre.
            let part = |t: &egui::TextureHandle, area: Rect, radius: CornerRadius| {
                let uv = cover_uv(t.size_vec2(), rect.size());
                let at = |y: f32| uv.top() + uv.height() * (y - rect.top()) / rect.height();
                let uv = Rect::from_min_max(pos2(uv.left(), at(area.top())), pos2(uv.right(), at(area.bottom())));
                p.add(egui::epaint::RectShape::filled(area, radius, Color32::WHITE).with_texture(t.id(), uv));
            };
            let round = theme::RADIUS;
            part(sharp, rect.with_max_y(image.bottom()), TOP);
            part(frosted, rect.with_min_y(image.bottom()), CornerRadius { nw: 0, ne: 0, sw: round, se: round });
        }
        [sharp, _] => picture(p, image, TOP, sharp, state.kind),
    }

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
        for (icon, text) in state.facts.iter().rev() {
            let text = ui.painter().layout_no_wrap(text.clone(), FontId::proportional(theme::DETAIL), theme::TEXT());
            let left = right - text.size().x - theme::GAP_ICON - theme::ICON;
            if left < x {
                break;
            }
            icons::paint(ui.painter(), Rect::from_center_size(pos2(left + theme::ICON / 2.0, two), Vec2::splat(theme::ICON)), icon, theme::TEXT_MUTED());
            ui.painter().galley(pos2(right - text.size().x, two - text.size().y / 2.0), text, theme::TEXT());
            right = left - theme::GAP;
        }
    }
    let dots = Rect::from_min_size(pos2(rect.right() - pad - theme::ROW, image.top() + pad), Vec2::splat(theme::ROW));
    let whole = ui.opacity();
    ui.multiply_opacity(up);
    if up > 0.0 {
        let mut at = Rect::from_min_size(pos2(rect.left() + pad, image.bottom() - pad - BUBBLE), Vec2::splat(BUBBLE));
        for (n, (icon, color, tip)) in state.bubbles.iter().enumerate() {
            let p = ui.painter();
            p.circle(at.center(), BUBBLE / 2.0, *color, Stroke::new(2.0, theme::BG()));
            icons::paint(p, Rect::from_center_size(at.center(), Vec2::splat(theme::ICON)), icon, theme::BG());
            ui.interact(at, ui.scope_id().with(("bulle", n)), Sense::hover()).on_hover_text(tip);
            at = at.translate(vec2(BUBBLE + theme::GAP_ICON, 0.0));
        }
        if state.more && icons::button(ui, dots, &icons::MORE, more, theme::SURFACE_HI()).clicked() {
            action = Some(Action::More(dots, resp.id, None));
        }
    }
    if state.more && resp.secondary_clicked() {
        action = Some(Action::More(dots, resp.id, resp.interact_pointer_pos()));
    }
    ui.set_opacity(whole);
    theme::focus_ring(ui.painter(), &resp, rect, theme::RADIUS);
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    (action, on, (state.menu == Some(resp.id)).then_some(dots))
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
    fn une_bulle_par_etat() {
        let colors = |changed: bool, unsent: bool, incoming: bool| {
            let status = vcs::Status { changed, unsent, incoming, ..Default::default() };
            let info = Info { git: Some(Ok(Some(status))), ..Default::default() };
            bubbles(Some(&info)).into_iter().map(|(_, c, _)| c).collect::<Vec<_>>()
        };
        let (red, violet, gray) = (theme::UNSENT(), theme::BEHIND(), theme::TEXT_FAINT());
        assert_eq!(colors(true, false, false), [red]);
        assert_eq!(colors(false, true, false), [red]);
        assert_eq!(colors(false, false, true), [violet]);
        assert_eq!(colors(true, true, true), [red, violet]);
        assert_eq!(colors(false, false, false), [gray]);
        let info = Info { git: Some(Ok(None)), ..Default::default() };
        assert!(bubbles(Some(&info)).is_empty(), "sans Git");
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
