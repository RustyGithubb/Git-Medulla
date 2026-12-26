//! Réservations d'un projet en équipe : qui travaille sur quoi, réserver, libérer. Un état par projet.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui::{self, Rect, RichText, Sense, Vec2, pos2, vec2};
use hub_core::vcs::{self, Failure, Kind, Operation, Reservation, Reservations};

use super::receiving::{FOOT, LIST_HEAD, Line, big, centre, foot_line, head, rows};
use super::{Library, ago, project::since};
use crate::overlay::{Panel, large_area};
use crate::{icons, theme, widgets};

/// En revenant sur un projet, la liste n'est redemandée qu'après ce délai.
const FRESH: Duration = Duration::from_secs(60);

#[derive(Default)]
struct Booked {
    known: Option<Reservations>,
    running: Option<(Operation<Reservations>, What)>,
    failure: Option<Failure>,
    /// L'échec vient d'une action : relire la liste ne l'efface pas.
    acted: bool,
    /// À redemander dès que le projet est libre.
    wanted: bool,
    tried: Option<Instant>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum What {
    List,
    Reserve,
    Release,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Filter {
    #[default]
    All,
    Mine,
    Team,
}

pub(super) struct Reserving {
    pub panel: Panel,
    file: PathBuf,
    projects: HashMap<PathBuf, Booked>,
    query: String,
    filter: Filter,
    /// Assets cochés du projet montré.
    checked: HashSet<PathBuf>,
    /// Libérer ce qui est à quelqu'un d'autre : question posée.
    confirm: bool,
}

enum Do {
    Refresh,
    Reserve(Vec<PathBuf>),
    Release(Vec<String>, bool),
    Ask,
    Keep,
    Cancel,
    Receive,
    Send,
    Setup,
    Account,
    Close,
}

impl Default for Reserving {
    fn default() -> Self {
        Reserving {
            panel: Panel::new("reservations"),
            file: PathBuf::new(),
            projects: HashMap::new(),
            query: String::new(),
            filter: Filter::All,
            checked: HashSet::new(),
            confirm: false,
        }
    }
}

impl Reserving {
    pub fn busy(&self, file: &Path) -> bool {
        self.projects.get(file).is_some_and(|b| b.running.is_some())
    }

    /// Une simple lecture laisse la place à ce que l'utilisateur demande ; elle sera refaite après.
    pub fn give_way(&mut self, file: &Path) {
        if let Some(b) = self.projects.get_mut(file)
            && b.running.as_ref().is_some_and(|(_, what)| *what == What::List)
        {
            (b.running, b.wanted) = (None, true);
        }
    }

    pub fn check(&mut self, assets: &[PathBuf]) {
        self.checked.extend(assets.iter().cloned());
    }

    pub fn cancel(&self) {
        self.projects.values().filter_map(|b| b.running.as_ref()).for_each(|(op, _)| op.cancel());
    }

    /// Dernière liste connue, si le projet est en équipe ou a encore des réservations.
    pub fn list(&self, file: &Path) -> Option<&[Reservation]> {
        let known = self.projects.get(file)?.known.as_ref()?;
        (!known.assets.is_empty() || !known.list.is_empty()).then_some(&known.list)
    }

    /// Fichiers de `files` réservés par quelqu'un d'autre.
    pub fn taken<'a>(&'a self, file: &Path, files: &HashSet<&Path>) -> Vec<&'a Reservation> {
        self.list(file).unwrap_or_default().iter().filter(|r| !r.mine && files.contains(r.path.as_path())).collect()
    }

    /// Réservations de ce compte parmi `files`.
    pub fn mine(&self, file: &Path, files: &[PathBuf]) -> Vec<String> {
        self.list(file).unwrap_or_default().iter().filter(|r| r.mine && files.contains(&r.path)).map(|r| r.id.clone()).collect()
    }

