//! Imports a DayZ Editor mapping into a copy of an existing project or terrain source,
//! then exports its WRP and builds the PBOs without opening the editor.
//!
//! cargo run -p dz-core --example world_craft_real -- <source or project folder> <output folder> <dze> [mod folder ...]
use anyhow::{ensure, Context};
use dz_core::*;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Instant;

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let source = PathBuf::from(args.next().context("Missing source folder")?);
    let project = PathBuf::from(args.next().context("Missing output folder")?);
    let dze = PathBuf::from(args.next().context("Missing mapping file")?);
    let mut mods = Vec::new();
    let mut map_id = None;
    let mut allowed_missing = BTreeSet::new();
    let mut skip_broken = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--map-id" => map_id = Some(args.next().context("--map-id needs a world class name")?),
            "--skip-missing-model" => {
                let model = args.next().context("--skip-missing-model needs a P3D path")?;
                allowed_missing.insert(objects::ObjectStore::normalize_path(&model));
            }
            "--skip-broken-placements" => skip_broken = true,
            _ if arg.starts_with("--") => anyhow::bail!("Unknown option: {arg}"),
            _ => mods.push(PathBuf::from(arg)),
        }
    }

    let template = if project::is_project(&source) {
        ensure!(project.canonicalize().ok() != Some(source.canonicalize()?), "Use another output folder for the project copy");
        let source = std::path::absolute(&source)?;
        let world = project::load(&source)?;
        mods.extend(world.meta.asset_sources.iter().map(|path| source.join(path)));
        Some(world)
    } else {
        None
    };
    let cwd = std::env::current_dir()?;
    for path in &mut mods {
        if path.is_relative() { *path = cwd.join(&*path); }
    }
    let mut seen = BTreeSet::new();
    mods.retain(|path| seen.insert(path.clone()));

    let mut paths = build::detect();
    if !paths.work_drive.is_dir() && Path::new(r"D:\DayZ").is_dir() {
        paths.work_drive = PathBuf::from(r"D:\DayZ");
    }
    ensure!(paths.work_drive.is_dir(), "Work drive {} is missing", paths.work_drive.display());
    let job = Job::default();
    let started = Instant::now();

    let cache = std::env::var_os("DZWE_LINKED_CACHE")
        .map(PathBuf::from)
        .unwrap_or_else(|| dirs_data().join("linked-pbos"));
    let mut linked = Vec::new();
    for path in &mods {
        for pbo in linked_assets::archives(path).with_context(|| format!("Linking {}", path.display()))? {
            let root = linked_assets::cache_archive(&pbo, &cache, &paths.dayz_tools, &job)
                .with_context(|| format!("Linking {}", pbo.display()))?;
            if !linked.contains(&root) {
                println!("linked {}", pbo.display());
                linked.push(root);
            }
        }
    }
    let db = model_info::ModelDb::new(paths.work_drive.clone()).with_linked(linked.clone());
    let assets = asset_index(&paths.work_drive, &linked, &job);
    let mut world = if let Some(world) = template {
        world
    } else {
        let scan = import::scan_folder(&source);
        let mut plan = import::ImportPlan::from_scan(&source, &scan);
        plan.objects_from_wrp = false;
        plan.lists.clear();
        // A flat ASC can have a different cell size from the built map.
        if let Some(wrp) = plan.wrp.as_ref().filter(|_| plan.asc.is_some()) {
            plan.size_override = Some(wrp_world_size(wrp)?);
        }
        import::import_plan(&plan, &assets, &db, &job)?
    };
    if let Some(id) = map_id { world.meta.map_id = id; }
    world.meta.asset_sources = mods;

    let bytes = std::fs::read(&dze).with_context(|| format!("Reading {}", dze.display()))?;
    let classes = mission::classes::ClassIndex::scan_work_drive(&paths.work_drive);
    let mut imported = dayz_editor::parse_dayz_objects(&bytes, &mut world, &assets, Some(&classes), &db)?;
    for warning in imported.warnings() { println!("NOTE {warning}"); }
    ensure!(imported.unresolved.is_empty(), "Resolve all DZE model names before building");
    ensure!(skip_broken || imported.broken == 0, "Repair the broken DZE transforms or pass --skip-broken-placements");
    let mut missing: BTreeSet<_> = imported.objects.iter()
        .map(|object| world.objects.model_path(object).to_owned()).collect();
    missing.retain(|path| !db.file(path).is_file());
    let unexpected = missing.difference(&allowed_missing).cloned().collect::<Vec<_>>();
    ensure!(unexpected.is_empty(), "Missing DZE models: {}. Link their PBOs or allow individual paths with --skip-missing-model", unexpected.join(", "));
    let mut skipped = std::collections::BTreeMap::new();
    imported.objects.retain(|object| {
        let path = world.objects.model_path(object);
        if !missing.contains(path) { return true; }
        *skipped.entry(path.to_owned()).or_insert(0u32) += 1;
        false
    });
    for (path, count) in skipped { println!("NOTE Skipped {count} placements of {path}"); }
    println!("Imported {} placements from {}", imported.objects.len(), dze.display());
    let layer_name = dze.file_stem().unwrap_or_default().to_string_lossy();
    imported.add_layer(&mut world, &layer_name);

    let issues = check::check(&world, &db, Some(&paths.work_drive), &job);
    for issue in &issues { println!("{:?} {:?} {} x{}", issue.level(), issue.kind, issue.name, issue.count); }
    ensure!(!issues.iter().any(|i| i.level() == check::Level::Error), "Map check failed");

    project::save(&world, &project, project::SaveParts::ALL)?;
    let report = export::run(&world, &db, &export::ExportOptions {
        root: paths.work_drive.clone(), layers: true, world: true, config: true, source: false,
    }, &job)?;
    ensure!(report.missing_models.is_empty(), "Models missing at export: {}", report.missing_models.join(", "));
    println!("Exported {} WRP objects to {}", report.objects, report.folder.display());
    let pbo = build::build_pbo(&paths, &world.meta.map_id, &world.meta.build_folders, &linked, &job);
    for line in job.take_log() { println!("LOG {line}"); }
    let pbo = pbo.context("Building the map PBO")?;
    println!("Built {} in {:?}", pbo.display(), started.elapsed());
    Ok(())
}

