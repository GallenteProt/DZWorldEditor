//! A disposable, file-patched DayZDiag session.
use super::{Session, ToolPaths};
use crate::{export, fsutil::atomic_write, model_info::ModelDb, world::World, Job};
use anyhow::{ensure, Context, Result};
use serde::Serialize;
use std::{
    fs,
    path::{Path, PathBuf},
};

const PORT: u16 = 24942;
const QUERY_PORT: u16 = PORT + 3;
const BRIDGE: &str = "DZWEPreviewBridge";
const SYNC_DIR: &str = "dzwe-preview";

#[derive(Serialize)]
struct Placement<'a> {
    id: String,
    name: &'a str,
    pos: [f32; 3],
    ypr: [f32; 3],
    scale: f32,
}

fn write_placements(sync: &Path, w: &World, db: &ModelDb, revision: u32) -> Result<()> {
    let rows: Vec<_> = w
        .objects
        .iter()
        .filter(|(_, o)| w.object_exported(o))
        .map(|(id, o)| {
            let (pos, ypr) = crate::dayz_editor::to_dayz_transform(o, w, db);
            Placement {
                id: w.objects.uid(id).to_string(),
                name: w.objects.model_path(o),
                pos,
                ypr,
                scale: o.scale,
            }
        })
        .collect();
    atomic_write(&sync.join("objects.json"), &serde_json::to_vec(&rows)?)?;
    atomic_write(&sync.join("revision"), revision.to_string().as_bytes())
}

struct Junction(PathBuf);

impl Junction {
    #[cfg(windows)]
    fn new(path: PathBuf, target: &Path) -> Result<Self> {
        ensure!(
            fs::symlink_metadata(&path).is_err(),
            "{} already exists",
            path.display()
        );
        let output = super::hide(&mut std::process::Command::new("powershell.exe"))
            .args(["-NoProfile", "-NonInteractive", "-Command",
                "New-Item -ItemType Junction -Path $env:DZWE_PREVIEW_LINK -Target $env:DZWE_PREVIEW_DATA -ErrorAction Stop | Out-Null"])
            .env("DZWE_PREVIEW_LINK", &path)
            .env("DZWE_PREVIEW_DATA", target)
            .output()?;
        ensure!(
            output.status.success(),
            "Could not mount loose data at {}: {}",
            path.display(),
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(Self(path))
    }

    #[cfg(not(windows))]
    fn new(_: PathBuf, _: &Path) -> Result<Self> {
        anyhow::bail!("Playing with loose data requires DayZDiag on Windows")
    }
}

impl Drop for Junction {
    fn drop(&mut self) {
        let _ = fs::remove_dir(&self.0);
    }
}

pub struct Prepared {
    paths: ToolPaths,
    id: String,
    mission: PathBuf,
    profile: PathBuf,
    sync: PathBuf,
    db: ModelDb,
    mods: String,
    _mount: Junction,
    _client_sync: Junction,
    _data: tempfile::TempDir,
}

pub struct Preview {
    session: Session,
    prepared: Prepared,
    revision: u32,
    reported: u32,
    with_client: bool,
}

pub struct PlacementReport {
    pub applied: u32,
    pub removed: u32,
    pub failed: u32,
}

impl Preview {
    pub fn exited(&mut self) -> Result<bool> {
        if self.session.server.try_wait()?.is_some() {
            return Ok(true);
        }
        if let Some(client) = &mut self.session.client {
            return Ok(client.try_wait()?.is_some());
        }
        if self.with_client
            && self
                .prepared
                .profile
                .join("server/dzwe-preview.ready")
                .is_file()
        {
            self.session.client = Some(self.prepared.start_client()?);
        }
        Ok(false)
    }

    pub fn update(&mut self, w: &World) -> Result<()> {
        let revision = self.revision + 1;
        write_placements(&self.prepared.sync, w, &self.prepared.db, revision)?;
        self.revision = revision;
        Ok(())
    }

    pub fn take_report(&mut self) -> Option<PlacementReport> {
        let text =
            fs::read_to_string(self.prepared.profile.join("server/dzwe-preview.result")).ok()?;
        let mut fields = text.split_whitespace().map(str::parse::<u32>);
        let revision = fields.next()?.ok()?;
        let applied = fields.next()?.ok()?;
        let removed = fields.next()?.ok()?;
        let failed = fields.next()?.ok()?;
        if revision <= self.reported {
            return None;
        }
        self.reported = revision;
        Some(PlacementReport {
            applied,
            removed,
            failed,
        })
    }

