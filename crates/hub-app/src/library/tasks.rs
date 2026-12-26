//! Tâches du projet : un tableau à trois colonnes, sur la page du projet et en grand.

mod board;
mod calendar;
mod edit;

use std::path::{Path, PathBuf};

use eframe::egui::{self, RichText, Stroke};
use hub_core::projects::launch;
use hub_core::tasks::{self, Column, Entry, Task};
use hub_core::{Error, Result, documents, paths};

use super::writing::{problem, stopped};
use super::{Library, Pick};
use crate::jobs::{Job, Poll};
use crate::overlay::{Panel, large_area, panel_scroll};
use crate::{icons, theme, widgets};
use board::{Do, Looks};
use edit::{Edit, Known};

/// Cartes par colonne sur la page du projet.
const SHOWN: usize = 4;

pub(super) struct Tasks {
    project: PathBuf,
    reading: Option<Job<Result<Vec<Entry>>>>,
    list: Option<Result<Vec<Entry>>>,
    query: String,
    /// Seulement celles de l'utilisateur.
    mine: bool,
    edit: Option<Edit>,
    /// Avec vrai si le travail vient de la fenêtre de la tâche.
    saving: Option<(bool, Job<Result<()>>)>,
    /// Fermeture du Hub retenue le temps d'enregistrer.
    quitting: bool,
    error: Option<Error>,
    panel: Panel,
}

impl Library {
    pub fn tasks_open(&self) -> bool {
        self.tasks.as_ref().is_some_and(|t| t.panel.is_open())
    }

    pub(super) fn task_dialog_open(&self) -> bool {
        self.tasks.as_ref().is_some_and(|t| t.edit.is_some())
    }

    /// Fermeture du Hub : vrai s'il faut la retenir, pour une tâche pas encore enregistrée.
    pub(super) fn hold_task(&mut self) -> bool {
        let Some(t) = &mut self.tasks else { return false };
        if t.saving.is_some() {
            t.quitting = true;
            return true;
        }
        t.edit.as_mut().is_some_and(|e| e.ask_to_leave(true))
    }

    /// La fermeture attend un enregistrement ou une réponse.
    pub(super) fn tasks_leaving(&self) -> bool {
        self.tasks.as_ref().is_some_and(|t| t.quitting || t.edit.as_ref().is_some_and(|e| e.leaving == Some(true)))
    }

    /// Tâches du projet qui s'ouvre.
    pub(super) fn enter_tasks(&mut self, ctx: &egui::Context, file: &Path) {
        if self.tasks.as_ref().is_none_or(|t| t.project != file) {
            let project = file.to_path_buf();
            self.tasks = Some(Tasks {
                project,
                reading: None,
                list: None,
                query: String::new(),
                mine: false,
                edit: None,
                saving: None,
                quitting: false,
                error: None,
                panel: Panel::new("taches"),
            });
        }
        self.refresh_tasks(ctx, file);
    }

    pub(super) fn refresh_tasks(&mut self, ctx: &egui::Context, file: &Path) {
        if let Some(t) = self.tasks.as_mut().filter(|t| t.project == file)
            && let Some(dir) = file.parent().map(Path::to_path_buf)
        {
            t.reading = Some(Job::start(ctx, move || tasks::read(&dir)));
        }
    }