    /// Échec de la dernière action, pas d'une simple lecture.
    pub fn failure(&self, file: &Path) -> Option<&Failure> {
        self.projects.get(file).filter(|b| b.acted)?.failure.as_ref()
    }
}

/// « Camille », ou « quelqu'un » si le serveur ne le dit pas.
pub(super) fn owner(r: &Reservation) -> &str {
    if r.owner.is_empty() { t!("quelqu'un", "someone") } else { &r.owner }
}

impl Library {
    pub fn reserving_open(&self) -> bool {
        self.reserving.panel.is_open()
    }

    pub(super) fn open_reserving(&mut self, ctx: &egui::Context, file: &Path) {
        let r = &mut self.reserving;
        if r.file != file {
            r.checked.clear();
            r.query.clear();
            r.filter = Filter::All;
        }
        (r.file, r.confirm) = (file.to_path_buf(), false);
        if let Some(b) = r.projects.get_mut(file) {
            b.failure = None;
        }
        if !r.panel.is_open() {
            r.panel.toggle(ctx);
        }
        self.want_reservations(file, false);
        ctx.request_repaint();
    }

    /// Demande la liste. `now` : même si elle vient d'être lue.
    pub(super) fn want_reservations(&mut self, file: &Path, now: bool) {
        let b = self.reserving.projects.entry(file.to_path_buf()).or_default();
        b.wanted |= now || b.tried.is_none_or(|t| t.elapsed() >= FRESH);
    }

    pub(super) fn update_reserving(&mut self, ctx: &egui::Context) {
        for file in self.reserving.projects.keys().cloned().collect::<Vec<_>>() {
            let Some(b) = self.reserving.projects.get_mut(&file) else { continue };
            if let Some((op, what)) = &mut b.running {
                let what = *what;
                let Some(done) = op.poll() else { continue };
                b.running = None;
                match done {
                    Ok(known) => {
                        // Libérés, pris, ou plus dans le projet : à ne pas garder cochés.
                        if self.reserving.file == file && what != What::List {
                            self.reserving.checked.clear();
                        }
                        b.known = Some(known);
                        if what != What::List || !b.acted {
                            b.failure = None;
                        }
                    }
                    Err(f) if f.kind == Kind::Cancelled => {}
                    // Un autre outil tient le projet : la prochaine lecture suffira.
                    Err(f) if f.kind == Kind::Busy && what == What::List => {}
                    Err(_) if what == What::List && b.acted && b.failure.is_some() => {}
                    Err(f) => {
                        // Quelqu'un a été plus rapide, ou la réponse s'est perdue : la liste est à relire.
                        b.acted = what != What::List;
                        b.wanted = b.acted;
                        b.failure = Some(f);
                    }
                }
                if self.docs.as_ref().is_some_and(|d| d.project == file) {
                    self.enter_server(ctx, &file);
                }
                continue;
            }
            if !b.wanted {
                continue;
            }
            // Le reste d'abord : lecture du dépôt, vérification du serveur, échanges.
            let server = self.servers.get(&file);
            let ready = server.is_some_and(|s| s.reading.is_none() && !s.checking() && matches!(&s.state, Some(Ok(Some(o))) if o.remote));
            if ready && !self.held(&file) {
                self.start_reserving(ctx, &file, What::List, vcs::reservations);
            }
        }
    }

    fn start_reserving(
        &mut self,
        ctx: &egui::Context,
        file: &Path,
        what: What,
        start: impl FnOnce(&Path, vcs::Token, Box<dyn Fn() + Send>) -> Result<Operation<Reservations>, Failure>,
    ) {
        let Some(dir) = file.parent() else { return };
        let notify = ctx.clone();
        let started = start(dir, self.token(false), Box::new(move || notify.request_repaint()));
        let b = self.reserving.projects.entry(file.to_path_buf()).or_default();
        (b.wanted, b.tried) = (false, Some(Instant::now()));
        match started {
            Ok(op) => {
                if what != What::List {
                    b.failure = None;
                }
                b.running = Some((op, what));
            }
            Err(f) => (b.failure, b.acted) = (Some(f), what != What::List),
        }
    }

