use crate::{
    i18n::{t, tf},
    icons,
};
use dz_core::{
    build::ToolPaths,
    linked_assets::{archives, discover_mods},
    objects::ObjectStore,
};
use eframe::egui;
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
};

#[derive(Clone)]
struct Source {
    path: PathBuf,
    full: PathBuf,
    key: PathBuf,
}

impl Source {
    fn new(path: PathBuf, project: Option<&Path>) -> Self {
        let full = project.map_or_else(|| path.clone(), |dir| dir.join(&path));
        let key = full.canonicalize().unwrap_or_else(|_| full.clone());
        #[cfg(windows)]
        let key = PathBuf::from(key.to_string_lossy().to_lowercase());
        Self { path, full, key }
    }

    fn name(&self) -> String {
        self.path
            .file_name()
            .unwrap_or(self.path.as_os_str())
            .to_string_lossy()
            .into_owned()
    }
}

/// The same given sources in another order are not a change to apply.
fn sources_changed(selection: &[Source], current: &[PathBuf]) -> bool {
    let chosen: std::collections::BTreeSet<_> = selection.iter().map(|source| &source.path).collect();
    let current: std::collections::BTreeSet<_> = current.iter().collect();
    chosen != current
}

/// What the models of the map are covered by: the game data on the work drive, the chosen
/// sources, or nothing yet.
#[derive(Default)]
pub(crate) struct ModelSummary {
    pub total: usize,
    pub vanilla: usize,
    pub from_mods: usize,
    pub missing: usize,
    pub examples: Vec<String>,
}

fn summarize(
    models: &HashSet<String>,
    vanilla: &HashSet<String>,
    providers: &HashMap<String, Vec<PathBuf>>,
    selected: &HashSet<&PathBuf>,
) -> ModelSummary {
    let mut summary = ModelSummary { total: models.len(), ..Default::default() };
    let mut missing: Vec<&String> = Vec::new();
    for model in models {
        if vanilla.contains(model) {
            summary.vanilla += 1;
        } else if providers.get(model).is_some_and(|sources| sources.iter().any(|key| selected.contains(key))) {
            summary.from_mods += 1;
        } else {
            summary.missing += 1;
            missing.push(model);
        }
    }
    missing.sort_unstable();
    missing.truncate(12);
    summary.examples = missing.into_iter().cloned().collect();
    summary
}

#[derive(Default)]
struct Catalog {
    work_drive: Vec<Source>,
    workshop: Vec<Source>,
    local: Vec<Source>,
    empty_folders: Vec<PathBuf>,
    providers: HashMap<String, Vec<PathBuf>>,
    used_archives: HashMap<PathBuf, Vec<ArchiveMatch>>,
    archives: HashMap<PathBuf, Vec<PathBuf>>,
    /// Models the game data on the work drive already has.
    vanilla: HashSet<String>,
    unavailable: HashSet<PathBuf>,
}

#[derive(Default)]
struct Usage<'a> {
    required: HashSet<&'a str>,
    available: usize,
}

struct ArchiveMatch {
    path: PathBuf,
    models: Vec<String>,
}

