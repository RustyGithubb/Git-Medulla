//! Nouveau document d'un projet : un nom, un dossier, un modèle, puis l'éditeur.

use std::path::{Path, PathBuf};

use eframe::egui::{self, Key, RichText};
use hub_core::{Error, Result, date, documents};

use super::Library;
use crate::app::Page;
use crate::jobs::{Job, Poll};
use crate::overlay::dialog;
use crate::templates::Template;
use crate::{icons, theme, widgets};

const WIDTH: f32 = 440.0;

pub(super) struct Writing {
    project: PathBuf,
    name: String,
    template: Template,
    place: Place,
    saving: Option<Job<Result<PathBuf>>>,
    error: Option<Error>,
    opening: bool,
}

/// Dossier choisi, et sous-dossier à y créer.
#[derive(Clone, Default)]
pub(super) struct Place {
    pub folder: String,
    pub new: String,
}

impl Place {
    pub fn value(&self) -> String {
        [self.folder.as_str(), self.new.trim()].iter().filter(|p| !p.is_empty()).copied().collect::<Vec<_>>().join("/")
    }

    /// Renvoie le choix du dossier, premier élément à recevoir le clavier.
    pub fn show(&mut self, ui: &mut egui::Ui, folders: &[String]) -> egui::Response {
        let root = t!("Documents", "Documents");
        let shown = if self.folder.is_empty() { root } else { &self.folder }.to_owned();
        let first = widgets::select(ui, &icons::FOLDER, &shown, t!("Dossier", "Folder"), true, |ui| {
            widgets::list(ui, |ui| {
                for f in std::iter::once("").chain(folders.iter().map(String::as_str)) {
                    if widgets::item(ui, &icons::FOLDER, if f.is_empty() { root } else { f }, "") {
                        self.folder = f.to_owned();
                        ui.close();
                    }
                }
            });
        });
        widgets::field(ui, &mut self.new, t!("Nouveau sous-dossier", "New subfolder"), t!("Nouveau sous-dossier (facultatif)", "New subfolder (optional)"));
        first
    }
}

/// Titre d'une fenêtre de question.
pub(super) fn title(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).font(theme::title_font(theme::SECTION)));
}

pub(super) fn problem(ui: &mut egui::Ui, error: Option<&Error>) {
    if let Some(e) = error {
        widgets::banner(ui, &icons::WARNING, theme::DANGER(), &e.message, "", |ui| widgets::error_detail(ui, e));
    }
}

pub(super) fn stopped() -> Error {
    Error::new(t!("L'enregistrement s'est arrêté. Réessaie.", "Saving stopped. Try again."), "fil interrompu")
}

impl Library {
    pub(super) fn open_writing(&mut self, project: &Path) {
        // Dans le dossier que la page montre.
        let folder = self.docs.as_ref().filter(|d| d.project == project).map(|d| d.folder.clone()).unwrap_or_default();
        self.writing = Some(Writing {
            project: project.to_path_buf(),
            name: String::new(),
            template: Template::default(),
            place: Place { folder, new: String::new() },
            saving: None,
            error: None,
            opening: true,
        });
    }

    pub(super) fn update_writing(&mut self, ctx: &egui::Context) {
        let Some(w) = &mut self.writing else { return };
        let done = match w.saving.as_ref().map(Job::poll) {
            Some(Poll::Done(done)) => done,
            Some(Poll::Lost) => Err(stopped()),
            _ => return,
        };
        w.saving = None;
        match done {
            Ok(file) => {
                let project = w.project.clone();
                self.writing = None;
                if let Some(docs) = self.docs.as_mut().filter(|d| d.project == project) {
                    docs.refresh(ctx);
                }
                // Un fichier de plus : l'état du projet a changé.
                self.enter_server(ctx, &project);
                self.edit(ctx, &project, &file);
                self.going = Some(Page::Document { project, file });
            }
            Err(e) => w.error = Some(e),
        }
    }

    pub fn show_writing(&mut self, ctx: &egui::Context) {
        let Some(project) = self.writing.as_ref().map(|w| w.project.clone()) else { return };
        // Git remplace les fichiers : on n'en ajoute pas en même temps.
        let held = self.replacing(&project);
        let folders = self.docs.as_ref().filter(|d| d.project == project).map(super::documents::Docs::folders).unwrap_or_default();
        let Some(w) = &mut self.writing else { return };
        let busy = w.saving.is_some();
        let (mut close, mut save) = (false, false);
        let aside = dialog(ctx, "nouveau_document", WIDTH, |ui| {
            title(ui, t!("Nouveau document", "New document"));
            problem(ui, w.error.as_ref());
            let name = widgets::field(ui, &mut w.name, t!("Nom du document", "Document name"), t!("Nom", "Name"));
            if std::mem::take(&mut w.opening) {
                name.request_focus();
            }
            let enter = name.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let half = ((ui.available_width() - theme::GAP) / 2.0).floor();
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing = egui::Vec2::splat(theme::GAP);
                for pair in Template::ALL.chunks(2) {
                    ui.horizontal(|ui| {
                        for t in pair {
                            if widgets::choice(ui, t.name(), w.template == *t, half) {
                                w.template = *t;
                            }
                        }
                    });
                }
            });
            w.place.show(ui, &folders);
            let ready = !busy && !held && !w.name.trim().is_empty();
            waiting(ui, held);
            (save, close) = answers(ui, if busy { t!("Création…", "Creating…") } else { t!("Créer", "Create") }, ready);
            save |= enter && ready;
        });
        if save {
            w.error = None;
            let (project, name, place, template) = (project, w.name.clone(), w.place.value(), w.template);
            w.saving = Some(Job::start(ctx, move || {
                let title = name.trim();
                let title = title.strip_suffix(".md").unwrap_or(title);
                documents::create(&project, &place, &name, &template.text(title, &date::text(date::today())))
            }));
        }
        if (close || aside) && !busy {
            self.writing = None;
        }
    }
}

/// Pourquoi le bouton principal attend.
pub(super) fn waiting(ui: &mut egui::Ui, held: bool) {
    if held {
        ui.label(RichText::new(t!("Le projet se met à jour : un instant.", "The project is updating: one moment.")).size(theme::DETAIL).color(theme::TEXT_MUTED()));
    }
}

/// Bouton principal et Annuler.
pub(super) fn answers(ui: &mut egui::Ui, label: &str, ready: bool) -> (bool, bool) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = theme::GAP_INSET;
        (widgets::primary(ui, label, ready).clicked(), widgets::plain(ui, t!("Annuler", "Cancel")).clicked())
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn document_cree_puis_ouvert_dans_l_editeur() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Forêt.uproject");
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let mut l = Library::with(Default::default(), None, None);
        l.open_writing(&file);
        let w = l.writing.as_mut().unwrap();
        (w.name, w.template, w.place.new) = ("Port".into(), Template::Mechanic, "Niveaux".into());
        let frame = |l: &mut Library, events| {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, 640.0))), events, ..Default::default() };
            ctx.run_ui(input, |ui| l.show_writing(ui.ctx())).textures_delta.clear();
        };
        frame(&mut l, vec![]);
        frame(&mut l, vec![]);
        frame(&mut l, vec![egui::Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }]);
        for _ in 0..200 {
            l.update_writing(&ctx);
            if l.writing.is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let created = dir.path().join("Docs/Niveaux/Port.md");
        assert!(std::fs::read_to_string(&created).unwrap().starts_with("# Port\n"));
        assert!(matches!(l.going.take(), Some(Page::Document { file: f, .. }) if f == created) && l.is_edited(&created));
    }
}
