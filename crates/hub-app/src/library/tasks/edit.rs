//! Fenêtre d'une tâche.

use std::collections::BTreeSet;

use eframe::egui::{self, Key, Modifiers, RichText};
use hub_core::tasks::{self, Column, Entry, Task};
use hub_core::{Error, date};

use super::board::{Do, short_date};
use super::{calendar, column_name, same_person};
use crate::library::writing::{problem, title};
use crate::overlay::dialog;
use crate::{icons, theme, widgets};

const WIDTH: f32 = 520.0;

pub(super) struct Edit {
    /// `None` : tâche neuve.
    pub old: Option<Entry>,
    before: Task,
    pub title: String,
    column: Column,
    owner: String,
    due: Option<i64>,
    /// Mois montré par le calendrier.
    month: i64,
    tags: String,
    pub link: String,
    text: String,
    deleting: bool,
    /// Question posée : fermer sans enregistrer ? Vrai si c'est tout le Hub.
    pub leaving: Option<bool>,
    /// Une autre personne a changé les mêmes champs.
    pub conflict: bool,
    opening: bool,
}

/// Ce que la fenêtre propose.
pub(super) struct Known<'a> {
    pub me: &'a str,
    pub authors: &'a [String],
    pub tasks: &'a [Entry],
    /// Documents du projet : nom et adresse.
    pub papers: &'a [(String, String)],
    pub git: bool,
    pub free: bool,
}

impl Edit {
    pub fn new(old: Option<Entry>, task: Task) -> Edit {
        Edit {
            old,
            title: task.title.clone(),
            column: task.column,
            owner: task.owner.clone(),
            due: task.due,
            month: task.due.unwrap_or_else(date::today),
            tags: task.tags.join(", "),
            link: task.link.clone(),
            text: task.text.clone(),
            before: task,
            deleting: false,
            leaving: None,
            conflict: false,
            opening: true,
        }
    }

    pub fn task(&self) -> Task {
        Task {
            title: self.title.trim().to_owned(),
            column: self.column,
            owner: self.owner.trim().to_owned(),
            due: self.due,
            tags: tasks::tags(&self.tags),
            link: self.link.clone(),
            text: self.text.clone(),
        }
    }

    fn changed(&self) -> bool {
        self.task() != self.before
    }

    /// Pose la question s'il y a de quoi perdre. `quit` : le Hub se ferme.
    pub fn ask_to_leave(&mut self, quit: bool) -> bool {
        let changed = self.changed();
        if changed {
            (self.leaving, self.deleting) = (Some(quit), false);
        }
        changed
    }

    /// La liste vient d'être relue : reprend ce qui a changé ailleurs, sauf dans un champ changé ici aussi.
    pub fn follow(&mut self, list: &[Entry]) {
        let Some(old) = &self.old else { return };
        let Some(new) = list.iter().find(|e| e.id == old.id) else {
            self.conflict = true;
            return;
        };
        if new == old {
            return;
        }
        let Ok(theirs) = new.task.clone() else {
            self.conflict = true;
            return;
        };
        let (mine, before) = (self.task(), &self.before);
        // `None` : changé des deux côtés, autrement.
        fn one<T: PartialEq + Clone>(before: &T, mine: &T, theirs: &T) -> Option<T> {
            if mine == before || mine == theirs { Some(theirs.clone()) } else { (theirs == before).then(|| mine.clone()) }
        }
        let merged = || {
            Some(Task {
                title: one(&before.title, &mine.title, &theirs.title)?,
                column: one(&before.column, &mine.column, &theirs.column)?,
                owner: one(&before.owner, &mine.owner, &theirs.owner)?,
                due: one(&before.due, &mine.due, &theirs.due)?,
                tags: one(&before.tags, &mine.tags, &theirs.tags)?,
                link: one(&before.link, &mine.link, &theirs.link)?,
                text: one(&before.text, &mine.text, &theirs.text)?,
            })
        };
        let Some(t) = merged() else {
            self.conflict = true;
            return;
        };
        if t.tags != mine.tags {
            self.tags = t.tags.join(", ");
        }
        // Seul un champ venu d'ailleurs est réécrit : la saisie en cours ne bouge pas.
        if t.title != mine.title {
            self.title = t.title;
        }
        if t.owner != mine.owner {
            self.owner = t.owner;
        }
        (self.column, self.due, self.link, self.text) = (t.column, t.due, t.link, t.text);
        (self.old, self.before, self.conflict) = (Some(new.clone()), theirs, false);
    }
}

