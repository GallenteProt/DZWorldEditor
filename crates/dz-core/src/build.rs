//! Finds DayZ Tools and the game, packs the map and starts a local test session.
use crate::{road_net::packing, Job};
use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub mod preview;

#[derive(Clone, Debug, Serialize, Deserialize, Default, PartialEq)]
pub struct ToolPaths {
    pub work_drive: PathBuf,
    pub dayz_tools: PathBuf,
    pub dayz: PathBuf,
    /// Private key (`.biprivatekey`) the built PBOs are signed with; empty leaves them unsigned.
    #[serde(default)]
    pub sign_key: PathBuf,
}

#[cfg(windows)]
fn hide(c: &mut Command) -> &mut Command {
    use std::os::windows::process::CommandExt;
    c.creation_flags(0x0800_0000)
}
#[cfg(not(windows))]
fn hide(c: &mut Command) -> &mut Command {
    c
}
pub(crate) fn hidden(c: &mut Command) -> &mut Command {
    hide(c)
}

#[cfg(windows)]
fn reg_value(key: &str, value: &str) -> Option<String> {
    let out = hide(Command::new("reg").args(["query", key, "/v", value])).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().find(|l| l.trim_start().to_ascii_lowercase().starts_with(&value.to_ascii_lowercase()))?;
    let (_, v) = line.split_once("REG_SZ")?;
    Some(v.trim().to_string())
}

#[cfg(not(windows))]
fn reg_value(_key: &str, _value: &str) -> Option<String> { None }

fn steam_libraries() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut roots = Vec::new();
    if let Some(root) = std::env::var_os("STEAM_ROOT") { roots.push(PathBuf::from(root)); }
    if let Some(root) = reg_value("HKCU\\Software\\Valve\\Steam", "SteamPath") { roots.push(PathBuf::from(root)); }
    if !cfg!(windows) {
        if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
            for rel in [".local/share/Steam", ".steam/steam", ".var/app/com.valvesoftware.Steam/.local/share/Steam", "Library/Application Support/Steam"] {
                roots.push(home.join(rel));
            }
        }
    }
    for steam in roots {
        if !steam.is_dir() { continue; }
        out.push(steam.clone());
        if let Ok(text) = std::fs::read_to_string(steam.join("steamapps/libraryfolders.vdf")) {
        for l in text.lines() {
            if l.trim_start().starts_with("\"path\"") {
                if let Some(v) = l.split('"').nth(3) {
                    out.push(PathBuf::from(v.replace("\\\\", "\\")));
                }
            }
        }
        }
    }
    out.dedup();
    out
}

/// Best guess of where everything is; every field may be corrected in the settings.
pub fn detect() -> ToolPaths {
    let work_drive = std::env::var_os("DAYZ_PDRIVE_PATH").map(PathBuf::from)
        .unwrap_or_else(|| if cfg!(windows) { PathBuf::from("P:\\") } else {
            std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("P")
        });
    let mut p = ToolPaths { work_drive, ..Default::default() };
    if let Some(v) = reg_value("HKCU\\Software\\bohemia interactive\\Dayz Tools", "path") {
        p.dayz_tools = PathBuf::from(v);
    }
    let libraries = steam_libraries();
    for lib in &libraries {
        let c = lib.join("steamapps/common");
        if !p.dayz_tools.join("Bin/AddonBuilder/AddonBuilder.exe").is_file() && c.join("DayZ Tools/Bin/AddonBuilder/AddonBuilder.exe").is_file() {
            p.dayz_tools = c.join("DayZ Tools");
        }
        if !p.dayz.join("DayZDiag_x64.exe").is_file() && c.join("DayZ/DayZDiag_x64.exe").is_file() {
            p.dayz = c.join("DayZ");
        }
    }
    p
}

impl ToolPaths {
    /// The folder the export and the build work in: the configured work drive, or a folder of the
    /// application's own when that drive is not mounted, so a map can be built without `P:\` and
    /// models come only from the unpacked mods.
    pub fn effective_work_drive(&self) -> PathBuf {
        if self.work_drive.is_dir() {
            return self.work_drive.clone();
        }
        let root = std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("DayZWorldCraft")
            .join("work-drive");
        let _ = std::fs::create_dir_all(&root);
        root
    }
    /// The named Workshop mod folders beside the configured or detected DayZ installations.
    pub fn workshop_roots(&self) -> Vec<PathBuf> {
        let mut roots = Vec::new();
        if !self.dayz.as_os_str().is_empty() {
            roots.push(self.dayz.join("!Workshop"));
        }
        roots.extend(steam_libraries().into_iter()
            .map(|library| library.join("steamapps/common/DayZ/!Workshop")));
        let mut seen = std::collections::HashSet::new();
        roots.retain(|root| seen.insert(root.clone()) && root.is_dir());
        roots
    }

    pub fn sign_tool(&self) -> PathBuf {
        self.dayz_tools.join("Bin/DsUtils/DSSignFile.exe")
    }
    pub fn addon_builder(&self) -> PathBuf {
        self.dayz_tools.join("Bin/AddonBuilder/AddonBuilder.exe")
    }
    pub fn binarize(&self) -> PathBuf {
        let dir = self.dayz_tools.join("Bin/Binarize");
        let lower = dir.join("binarize.exe");
        if lower.is_file() { lower } else { dir.join("Binarize.exe") }
    }
    pub fn cfg_convert(&self) -> PathBuf {
        let dir = self.dayz_tools.join("Bin/CfgConvert");
        let lower = dir.join("cfgConvert.exe");
        if lower.is_file() { lower } else { dir.join("CfgConvert.exe") }
    }
    pub fn navmesh_generator(&self) -> PathBuf {
        self.dayz_tools.join("Bin/NavMeshGenerator/NavMeshGenerator_x64.exe")
    }
    pub fn diag(&self) -> PathBuf {
        self.dayz.join("DayZDiag_x64.exe")
    }
    /// Problems to show the user before building.
    pub fn check(&self) -> Vec<String> {
        let mut v = Vec::new();
        if !self.work_drive.is_dir() {
            v.push(format!("Work drive {} is not mounted", self.work_drive.display()));
        }
        if !self.addon_builder().is_file() {
            v.push("AddonBuilder.exe not found; set the DayZ Tools folder".into());
        }
        if !self.binarize().is_file() {
            v.push("Binarize.exe not found; install DayZ Tools".into());
        }
        if cfg!(target_os = "linux") && self.work_drive.is_dir() && self.addon_builder().is_file() {
            if let Err(e) = crate::tool_runtime::windows_command(&self.addon_builder(), &steam_libraries()) {
                v.push(e.to_string());
            }
            if let Err(e) = crate::tool_runtime::ToolPathMap::new(&self.work_drive)
                .and_then(|m| m.convert(&self.dayz_tools)) {
                v.push(e.to_string());
            }
        }
        v
    }
}