impl Catalog {
    fn scan(
        tools: &ToolPaths,
        local_folders: Vec<PathBuf>,
        linked: Vec<Source>,
        models: HashSet<String>,
    ) -> Self {
        let mut seen = HashSet::new();
        let mut sources = |paths: Vec<PathBuf>| {
            let mut list: Vec<_> = paths
                .into_iter()
                .map(|path| Source::new(path, None))
                .filter(|source| seen.insert(source.key.clone()))
                .collect();
            list.sort_by_key(|source| source.name().to_lowercase());
            list
        };
        let mut drive = Vec::new();
        if !tools.work_drive.as_os_str().is_empty() {
            drive.extend(discover_mods(&tools.work_drive));
            drive.extend(discover_mods(&tools.work_drive.join("Mods")));
        }
        let work_drive = sources(drive);
        let workshop = sources(
            tools
                .workshop_roots()
                .iter()
                .flat_map(|root| discover_mods(root))
                .collect(),
        );
        let mut local = Vec::new();
        let mut empty_folders = Vec::new();
        for folder in local_folders {
            let mut found = discover_mods(&folder);
            found.extend(discover_mods(&folder.join("Mods")));
            if found.is_empty() && archives(&folder).is_ok() {
                found.push(folder.clone());
            }
            if found.is_empty() {
                empty_folders.push(folder);
            }
            local.extend(found);
        }
        let local = sources(local);
        let candidates = work_drive
            .iter()
            .chain(&workshop)
            .chain(&local)
            .chain(&linked);
        let mut providers: HashMap<String, Vec<PathBuf>> = HashMap::new();
        let mut used_archives: HashMap<_, Vec<_>> = HashMap::new();
        let mut archives_by_source: HashMap<PathBuf, Vec<PathBuf>> = HashMap::new();
        let mut unavailable = HashSet::new();
        let mut scanned = HashSet::new();
        for source in candidates.filter(|source| scanned.insert(&source.key)) {
            let Ok(archives) = archives(&source.full) else {
                unavailable.insert(source.key.clone());
                continue;
            };
            if models.is_empty() {
                archives_by_source.insert(source.key.clone(), archives);
                continue;
            }
            for archive in archives {
                let matching: Vec<_> = dz_core::pbo::model_paths(&archive)
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|model| models.contains(model))
                    .collect();
                for model in &matching {
                    let available = providers.entry(model.clone()).or_default();
                    if available.last() != Some(&source.key) {
                        available.push(source.key.clone());
                    }
                }
                archives_by_source
                    .entry(source.key.clone())
                    .or_default()
                    .push(archive.clone());
                used_archives
                    .entry(source.key.clone())
                    .or_default()
                    .push(ArchiveMatch {
                        path: archive,
                        models: matching,
                    });
            }
        }
        let mut vanilla = HashSet::new();
        if !models.is_empty() && tools.work_drive.is_dir() {
            // The model database resolves the folded paths with the spelling on disk.
            let db = dz_core::model_info::ModelDb::new(tools.work_drive.clone());
            for model in &models {
                if db.file(model).is_file() {
                    vanilla.insert(model.clone());
                }
            }
        }
        Self {
            work_drive,
            workshop,
            local,
            empty_folders,
            providers,
            used_archives,
            archives: archives_by_source,
            vanilla,
            unavailable,
        }
    }

    fn usage(&self, selected: &[Source]) -> HashMap<&PathBuf, Usage<'_>> {
        let selected: HashSet<_> = selected.iter().map(|source| &source.key).collect();
        let mut usage: HashMap<_, Usage> = HashMap::new();
        for (model, providers) in &self.providers {
            for key in providers {
                usage.entry(key).or_default().available += 1;
            }
            let preferred = if providers.len() == 1 {
                providers.first()
            } else {
                let mut enabled = providers.iter().filter(|key| selected.contains(key));
                let first = enabled.next();
                if enabled.next().is_none() {
                    first
                } else {
                    None
                }
            };
            if let Some(key) = preferred {
                usage
                    .entry(key)
                    .or_default()
                    .required
                    .insert(model.as_str());
            }
        }
        usage
    }
}

/// The catalog of mod sources around a project, matched against the models it places.
#[derive(Default)]
pub struct ProjectMods {
    scan: Option<Receiver<Catalog>>,
    catalog: Catalog,
    local_folders: Vec<PathBuf>,
    selection: Vec<Source>,
    other: Vec<Source>,
    search: String,
    models: HashSet<String>,
    model_revision: Option<u64>,
    /// A catalog was read, so a missing model is known rather than unknown.
    scanned: bool,
}

impl ProjectMods {
    pub fn for_project(
        tools: &ToolPaths,
        ctx: &egui::Context,
        project: Option<&Path>,
        current: &[PathBuf],
        objects: &ObjectStore,
    ) -> Self {
        let other: Vec<_> = current
            .iter()
            .map(|path| Source::new(path.clone(), project))
            .collect();
        let mut mods = Self {
            selection: other.clone(),
            other,
            ..Default::default()
        };
        mods.update_models(objects);
        mods.scan(tools, ctx);
        mods
    }