pub(super) fn show(ctx: &egui::Context, e: &mut Edit, known: &Known, error: Option<&Error>) -> Option<Do> {
    let mut action = None;
    let asked = e.deleting || e.leaving.is_some();
    let away = dialog(ctx, "tache", WIDTH, |ui| action = if e.deleting { confirm(ui, e, known, error) } else { form(ui, e, known, error) });
    // Un clic à côté ne perd pas un texte en cours ; Échap demande d'abord.
    let aside = ctx.input(|i| i.pointer.any_click());
    if action.is_none() && away {
        if asked {
            (e.deleting, e.leaving) = (false, None);
        } else if known.free && !e.changed() {
            return Some(Do::Close);
        } else if known.free && !aside {
            e.leaving = Some(false);
        }
    }
    action
}

fn confirm(ui: &mut egui::Ui, e: &mut Edit, known: &Known, error: Option<&Error>) -> Option<Do> {
    let mut action = None;
    title(ui, &t!(format!("Supprimer « {} » ?", e.before.title), format!("Delete \"{}\"?", e.before.title)));
    let text = if known.git {
        t!("Elle disparaîtra pour l'équipe après Envoyer. Une copie reste dans les copies de secours.", "It will disappear for the team after Send. A copy stays in the backups.")
    } else {
        t!("Une copie reste dans les copies de secours.", "A copy stays in the backups.")
    };
    ui.label(RichText::new(text).color(theme::TEXT_MUTED()));
    problem(ui, error);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = theme::GAP_INSET;
        if widgets::danger(ui, &icons::TRASH, t!("Supprimer", "Delete"), known.free).clicked() {
            action = Some(Do::Delete);
        }
        let cancel = widgets::plain(ui, t!("Annuler", "Cancel"));
        if std::mem::take(&mut e.opening) {
            cancel.request_focus();
        }
        if cancel.clicked() {
            e.deleting = false;
        }
    });
    action
}

fn form(ui: &mut egui::Ui, e: &mut Edit, known: &Known, error: Option<&Error>) -> Option<Do> {
    let mut action = None;
    ui.horizontal(|ui| {
        ui.set_min_height(theme::ROW);
        title(ui, if e.old.is_some() { t!("Tâche", "Task") } else { t!("Nouvelle tâche", "New task") });
        if e.old.is_some() {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icons::small_button(ui, &icons::TRASH, t!("Supprimer la tâche", "Delete the task"), true).clicked() {
                    (e.deleting, e.opening) = (true, true);
                }
            });
        }
    });
    problem(ui, error);
    // Avant les champs, qui prendraient ces touches.
    let keys = ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));
    let name = widgets::field(ui, &mut e.title, t!("Titre de la tâche", "Task title"), t!("Que faut-il faire ?", "What needs doing?"));
    if std::mem::take(&mut e.opening) {
        name.request_focus();
    }
    let part = |ui: &egui::Ui, n: f32| ((ui.available_width() - (n - 1.0) * theme::GAP) / n).floor();
    let third = part(ui, 3.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = theme::GAP;
        for c in Column::ALL {
            if widgets::choice(ui, column_name(c), e.column == c, third) {
                e.column = c;
            }
        }
    });
    let half = part(ui, 2.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = theme::GAP;
        ui.allocate_ui(egui::vec2(half, theme::ROW), |ui| owner(ui, e, known));
        ui.allocate_ui(egui::vec2(half, theme::ROW), |ui| due(ui, e));
    });
    widgets::field(ui, &mut e.tags, t!("Étiquettes", "Tags"), t!("Étiquettes, séparées par des virgules", "Tags, separated by commas"));
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = theme::GAP;
        let room = if e.link.is_empty() { 0.0 } else { theme::ROW + theme::GAP };
        ui.allocate_ui(egui::vec2(ui.available_width() - room, theme::ROW), |ui| action = link(ui, e, known));
        // Suivre le lien ferme la fenêtre : rien ne doit y être en attente.
        if !e.link.is_empty() {
            let tip = if e.changed() { t!("Enregistre d'abord la tâche", "Save the task first") } else { t!("Ouvrir", "Open") };
            if icons::small_button(ui, &icons::ELSEWHERE, tip, !e.changed()).clicked() {
                action = Some(Do::Follow(e.link.clone()));
            }
        }
    });
    egui::ScrollArea::vertical().id_salt("texte de la tache").max_height(144.0).show(ui, |ui| {
        let edit = egui::TextEdit::multiline(&mut e.text).hint_text(t!("Détails", "Details")).desired_rows(5).desired_width(f32::INFINITY).margin(theme::GAP_INSET);
        let resp = ui.add(edit);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::MultilineTextInput, true, t!("Détails", "Details")));
        theme::focus_ring(ui.painter(), &resp, resp.rect, theme::RADIUS);
    });
    if let Some(quit) = e.leaving {
        ui.label(if quit {
            t!("Quitter Git Medulla sans enregistrer cette tâche ?", "Quit Git Medulla without saving this task?")
        } else {
            t!("Fermer sans enregistrer ?", "Close without saving?")
        });
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = theme::GAP_INSET;
            if widgets::danger(ui, &icons::TRASH, if quit { t!("Quitter", "Quit") } else { t!("Fermer", "Close") }, true).clicked() {
                action = Some(if quit { Do::Quit } else { Do::Close });
            }
            if widgets::plain(ui, t!("Continuer", "Keep editing")).clicked() {
                e.leaving = None;
            }
        });
        return action;
    }
    if e.conflict {
        ui.label(RichText::new(t!("Cette tâche a changé entre-temps, dans les mêmes champs.", "This task changed meanwhile, in the same fields.")).color(theme::DANGER()));
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = theme::GAP_INSET;
        let ready = known.free && !e.title.trim().is_empty() && (e.old.is_none() || e.changed());
        let label = if e.conflict {
            t!("Enregistrer à part", "Save separately")
        } else if e.old.is_some() {
            t!("Enregistrer", "Save")
        } else {
            t!("Créer", "Create")
        };
        if widgets::primary(ui, label, ready).on_hover_text(t!("Ctrl+Entrée", "Ctrl+Enter")).clicked() || (keys && ready) {
            action = Some(if e.conflict { Do::SaveApart } else { Do::Save });
        }
        if widgets::plain(ui, t!("Annuler", "Cancel")).clicked() {
            action = Some(Do::Close);
        }
    });
    action
}