fn stream(mut cmd: Command, job: &Job) -> Result<i32> {
    let mut child = hide(cmd.stdout(Stdio::piped()).stderr(Stdio::piped())).spawn().context("Could not start the tool")?;
    let out = child.stdout.take().unwrap();
    let err = child.stderr.take().unwrap();
    let j = job.clone();
    let a = std::thread::spawn(move || {
        for l in BufReader::new(out).lines().map_while(Result::ok) { j.log(l); }
    });
    let j = job.clone();
    let b = std::thread::spawn(move || {
        for l in BufReader::new(err).lines().map_while(Result::ok) { j.log(l); }
    });
    let status = loop {
        if job.cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(anyhow::anyhow!("Cancelled"));
        }
        if let Some(status) = child.try_wait()? { break status; }
        std::thread::sleep(std::time::Duration::from_millis(50));
    };
    let _ = a.join();
    let _ = b.join();
    Ok(status.code().unwrap_or(-1))
}

pub fn mod_folder(paths: &ToolPaths, id: &str) -> PathBuf {
    paths.work_drive.join("Mods").join(format!("@{id}"))
}

/// Resolve project asset sources that belong to a loadable DayZ mod. A loose PBO can
/// provide editor assets, but DayZ's `-mod` argument needs a folder containing Addons.
pub fn play_mods(project: Option<&Path>, sources: &[PathBuf], extra: &str) -> String {
    let mut mods: Vec<PathBuf> = Vec::new();
    let identity = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_owned());
    let mut seen = Vec::new();
    let mut add = |path: PathBuf| {
        let key = identity(&path);
        if !seen.iter().any(|p: &PathBuf| if cfg!(windows) {
            p.to_string_lossy().eq_ignore_ascii_case(&key.to_string_lossy())
        } else {
            *p == key
        }) {
            seen.push(key);
            mods.push(path);
        }
    };
    for path in extra.split(';').map(str::trim).filter(|path| !path.is_empty()) {
        add(PathBuf::from(path));
    }
    for source in sources {
        let full = project.map_or_else(|| source.clone(), |dir| dir.join(source));
        let folder = if full.is_file() { full.parent().unwrap_or(&full) } else { &full };
        if folder.join("Addons").is_dir() {
            add(folder.to_owned());
        } else if let Some(parent) = folder.parent().filter(|p| p.join("Addons").is_dir()) {
            if folder.file_name().is_some_and(|name| name.eq_ignore_ascii_case("Addons")) {
                add(parent.to_owned());
            }
        }
    }
    mods.iter().map(|path| path.to_string_lossy()).collect::<Vec<_>>().join(";")
}

/// Folders of the export packed each into a PBO of its own; `surfaces` holds the map's own
/// and changed surfaces (CfgSurfaces) when it has any. The generated roads have folders of
/// their own beside these (`road_net::packing`).
pub const MAP_PARTS: [&str; 5] = ["world", "data", "navmesh", "surfaces", "ce"];

/// The biggest PBO the game can use.
const PBO_LIMIT: u64 = 2 * 1024 * 1024 * 1024;

fn has_files(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|mut d| d.next().is_some())
}

/// A folder of the work drive packed with the map into a PBO of its own: buildings and other
/// content of the map's mod.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct BuildFolder {
    /// Relative to the work drive, e.g. `MyMap\structures`; it is also the PBO prefix.
    pub folder: String,
    pub enabled: bool,
    /// Binarised with AddonBuilder (models, configs); off packs the files as they are, for
    /// models that are binarised already.
    pub binarize: bool,
}

impl BuildFolder {
    pub fn new(folder: &str) -> Self {
        Self { folder: normalize(folder), enabled: true, binarize: true }
    }
    /// The PBO's file name without `.pbo`: the part after the map's folder, or the whole path.
    pub fn pbo_name(&self, id: &str) -> String {
        let f = normalize(&self.folder);
        let inside = f.len() > id.len() + 1 && f[..id.len()].eq_ignore_ascii_case(id) && f.as_bytes()[id.len()] == b'\\';
        let name = if inside { &f[id.len() + 1..] } else { &f[..] };
        name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' }).collect()
    }
}

fn normalize(folder: &str) -> String {
    folder.trim().replace('/', "\\").trim_matches('\\').to_string()
}

// Game prefixes always use backslashes; host filesystem paths use native components.
fn resolve_work_folder(root: &Path, prefix: &str) -> Result<PathBuf> {
    let mut path = root.to_path_buf();
    for component in prefix.split(['\\', '/']) {
        ensure!(!component.is_empty() && component != "." && component != ".." && !component.contains(':'),
            "Invalid work-drive folder: {prefix}");
        path.push(component);
    }
    Ok(path)
}

/// Folders inside `P:\<id>` that the export does not write, which may hold buildings and other
/// content of the mod, as `<id>\<folder>`.
pub fn mod_folders(work_drive: &Path, id: &str) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(work_drive.join(id)) else { return Vec::new() };
    let mut out: Vec<String> = rd
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| !n.starts_with('.') && !MAP_PARTS.iter().any(|p| p.eq_ignore_ascii_case(n)) && !packing::is_folder(n) && !n.eq_ignore_ascii_case("source"))
        .map(|n| format!("{id}\\{n}"))
        .collect();
    out.sort_by_key(|n| n.to_ascii_lowercase());
    out
}