    /// Réserver et libérer passent avant une simple lecture.
    pub(super) fn make_room(&mut self, file: &Path) -> bool {
        self.reserving.give_way(file);
        if let Some(server) = self.servers.get_mut(file).filter(|s| s.checking()) {
            server.cancel();
            (server.check, server.tried) = (None, None);
        }
        !self.held(file)
    }

    pub(super) fn release(&mut self, ctx: &egui::Context, file: &Path, ids: Vec<String>, force: bool) {
        if self.make_room(file) {
            self.start_reserving(ctx, file, What::Release, |dir, token, notify| vcs::release(dir, ids, force, token, notify));
        }
    }

    pub fn show_reserving(&mut self, ctx: &egui::Context) {
        let file = self.reserving.file.clone();
        let mut panel = std::mem::replace(&mut self.reserving.panel, Panel::new("reservations"));
        let name = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        // Un autre échange tient le projet.
        let held = self.receiving.busy(&file) || self.sending.busy(&file) || self.configuring.busy(&file) || self.branching.busy(&file) || self.plugging.busy(&file);
        let mut action = None;
        let r = &mut self.reserving;
        // Échap répond « Ne rien changer », puis vide la recherche, avant de fermer le panneau.
        if (r.confirm || !r.query.is_empty()) && panel.is_open() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) && !std::mem::take(&mut r.confirm) {
            r.query.clear();
        }
        panel.show(ctx, large_area, |ui, bottom, _| {
            if head(ui, &name, t!("Réservations", "Reservations")) {
                action = Some(Do::Close);
            }
            let Some(b) = r.projects.get(&file) else { return };
            let mut view = View { query: &mut r.query, filter: &mut r.filter, checked: &mut r.checked, confirm: r.confirm };
            let asked = body(ui, b, &mut view, bottom - FOOT);
            foot_line(ui);
            action = foot(ui, b, &view, held).or(asked).or(action.take());
        });
        self.reserving.panel = panel;
        let mut close = false;
        match action {
            Some(Do::Refresh) => {
                if let Some(b) = self.reserving.projects.get_mut(&file) {
                    b.failure = None;
                }
                self.want_reservations(&file, true);
                ctx.request_repaint();
            }
            Some(Do::Reserve(files)) => {
                if self.make_room(&file) {
                    self.start_reserving(ctx, &file, What::Reserve, |dir, token, notify| vcs::reserve(dir, files, token, notify));
                }
            }
            Some(Do::Release(ids, force)) => {
                self.reserving.confirm = false;
                self.release(ctx, &file, ids, force);
            }
            Some(Do::Ask) => self.reserving.confirm = true,
            Some(Do::Keep) => self.reserving.confirm = false,
            Some(Do::Cancel) => {
                if let Some((op, _)) = self.reserving.projects.get(&file).and_then(|b| b.running.as_ref()) {
                    op.cancel();
                }
            }
            // Un seul panneau à la fois : celui-ci laisse la place.
            Some(Do::Receive) => {
                close = true;
                self.open_receiving(ctx, &file);
            }
            Some(Do::Send) => {
                close = true;
                self.open_sending(ctx, &file);
            }
            Some(Do::Setup) => {
                close = true;
                self.open_setup(ctx, &file);
            }
            Some(Do::Account) => (close, self.wants_account) = (true, true),
            Some(Do::Close) => close = true,
            None => {}
        }
        if close {
            self.reserving.panel.close(ctx);
        }
    }
}

struct View<'a> {
    query: &'a mut String,
    filter: &'a mut Filter,
    checked: &'a mut HashSet<PathBuf>,
    confirm: bool,
}

