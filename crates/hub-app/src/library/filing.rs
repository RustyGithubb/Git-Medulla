//! Renommer, ranger ou supprimer un document, et corriger les liens qui y mènent.

use std::path::{Path, PathBuf};

use eframe::egui::{self, Key, RichText};
use hub_core::documents::{self, Document, Fix};
use hub_core::{Error, Result, paths, tasks};

use super::Library;
use super::writing::{Place, answers, problem, stopped, title, waiting};
use crate::jobs::{Job, Poll};
use crate::overlay::dialog;
use crate::{icons, theme, widgets};

const WIDTH: f32 = 440.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Ask {
    Rename,
    Move,
    Delete,
}

/// Document déplacé : nouvelle place, documents à corriger, nombre de tâches liées.
type Moved = (PathBuf, Vec<Fix>, usize);

pub(super) struct Filing {
    project: PathBuf,
    document: Document,
    ask: Ask,
    name: String,
    place: Place,
    working: Option<Job<Result<Option<Moved>>>>,
    /// Liens à corriger, si l'utilisateur est d'accord.
    links: Option<Moved>,
    error: Option<Error>,
    opening: bool,
}

impl Library {
    pub(super) fn open_filing(&mut self, project: &Path, document: Document, ask: Ask) {
        let name = document.path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let place = Place { folder: document.folder.clone(), new: String::new() };
        self.filing = Some(Filing { project: project.to_path_buf(), document, ask, name, place, working: None, links: None, error: None, opening: true });
    }

    pub(super) fn update_filing(&mut self, ctx: &egui::Context) {
        let Some(f) = &mut self.filing else { return };
        let done = match f.working.as_ref().map(Job::poll) {
            Some(Poll::Done(done)) => done,
            Some(Poll::Lost) => Err(stopped()),
            _ => return,
        };
        f.working = None;
        let project = f.project.clone();
        match done {
            Ok(Some(moved)) if !moved.1.is_empty() || moved.2 > 0 => (f.links, f.opening) = (Some(moved), true),
            Ok(_) => self.filing = None,
            Err(e) => f.error = Some(e),
        }
        if let Some(docs) = self.docs.as_mut().filter(|d| d.project == project) {
            docs.refresh(ctx);
        }
        self.refresh_tasks(ctx, &project);
        self.enter_server(ctx, &project);
    }

    pub fn show_filing(&mut self, ctx: &egui::Context) {
        let Some((project, file)) = self.filing.as_ref().map(|f| (f.project.clone(), f.document.path.clone())) else { return };
        let held = self.replacing(&project) || self.is_edited(&file);
        let folders = self.docs.as_ref().filter(|d| d.project == project).map(super::documents::Docs::folders).unwrap_or_default();
        let git = matches!(self.servers.get(&project).and_then(|s| s.state.as_ref()), Some(Ok(Some(_))));
        let Some(f) = &mut self.filing else { return };
        let busy = f.working.is_some();
        let free = !busy && !held;
        let (mut go, mut close) = (false, false);
        let aside = dialog(ctx, "ranger_document", WIDTH, |ui| {
            if let Some((_, fixes, tasks)) = &f.links {
                title(ui, t!("Corriger les liens ?", "Fix the links?"));
                let what = count(fixes.len(), *tasks);
                ui.label(RichText::new(t!(format!("{what} avec un lien vers l'ancien emplacement."), format!("{what} with a link to the old place."))).color(theme::TEXT_MUTED()));
                problem(ui, f.error.as_ref());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = theme::GAP_INSET;
                    let fix = widgets::primary(ui, t!("Corriger", "Fix"), free);
                    if std::mem::take(&mut f.opening) {
                        fix.request_focus();
                    }
                    go = fix.clicked();
                    close = widgets::plain(ui, t!("Laisser", "Leave")).clicked();
                });
                return;
            }
            let opening = std::mem::take(&mut f.opening);
            waiting(ui, held);
            match f.ask {
                Ask::Rename => {
                    title(ui, t!("Renommer", "Rename"));
                    problem(ui, f.error.as_ref());
                    let field = widgets::field(ui, &mut f.name, t!("Nom du document", "Document name"), t!("Nom", "Name"));
                    if opening {
                        field.request_focus();
                    }
                    let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    let ready = free && !f.name.trim().is_empty();
                    (go, close) = answers(ui, t!("Renommer", "Rename"), ready);
                    go |= enter && ready;
                }
                Ask::Move => {
                    title(ui, &t!(format!("Déplacer « {} »", f.name), format!("Move \"{}\"", f.name)));
                    problem(ui, f.error.as_ref());
                    let first = f.place.show(ui, &folders);
                    if opening {
                        first.request_focus();
                    }
                    (go, close) = answers(ui, t!("Déplacer", "Move"), free && f.place.value() != f.document.folder);
                }
                Ask::Delete => {
                    title(ui, &t!(format!("Supprimer « {} » ?", f.name), format!("Delete \"{}\"?", f.name)));
                    let text = if git {
                        t!(
                            "Il disparaîtra pour l'équipe après Envoyer. Une copie reste dans les copies de secours.",
                            "It will disappear for the team after Send. A copy stays in the backups."
                        )
                    } else {
                        t!("Une copie reste dans les copies de secours.", "A copy stays in the backups.")
                    };
                    ui.label(RichText::new(text).color(theme::TEXT_MUTED()));
                    problem(ui, f.error.as_ref());
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = theme::GAP_INSET;
                        go = widgets::danger(ui, &icons::TRASH, t!("Supprimer", "Delete"), free).clicked();
                        let cancel = widgets::plain(ui, t!("Annuler", "Cancel"));
                        if opening {
                            cancel.request_focus();
                        }
                        close = cancel.clicked();
                    });
                }
            }
        });
        if go {
            f.error = None;
            let (ask, name, place, links) = (f.ask, f.name.clone(), f.place.value(), f.links.as_ref().map(|l| (l.0.clone(), l.1.clone())));
            f.working = Some(Job::start(ctx, move || work(&project, &file, ask, &name, &place, links)));
        } else if (close || aside) && !busy {
            self.filing = None;
        }
    }
}