/// Runs AddonBuilder on `source`, writing its PBO into `out`.
fn addon_builder(paths: &ToolPaths, source: &Path, out: &Path, prefix: &str, temp: &Path, include: &Path, job: &Job) -> Result<i32> {
    let m = crate::tool_runtime::ToolPathMap::new(&paths.work_drive)?;
    let tools_dir = m.convert(&paths.dayz_tools)?;
    let mut c = crate::tool_runtime::windows_command(&paths.addon_builder(), &steam_libraries())?;
    c.current_dir(&paths.work_drive)
        .arg(m.convert(source)?)
        .arg(m.convert(out)?)
        .arg(format!("-prefix={prefix}"))
        .arg(format!("-temp={}", m.convert(temp)?))
        .arg(format!("-project={}", m.convert(&paths.work_drive)?))
        .arg(format!("-include={}", m.convert(include)?))
        .arg(format!("-toolsDirectory={tools_dir}"))
        .arg("-binarizeFullLogs")
        .arg("-clear");
    let code = stream(c, job)?;
    if job.cancelled() {
        bail!("Cancelled");
    }
    Ok(code)
}

/// Prefixes of mod PBOs, linked from the unpacked cache onto the work drive while a build runs,
/// then removed again: AddonBuilder and Binarize read models only through the work drive, and the
/// cache folder may live anywhere (no `P:` of the user's own is needed).
pub(crate) struct PrefixLinks {
    made: Vec<PathBuf>,
}

impl Drop for PrefixLinks {
    fn drop(&mut self) {
        for link in &self.made {
            crate::linked_assets::unlink_dir(link);
        }
    }
}

impl PrefixLinks {
    /// Links `target` at `link` when nothing of that name is there yet, and removes it again when
    /// the build ends.
    pub(crate) fn link_if_free(&mut self, link: &Path, target: &Path, job: &Job) {
        if std::fs::symlink_metadata(link).is_ok() { return; }
        match crate::linked_assets::link_dir(link, target) {
            Ok(()) => {
                job.log(format!("Linked {} for the build", link.display()));
                self.made.push(link.to_path_buf());
            }
            Err(e) => job.log(format!("WARNING: could not link {}: {e:#}", link.display())),
        }
    }
    /// Links each folder of an unpacked PBO at the top of the work drive, unless something of that
    /// name is already there (the work drive wins, so vanilla data is never replaced).
    pub(crate) fn new(work_drive: &Path, unpacked: &[PathBuf], job: &Job) -> Self {
        let mut links = Self { made: Vec::new() };
        for root in unpacked {
            let Ok(entries) = std::fs::read_dir(root) else { continue };
            for entry in entries.flatten() {
                if !entry.file_type().is_ok_and(|t| t.is_dir()) { continue; }
                links.link_if_free(&work_drive.join(entry.file_name()), &entry.path(), job);
            }
        }
        links
    }
}

/// Builds the map into one PBO, `@<id>\Addons\<id>.pbo`: the exported parts go through
/// AddonBuilder one by one, are put together again and packed once. The linked mods supply their
/// models through prefixes linked for the build, so the user only points at folders with PBOs.
pub fn build_pbo(paths: &ToolPaths, id: &str, extra: &[BuildFolder], unpacked: &[PathBuf], job: &Job) -> Result<PathBuf> {
    // AddonBuilder takes its `-project` for the whole world and reads every folder under it, so the
    // build gets a project of its own: the exported map and the prefixes of the linked mods. The
    // user's work drive is never the project root, and a mounted vanilla folder is never walked.
    let export_root = paths.effective_work_drive();
    let map = export_root.join(id);
    ensure!(map.join("world").is_dir(), "Export the map first: {} does not exist", map.join("world").display());
    let project = tempfile::Builder::new().prefix("dzwe-project-").tempdir()?;
    let id_link = project.path().join(id);
    crate::linked_assets::link_dir(&id_link, &map)
        .with_context(|| format!("Could not link the exported map at {}", id_link.display()))?;
    let links = PrefixLinks::new(project.path(), unpacked, job);
    // Models of the map may come from the game data on the work drive (`dz`, `core`, ...).
    // Only the top folders the WRP names are linked, so nothing else of the drive is walked.
    let mut links = links;
    let wrp_path = map.join("world").join(format!("{}.wrp", id.to_ascii_lowercase()));
    if let Ok(bytes) = std::fs::read(&wrp_path) {
        if !bytes.starts_with(b"OPRW") {
            if let Ok(wrp) = crate::wrp::Wrp::parse(&bytes) {
                let mut prefixes: Vec<&str> = wrp.objects.iter().filter_map(|o| o.model.split('\\').next()).collect();
                prefixes.sort_by_key(|p| p.to_ascii_lowercase());
                prefixes.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
                for prefix in prefixes {
                    let source = export_root.join(prefix);
                    if prefix.is_empty() || !source.is_dir() { continue; }
                    links.link_if_free(&project.path().join(prefix), &source, job);
                }
            }
        }
    }
    // Folders of the map's mod built besides the map (`<id>\props`, or another folder of the work
    // drive): each gets its top folder in the build project, so AddonBuilder sees it there.
    for f in extra.iter().filter(|f| f.enabled && !normalize(&f.folder).is_empty()) {
        let top = normalize(&f.folder).split('\\').next().unwrap_or_default().to_string();
        let source = export_root.join(&top);
        let link = project.path().join(&top);
        if top.is_empty() || !source.is_dir() || std::fs::symlink_metadata(&link).is_ok() { continue; }
        if let Err(e) = crate::linked_assets::link_dir(&link, &source) {
            job.log(format!("WARNING: could not link {}: {e:#}", source.display()));
        }
    }
    let mut tool_paths = paths.clone();
    tool_paths.work_drive = project.path().to_path_buf();
    let target = ToolPaths { work_drive: export_root.clone(), ..paths.clone() };
    let temp = project.path().join("temp");
    // One PBO of the map: world, data, navmesh, surfaces, its own models and generated roads all
    // live under `<id>` and keep those paths inside the archive.
    let built = build_pbo_at(&tool_paths, id, extra, &mod_folder(&target, id), &temp, job);
    drop(links);
    built
}