/// Une ligne du panneau : un asset, et sa réservation s'il en a une.
struct Item<'a> {
    path: &'a Path,
    booked: Option<&'a Reservation>,
}

/// Les miennes, celles des autres, puis ce qui est libre.
fn items(known: &Reservations) -> Vec<Item<'_>> {
    let booked: HashSet<&Path> = known.list.iter().map(|r| r.path.as_path()).collect();
    let part = |mine: bool| known.list.iter().filter(move |r| r.mine == mine).map(|r| Item { path: &r.path, booked: Some(r) });
    let free = known.assets.iter().filter(|a| !booked.contains(a.as_path())).map(|a| Item { path: a, booked: None });
    part(true).chain(part(false)).chain(free).collect()
}

/// Ce que donnent les lignes cochées : à réserver, à moi, aux autres.
fn split<'a>(known: &'a Reservations, checked: &HashSet<PathBuf>) -> (Vec<PathBuf>, Vec<&'a Reservation>, Vec<&'a Reservation>) {
    let (mine, others): (Vec<_>, Vec<_>) = known.list.iter().filter(|r| checked.contains(&r.path)).partition(|r| r.mine);
    let free = known.assets.iter().filter(|a| checked.contains(*a) && !known.list.iter().any(|r| r.path == **a)).cloned().collect();
    (free, mine, others)
}

fn body(ui: &mut egui::Ui, b: &Booked, view: &mut View, bottom: f32) -> Option<Do> {
    let mut action = None;
    ui.spacing_mut().item_spacing.y = theme::GAP_INSET;
    if let Some(f) = &b.failure {
        failed(ui, f, &mut action);
    }
    let Some(known) = &b.known else {
        if b.failure.is_none() {
            centre(ui, bottom, |ui| {
                ui.add(egui::Spinner::new().size(theme::ICON_BIG));
                ui.label(RichText::new(t!("Lecture des réservations…", "Reading the reservations…")).font(theme::title_font(theme::SECTION)));
            });
        }
        return action;
    };
    if let Some(f) = &known.offline {
        let d = ago(since(known.known));
        let text = t!(format!("Liste vue {d}. Réserver demande le réseau."), format!("List seen {d}. Reserving needs the network."));
        widgets::banner(ui, &icons::CLOUD, theme::ACCENT(), t!("Hors ligne", "Offline"), &text, |ui| {
            if ui.button(t!("Réessayer", "Try again")).clicked() {
                action = Some(Do::Refresh);
            }
            widgets::error_detail(ui, &f.error);
        });
    }
    let all = items(known);
    if all.is_empty() {
        centre(ui, bottom, |ui| {
            big(ui, &icons::BOOKMARK, t!("Rien à réserver", "Nothing to reserve"));
            ui.label(
                RichText::new(t!("Réserver sert en équipe : active le mode équipe du projet.", "Reserving is for teams: turn on the project's team mode."))
                    .color(theme::TEXT_MUTED()),
            );
            if ui.button(t!("Vérifier la configuration", "Check the setup")).clicked() {
                action = Some(Do::Setup);
            }
        });
        return action;
    }
    if view.confirm {
        let (_, _, others) = split(known, view.checked);
        if !others.is_empty() {
            confirm(ui, &others, &mut action);
        }
    }
    let mine = known.list.iter().filter(|r| r.mine).count();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(theme::GAP);
        for (filter, icon, label, n) in [
            (Filter::All, &icons::CUBE, t!("Tous les assets", "All assets"), all.len()),
            (Filter::Mine, &icons::BOOKMARK, t!("Les miennes", "Mine"), mine),
            (Filter::Team, &icons::PERSON, t!("Celles de l'équipe", "The team's"), known.list.len() - mine),
        ] {
            if widgets::chip(ui, icon, n, label, *view.filter == filter).clicked() {
                *view.filter = filter;
            }
        }
        let width = (ui.available_width() - theme::ROW - theme::GAP).clamp(144.0, 288.0);
        widgets::search_field(ui, view.query, width, t!("Rechercher un asset (Ctrl+F)", "Search an asset (Ctrl+F)"));
        if icons::small_button(ui, &icons::REFRESH, t!("Relire la liste", "Read the list again"), b.running.is_none()).clicked() {
            action = Some(Do::Refresh);
        }
    });
    let query = view.query.trim().to_lowercase();
    let shown: Vec<&Item> = all
        .iter()
        .filter(|i| match *view.filter {
            Filter::All => true,
            Filter::Mine => i.booked.is_some_and(|r| r.mine),
            Filter::Team => i.booked.is_some_and(|r| !r.mine),
        })
        .filter(|i| query.is_empty() || i.path.to_string_lossy().to_lowercase().contains(&query) || i.booked.is_some_and(|r| r.owner.to_lowercase().contains(&query)))
        .collect();
    if shown.is_empty() {
        let text = match *view.filter {
            _ if !query.is_empty() => t!("Aucun asset ne correspond", "No matching asset"),
            Filter::Mine => t!("Tu n'as rien réservé", "You reserved nothing"),
            _ => t!("Personne n'a rien réservé", "Nobody reserved anything"),
        };
        ui.label(RichText::new(text).color(theme::TEXT_MUTED()));
        return action;
    }
    let height = (bottom - ui.cursor().top() - LIST_HEAD / 2.0).max(120.0);
    let clicked = rows(ui, "reservations", shown.len(), height, |i| {
        let item = shown[i];
        let (icon, state) = match item.booked {
            None => (&icons::CUBE, String::new()),
            Some(r) => {
                let who = if r.mine { t!("Par toi", "By you") } else { owner(r) };
                let when = r.since.map(|d| format!(" · {}", ago(since(d)))).unwrap_or_default();
                (if r.mine { &icons::BOOKMARK } else { &icons::PERSON }, format!("{who}{when}"))
            }
        };
        Line { checked: Some(view.checked.contains(item.path)), ..Line::new(icon, item.path, state) }
    });
    if let Some(i) = clicked {
        let path = shown[i].path;
        if !view.checked.remove(path) {
            view.checked.insert(path.to_path_buf());
        }
        // La question portait sur un autre choix.
        action = Some(Do::Keep);
    }
    action
}

