use crate::{
    app::{App, Doc, Finish},
    i18n::{t, tf},
};
use anyhow::{Context, Result};
use dz_core::{
    assets::AssetIndex,
    dayz_editor::{self, MappingImport},
    edit::Change,
    mission::classes::ClassIndex,
    model_info::ModelDb,
    world::World,
};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};

const POLL: Duration = Duration::from_millis(750);
const RETRY: Duration = Duration::from_secs(4);

#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    modified: SystemTime,
    length: u64,
}

impl Stamp {
    fn read(path: &Path) -> std::io::Result<Self> {
        let metadata = fs::metadata(path)?;
        Ok(Self {
            modified: metadata.modified()?,
            length: metadata.len(),
        })
    }
}

#[derive(Default)]
struct Tracked {
    path: PathBuf,
    observed: Option<Stamp>,
    applied: Option<Stamp>,
    retry: Option<Instant>,
    issue: Option<String>,
}

impl Tracked {
    fn warn_once(&mut self, issue: String) -> Option<String> {
        if self.issue.as_ref() == Some(&issue) {
            return None;
        }
        self.issue = Some(issue.clone());
        Some(issue)
    }
}

#[derive(Default)]
pub(crate) struct LinkedDze {
    project_revision: u64,
    poll_at: Option<Instant>,
    files: BTreeMap<u16, Tracked>,
}

impl LinkedDze {
    pub(crate) fn reset(&mut self) {
        let project_revision = self.project_revision.wrapping_add(1);
        *self = Self {
            project_revision,
            ..Default::default()
        };
    }

    pub(crate) fn refresh(&mut self, layer: u16) {
        self.files.remove(&layer);
        self.poll_at = None;
    }
}

struct Request {
    layer: Option<u16>,
    path: PathBuf,
    observed: Option<Stamp>,
}

struct Snapshot {
    stamp: Stamp,
    mapping: MappingImport,
    warnings: Vec<String>,
}

fn resolve(project: Option<&Path>, source: &Path) -> PathBuf {
    project.map_or_else(|| source.to_owned(), |dir| dir.join(source))
}

fn linked_path(doc: &Doc, layer: u16) -> Option<PathBuf> {
    let layer = doc.world.object_layers.get(layer as usize)?;
    if layer.deleted || !doc.world.may_edit(layer) {
        return None;
    }
    Some(resolve(doc.dir.as_deref(), layer.linked_dze.as_deref()?))
}

fn same_file(a: &Path, b: &Path) -> bool {
    a == b
        || fs::canonicalize(a)
            .ok()
            .is_some_and(|a| fs::canonicalize(b).ok() == Some(a))
}

fn read_snapshot(
    request: &Request,
    world: &mut World,
    assets: &AssetIndex,
    classes: Option<&ClassIndex>,
    db: &ModelDb,
) -> Result<Option<Snapshot>> {
    let path = &request.path;
    let before = Stamp::read(path)?;
    if request.observed.is_some_and(|expected| expected != before) {
        return Ok(None);
    }
    let bytes = fs::read(path)?;
    if Stamp::read(path)? != before {
        return Ok(None);
    }
    let parsed = dayz_editor::parse_linked_dze(&bytes, world, assets, classes, db);
    if Stamp::read(path)? != before {
        return Ok(None);
    }
    let mapping = parsed?;
    let warnings = mapping
        .warnings()
        .chain(mapping.missing_files(world, db))
        .collect();
    Ok(Some(Snapshot {
        stamp: before,
        mapping,
        warnings,
    }))
}

impl App {
    pub(crate) fn pick_linked_dze(&mut self) {
        self.pick_dze(false);
    }

    pub(crate) fn pick_dze_for_wrp(&mut self) {
        self.pick_dze(true);
    }