fn build_pbo_at(paths: &ToolPaths, id: &str, extra: &[BuildFolder], mod_dir: &Path, temp: &Path, job: &Job) -> Result<PathBuf> {
    ensure!(paths.addon_builder().is_file(), "AddonBuilder.exe not found");
    ensure!(paths.binarize().is_file(), "Binarize.exe not found");
    let root = paths.work_drive.join(id);
    ensure!(root.join("world").is_dir(), "Export the map first: {} does not exist", root.join("world").display());
    let wrp_path = root.join("world").join(format!("{}.wrp", id.to_ascii_lowercase()));
    if wrp_path.is_file() {
        let bytes = std::fs::read(&wrp_path)?;
        if !bytes.starts_with(b"OPRW") {
            let wrp = crate::wrp::Wrp::parse(&bytes).with_context(|| format!("Reading {}", wrp_path.display()))?;
            let db = crate::model_info::ModelDb::new(&paths.work_drive);
            let models: std::collections::BTreeSet<_> = wrp.objects.iter().map(|object| &object.model).collect();
            let missing: Vec<_> = models.into_iter().filter(|model| !db.file(model).is_file()).collect();
            let examples = missing.iter().take(8).map(|model| model.as_str()).collect::<Vec<_>>().join(", ");
            ensure!(missing.is_empty(), "Binarize needs {} WRP models under their PBO prefixes on {}. Mount the linked assets on the work drive before building: {examples}", missing.len(), paths.work_drive.display());
        }
    }
    std::fs::create_dir_all(mod_dir)?;
    let live = mod_dir.join("Addons");
    let staging = tempfile::Builder::new().prefix(".world-craft-build-").tempdir_in(mod_dir)?;
    let target = staging.path().join("Addons");
    std::fs::create_dir_all(&target)?;
    std::fs::create_dir_all(temp)?;
    // AddonBuilder only copies listed extensions.
    let include = temp.join("include.lst");
    std::fs::write(&include, "*.paa;*.rvmat;*.wrp;*.nm;*.xml;*.bin;*.cfg;*.hpp;*.csv;*.json;*.txt;*.layout;*.emat;*.edds;*.ptc;*.bisurf;*.ogg;*.wss;*.lip;*.c;*.map")?;
    let roads = packing::folders(&root);
    let parts: Vec<&str> = MAP_PARTS.into_iter().chain(roads.iter().map(|r| r.as_str())).collect();
    // AddonBuilder leaves here what it binarised. Roads left by the last build break binarising
    // the world ("can't resize AutoArray to negative size"), and it only clears the folder it
    // is packing.
    for part in &parts {
        let _ = std::fs::remove_dir_all(temp.join(id).join(part));
    }
    // The map as one PBO: every part is binarised on its own (Binarize crashes on the map's
    // already binarised models, so those are never handed to it), then all of them are put
    // together under `<id>` with the paths the map uses. Binarising `data` is what writes
    // `texheaders.bin`, which the game needs for the layered terrain textures.
    let merged = temp.join("merged").join(id);
    let _ = std::fs::remove_dir_all(temp.join("merged"));
    std::fs::create_dir_all(&merged)?;
    let part_out = temp.join("part");
    for &part in &parts {
        let source = root.join(part);
        if !has_files(&source) { continue; }
        let _ = std::fs::remove_dir_all(&part_out);
        std::fs::create_dir_all(&part_out)?;
        job.stage(format!("Binarising {part}"));
        let prefix = format!("{id}\\{part}");
        let code = addon_builder(paths, &source, &part_out, &prefix, &temp, &include, job)?;
        let made = std::fs::read_dir(&part_out)?.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("pbo")))
            .with_context(|| format!("AddonBuilder finished with code {code} and produced no PBO of {part}; see the log above"))?;
        ensure!(code == 0 && made.metadata()?.len() > 0, "AddonBuilder failed for {part}: {code}");
        let unpacked = crate::linked_assets::cache_archive(&made, &temp.join("unpacked"), &paths.dayz_tools, job)?;
        let from = unpacked.join(id).join(part);
        ensure!(from.is_dir(), "The built {part}.pbo has no {id}\\{part}");
        copy_tree(&from, &merged.join(part))?;
        job.log(format!("{part} built"));
    }
    // Models, textures and materials of the map itself (`res`, `source`) are used as they are:
    // Binarize cannot read binarised models, and the game wants them exactly like this.
    for entry in std::fs::read_dir(&root)?.flatten() {
        if !entry.file_type()?.is_dir() { continue; }
        let name = entry.file_name();
        let text = name.to_string_lossy();
        if MAP_PARTS.iter().any(|p| p.eq_ignore_ascii_case(&text)) || packing::is_folder(&text) { continue; }
        copy_tree(&entry.path(), &merged.join(&name))?;
    }
    for f in extra.iter().filter(|f| f.enabled && !normalize(&f.folder).is_empty()) {
        let prefix = normalize(&f.folder);
        // Folders inside the map folder are already copied above, under the same paths.
        if prefix.split('\\').next().is_some_and(|top| top.eq_ignore_ascii_case(id)) { continue; }
        let source = resolve_work_folder(&paths.work_drive, &prefix)?;
        if !has_files(&source) {
            job.log(format!("Skipped {}: the folder is empty or missing", source.display()));
            continue;
        }
        copy_tree(&source, &merged.join(&prefix))?;
    }
    let pbo = target.join(format!("{id}.pbo"));
    // The game reads configs in their binary form only.
    binarise_configs(paths, &merged, job)?;
    job.stage(format!("Packing {id}"));
    crate::pbo::pack(&merged, &pbo, id)?;
    job.log(format!("{} ({:.1} MB)", pbo.display(), pbo.metadata()?.len() as f64 / 1_048_576.0));
    if pbo.metadata()?.len() > PBO_LIMIT {
        job.log(format!("WARNING: {} is over 2 GB, which is more than the game can use", pbo.display()));
    }
    let built = vec![pbo.clone()];
    if !paths.sign_key.as_os_str().is_empty() {
        // The public key belongs beside the live PBOs: `paths.work_drive` is the build project.
        sign(paths, mod_dir, &built, job)?;
    }
    ensure!(!job.cancelled(), "Cancelled");
    // One PBO now holds the whole map; the parts of the last build must not load beside it.
    let mut obsolete = vec![format!("{id}.pbo")];
    for part in MAP_PARTS.into_iter().chain(roads.iter().map(|r| r.as_str())) {
        obsolete.push(format!("{part}.pbo"));
    }
    for f in extra.iter().filter(|f| f.enabled) { obsolete.push(format!("{}.pbo", f.pbo_name(id))); }
    publish_addons(&target, &live, &obsolete, job)?;
    Ok(live.join(format!("{id}.pbo")))
}