fn confirm(ui: &mut egui::Ui, others: &[&Reservation], action: &mut Option<Do>) {
    let mut names: Vec<&str> = others.iter().map(|r| owner(r)).collect();
    names.sort_unstable();
    names.dedup();
    let who = names.join(", ");
    let title = match others {
        [one] => {
            let file = one.path.file_name().unwrap_or_default().to_string_lossy();
            t!(format!("Libérer « {file} », réservé par {who} ?"), format!("Release “{file}”, reserved by {who}?"))
        }
        _ => t!(format!("Libérer {} assets réservés par {who} ?", others.len()), format!("Release {} assets reserved by {who}?", others.len())),
    };
    let text = t!(format!("Le travail pas encore envoyé de {who} pourrait se perdre. Demande-lui d'abord."), format!("Work that {who} has not sent yet could be lost. Ask first."));
    widgets::banner(ui, &icons::WARNING, theme::DANGER(), &title, &text, |ui| {
        ui.horizontal(|ui| {
            if ui.button(t!("Ne rien changer", "Change nothing")).clicked() {
                *action = Some(Do::Keep);
            }
            if widgets::danger(ui, &icons::BOOKMARK, t!("Libérer quand même", "Release anyway"), true).clicked() {
                *action = Some(Do::Release(others.iter().map(|r| r.id.clone()).collect(), true));
            }
        });
    });
}