fn count(documents: usize, tasks: usize) -> String {
    let some = |n: usize, one: &str, many: &str| (n > 0).then(|| format!("{n} {}", if n > 1 { many } else { one }));
    let list = [some(documents, "document", "documents"), some(tasks, t!("tâche", "task"), t!("tâches", "tasks"))];
    list.into_iter().flatten().collect::<Vec<_>>().join(t!(" et ", " and "))
}

fn work(project: &Path, file: &Path, ask: Ask, name: &str, place: &str, links: Option<(PathBuf, Vec<Fix>)>) -> Result<Option<Moved>> {
    let dir = project.parent().unwrap_or(project);
    let backups = paths::backups_dir()?;
    if let Some((new, fixes)) = links {
        // L'échec de l'un n'empêche pas l'autre.
        let papers = if fixes.is_empty() { Ok(()) } else { documents::relink(project, &fixes, &backups) };
        let linked = tasks::relink(dir, file, &new);
        return papers.and(linked).map(|()| None);
    }
    let new = match ask {
        Ask::Rename => documents::rename(project, file, name)?,
        Ask::Move => documents::move_to(project, file, place)?,
        Ask::Delete => {
            documents::delete(project, file, &backups)?;
            return Ok(None);
        }
    };
    if new == file {
        return Ok(None);
    }
    let fixes = documents::broken_by(project, file, &new);
    let linked = tasks::count_linked(dir, file);
    Ok(Some((new, fixes, linked)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renommer_puis_corriger_les_liens() {
        let tmp = tempfile::tempdir().unwrap();
        let project = tmp.path().join("Jeu.uproject");
        let file = documents::create(&project, "", "GDD", "").unwrap();
        documents::create(&project, "", "Sommaire", "[GDD](GDD.md)").unwrap();
        tasks::save(tmp.path(), None, &tasks::Task { title: "Relire".into(), link: "Docs/GDD.md".into(), ..Default::default() }).unwrap();
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let mut l = Library::with(Default::default(), None, None);
        let document = documents::index(&project, || false).unwrap().documents.into_iter().find(|d| d.path == file).unwrap();
        l.open_filing(&project, document, Ask::Rename);
        l.filing.as_mut().unwrap().name = "Bible".into();
        let press = |key| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
        let frame = |l: &mut Library, events| {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, 640.0))), events, ..Default::default() };
            ctx.run_ui(input, |ui| l.show_filing(ui.ctx())).textures_delta.clear();
            for _ in 0..200 {
                l.update_filing(&ctx);
                if l.filing.as_ref().is_none_or(|f| f.working.is_none()) {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        };
        frame(&mut l, vec![]);
        frame(&mut l, vec![]);
        frame(&mut l, vec![press(Key::Enter)]);
        assert!(tmp.path().join("Docs/Bible.md").exists());
        let (new, fixes, linked) = l.filing.as_ref().unwrap().links.clone().unwrap();
        assert_eq!((fixes.len(), linked, count(fixes.len(), linked)), (1, 1, format!("1 document{}1 {}", t!(" et ", " and "), t!("tâche", "task"))));
        // Rien n'est corrigé sans accord.
        assert_eq!(std::fs::read_to_string(tmp.path().join("Docs/Sommaire.md")).unwrap(), "[GDD](GDD.md)");
        tasks::relink(tmp.path(), &file, &new).unwrap();
        frame(&mut l, vec![press(Key::Escape)]);
        assert!(l.filing.is_none());
        assert_eq!(tasks::count_linked(tmp.path(), &new), 1);
    }
}