/// Converts every `config.cpp` under `dir` into the `config.bin` the game reads, with DayZ Tools'
/// own CfgConvert. A folder without one is left as it is.
fn binarise_configs(paths: &ToolPaths, dir: &Path, job: &Job) -> Result<()> {
    let convert = paths.cfg_convert();
    for entry in std::fs::read_dir(dir)?.flatten() {
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            binarise_configs(paths, &path, job)?;
            continue;
        }
        if !entry.file_name().to_string_lossy().eq_ignore_ascii_case("config.cpp") { continue; }
        ensure!(convert.is_file(), "CfgConvert.exe not found; install DayZ Tools");
        let bin = path.with_file_name("config.bin");
        let mut command = Command::new(&convert);
        let output = hidden(&mut command)
            .args(["-bin", "-dst", &bin.to_string_lossy()])
            .arg(&path)
            .output()
            .context("Start DayZ Tools CfgConvert")?;
        ensure!(output.status.success() && bin.is_file(), "CfgConvert failed for {}: {}", path.display(), String::from_utf8_lossy(&output.stdout));
        let _ = std::fs::remove_file(&path);
        job.log(format!("Converted {}", path.display()));
    }
    Ok(())
}

/// Copies a folder with everything in it, keeping the layout.
fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)?.flatten() {
        let path = entry.path();
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&path, &target)?;
        } else {
            std::fs::copy(&path, &target).with_context(|| format!("Copying {}", path.display()))?;
        }
    }
    Ok(())
}

/// Publish only completed outputs, preserving unrelated files and restoring replaced files
/// if a rename fails. The backup directory is retained if rollback itself fails.
fn publish_addons(stage: &Path, live: &Path, obsolete: &[String], job: &Job) -> Result<()> {
    std::fs::create_dir_all(live)?;
    let incoming: Vec<_> = std::fs::read_dir(stage)?.collect::<std::io::Result<Vec<_>>>()?
        .into_iter().map(|e| e.file_name()).collect();
    let mut affected: Vec<String> = obsolete.iter().map(|n| n.to_ascii_lowercase()).collect();
    affected.extend(incoming.iter().filter_map(|n| {
        let n = n.to_string_lossy().to_ascii_lowercase();
        n.ends_with(".pbo").then_some(n)
    }));
    let backup = tempfile::Builder::new().prefix(".world-craft-backup-").tempdir_in(live.parent().context("Missing Addons parent")?)?;
    let mut moved_old = Vec::new();
    let mut moved_new = Vec::new();
    let result = (|| -> Result<()> {
        for entry in std::fs::read_dir(live)? {
            let entry = entry?;
            let name = entry.file_name();
            let lower = name.to_string_lossy().to_ascii_lowercase();
            if affected.iter().any(|p| lower == *p || (lower.starts_with(&format!("{p}.")) && lower.ends_with(".bisign")))
                || incoming.iter().any(|n| n == &name) {
                ensure!(entry.file_type()?.is_file(), "Cannot replace non-file {}", entry.path().display());
                std::fs::rename(entry.path(), backup.path().join(&name))?;
                moved_old.push(name);
            }
        }
        for name in incoming {
            std::fs::rename(stage.join(&name), live.join(&name))?;
            moved_new.push(name);
        }
        Ok(())
    })();
    if let Err(e) = result {
        let mut errors = Vec::new();
        for name in moved_new.iter().rev() {
            if let Err(err) = std::fs::rename(live.join(name), stage.join(name)) { errors.push(err.to_string()); }
        }
        for name in moved_old.iter().rev() {
            if let Err(err) = std::fs::rename(backup.path().join(name), live.join(name)) { errors.push(err.to_string()); }
        }
        if !errors.is_empty() {
            let saved = backup.keep();
            bail!("Publish failed: {e}; rollback incomplete: {}; backup: {}", errors.join("; "), saved.display());
        }
        return Err(e);
    }
    job.log("Published completed PBOs");
    Ok(())
}

/// Signatures of a PBO by any key: `<file>.pbo.<key>.bisign`.
fn remove_signatures(pbo: &Path) {
    let (Some(dir), Some(name)) = (pbo.parent(), pbo.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase())) else { return };
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let f = e.file_name().to_string_lossy().to_ascii_lowercase();
        if f.starts_with(&format!("{name}.")) && f.ends_with(".bisign") {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// The public key (`.bikey`) of a private one: next to it, with the same name.
pub fn public_key(private: &Path) -> PathBuf {
    private.with_extension("bikey")
}

/// Signs the PBOs with the private key of the paths, as servers that check signatures want:
/// each gets its `.bisign`, signatures by other keys go, and the public key is put into
/// `Keys` of the mod folder for servers to take.
pub fn sign(paths: &ToolPaths, mod_dir: &Path, pbos: &[PathBuf], job: &Job) -> Result<()> {
    let key = &paths.sign_key;
    ensure!(key.extension().is_some_and(|e| e.eq_ignore_ascii_case("biprivatekey")) && key.is_file(), "The signing key {} is not a .biprivatekey file", key.display());
    // An explicit override is authoritative; otherwise use native dayzmake on
    // non-Windows hosts. Windows retains the original default for compatibility.
    let native = std::env::var_os("DAYZMAKE_PATH").filter(|p| !p.is_empty())
        .map(PathBuf::from).or_else(|| (!cfg!(windows)).then(|| PathBuf::from("dayzmake")));
    if native.is_none() {
        ensure!(paths.sign_tool().is_file(), "DSSignFile.exe not found in DayZ Tools (Bin\\DsUtils)");
    }
    job.stage(format!("Signing {} PBOs", pbos.len()));
    for pbo in pbos {
        let code = if let Some(tool) = &native {
            // Do not delete the previous signature before native signing succeeds.
            // dayzmake writes its output atomically; -f allows a deliberate rebuild.
            let mut c = Command::new(tool);
            c.arg("sign").arg("-f").arg(key).arg(pbo);
            job.log("Signing with dayzmake (native backend)");
            stream(c, job)?
        } else {
            // DSSignFile requires native path separators on Windows.
            let pbo_path = std::path::absolute(pbo)?;
            let key_path = std::path::absolute(key)?;
            remove_signatures(pbo);
            let mut c = Command::new(paths.sign_tool());
            c.current_dir(pbo_path.parent().context("PBO has no parent directory")?).arg(key_path).arg(pbo_path);
            stream(c, job)?
        };
        // Named after the authority inside the key, which is usually the key's file name.
        let file = pbo.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        let signed = pbo.parent().and_then(|d| std::fs::read_dir(d).ok()).is_some_and(|rd| rd.flatten().any(|e| {
            let f = e.file_name().to_string_lossy().to_ascii_lowercase();
            f.starts_with(&format!("{file}.")) && f.ends_with(".bisign")
        }));
        ensure!(code == 0 && signed, "Signing backend finished with code {code} or wrote no signature for {}", pbo.display());
    }
    let public = public_key(key);
    if public.is_file() {
        let keys = mod_dir.join("Keys");
        std::fs::create_dir_all(&keys)?;
        std::fs::copy(&public, keys.join(public.file_name().unwrap_or_default()))?;
        job.log(format!("Signed with {}; its public key is in {}", key.display(), keys.display()));
    } else {
        job.log(format!("Signed with {}; no {} next to it to give servers", key.display(), public.display()));
    }
    Ok(())
}

/// Prepares `mpmissions/dayzOffline.<id>` from a vanilla mission with a spawn on the new map.
pub fn prepare_mission(paths: &ToolPaths, id: &str, spawn: [f32; 2], job: &Job) -> Result<PathBuf> {
    let name = format!("dayzOffline.{id}");
    let target = paths.dayz.join("mpmissions").join(&name);
    if !target.join("init.c").is_file() {
        copy_vanilla_mission(paths, &target, spawn, job)?;
    } else {
        write_spawn_points(&target.join("cfgplayerspawnpoints.xml"), spawn)?;
    }
    Ok(target)
}

fn copy_vanilla_mission(paths: &ToolPaths, target: &Path, spawn: [f32; 2], job: &Job) -> Result<()> {
    let server = paths.dayz.parent().map(|p| p.join("DayZServer").join("mpmissions")).unwrap_or_default();
    let template = [paths.dayz.join("mpmissions"), server].iter()
        .flat_map(|dir| ["dayzOffline.enoch", "dayzOffline.chernarusplus"].map(|name| dir.join(name)))
        .find(|dir| dir.join("init.c").is_file())
        .context("No vanilla mission (dayzOffline.enoch) found in mpmissions of DayZ or DayZServer")?;
    job.log(format!("Mission template: {}", template.display()));
    copy_mission(&template, target)?;
    write_spawn_points(&target.join("cfgplayerspawnpoints.xml"), spawn)
}

fn copy_mission(from: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with("storage_") || name.contains("_storage") {
            continue;
        }
        if e.file_type()?.is_dir() {
            copy_mission(&e.path(), &to.join(&name))?;
        } else {
            std::fs::copy(e.path(), to.join(&name))?;
        }
    }
    Ok(())
}