fn failed(ui: &mut egui::Ui, f: &Failure, action: &mut Option<Do>) {
    let title = match f.kind {
        Kind::Offline => t!("Hors ligne", "Offline"),
        Kind::Denied => t!("Serveur : accès refusé", "Server: access denied"),
        Kind::Account => t!("Compte à vérifier", "Check your account"),
        Kind::MissingLfs => t!("Git LFS est absent de cette machine", "Git LFS is missing on this computer"),
        Kind::Outdated => t!("Version d'ici périmée", "Your version is out of date"),
        Kind::Unsent => t!("À envoyer d'abord", "Send first"),
        _ => t!("Réservations : ça n'a pas marché", "Reservations: that did not work"),
    };
    // « … est déjà réservé par Camille » dit tout.
    let (title, text) = if f.kind == Kind::Taken { (f.error.message.as_str(), "") } else { (title, f.error.message.as_str()) };
    widgets::banner(ui, &icons::WARNING, theme::DANGER(), title, text, |ui| {
        ui.horizontal(|ui| {
            let (label, to) = match f.kind {
                Kind::Outdated => (t!("Récupérer", "Get"), Do::Receive),
                Kind::Unsent => (t!("Envoyer", "Send"), Do::Send),
                Kind::Taken => (t!("Compris", "Got it"), Do::Refresh),
                _ => (t!("Réessayer", "Try again"), Do::Refresh),
            };
            if ui.button(label).clicked() {
                *action = Some(to);
            }
            if matches!(f.kind, Kind::Denied | Kind::Account) && ui.button(t!("Ouvrir le Compte", "Open Account")).clicked() {
                *action = Some(Do::Account);
            }
        });
        if !matches!(f.kind, Kind::Taken | Kind::Outdated | Kind::Unsent) {
            widgets::error_detail(ui, &f.error);
        }
    });
}

fn foot(ui: &mut egui::Ui, b: &Booked, view: &View, held: bool) -> Option<Do> {
    let mut action = None;
    widgets::foot(ui, |ui| {
        let mut text = "";
        if let Some((_, what)) = &b.running {
            text = match what {
                What::List => t!("Lecture de la liste…", "Reading the list…"),
                What::Reserve => t!("Réservation…", "Reserving…"),
                What::Release => t!("Libération…", "Releasing…"),
            };
            if *what != What::List {
                ui.add(egui::Spinner::new().size(theme::ICON_BIG));
                if ui.button(t!("Annuler", "Cancel")).clicked() {
                    action = Some(Do::Cancel);
                }
                return text;
            }
        }
        if let Some(known) = &b.known {
            let (free, mine, others) = split(known, view.checked);
            let can = !held && known.offline.is_none();
            let counted = |word: &str, n: usize| if n > 1 { format!("{word} ({n})") } else { word.to_owned() };
            let main = !free.is_empty() || (mine.is_empty() && others.is_empty() && !known.assets.is_empty());
            if main && widgets::primary(ui, &counted(t!("Réserver", "Reserve"), free.len()), can && !free.is_empty()).clicked() {
                action = Some(Do::Reserve(free.clone()));
            }
            if !mine.is_empty() {
                let label = counted(t!("Libérer", "Release"), mine.len());
                let clicked = if main { ui.add_enabled(can, egui::Button::new(label)).clicked() } else { widgets::primary(ui, &label, can).clicked() };
                if clicked {
                    action = Some(Do::Release(mine.iter().map(|r| r.id.clone()).collect(), false));
                }
            }
            let label = counted(t!("Forcer la libération", "Force release"), others.len());
            if !others.is_empty() && !view.confirm && ui.add_enabled(can, egui::Button::new(label)).clicked() {
                action = Some(Do::Ask);
            }
            if held {
                text = t!("Un autre échange est en cours sur ce projet.", "Another exchange is in progress on this project.");
            } else if text.is_empty() && can && free.is_empty() && mine.is_empty() && others.is_empty() && !known.assets.is_empty() {
                text = t!("Coche les assets à réserver ou à libérer.", "Check the assets to reserve or release.");
            }
        }
        if ui.button(t!("Fermer", "Close")).clicked() {
            action = Some(Do::Close);
        }
        text
    });
    action
}

