use crate::{
    app::{App, BottomTab},
    i18n::{t, tf},
};
use dz_core::{
    build::{
        self,
        preview::{Prepared, Preview},
    },
    world::World,
    Job,
};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    time::{Duration, Instant},
};

const EDIT_PAUSE: Duration = Duration::from_secs(2);
const POLL_INTERVAL: Duration = Duration::from_millis(500);
type EditRevision = (u64, u64, Option<u64>);

pub struct PreviewState {
    running: Option<Preview>,
    applied: Option<u64>,
    observed: EditRevision,
    changed_at: Option<Instant>,
    preparing: bool,
    polled_at: Instant,
}

fn revision(app: &App) -> Option<EditRevision> {
    let doc = app.doc.as_ref()?;
    Some((
        doc.history.revision,
        doc.world.objects.revision,
        doc.world.mission.as_ref().map(|m| m.rev),
    ))
}

fn world_key(w: &World) -> u64 {
    let mut hash = DefaultHasher::new();
    let mut meta = w.meta.clone();
    meta.views.clear();
    serde_json::to_vec(&(&meta, &w.layers, &w.road_net, &w.keypoints))
        .ok()
        .hash(&mut hash);
    (w.height.cols, w.height.rows, w.height.cell.to_bits()).hash(&mut hash);
    for &height in &w.height.data {
        height.to_bits().hash(&mut hash);
    }
    (w.mask.width, w.mask.height, &w.mask.data).hash(&mut hash);
    w.satellite
        .as_ref()
        .map(|image| (image.width, image.height, &image.data))
        .hash(&mut hash);
    w.holes.hash(&mut hash);
    w.tunnel_holes.hash(&mut hash);
    w.pictures.keys().for_each(|name| name.hash(&mut hash));
    w.mission
        .as_ref()
        .map(|mission| mission.rev)
        .hash(&mut hash);
    hash.finish()
}

impl App {
    pub fn start_preview(&mut self) {
        if self.task.is_some() || self.session.is_some() || self.preview.is_some() {
            return;
        }
        let Some(observed) = revision(self) else {
            return;
        };
        let key = world_key(&self.doc.as_ref().unwrap().world);
        self.preview = Some(PreviewState {
            running: None,
            applied: None,
            observed,
            changed_at: None,
            preparing: false,
            polled_at: Instant::now(),
        });
        self.bottom = BottomTab::Output;
        self.prepare_preview(key);
    }

    fn prepare_preview(&mut self, key: u64) {
        let Some(snapshot_revision) = revision(self) else {
            return;
        };
        let Some(doc) = &self.doc else { return };
        let paths = self.settings.tools.clone();
        let mods = build::play_mods(
            doc.dir.as_deref(),
            &doc.world.meta.asset_sources,
            &self.settings.extra_mods,
        );
        let (world, db) = (doc.world.clone(), self.db.clone());
        let state = self.preview.as_mut().unwrap();
        let title = if state.running.is_some() {
            t("Refreshing the DayZ preview")
        } else {
            t("Preparing the DayZ preview")
        };
        state.preparing = true;
        state.changed_at = None;
        self.spawn(title, move |job| {
            let prepared = build::preview::prepare(&paths, world, &db, &mods, job);
            Ok(Box::new(move |app: &mut App| {
                app.finish_preview(key, snapshot_revision, prepared)
            }))
        });
    }

    fn finish_preview(
        &mut self,
        key: u64,
        snapshot_revision: EditRevision,
        prepared: anyhow::Result<Prepared>,
    ) {
        let current = revision(self);
        let Some(state) = &mut self.preview else {
            return;
        };
        state.preparing = false;
        if let Some(current) = current.filter(|&current| current != snapshot_revision) {
            if self
                .doc
                .as_ref()
                .is_some_and(|doc| world_key(&doc.world) != key)
            {
                state.observed = current;
                state.changed_at.get_or_insert_with(Instant::now);
                return;
            }
        }
        let job = Job::default();
        let restarting = state.running.is_some();
        let result = prepared.and_then(|prepared| {
            if let Some(running) = &mut state.running {
                running.restart(prepared, &job)
            } else {
                state.running = Some(prepared.launch(self.settings.with_client, &job)?);
                Ok(())
            }
        });
        match result {
            Ok(()) => {
                state.applied = Some(key);
                self.info(if restarting {
                    t("DayZ preview restarted")
                } else {
                    t("DayZ preview started")
                });
            }
            Err(error) => {
                if state.running.is_none() {
                    self.preview = None;
                }
                self.error(format!("{} — {error:#}", t("DayZ preview")));
            }
        }
    }

    pub fn stop_preview(&mut self) -> bool {
        let Some(state) = self.preview.take() else {
            return false;
        };
        if state.preparing {
            if let Some(task) = &self.task {
                task.job.cancel();
            }
        }
        drop(state);
        true
    }

    pub fn tick_preview(&mut self) {
        let Some(current) = revision(self) else {
            return;
        };
        let Some(state) = &mut self.preview else {
            return;
        };
        self.ctx.request_repaint_after(POLL_INTERVAL);
        let mut report = None;
        if state.polled_at.elapsed() >= POLL_INTERVAL {
            state.polled_at = Instant::now();
            if let Some(running) = &mut state.running {
                match running.exited() {
                    Ok(false) => report = running.take_report(),
                    Ok(true) => {
                        self.stop_preview();
                        self.info(t("Test session stopped"));
                        return;
                    }
                    Err(error) => {
                        self.stop_preview();
                        self.error(format!("{} — {error:#}", t("DayZ preview")));
                        return;
                    }
                }
            }
        }
        if current != state.observed {
            state.observed = current;
            state.changed_at = Some(Instant::now());
        }
        let ready = state
            .changed_at
            .is_some_and(|at| at.elapsed() >= EDIT_PAUSE)
            && self.task.is_none()
            && !state.preparing
            && self.stroke.is_none()
            && self.mask_stroke.is_none()
            && self.mask_mod_stroke.is_none()
            && self.drag.is_none()
            && self.place_stroke.is_empty();
        if ready {
            let world = &self.doc.as_ref().unwrap().world;
            let key = world_key(world);
            if state.applied != Some(key) {
                self.prepare_preview(key);
            } else if let Some(running) = &mut state.running {
                state.changed_at = None;
                if let Err(error) = running.update(world) {
                    self.error(format!("{} — {error:#}", t("DayZ preview")));
                }
            }
        }
        if let Some(report) = report {
            if report.applied > 0 || report.removed > 0 {
                self.info(tf(
                    "DayZ preview: {0} placements applied, {1} removed",
                    &[&report.applied.to_string(), &report.removed.to_string()],
                ));
            }
            if report.failed > 0 {
                self.warn(tf(
                    "DayZ preview: {0} placements failed. Check the game RPT.",
                    &[&report.failed.to_string()],
                ));
            }
        }
    }
}