pub fn write_spawn_points(path: &Path, spawn: [f32; 2]) -> Result<()> {
    let group = |tag: &str| format!(
r#"    <{tag}>
        <spawn_params>
            <min_dist_infected>0</min_dist_infected>
            <max_dist_infected>9999</max_dist_infected>
            <min_dist_player>0</min_dist_player>
            <max_dist_player>9999</max_dist_player>
            <min_dist_static>0</min_dist_static>
            <max_dist_static>9999</max_dist_static>
        </spawn_params>
        <generator_params>
            <grid_density>4</grid_density>
            <grid_width>40</grid_width>
            <grid_height>40</grid_height>
            <min_dist_static>0</min_dist_static>
            <max_dist_static>9999</max_dist_static>
            <min_steepness>-45</min_steepness>
            <max_steepness>45</max_steepness>
        </generator_params>
        <generator_posbubbles>
            <pos x="{:.1}" z="{:.1}" />
        </generator_posbubbles>
    </{tag}>
"#, spawn[0], spawn[1]);
    let text = format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\" ?>\n<playerspawnpoints>\n{}{}{}</playerspawnpoints>\n", group("fresh"), group("hop"), group("travel"));
    crate::fsutil::atomic_write(path, text.as_bytes())
}

pub struct Session {
    pub server: std::process::Child,
    pub client: Option<std::process::Child>,
}

impl Session {
    pub fn stop(&mut self) {
        if let Some(client) = &mut self.client {
            let _ = client.kill();
            let _ = client.wait();
        }
        let _ = self.server.kill();
        let _ = self.server.wait();
    }
}

/// Writes the local server configuration of the map.
pub fn write_server_config(dir: &Path, id: &str) -> Result<PathBuf> {
    write_server_config_at(dir, id, 2305)
}

fn write_server_config_at(dir: &Path, id: &str, query_port: u16) -> Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join("serverDZ.cfg");
    let text = format!(
        "hostname = \"DZ World Editor test: {id}\";\npassword = \"\";\npasswordAdmin = \"\";\nmaxPlayers = 4;\nverifySignatures = 0;\nforceSameBuild = 1;\ndisableVoN = 1;\nvonCodecQuality = 7;\ndisable3rdPerson = 0;\ndisableCrosshair = 0;\nserverTime = \"SystemTime\";\nserverTimeAcceleration = 1;\nserverTimePersistent = 0;\nguaranteedUpdates = 1;\nloginQueueConcurrentPlayers = 5;\nloginQueueMaxPlayers = 500;\ninstanceId = 1;\nstorageAutoFix = 1;\nallowFilePatching = 1;\nsteamQueryPort = {query_port};\nclass Missions\n{{\n\tclass DayZ\n\t{{\n\t\ttemplate = \"dayzOffline.{id}\";\n\t}};\n}};\n"
    );
    crate::fsutil::atomic_write(&path, text.as_bytes())?;
    Ok(path)
}