/// Largeur de la pastille des réservations, sur l'image du projet.
pub(super) fn pill_width(ui: &egui::Ui, n: usize) -> f32 {
    let text = if n == 0 { 0.0 } else { theme::GAP_ICON + ui.painter().layout_no_wrap(n.to_string(), theme::title_font(theme::BODY), theme::TEXT()).size().x };
    (2.0 * theme::GAP_INSET + theme::ICON + text).max(theme::ROW)
}

/// Pastille : nombre de réservations ; elle ouvre le panneau.
pub(super) fn pill(ui: &egui::Ui, rect: Rect, list: &[Reservation], fill: egui::Color32) -> bool {
    let mine = list.iter().filter(|r| r.mine).count();
    let team = list.len() - mine;
    let words = t!(format!("Réservations : {mine} à toi, {team} à l'équipe"), format!("Reservations: {mine} yours, {team} the team's"));
    let resp = ui.interact(rect, ui.scope_id().with("reservations"), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &words));
    let p = ui.painter();
    p.rect_filled(rect, theme::RADIUS, if resp.hovered() { theme::BG() } else { fill });
    let x = rect.left() + theme::GAP_INSET;
    let color = if mine > 0 { theme::ACCENT() } else { theme::TEXT() };
    icons::paint(p, Rect::from_center_size(pos2(x + theme::ICON / 2.0, rect.center().y), vec2(theme::ICON, theme::ICON)), &icons::BOOKMARK, color);
    if !list.is_empty() {
        p.text(pos2(x + theme::ICON + theme::GAP_ICON, rect.center().y), egui::Align2::LEFT_CENTER, list.len(), theme::title_font(theme::BODY), theme::TEXT());
    }
    theme::focus_ring(p, &resp, rect, theme::RADIUS);
    let names = list.iter().filter(|r| !r.mine).take(5).map(|r| format!("\n{} · {}", owner(r), r.path.file_name().unwrap_or_default().to_string_lossy()));
    resp.on_hover_text(words.clone() + &names.collect::<String>()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::SystemTime;

    fn known() -> Reservations {
        let one = |id: &str, path: &str, owner: &str, hours: u64, mine| Reservation {
            id: id.into(),
            path: path.into(),
            owner: owner.into(),
            since: Some(SystemTime::now() - Duration::from_secs(hours * 3600 + 60)),
            mine,
        };
        let assets = ["BP_Barque", "BP_Mouette", "BP_Phare", "BP_Quai", "M_Vagues", "T_Corde"].map(|n| PathBuf::from(format!("Content/Port/{n}.uasset")));
        Reservations {
            list: vec![one("1", "Content/Port/BP_Phare.uasset", "sacha", 2, true), one("2", "Content/Port/M_Vagues.uasset", "camille", 26, false)],
            known: SystemTime::now() - Duration::from_secs(7_300),
            offline: None,
            assets: assets.into(),
        }
    }

    type Case = (&'static str, Option<Reservations>, Option<Failure>, &'static [&'static str], bool, Vec<&'static str>);

    fn cases() -> Vec<(&'static str, Library, Vec<&'static str>)> {
        let failure = |kind, m: &str| Failure { kind, error: hub_core::Error::new(m, "détail") };
        let solo = Reservations { list: vec![], assets: vec![], ..known() };
        let list: Vec<Case> = vec![
            ("lecture", None, None, &[], false, vec!["Lecture des réservations…", "Fermer"]),
            ("liste", Some(known()), None, &[], false, vec!["BP_Phare.uasset", "Par toi · il y a 2 h", "camille · il y a 1 jour", "Coche les assets"]),
            ("choix", Some(known()), None, &["BP_Quai", "BP_Barque", "BP_Phare"], false, vec!["Réserver (2)", "Libérer"]),
            ("autre", Some(known()), None, &["M_Vagues"], false, vec!["Forcer la libération"]),
            ("forcer", Some(known()), None, &["M_Vagues"], true, vec!["Libérer « M_Vagues.uasset », réservé par camille ?", "Libérer quand même", "Ne rien changer"]),
            ("solo", Some(solo), None, &[], false, vec!["Rien à réserver", "Vérifier la configuration"]),
            ("hors-ligne", Some(Reservations { offline: Some(failure(Kind::Offline, "x")), ..known() }), None, &["BP_Quai"], false, vec!["Hors ligne", "Liste vue il y a 2 h"]),
            ("pris", Some(known()), Some(failure(Kind::Taken, "« BP_Quai » est déjà réservé par camille.")), &[], false, vec!["déjà réservé par camille"]),
            ("perime", Some(known()), Some(failure(Kind::Outdated, "Récupère d'abord.")), &[], false, vec!["Version d'ici périmée", "Récupérer"]),
        ];
        list.into_iter()
            .map(|(name, known, failure, checked, confirm, words)| {
                let mut l = Library::with(Default::default(), None, None);
                let file = PathBuf::from("/jeux/Lanterne Creuse.uproject");
                l.reserving.projects.insert(file.clone(), Booked { known, failure, ..Default::default() });
                l.reserving.checked = checked.iter().map(|n| PathBuf::from(format!("Content/Port/{n}.uasset"))).collect();
                (l.reserving.file, l.reserving.confirm) = (file, confirm);
                (name, l, words)
            })
            .collect()
    }

    fn read(shape: &egui::Shape, all: &mut String) {
        match shape {
            egui::Shape::Text(t) => *all += &format!("{}\n", t.galley.text()),
            egui::Shape::Vec(v) => v.iter().for_each(|s| read(s, all)),
            _ => {}
        }
    }

    #[test]
    fn chaque_etat_s_affiche() {
        for size in [vec2(1280.0, 800.0), vec2(683.0, 1200.0)] {
            for (name, mut l, words) in cases() {
                let ctx = egui::Context::default();
                theme::apply(&ctx);
                l.reserving.panel.toggle(&ctx);
                let mut text = String::new();
                for _ in 0..4 {
                    let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)), ..Default::default() };
                    let mut out = ctx.run_ui(input, |ui| l.show_reserving(ui.ctx()));
                    out.textures_delta.clear();
                    text.clear();
                    out.shapes.iter().for_each(|s| read(&s.shape, &mut text));
                }
                for w in words {
                    assert!(text.contains(w), "{name} {size:?} : « {w} » absent de :\n{text}");
                }
            }
        }
    }

    #[test]
    fn choix_partage_entre_reserver_et_liberer() {
        let k = known();
        assert_eq!(items(&k).iter().map(|i| i.booked.map(|r| r.mine)).collect::<Vec<_>>(), [Some(true), Some(false), None, None, None, None]);
        let checked: HashSet<PathBuf> = ["BP_Quai", "BP_Phare", "M_Vagues"].iter().map(|n| PathBuf::from(format!("Content/Port/{n}.uasset"))).collect();
        let (free, mine, others) = split(&k, &checked);
        assert_eq!(free, [PathBuf::from("Content/Port/BP_Quai.uasset")]);
        assert!(mine.len() == 1 && mine[0].id == "1" && others.len() == 1 && others[0].id == "2");

        let mut l = Library::with(Default::default(), None, None);
        let file = Path::new("/a/a.uproject");
        l.reserving.projects.insert(file.into(), Booked { known: Some(k), ..Default::default() });
        let sent: Vec<PathBuf> = checked.into_iter().collect();
        assert_eq!(l.reserving.mine(file, &sent), ["1"]);
        assert_eq!(l.reserving.taken(file, &sent.iter().map(PathBuf::as_path).collect()).len(), 1);
    }
}