    pub(super) fn update_tasks(&mut self, ctx: &egui::Context) {
        let Some(t) = &mut self.tasks else { return };
        match t.reading.as_ref().map(Job::poll) {
            Some(Poll::Done(list)) => {
                if let (Some(edit), Ok(list)) = (&mut t.edit, &list) {
                    edit.follow(list);
                }
                (t.list, t.reading) = (Some(list), None);
            }
            Some(Poll::Lost) => t.reading = None,
            _ => {}
        }
        let (dialog, done) = match t.saving.as_ref().map(|(dialog, job)| (*dialog, job.poll())) {
            Some((dialog, Poll::Done(done))) => (dialog, done),
            Some((dialog, Poll::Lost)) => (dialog, Err(stopped())),
            _ => return,
        };
        t.saving = None;
        match done {
            Ok(()) => {
                t.error = None;
                if dialog {
                    t.edit = None;
                }
                if std::mem::take(&mut t.quitting) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            Err(e) => (t.error, t.quitting) = (Some(e), false),
        }
        // Après un échec aussi : une carte déplacée revient à sa place.
        let file = t.project.clone();
        self.refresh_tasks(ctx, &file);
        self.enter_server(ctx, &file);
    }

    /// Section de la page du projet.
    pub(super) fn show_tasks(&mut self, ui: &mut egui::Ui, file: &Path) {
        let held = self.replacing(file);
        let me = self.config.signature.name.trim().to_owned();
        let Some(t) = self.tasks.as_mut().filter(|t| t.project == file) else { return };
        let list = match &t.list {
            None => return,
            Some(Err(e)) => return widgets::error(ui, e),
            Some(Ok(list)) => list,
        };
        let mut action = None;
        if list.is_empty() {
            if t.edit.is_none() && t.error.is_some() {
                problem(ui, t.error.as_ref());
            }
            let resp = ui.add_enabled(!held, egui::Button::new(t!("+  Tâche", "+  Task")).min_size(egui::vec2(0.0, theme::ROW)));
            action = resp.clicked().then_some(Do::New);
        } else {
            let frame = egui::Frame::new().fill(theme::SURFACE()).stroke(Stroke::new(1.0, theme::BORDER())).corner_radius(theme::RADIUS_BLOCK).inner_margin(theme::GAP_BLOCK);
            frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = theme::GAP_INSET;
                ui.horizontal(|ui| {
                    ui.set_min_height(theme::ROW);
                    icons::show(ui, &icons::CHECKBOX, theme::ICON_BIG, theme::ACCENT());
                    ui.label(RichText::new(t!("Tâches", "Tasks")).font(theme::title_font(theme::SECTION)));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icons::small_button(ui, &icons::FIT, t!("Voir le tableau en grand", "Show the board in full"), true).clicked() {
                            action = Some(Do::Enlarge);
                        }
                        if icons::small_button(ui, &icons::PLUS, t!("Nouvelle tâche", "New task"), !held).clicked() {
                            action = Some(Do::New);
                        }
                    });
                });
                if t.edit.is_none() && !t.panel.is_open() {
                    problem(ui, t.error.as_ref());
                }
                let looks = Looks { limit: Some(SHOWN), frozen: held || t.saving.is_some() || t.reading.is_some(), me: &me };
                action = board::show(ui, list, |_| true, &looks).or(action.take());
            });
        }
        if let Some(action) = action {
            self.act_on_tasks(ui.ctx(), action);
        }
    }

    /// Le tableau en grand, et la fenêtre de la tâche ouverte.
    pub fn show_board(&mut self, ctx: &egui::Context) {
        let Some(file) = self.tasks.as_ref().map(|t| t.project.clone()) else { return };
        let held = self.replacing(&file);
        let me = self.config.signature.name.trim().to_owned();
        let authors = self.servers.get(&file).and_then(|s| s.state.as_ref()?.as_ref().ok()?.as_ref());
        let authors: Vec<String> = authors.into_iter().flat_map(|o| &o.versions).map(|v| v.author.clone()).collect();
        let papers: Vec<(String, String)> = match (&self.docs, file.parent()) {
            (Some(d), Some(dir)) if d.project == file => d.found("").filter_map(|d| Some((d.name.clone(), tasks::link_to(dir, &d.path)?))).collect(),
            _ => Vec::new(),
        };
        let git = matches!(self.servers.get(&file).and_then(|s| s.state.as_ref()), Some(Ok(Some(_))));
        let Some(t) = &mut self.tasks else { return };
        let mut action = None;
        let name = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let empty = Vec::new();
        let list = t.list.as_ref().and_then(|l| l.as_ref().ok()).unwrap_or(&empty);
        t.panel.show(ctx, large_area, |ui, bottom, opening| {
            if widgets::panel_head(ui, &name, t!("Tâches", "Tasks"), &icons::SHRINK, t!("Réduire (Échap)", "Shrink (Esc)")) {
                action = Some(Do::Shrink);
            }
            ui.spacing_mut().item_spacing.y = theme::GAP_INSET;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = theme::GAP_INSET;
                widgets::search_field(ui, &mut t.query, 233.0, t!("Rechercher (Ctrl+F)", "Search (Ctrl+F)"));
                let n = list.iter().filter_map(|e| e.task.as_ref().ok()).filter(|t| same_person(&t.owner, &me)).count();
                if widgets::chip(ui, &icons::PERSON, n, t!("Les miennes", "Mine"), t.mine).clicked() {
                    t.mine = !t.mine;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::primary(ui, t!("Nouvelle tâche", "New task"), !held).clicked() {
                        action = Some(Do::New);
                    }
                });
            });
            if t.edit.is_none() {
                problem(ui, t.error.as_ref());
            }
            let (query, mine) = (t.query.trim().to_owned(), t.mine);
            let keep = |task: &Task| (!mine || same_person(&task.owner, &me)) && found(task, &query);
            let looks = Looks { limit: None, frozen: held || t.saving.is_some() || t.reading.is_some(), me: &me };
            panel_scroll(ui, bottom, opening, |ui| action = board::show(ui, list, keep, &looks).or(action.take()));
        });
        let busy = t.saving.is_some();
        if let Some(edit) = &mut t.edit {
            let known = Known { me: &me, authors: &authors, tasks: list, papers: &papers, git, free: !busy && !held };
            action = edit::show(ctx, edit, &known, t.error.as_ref()).or(action.take());
        }
        if let Some(action) = action {
            self.act_on_tasks(ctx, action);
        }
    }

    fn act_on_tasks(&mut self, ctx: &egui::Context, action: Do) {
        let Some(t) = &mut self.tasks else { return };
        let Some(dir) = t.project.parent().map(Path::to_path_buf) else { return };
        let entry = |t: &Tasks, id: &str| t.list.as_ref()?.as_ref().ok()?.iter().find(|e| e.id == id).cloned();
        match action {
            Do::Enlarge => {
                if !t.panel.is_open() {
                    t.panel.toggle(ctx);
                }
            }
            Do::Shrink => t.panel.close(ctx),
            Do::New => (t.edit, t.error) = (Some(Edit::new(None, Task::default())), None),
            Do::Open(id) => {
                if let Some(e) = entry(t, &id) {
                    match e.task.clone() {
                        Ok(task) => (t.edit, t.error) = (Some(Edit::new(Some(e), task)), None),
                        Err(e) => t.error = Some(e),
                    }
                }
            }
            Do::Move(id, column) => {
                let Some(old) = entry(t, &id) else { return };
                let Ok(mut task) = old.task.clone() else { return };
                if task.column == column || t.saving.is_some() {
                    return;
                }
                task.column = column;
                // La carte change de place tout de suite.
                if let Some(Ok(list)) = &mut t.list
                    && let Some(e) = list.iter_mut().find(|e| e.id == id)
                {
                    e.task = Ok(task.clone());
                }
                t.error = None;
                t.saving = Some((false, Job::start(ctx, move || tasks::save(&dir, Some(&old), &task))));
            }
            Do::Close => (t.edit, t.error) = (None, None),
            Do::Quit => {
                (t.edit, t.error) = (None, None);
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Do::SaveApart => {
                if let Some(edit) = &mut t.edit {
                    edit.old = None;
                }
                self.act_on_tasks(ctx, Do::Save);
            }
            Do::Save => {
                if let Some(edit) = &t.edit {
                    let (old, task) = (edit.old.clone(), edit.task());
                    t.error = None;
                    t.saving = Some((true, Job::start(ctx, move || tasks::save(&dir, old.as_ref(), &task))));
                }
            }
            Do::Delete => {
                if let Some(old) = t.edit.as_ref().and_then(|e| e.old.clone()) {
                    t.error = None;
                    t.saving = Some((true, Job::start(ctx, move || tasks::delete(&dir, &old, &paths::backups_dir()?))));
                }
            }
            Do::PickAsset => self.want = Some((Pick::TaskLink(dir), t!("Asset ou fichier du projet", "Asset or file of the project").to_owned())),
            Do::Follow(link) => {
                let Some(file) = tasks::linked(&dir, &link).filter(|f| f.is_file()) else {
                    t.error = Some(Error::new(t!("Le fichier lié n'est plus dans le projet.", "The linked file is no longer in the project."), link));
                    return;
                };
                (t.edit, t.error) = (None, None);
                if t.panel.is_open() {
                    t.panel.close(ctx);
                }
                let project = t.project.clone();
                if documents::kind(&file).is_some() {
                    self.going = self.open_document(&project, &file);
                } else if let Some(folder) = file.parent() {
                    self.launched(&project, launch::open_folder(folder));
                }
            }
        }
        ctx.request_repaint();
    }

    /// Fichier choisi dans la fenêtre du système, pour la tâche ouverte.
    pub(super) fn link_picked(&mut self, dir: &Path, file: &Path) {
        let Some(t) = &mut self.tasks else { return };
        let real = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
        match (tasks::link_to(&real(dir), &real(file)), &mut t.edit) {
            (Some(link), Some(edit)) => (edit.link, t.error) = (link, None),
            (None, _) => t.error = Some(Error::new(t!("Choisis un fichier de ce projet.", "Choose a file of this project."), file.display())),
            _ => {}
        }
    }
}