/// Starts server and optionally a client connected to it.
pub fn launch(paths: &ToolPaths, id: &str, session_dir: &Path, with_client: bool, extra_mods: &str, job: &Job) -> Result<Session> {
    ensure!(paths.diag().is_file(), "DayZDiag_x64.exe not found");
    let mission = paths.dayz.join("mpmissions").join(format!("dayzOffline.{id}"));
    ensure!(mission.join("init.c").is_file(), "The test mission is missing");
    let cfg = write_server_config(session_dir, id)?;
    let (server_profile, client_profile) = (session_dir.join("server"), session_dir.join("client"));
    std::fs::create_dir_all(&server_profile)?;
    std::fs::create_dir_all(&client_profile)?;
    let map_mod = mod_folder(paths, id).display().to_string();
    let mods = if extra_mods.trim().is_empty() { map_mod } else { format!("{};{map_mod}", extra_mods.trim().trim_end_matches(';')) };
    job.stage("Starting local server");
    let server = crate::tool_runtime::windows_command(&paths.diag(), &steam_libraries())?
        .current_dir(&paths.dayz)
        .arg("-server")
        .arg(format!("-config={}", cfg.display()))
        .arg(format!("-profiles={}", server_profile.display()))
        .arg(format!("-mission={}", mission.display()))
        .arg(format!("-mod={mods}"))
        .arg("-port=2302")
        .arg("-doLogs")
        .arg("-newErrorsAreWarnings=1")
        .spawn()
        .context("Could not start DayZDiag as server")?;
    let client = if with_client {
        job.stage("Starting game");
        Some(crate::tool_runtime::windows_command(&paths.diag(), &steam_libraries())?
            .current_dir(&paths.dayz)
            .arg("-window")
            .arg(format!("-profiles={}", client_profile.display()))
            .arg(format!("-mod={mods}"))
            .arg("-connect=127.0.0.1")
            .arg("-port=2302")
            .arg("-doLogs")
            .arg("-newErrorsAreWarnings=1")
            .spawn()
            .context("Could not start the DayZDiag client")?)
    } else {
        None
    };
    Ok(Session { server, client })
}

/// Explicit geometry source for the native generator. No game installation is required
/// for a capture, and an external server remains owned by its operator.
#[derive(Clone, Debug)]
pub enum NavmeshSource {
    Capture(PathBuf),
    Server(String),
}

pub fn native_navmesh_source() -> Result<Option<NavmeshSource>> {
    let capture = std::env::var_os("DAYZ_NAVMESH_CAPTURE").filter(|p| !p.is_empty());
    let server = std::env::var("DAYZ_NAVMESH_SERVER").ok().filter(|s| !s.trim().is_empty());
    ensure!(capture.is_none() || server.is_none(), "Choose DAYZ_NAVMESH_CAPTURE or DAYZ_NAVMESH_SERVER, not both");
    Ok(capture.map(|p| NavmeshSource::Capture(p.into())).or_else(|| server.map(NavmeshSource::Server)))
}

fn native_navmesh_command(tool: &Path, source: &NavmeshSource, target: &Path) -> Command {
    let mut c = Command::new(tool);
    c.args(["navmesh", "generate"]);
    match source {
        NavmeshSource::Capture(file) => { c.arg("--capture").arg(file); }
        NavmeshSource::Server(host) => { c.arg("--server").arg(host); }
    }
    c.arg(target);
    c
}

/// Write to an isolated staging directory: dayzmake can produce partial output on failure.
pub fn generate_native_navmesh(paths: &ToolPaths, id: &str, source: &NavmeshSource, job: &Job) -> Result<PathBuf> {
    ensure!(!id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'), "Invalid map ID");
    if let NavmeshSource::Capture(file) = source {
        ensure!(file.is_file(), "Geometry capture not found: {}", file.display());
    }
    let dir = paths.work_drive.join(id).join("navmesh");
    std::fs::create_dir_all(&dir)?;
    let target = dir.join("navmesh.nm");
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos();
    let staging = dir.join(format!(".world-craft-navmesh-{}-{nonce}", std::process::id()));
    std::fs::create_dir(&staging)?;
    let temporary = staging.join("navmesh.nm");
    let tool = std::env::var_os("DAYZMAKE_PATH").filter(|p| !p.is_empty()).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("dayzmake"));
    job.stage("Generating navmesh with dayzmake");
    let result = (|| -> Result<()> {
        let code = stream(native_navmesh_command(&tool, source, &temporary), job)?;
        ensure!(!job.cancelled(), "Cancelled");
        ensure!(code == 0, "dayzmake returned {code}; existing navmesh preserved");
        ensure!(temporary.metadata()?.len() > 0, "Empty navmesh output");
        // Preserve the old file if publishing the new one fails, including on Windows.
        let backup = staging.join("previous.nm");
        let had_old = target.is_file();
        if had_old { std::fs::rename(&target, &backup)?; }
        if let Err(e) = std::fs::rename(&temporary, &target) {
            if had_old {
                std::fs::rename(&backup, &target).with_context(|| format!("Restore failed: previous mesh remains at {}", backup.display()))?;
            }
            return Err(e.into());
        }
        Ok(())
    })();
    // Never remove a backup that could not be restored.
    if result.is_ok() || !staging.join("previous.nm").exists() {
        let _ = std::fs::remove_dir_all(&staging);
    }
    result?;
    job.log(format!("Navmesh saved: {}", target.display()));
    Ok(target)
}