    fn update_models(&mut self, objects: &ObjectStore) -> bool {
        if self.model_revision == Some(objects.revision) {
            return false;
        }
        self.model_revision = Some(objects.revision);
        let indices: HashSet<_> = objects.iter().map(|(_, object)| object.model).collect();
        let models = indices
            .into_iter()
            .map(|index| objects.models[index as usize].path.clone())
            .collect();
        let previous = std::mem::replace(&mut self.models, models);
        self.models != previous
    }

    fn scan(&mut self, tools: &ToolPaths, ctx: &egui::Context) {
        self.scanned = false;
        let (send, receive) = mpsc::channel();
        let (tools, folders, ctx) = (tools.clone(), self.local_folders.clone(), ctx.clone());
        let (linked, models) = (self.other.clone(), self.models.clone());
        std::thread::spawn(move || {
            let _ = send.send(Catalog::scan(&tools, folders, linked, models));
            ctx.request_repaint();
        });
        self.scan = Some(receive);
    }

    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        tools: &ToolPaths,
        objects: &ObjectStore,
        current: &[PathBuf],
        busy: bool,
    ) -> Option<Vec<PathBuf>> {
        if self.update_models(objects) {
            self.scan(tools, ui.ctx());
        }
        let refresh = self.picker(ui, tools, busy);
        let pending = sources_changed(&self.selection, current);
        if ui
            .add_enabled(pending && !busy, egui::Button::new(t("Apply")))
            .clicked()
        {
            Some(self.selected_sources())
        } else {
            refresh.then(|| current.to_vec())
        }
    }

    pub fn selected_sources(&self) -> Vec<PathBuf> {
        self.selection
            .iter()
            .map(|source| source.path.clone())
            .collect()
    }

    pub fn can_open(&self) -> bool {
        self.scan.is_none()
    }

    pub fn scanned(&self) -> bool {
        self.scanned
    }

    /// How the models of the map are covered by the game data and the chosen sources.
    pub(crate) fn summary(&self) -> ModelSummary {
        let selected: HashSet<_> = self.selection.iter().map(|source| &source.key).collect();
        summarize(&self.models, &self.catalog.vanilla, &self.catalog.providers, &selected)
    }

    pub fn picker(&mut self, ui: &mut egui::Ui, tools: &ToolPaths, busy: bool) -> bool {
        if let Some(scan) = &self.scan {
            match scan.try_recv() {
                Ok(catalog) => {
                    self.catalog = catalog;
                    self.scan = None;
                    self.scanned = true;
                }
                Err(TryRecvError::Disconnected) => self.scan = None,
                Err(TryRecvError::Empty) => {}
            }
        }

        let mut refresh = false;
        let mut add_pbos = false;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(self.scan.is_none(), egui::Button::new(t("Add local mod")))
                .clicked()
            {
                if let Some(folder) = rfd::FileDialog::new()
                    .set_title(t("Add local mod"))
                    .pick_folder()
                {
                    if !self.local_folders.contains(&folder) {
                        self.local_folders.push(folder);
                    }
                    self.search.clear();
                    self.scan(tools, ui.ctx());
                }
            }
            add_pbos = ui.button(t("Add PBO")).clicked();
            refresh = ui
                .add_enabled(
                    self.scan.is_none() && !busy,
                    egui::Button::new(icons::ARROWS_CLOCKWISE),
                )
                .on_hover_text(t("Reload"))
                .clicked();
            if self.scan.is_some() {
                ui.spinner();
            }
        });
        if refresh {
            self.scan(tools, ui.ctx());
        }
        if add_pbos {
            let files = rfd::FileDialog::new()
                .add_filter("PBO", &["pbo"])
                .pick_files()
                .unwrap_or_default();
            let added = !files.is_empty();
            for path in files {
                let source = Source::new(path, None);
                if !self.other.iter().any(|entry| entry.key == source.key) {
                    self.other.push(source.clone());
                }
                if !self.selection.iter().any(|entry| entry.key == source.key) {
                    self.selection.push(source);
                }
            }
            if added {
                self.search.clear();
                self.scan(tools, ui.ctx());
            }
        }
        ui.add(
            egui::TextEdit::singleline(&mut self.search)
                .hint_text(t("Search..."))
                .desired_width(f32::INFINITY),
        );
        if self.scanned && !self.models.is_empty() {
            let summary = self.summary();
            let color = if summary.missing == 0 { crate::theme::pal().ok } else { crate::theme::pal().warn };
            ui.colored_label(
                color,
                tf(
                    "Missing {0} of {1} models",
                    &[&summary.missing.to_string(), &summary.total.to_string()],
                ),
            );
            ui.weak(tf(
                "Vanilla {0}, from mods {1}",
                &[&summary.vanilla.to_string(), &summary.from_mods.to_string()],
            ));
        }
        let query = self.search.trim().to_lowercase();
        let catalog = &self.catalog;
        let selection = &mut self.selection;
        let usage = catalog.usage(selection);
        let groups = [
            ("Local mods", &catalog.local),
            ("Work drive", &catalog.work_drive),
            ("Steam Workshop", &catalog.workshop),
        ];
        let other: Vec<_> = self
            .other
            .iter()
            .filter(|source| {
                !groups
                    .iter()
                    .any(|(_, entries)| entries.iter().any(|entry| entry.key == source.key))
            })
            .cloned()
            .collect();
        let groups = groups.into_iter().chain([("Other sources", &other)]);
        let required = |source: &Source| {
            usage
                .get(&source.key)
                .is_some_and(|count| !count.required.is_empty())
        };
        let mut required_sources: Vec<_> = groups
            .clone()
            .flat_map(|(_, sources)| sources)
            .filter(|source| required(source))
            .collect();
        required_sources.sort_by_cached_key(|source| source.name().to_lowercase());
        let groups = std::iter::once(("Required PBOs", required_sources)).chain(groups.map(
            |(title, entries)| {
                (
                    title,
                    entries.iter().filter(|source| !required(source)).collect(),
                )
            },
        ));
        let any = egui::ScrollArea::vertical()
            .id_salt("project_mod_list")
            .max_height(240.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                let mut any = false;
                for (title, entries) in groups {
                    let mut matches = entries
                        .into_iter()
                        .filter(|source| {
                            source
                                .path
                                .to_string_lossy()
                                .to_lowercase()
                                .contains(&query)
                                || catalog.archives.get(&source.key).is_some_and(|names| {
                                    names.iter().any(|archive| {
                                        archive
                                            .file_name()
                                            .unwrap_or(archive.as_os_str())
                                            .to_string_lossy()
                                            .to_lowercase()
                                            .contains(&query)
                                    })
                                })
                                || catalog.used_archives.get(&source.key).is_some_and(|archives| {
                                    archives.iter().any(|archive| {
                                        archive
                                            .path
                                            .to_string_lossy()
                                            .to_lowercase()
                                            .contains(&query)
                                    })
                                })
                        })
                        .peekable();
                    if matches.peek().is_none() {
                        continue;
                    }
                    any = true;
                    ui.strong(t(title));
                    for source in matches {
                        let archives = catalog.archives.get(&source.key).map(Vec::as_slice).unwrap_or_default();
                        let mut header = |ui: &mut egui::Ui| {
                            ui.horizontal_wrapped(|ui| {
                                let mut checked = selection.iter().any(|entry| entry.key == source.key);
                                if ui
                                    .checkbox(&mut checked, source.name())
                                    .on_hover_text(source.path.display().to_string())
                                    .changed()
                                {
                                    if checked {
                                        let saved =
                                            self.other.iter().find(|entry| entry.key == source.key);
                                        selection.push(saved.unwrap_or(source).clone());
                                    } else {
                                        selection.retain(|entry| entry.key != source.key);
                                    }
                                }
                                if let Some(usage) = usage.get(&source.key) {
                                    let badge = if !usage.required.is_empty() {
                                        ui.colored_label(
                                            crate::theme::pal().ok,
                                            tf(
                                                "Used by map ({0})",
                                                &[&usage.required.len().to_string()],
                                            ),
                                        )
                                    } else {
                                        ui.weak(tf(
                                            "Alternative for {0} models",
                                            &[&usage.available.to_string()],
                                        ))
                                    };
                                    if let Some(used) = catalog.used_archives.get(&source.key) {
                                        let names: Vec<_> = used
                                            .iter()
                                            .filter(|archive| !archive.models.is_empty())
                                            .map(|archive| {
                                                archive
                                                    .path
                                                    .file_name()
                                                    .unwrap_or(archive.path.as_os_str())
                                                    .to_string_lossy()
                                            })
                                            .collect();
                                        if !names.is_empty() {
                                            badge.on_hover_text(names.join("\n"));
                                        }
                                    }
                                } else if catalog.unavailable.contains(&source.key) {
                                    ui.colored_label(
                                        crate::theme::pal().warn,
                                        t("Mod source unavailable"),
                                    );
                                }
                            });
                        };
                        if source.full.is_file() || archives.is_empty() {
                            header(ui);
                            continue;
                        }
                        // The PBOs of the mod stay behind an arrow, so a long list is not in the way.
                        let id = ui.make_persistent_id(("mod_pbos", source.key.clone()));
                        egui::collapsing_header::CollapsingState::load_with_default_open(
                            ui.ctx(),
                            id,
                            false,
                        )
                        .show_header(ui, |ui| header(ui))
                        .body(|ui| {
                            for archive in archives {
                                let used = catalog
                                    .used_archives
                                    .get(&source.key)
                                    .and_then(|list| list.iter().find(|entry| entry.path == *archive))
                                    .map_or(0, |entry| entry.models.len());
                                let name = archive
                                    .file_name()
                                    .unwrap_or(archive.as_os_str())
                                    .to_string_lossy();
                                let text = if used > 0 { format!("{name} · {used}") } else { name.to_string() };
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::Label::new(egui::RichText::new(text).weak()).truncate(),
                                    )
                                    .on_hover_text(archive.display().to_string());
                                });
                            }
                        });
                    }
                    ui.add_space(4.0);
                }
                any
            })
            .inner;
        if !any && self.scan.is_none() {
            ui.weak(t(if query.is_empty() {
                "No mods found"
            } else {
                "No matching mods"
            }));
        }
        for folder in &catalog.empty_folders {
            ui.weak(tf("No mods found in {0}", &[&folder.display().to_string()]));
        }
        refresh
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_order_of_the_same_sources_is_not_a_change() {
        let selection = [Source::new("A".into(), None), Source::new("B".into(), None)];
        assert!(!sources_changed(&selection, &[PathBuf::from("B"), PathBuf::from("A")]));
        assert!(sources_changed(&selection, &[PathBuf::from("A")]));
        assert!(sources_changed(&selection, &[PathBuf::from("A"), PathBuf::from("C")]));
    }

    #[test]
    fn the_summary_counts_vanilla_and_chosen_sources() {
        let models: HashSet<String> = ["dz\\a.p3d", "mod\\b.p3d", "mod\\c.p3d", "mod\\d.p3d"]
            .into_iter()
            .map(str::to_string)
            .collect();
        let vanilla: HashSet<String> = ["dz\\a.p3d".to_string()].into_iter().collect();
        let key_b = PathBuf::from("key-b");
        let mut providers: HashMap<String, Vec<PathBuf>> = HashMap::new();
        providers.insert("mod\\b.p3d".into(), vec![key_b.clone()]);
        providers.insert("mod\\c.p3d".into(), vec![PathBuf::from("key-c")]);
        let selected: HashSet<&PathBuf> = [&key_b].into_iter().collect();
        let summary = summarize(&models, &vanilla, &providers, &selected);
        assert_eq!(
            (summary.total, summary.vanilla, summary.from_mods, summary.missing),
            (4, 1, 1, 2)
        );
        assert_eq!(summary.examples, ["mod\\c.p3d", "mod\\d.p3d"]);
    }
}