/// Size of the map in metres, from the WRP header. The binarised `OPRW` header carries the
/// easting and northing before the grid, so its fields sit 12 bytes later than a source world's.
fn wrp_world_size(path: &Path) -> anyhow::Result<f32> {
    let b = std::fs::read(path)?;
    anyhow::ensure!(b.len() >= 64, "WRP file is truncated");
    let word = |at: usize| -> anyhow::Result<u32> { Ok(u32::from_le_bytes(b.get(at..at + 4).context("short WRP")?.try_into()?)) };
    let (land_y, cell) = if b.starts_with(b"OPRW") {
        // magic, version, easting, northing, land_x, land_y, terrain_x, terrain_y, land_cell
        (word(20)?, f32::from_le_bytes(b[32..36].try_into()?))
    } else {
        // magic, land_x, land_y, terrain_x, terrain_y, land_cell
        (word(8)?, f32::from_le_bytes(b[20..24].try_into()?))
    };
    let size = land_y as f32 * cell;
    anyhow::ensure!(size > 100.0 && size < 200_000.0, "Implausible WRP size {size}");
    Ok(size)
}

/// The editor's data folder, so the PBO cache is shared with it.
fn dirs_data() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("DayZWorldCraft")).unwrap_or_else(|| std::env::temp_dir())
}

/// The list of models of the work drive plus the linked roots, for name lookups.
fn asset_index(root: &Path, linked: &[PathBuf], job: &Job) -> assets::AssetIndex {
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let mut index = assets::scan(root, &[], &cancel);
    if !linked.is_empty() {
        let mut paths: Vec<String> = index.assets.into_iter().map(|a| a.path).collect();
        for l in linked {
            paths.extend(assets::scan(l, &[], &cancel).assets.into_iter().map(|a| a.path));
        }
        paths.sort();
        paths.dedup();
        index = assets::from_paths(paths);
    }
    job.log(format!("{} models", index.assets.len()));
    index
}