fn same_person(a: &str, b: &str) -> bool {
    !b.is_empty() && a.trim().to_lowercase() == b.to_lowercase()
}

fn found(t: &Task, query: &str) -> bool {
    documents::matches(&format!("{} {} {} {} {}", t.title, t.owner, t.tags.join(" "), t.link, t.text), query)
}

fn column_name(c: Column) -> &'static str {
    match c {
        Column::Todo => t!("À faire", "To do"),
        Column::Doing => t!("En cours", "Doing"),
        Column::Done => t!("Fait", "Done"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(title: &str, owner: &str, column: Column) -> Task {
        Task { title: title.into(), owner: owner.into(), column, ..Task::default() }
    }

    #[test]
    fn filtres() {
        assert!(same_person(" Zoé ", "ZOÉ") && !same_person("", "") && !same_person("Zo", "Zoé"));
        let t = Task { tags: vec!["son".into()], text: "Trop fort la nuit".into(), ..task("Le port", "Zoé", Column::Todo) };
        for (query, ok) in [("", true), ("PORT son", true), ("zoé nuit", true), ("jour", false)] {
            assert_eq!(found(&t, query), ok, "{query}");
        }
    }

    #[test]
    fn tache_changee_pendant_la_saisie() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let read = || tasks::read(dir).unwrap();
        tasks::save(dir, None, &task("Port", "Zoé", Column::Todo)).unwrap();
        let old = read().remove(0);
        let mut edit = Edit::new(Some(old.clone()), old.task.clone().unwrap());
        edit.title = "Quai".into();
        // Une autre personne change autre chose : les deux changements restent.
        tasks::save(dir, Some(&old), &task("Port", "Léo", Column::Done)).unwrap();
        edit.follow(&read());
        assert_eq!(edit.task(), task("Quai", "Léo", Column::Done));
        assert!(!edit.conflict && edit.ask_to_leave(true));
        // Le même champ des deux côtés : rien n'est écrasé.
        let now = read().remove(0);
        tasks::save(dir, Some(&now), &task("Jetée", "Léo", Column::Done)).unwrap();
        edit.follow(&read());
        assert!(edit.conflict && edit.title == "Quai" && tasks::save(dir, edit.old.as_ref(), &edit.task()).is_err());
        assert_eq!(read()[0].task.as_ref().unwrap().title, "Jetée");
    }

    #[test]
    fn glisser_une_carte_puis_l_ouvrir() {
        let tmp = tempfile::tempdir().unwrap();
        let project = tmp.path().join("Jeu.uproject");
        tasks::save(tmp.path(), None, &task("Le port", "Zoé", Column::Todo)).unwrap();
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let mut l = Library::with(Default::default(), None, None);
        l.enter_tasks(&ctx, &project);
        let mut time = 0.0;
        let mut frame = |l: &mut Library, events: Vec<egui::Event>| {
            time += 0.05;
            for _ in 0..200 {
                l.update_tasks(&ctx);
                let t = l.tasks.as_ref().unwrap();
                if t.saving.is_none() && t.reading.is_none() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            let input =
                egui::RawInput { time: Some(time), screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, 640.0))), events, ..Default::default() };
            ctx.run_ui(input, |ui| {
                l.show_tasks(ui, &project);
                l.show_board(ui.ctx());
            })
            .textures_delta
            .clear();
        };
        let column = |l: &Library| l.tasks.as_ref().unwrap().list.as_ref().unwrap().as_ref().unwrap()[0].task.as_ref().unwrap().column;
        frame(&mut l, vec![]);
        frame(&mut l, vec![]);
        assert_eq!(column(&l), Column::Todo);
        let press = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        // Première carte, puis milieu de la deuxième colonne.
        let (from, to) = (egui::pos2(120.0, 130.0), egui::pos2(520.0, 130.0));
        frame(&mut l, vec![egui::Event::PointerMoved(from)]);
        frame(&mut l, vec![press(from, true)]);
        frame(&mut l, vec![egui::Event::PointerMoved(egui::pos2(300.0, 140.0))]);
        frame(&mut l, vec![egui::Event::PointerMoved(to)]);
        frame(&mut l, vec![press(to, false)]);
        frame(&mut l, vec![]);
        assert_eq!((column(&l), tasks::read(tmp.path()).unwrap()[0].task.as_ref().unwrap().column), (Column::Doing, Column::Doing));
        // Un simple clic l'ouvre ; Échap referme.
        frame(&mut l, vec![press(to, true)]);
        frame(&mut l, vec![press(to, false)]);
        assert!(l.task_dialog_open());
        l.tasks.as_mut().unwrap().edit.as_mut().unwrap().title = "Le quai".into();
        l.act_on_tasks(&ctx, Do::Save);
        frame(&mut l, vec![]);
        assert!(!l.task_dialog_open() && tasks::read(tmp.path()).unwrap()[0].task.as_ref().unwrap().title == "Le quai");
    }
}