/// Server exporting world data plus the navmesh generator window connected to it.
pub fn launch_navmesh(paths: &ToolPaths, id: &str, session_dir: &Path, job: &Job) -> Result<std::process::Child> {
    ensure!(paths.diag().is_file(), "DayZDiag_x64.exe not found");
    ensure!(paths.navmesh_generator().is_file(), "NavMeshGenerator_x64.exe not found");
    let mission = paths.dayz.join("mpmissions").join(format!("dayzOffline.{id}"));
    let cfg = write_server_config(session_dir, id)?;
    let profile = session_dir.join("navmesh");
    std::fs::create_dir_all(&profile)?;
    std::fs::create_dir_all(paths.work_drive.join(id).join("navmesh"))?;
    job.stage("Starting navmesh data server");
    let server = crate::tool_runtime::windows_command(&paths.diag(), &steam_libraries())?
        .current_dir(&paths.dayz)
        .arg("-server")
        .arg("-startNavmeshDataServer")
        .arg(format!("-config={}", cfg.display()))
        .arg(format!("-profiles={}", profile.display()))
        .arg(format!("-mission={}", mission.display()))
        .arg(format!("-mod={}", mod_folder(paths, id).display()))
        .arg("-port=2302")
        .arg("-newErrorsAreWarnings=1")
        .spawn()
        .context("Could not start DayZDiag for the navmesh")?;
    Command::new(paths.navmesh_generator()).current_dir(paths.navmesh_generator().parent().unwrap()).spawn().context("Could not start NavMeshGenerator")?;
    Ok(server)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn play_resolves_linked_addons_to_mod_folders_and_keeps_additional_mods() -> Result<()> {
        let project = tempfile::tempdir()?;
        let mod_dir = project.path().join("@Assets");
        let addons = mod_dir.join("Addons");
        std::fs::create_dir_all(&addons)?;
        std::fs::write(addons.join("objects.pbo"), [])?;
        std::fs::write(project.path().join("loose.pbo"), [])?;
        let sources = ["@Assets/Addons/objects.pbo", "@Assets/Addons", "@Assets", "loose.pbo"].map(PathBuf::from);
        let extra = format!("{};@Manual", mod_dir.display());
        assert_eq!(play_mods(Some(project.path()), &sources, &extra), format!("{};@Manual", mod_dir.display()));
        Ok(())
    }
    #[test]
    fn publish_preserves_unrelated_files_and_removes_stale_signatures() {
        let d = tempfile::tempdir().unwrap();
        let live = d.path().join("Addons");
        let stage = d.path().join("stage");
        std::fs::create_dir_all(&live).unwrap();
        std::fs::create_dir_all(&stage).unwrap();
        for name in ["world.pbo", "world.pbo.old.bisign", "ce.pbo", "custom.pbo"] {
            std::fs::write(live.join(name), b"old").unwrap();
        }
        std::fs::write(stage.join("world.pbo"), b"new").unwrap();
        publish_addons(&stage, &live, &["ce.pbo".into()], &Job::default()).unwrap();
        assert_eq!(std::fs::read(live.join("world.pbo")).unwrap(), b"new");
        assert_eq!(std::fs::read(live.join("custom.pbo")).unwrap(), b"old");
        assert!(!live.join("world.pbo.old.bisign").exists());
        assert!(!live.join("ce.pbo").exists());
    }
    #[test]
    fn native_navmesh_cli_arguments() {
        let c = native_navmesh_command(Path::new("dayzmake"), &NavmeshSource::Server("127.0.0.1:36533".into()), Path::new("output.nm"));
        let args: Vec<_> = c.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(args, ["navmesh", "generate", "--server", "127.0.0.1:36533", "output.nm"]);
        let c = native_navmesh_command(Path::new("dayzmake"), &NavmeshSource::Capture("world geometry.dzgeo".into()), Path::new("output.nm"));
        let args: Vec<_> = c.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(args, ["navmesh", "generate", "--capture", "world geometry.dzgeo", "output.nm"]);
    }
    #[test]
    #[ignore = "requires DayZ Tools and DZ_SIGN_KEY"]
    fn signing_a_pbo_with_a_real_key() {
        // DZ_SIGN_KEY: a .biprivatekey; DayZ Tools found as the editor finds them.
        let key = std::env::var("DZ_SIGN_KEY").expect("set DZ_SIGN_KEY for this integration test");
        let d = tempfile::tempdir().unwrap();
        let mut paths = detect();
        paths.work_drive = d.path().to_path_buf();
        paths.sign_key = key.into();
        std::fs::create_dir_all(d.path().join("src")).unwrap();
        std::fs::write(d.path().join("src/config.cpp"), "class CfgPatches { class T { units[]={}; }; };").unwrap();
        let pbo = d.path().join("Mods/@T/Addons/t.pbo");
        std::fs::create_dir_all(pbo.parent().unwrap()).unwrap();
        crate::pbo::pack(&d.path().join("src"), &pbo, "T").unwrap();
        let old_signature = pbo.with_file_name("t.pbo.Old.bisign");
        std::fs::write(&old_signature, b"x").unwrap();
        sign(&paths, &d.path().join("Mods/@T"), &[pbo.clone()], &Job::default()).unwrap();
        let new_signature = std::fs::read_dir(pbo.parent().unwrap()).unwrap().any(|entry| {
            let path = entry.unwrap().path();
            path != old_signature && path.extension().is_some_and(|ext| ext == "bisign")
        });
        assert!(new_signature, "the backend did not write a new signature");
        let uses_native_signing = !cfg!(windows) || std::env::var_os("DAYZMAKE_PATH").is_some_and(|path| !path.is_empty());
        assert_eq!(old_signature.exists(), uses_native_signing);
        let public_key = public_key(&paths.sign_key);
        let installed_key = d.path().join("Mods/@T/Keys").join(public_key.file_name().unwrap());
        assert_eq!(std::fs::read(installed_key).unwrap(), std::fs::read(public_key).unwrap());
    }

    #[test]
    fn extra_folders_get_names_and_are_found() {
        assert_eq!(BuildFolder::new("MyMap\\structures").pbo_name("MyMap"), "structures");
        assert_eq!(BuildFolder::new("mymap/structures/houses/").pbo_name("MyMap"), "structures_houses");
        assert_eq!(BuildFolder::new("\\OtherMod\\buildings").pbo_name("MyMap"), "OtherMod_buildings");
        assert_eq!(BuildFolder::new("MyMapX\\data").pbo_name("MyMap"), "MyMapX_data");
        let d = tempfile::tempdir().unwrap();
        for f in ["MyMap/world", "MyMap/structures", "MyMap/navmesh", "MyMap/generated_roads", "MyMap/generated_tunnels_2", "MyMap/Props"] {
            std::fs::create_dir_all(d.path().join(f)).unwrap();
        }
        assert_eq!(mod_folders(d.path(), "MyMap"), vec!["MyMap\\Props".to_string(), "MyMap\\structures".to_string()]);
    }
    #[test]
    fn game_prefix_uses_host_path_components() {
        let root = Path::new("work");
        assert_eq!(resolve_work_folder(root, "Map\\houses").unwrap(), root.join("Map").join("houses"));
        assert!(resolve_work_folder(root, "Map\\..\\outside").is_err());
    }
    #[test]
    fn spawn_points_contain_the_position() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("s.xml");
        write_spawn_points(&p, [123.5, 456.5]).unwrap();
        let t = std::fs::read_to_string(p).unwrap();
        assert_eq!(t.matches("<pos x=\"123.5\" z=\"456.5\" />").count(), 3);
    }
    #[test]
    fn missing_tools_are_reported() {
        let p = ToolPaths { work_drive: "Z:/nope".into(), dayz_tools: "Z:/x".into(), dayz: "Z:/y".into(), ..Default::default() };
        assert_eq!(p.check().len(), 3);
    }
    #[test]
    fn server_config_uses_the_map_mission() {
        let d = tempfile::tempdir().unwrap();
        let t = std::fs::read_to_string(write_server_config(d.path(), "Foo").unwrap()).unwrap();
        assert!(t.contains("template = \"dayzOffline.Foo\";"));
    }
}