    /// Keep the previous preparation available if starting the replacement fails.
    pub fn restart(&mut self, replacement: Prepared, job: &Job) -> Result<()> {
        self.session.stop();
        match replacement.launch(self.with_client, job) {
            Ok(next) => {
                *self = next;
                Ok(())
            }
            Err(error) => {
                if let Ok(session) = self.prepared.start_server(job) {
                    self.session = session;
                }
                Err(error)
            }
        }
    }
}

impl Drop for Preview {
    fn drop(&mut self) {
        self.session.stop();
    }
}

pub fn prepare(
    paths: &ToolPaths,
    mut w: World,
    db: &ModelDb,
    mods: &str,
    job: &Job,
) -> Result<Prepared> {
    ensure!(
        cfg!(windows),
        "Playing with loose data requires DayZDiag on Windows"
    );
    ensure!(paths.diag().is_file(), "DayZDiag_x64.exe not found");
    let mut paths = paths.clone();
    paths.sign_key.clear();
    // Same fallback as the build: a preview needs a writable folder even when P:\ is not mounted.
    paths.work_drive = paths.effective_work_drive();
    let export = tempfile::Builder::new()
        .prefix("DZWEPreview_")
        .tempdir_in(&paths.work_drive)?;
    let id = export
        .path()
        .file_name()
        .context("Missing preview map id")?
        .to_string_lossy()
        .to_string();
    let data = tempfile::Builder::new().prefix("dzwe-preview-").tempdir()?;
    let path = data.path();
    let profile = path.join("profile");
    let sync = profile.join("server").join(SYNC_DIR);
    write_placements(&sync, &w, db, 1)?;
    atomic_write(&sync.join("world"), id.as_bytes())?;
    w.meta.map_id.clone_from(&id);
    let options = export::ExportOptions {
        root: paths.work_drive.clone(),
        layers: true,
        world: true,
        config: true,
        source: false,
    };
    let report = export::run_preview(&w, db, &options, job)?;
    for warning in report.warnings {
        job.warn(warning);
    }

    // AddonBuilder produces game-ready WRP and materials. Mount its extracted
    // products, and give the engine only the config PBOs it needs to register them.
    let staging = tempfile::tempdir_in(path)?;
    let scratch = staging.path().join("scratch");
    let mod_dir = path.join("preview-mod");
    let addons = mod_dir.join("Addons");
    fs::create_dir_all(&addons)?;
    let temp = export.path().join(".binarize");
    // The mods of the project, as unpacked in the cache, go onto the work drive for the build.
    let links = super::PrefixLinks::new(&paths.work_drive, db.linked_roots(), job);
    super::build_pbo_at(&paths, &id, &w.meta.build_folders, &scratch, &temp, job)?;
    drop(links);
    let loose = path.join("loose");
    fs::create_dir_all(&loose)?;
    // The build makes one PBO of the map. The preview needs the map's files loose, so the editor
    // can patch them, and small config PBOs so the engine registers the world and its data.
    let map_pbo = fs::read_dir(scratch.join("Addons"))?.flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("pbo")))
        .context("The build made no PBO of the map")?;
    let unpacked = crate::linked_assets::cache_archive(&map_pbo, &staging.path().join("unpacked"), &paths.dayz_tools, job)?;
    let map = unpacked.join(&id);
    ensure!(map.is_dir(), "The built map PBO has no {id} folder");
    let mut parts: Vec<String> = super::MAP_PARTS.iter().map(|s| s.to_string()).collect();
    parts.extend(super::packing::folders(export.path()));
    for part in &parts {
        let dir = map.join(part);
        if !dir.is_dir() { continue; }
        let bootstrap = tempfile::tempdir_in(path)?;
        for file in ["config.bin", "config.cpp"] {
            if dir.join(file).is_file() {
                fs::rename(dir.join(file), bootstrap.path().join(file))?;
            }
        }
        if bootstrap.path().read_dir()?.next().is_some() {
            crate::pbo::pack(bootstrap.path(), &addons.join(format!("{part}.pbo")), &format!("{id}\\{part}"))?;
        }
        fs::rename(&dir, loose.join(part))?;
    }
    // Everything else of the map (its models, textures) goes into PBOs of its own, so the engine
    // finds `\(id)\res\...` while the world's files stay loose for the live patches.
    for entry in fs::read_dir(&map)?.flatten() {
        if !entry.file_type()?.is_dir() { continue; }
        let name = entry.file_name().to_string_lossy().to_string();
        if parts.iter().any(|p| p.eq_ignore_ascii_case(&name)) { continue; }
        crate::pbo::pack(&entry.path(), &addons.join(format!("{name}.pbo")), &format!("{id}\\{name}"))?;
    }
    ensure!(
        fs::read(
            loose
                .join("world")
                .join(format!("{}.wrp", id.to_ascii_lowercase()))
        )?
        .starts_with(b"OPRW"),
        "DayZ Tools did not produce a binarised WRP"
    );
    write_bridge(path, &addons)?;

    let mission = path.join(format!("dayzOffline.{id}"));
    if let Some(mut m) = w.mission.take() {
        crate::road_net::tunnel::sync_mission_triggers(&w, Some(&paths.work_drive), &mut m);
        m.write(&mission, false, false)?;
    } else {
        super::copy_vanilla_mission(&paths, &mission, w.meta.spawn, job)?;
    }
    let mods = [
        mods.trim().trim_end_matches(';'),
        &mod_dir.to_string_lossy(),
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join(";");
    job.check()?;
    // Both local game processes read the same atomic snapshot through their own profile.
    let client = profile.join("client");
    fs::create_dir_all(&client)?;
    let client_sync = Junction::new(client.join(SYNC_DIR), &sync)?;
    let mount = Junction::new(paths.dayz.join(&id), &loose)?;
    Ok(Prepared {
        paths,
        id,
        mission,
        profile,
        sync,
        db: db.clone(),
        mods,
        _mount: mount,
        _client_sync: client_sync,
        _data: data,
    })
}