    fn pick_dze(&mut self, export_wrp: bool) {
        if self.doc.is_none() || self.task.is_some() {
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .add_filter("DZE", &["dze"])
            .pick_file()
        else {
            return;
        };
        self.load_dze_path(path, export_wrp);
    }

    pub(crate) fn load_dze_path(&mut self, path: PathBuf, export_wrp: bool) {
        let Some(doc) = &self.doc else { return };
        if self.task.is_some() {
            self.warn(t("Another task is still running"));
            return;
        }
        if let Some(layer) = (0..doc.world.object_layers.len())
            .map(|layer| layer as u16)
            .find(|&layer| {
                linked_path(doc, layer).is_some_and(|current| same_file(&current, &path))
            })
        {
            if export_wrp {
                self.export_linked_dze(layer);
            } else {
                self.linked_dze.refresh(layer);
            }
            return;
        }
        self.load_linked_dze(
            vec![Request {
                layer: None,
                path,
                observed: None,
            }],
            export_wrp,
        );
    }

    pub(crate) fn export_linked_dze(&mut self, layer: u16) {
        if self.task.is_some() {
            self.warn(t("Another task is still running"));
            return;
        }
        let Some(path) = self.doc.as_ref().and_then(|doc| linked_path(doc, layer)) else {
            return;
        };
        self.load_linked_dze(
            vec![Request {
                layer: Some(layer),
                path,
                observed: None,
            }],
            true,
        );
    }

    pub(crate) fn tick_linked_dze(&mut self) {
        let Some(doc) = &self.doc else { return };
        let sources: BTreeMap<_, _> = (0..doc.world.object_layers.len())
            .filter_map(|index| {
                let layer = index as u16;
                Some((layer, linked_path(doc, layer)?))
            })
            .collect();
        self.linked_dze
            .files
            .retain(|layer, _| sources.contains_key(layer));
        if sources.is_empty() {
            return;
        }
        self.ctx.request_repaint_after(POLL);
        let now = Instant::now();
        if self.task.is_some() || self.linked_dze.poll_at.is_some_and(|next| next > now) {
            return;
        }
        self.linked_dze.poll_at = Some(now + POLL);
        let mut requests = Vec::new();
        let mut warnings = Vec::new();
        for (layer, path) in sources {
            let tracked = self.linked_dze.files.entry(layer).or_default();
            if tracked.path != path {
                *tracked = Tracked {
                    path: path.clone(),
                    ..Default::default()
                };
            }
            match Stamp::read(&path) {
                Ok(stamp) if tracked.observed != Some(stamp) => {
                    // Give a file being written at least one poll before parsing it.
                    tracked.observed = Some(stamp);
                    tracked.retry = None;
                    tracked.issue = None;
                }
                Ok(stamp)
                    if tracked.applied != Some(stamp)
                        && tracked.retry.is_none_or(|retry| retry <= now) =>
                {
                    requests.push(Request {
                        layer: Some(layer),
                        path,
                        observed: Some(stamp),
                    });
                }
                Ok(_) => {}
                Err(error) => {
                    tracked.observed = None;
                    tracked.applied = None;
                    if let Some(warning) =
                        tracked.warn_once(format!("{} — {error}", path.display()))
                    {
                        warnings.push(warning);
                    }
                }
            }
        }
        for warning in warnings {
            self.warn(warning);
        }
        if !requests.is_empty() {
            self.load_linked_dze(requests, false);
        }
    }

    fn load_linked_dze(&mut self, requests: Vec<Request>, export_wrp: bool) {
        let Some(doc) = &self.doc else { return };
        let mut source_world = doc.world.lite();
        let (assets, db) = (self.assets.clone(), self.db.clone());
        let classes = crate::mission_ui::class_index(self);
        let project_revision = self.linked_dze.project_revision;
        let title = t(if export_wrp {
            "Transfer DZE to WRP"
        } else {
            "Updating linked DZE"
        });
        self.spawn(title, move |job| {
            let mut snapshots = Vec::with_capacity(requests.len());
            for request in requests {
                job.check()?;
                let result = read_snapshot(
                    &request,
                    &mut source_world,
                    &assets,
                    classes.as_deref(),
                    &db,
                )
                .with_context(|| request.path.display().to_string());
                snapshots.push((request, result));
            }
            job.check()?;
            let models = source_world.objects.models;
            Ok(Box::new(move |app: &mut App| {
                if app.linked_dze.project_revision != project_revision {
                    return;
                }
                let mut applied = false;
                for (request, result) in snapshots {
                    applied |= app.finish_linked_dze(request, result, &models, export_wrp);
                }
                if export_wrp && applied {
                    app.export_map(false);
                }
            }) as Finish)
        });
    }

    fn finish_linked_dze(
        &mut self,
        request: Request,
        result: Result<Option<Snapshot>>,
        models: &[dz_core::objects::ModelRef],
        export_wrp: bool,
    ) -> bool {
        let Some(doc) = &mut self.doc else {
            return false;
        };
        if request
            .layer
            .is_some_and(|layer| linked_path(doc, layer).as_ref() != Some(&request.path))
        {
            return false;
        }
        let snapshot = match result {
            Ok(Some(snapshot)) => snapshot,
            Ok(None) if request.layer.is_some() && !export_wrp => return false,
            Ok(None) => {
                self.warn(tf(
                    "DZE changed while reading {0}",
                    &[&request.path.display().to_string()],
                ));
                return false;
            }
            Err(error) => {
                let message = format!("{error:#}");
                if let Some(tracked) = request
                    .layer
                    .and_then(|layer| self.linked_dze.files.get_mut(&layer))
                {
                    tracked.retry = Some(Instant::now() + RETRY);
                    let warning = if export_wrp {
                        Some(message)
                    } else {
                        tracked.warn_once(message)
                    };
                    if let Some(warning) = warning {
                        self.warn(warning);
                    }
                } else {
                    self.warn(message);
                }
                return false;
            }
        };
        let attached = request.layer.is_none();
        let label = t(if export_wrp {
            "Transfer DZE to WRP"
        } else if attached {
            "Link DZE mapping"
        } else {
            "Update linked DZE"
        });
        let previous_layers = (attached
            || export_wrp
                && request
                    .layer
                    .is_some_and(|layer| !doc.world.object_layers[layer as usize].export))
        .then(|| doc.world.object_layers.clone());
        let layer = if let Some(layer) = request.layer {
            layer
        } else {
            let name = request
                .path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy();
            let layer = doc.world.add_object_layer(&name);
            let target = &mut doc.world.object_layers[layer as usize];
            target.linked_dze = Some(request.path.clone());
            target.editable = false;
            layer
        };
        if export_wrp {
            doc.world.object_layers[layer as usize].export = true;
        }
        let count = snapshot.mapping.objects.len();
        let changes =
            dayz_editor::sync_linked_layer(&mut doc.world, layer, models, snapshot.mapping.objects);
        let changed = !changes.is_empty();
        let change = match (previous_layers, changed) {
            (Some(layers), true) => Some(Change::Group(vec![
                Change::ObjectLayers(layers),
                Change::Objects(changes),
            ])),
            (Some(layers), false) => Some(Change::ObjectLayers(layers)),
            (None, true) => Some(Change::Objects(changes)),
            (None, false) => None,
        };
        if let Some(change) = change {
            doc.history.push(label, change);
            doc.dirty.objects |= changed;
        }
        self.linked_dze.files.insert(
            layer,
            Tracked {
                path: request.path,
                observed: Some(snapshot.stamp),
                applied: Some(snapshot.stamp),
                ..Default::default()
            },
        );
        if attached || changed {
            self.info(tf(
                "Linked DZE updated ({0} objects)",
                &[&count.to_string()],
            ));
        }
        if attached || changed || export_wrp {
            for warning in snapshot.warnings {
                self.warn(warning);
            }
        }
        true
    }
}
