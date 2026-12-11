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

#[derive(Default)]
struct Catalog {
    work_drive: Vec<Source>,
    workshop: Vec<Source>,
    local: Vec<Source>,
    empty_folders: Vec<PathBuf>,
    providers: HashMap<String, Vec<PathBuf>>,
    used_archives: HashMap<PathBuf, Vec<ArchiveMatch>>,
    archives: HashMap<PathBuf, Vec<PathBuf>>,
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
                if !matching.is_empty() {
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
        }
        Self {
            work_drive,
            workshop,
            local,
            empty_folders,
            providers,
            used_archives,
            archives: archives_by_source,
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
        // The same chosen sources in another order are not a change to apply.
        let pending = {
            let chosen: std::collections::BTreeSet<_> = self.selection.iter().map(|source| &source.path).collect();
            let current: std::collections::BTreeSet<_> = current.iter().collect();
            chosen != current
        };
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

    pub fn picker(&mut self, ui: &mut egui::Ui, tools: &ToolPaths, busy: bool) -> bool {
        if let Some(scan) = &self.scan {
            match scan.try_recv() {
                Ok(catalog) => {
                    self.catalog = catalog;
                    self.scan = None;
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
                                if let Some(archives) = catalog.used_archives.get(&source.key) {
                                    badge.on_hover_text(
                                        archives
                                            .iter()
                                            .map(|archive| {
                                                archive
                                                    .path
                                                    .file_name()
                                                    .unwrap_or(archive.path.as_os_str())
                                                    .to_string_lossy()
                                            })
                                            .collect::<Vec<_>>()
                                            .join("\n"),
                                    );
                                }
                            } else if catalog.unavailable.contains(&source.key) {
                                ui.colored_label(
                                    crate::theme::pal().warn,
                                    t("Mod source unavailable"),
                                );
                            }
                        });
                        if let Some(usage) = usage
                            .get(&source.key)
                            .filter(|usage| !usage.required.is_empty())
                        {
                            if let Some(archives) = catalog.used_archives.get(&source.key) {
                                let required_archives = archives.iter().filter(|archive| {
                                    archive.path != source.full
                                        && archive
                                            .models
                                            .iter()
                                            .any(|model| usage.required.contains(model.as_str()))
                                });
                                for archive in required_archives {
                                    let name = archive
                                        .path
                                        .file_name()
                                        .unwrap_or(archive.path.as_os_str())
                                        .to_string_lossy();
                                    ui.horizontal(|ui| {
                                        ui.add_space(22.0);
                                        ui.add(
                                            egui::Label::new(egui::RichText::new(name).weak())
                                                .truncate(),
                                        )
                                        .on_hover_text(archive.path.display().to_string());
                                    });
                                }
                            }
                        }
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