fn owner(ui: &mut egui::Ui, e: &mut Edit, known: &Known) {
    let nobody = t!("Personne", "Nobody");
    let label = t!("Responsable", "Assignee");
    let shown = if e.owner.trim().is_empty() { nobody } else { &e.owner }.to_owned();
    widgets::select(ui, &icons::PERSON, &shown, label, true, |ui| {
        let others = known.tasks.iter().filter_map(|t| t.task.as_ref().ok()).map(|t| t.owner.as_str()).chain(known.authors.iter().map(String::as_str));
        let others: BTreeSet<&str> = others.map(str::trim).filter(|o| !o.is_empty() && !same_person(o, known.me)).collect();
        let names = [known.me].into_iter().filter(|m| !m.is_empty()).chain(others);
        widgets::list(ui, |ui| {
            for name in names {
                let shown = if name == known.me { t!(format!("{name} (moi)"), format!("{name} (me)")) } else { name.to_owned() };
                if widgets::item(ui, &icons::PERSON, &shown, "") {
                    e.owner = name.to_owned();
                    ui.close();
                }
            }
        });
        if !e.owner.is_empty() && widgets::item(ui, &icons::CLOSE, nobody, "") {
            e.owner.clear();
            ui.close();
        }
        let field = widgets::field(ui, &mut e.owner, label, t!("Autre nom", "Another name"));
        if field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            ui.close();
        }
    });
}

fn due(ui: &mut egui::Ui, e: &mut Edit) {
    let none = t!("Sans échéance", "No due date");
    let shown = e.due.map_or(none.to_owned(), |d| short_date(d, date::today()));
    widgets::select(ui, &icons::CALENDAR, &shown, t!("Échéance", "Due date"), true, |ui| {
        if let Some(day) = calendar::show(ui, &mut e.month, e.due) {
            e.due = Some(day);
            ui.close();
        }
        if e.due.is_some() && widgets::item(ui, &icons::CLOSE, none, "") {
            e.due = None;
            ui.close();
        }
    });
}

fn link(ui: &mut egui::Ui, e: &mut Edit, known: &Known) -> Option<Do> {
    let mut action = None;
    let none = t!("Aucun lien", "No link");
    let shown = e.link.rsplit('/').next().filter(|n| !n.is_empty()).unwrap_or(none).to_owned();
    widgets::select(ui, &icons::LINK, &shown, t!("Document ou asset lié", "Linked document or asset"), true, |ui| {
        widgets::list(ui, |ui| {
            for (name, address) in known.papers {
                if ui.push_id(address, |ui| widgets::item(ui, &icons::DOCUMENT, name, address)).inner {
                    e.link = address.clone();
                    ui.close();
                }
            }
        });
        if widgets::item(ui, &icons::CUBE, t!("Un asset…", "An asset…"), "") {
            action = Some(Do::PickAsset);
            ui.close();
        }
        if !e.link.is_empty() && widgets::item(ui, &icons::CLOSE, none, "") {
            e.link.clear();
            ui.close();
        }
    });
    action
}