fn write_bridge(path: &Path, addons: &Path) -> Result<()> {
    let source = path.join(BRIDGE);
    atomic_write(
        &source.join("config.cpp"),
        include_bytes!("preview/config.cpp"),
    )?;
    atomic_write(
        &source.join("scripts/5_Mission/Preview.c"),
        include_bytes!("preview/Preview.c"),
    )?;
    crate::pbo::pack(&source, &addons.join("dzwe_preview_bridge.pbo"), BRIDGE)?;
    Ok(())
}

impl Prepared {
    pub fn launch(self, with_client: bool, job: &Job) -> Result<Preview> {
        let session = self.start_server(job)?;
        Ok(Preview {
            session,
            prepared: self,
            revision: 1,
            reported: 0,
            with_client,
        })
    }

    fn command(&self, profile: &Path) -> std::process::Command {
        let mut cmd = std::process::Command::new(self.paths.diag());
        cmd.current_dir(&self.paths.dayz)
            .arg("-filePatching")
            .arg(format!("-profiles={}", profile.display()))
            .arg(format!("-mod={}", self.mods))
            .arg(format!("-port={PORT}"))
            .args(["-doLogs", "-noPause"]);
        cmd
    }

    fn start_server(&self, job: &Job) -> Result<Session> {
        job.check()?;
        let cfg = super::write_server_config_at(&self.profile, &self.id, QUERY_PORT)?;
        let server_profile = self.profile.join("server");
        let ready = server_profile.join("dzwe-preview.ready");
        if ready.is_file() {
            fs::remove_file(ready)?;
        }
        job.stage("Starting local DayZDiag preview");
        let server = super::hide(&mut self.command(&server_profile))
            .args(["-server", "-ip=127.0.0.1"])
            .arg(format!("-config={}", cfg.display()))
            .arg(format!("-mission={}", self.mission.display()))
            .spawn()
            .context("Could not start the DayZDiag preview server")?;
        Ok(Session {
            server,
            client: None,
        })
    }

    fn start_client(&self) -> Result<std::process::Child> {
        let profile = self.profile.join("client");
        fs::create_dir_all(&profile)?;
        self.command(&profile)
            .arg("-window")
            // DayZ's direct connect format takes the Steam query port as its third field.
            .arg(format!("-connect=127.0.0.1:{PORT}:{QUERY_PORT}"))
            .spawn()
            .context("Could not start the DayZDiag preview client")
    }
}
