//! Copies a map, links mod PBO assets and imports a DayZ Editor mapping into it, then
//! exports the WRP, without the editor.
//!
//!     cargo run -p dz-core --example world_craft_real -- <source folder> <project folder> <dze> [mod folder ...]
use dz_core::*;
use anyhow::Context;
use std::path::{Path, PathBuf};
use std::time::Instant;

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let source = PathBuf::from(args.first().ok_or_else(|| anyhow::anyhow!("source folder"))?);
    let project = PathBuf::from(args.get(1).ok_or_else(|| anyhow::anyhow!("project folder"))?);
    let dze = PathBuf::from(args.get(2).ok_or_else(|| anyhow::anyhow!("mapping file"))?);
    let mods: Vec<PathBuf> = args.iter().skip(3).map(PathBuf::from).collect();

    let paths = build::detect();
    // `P:` is a `subst` drive that this machine loses now and then. The same tree sits at
    // `D:\DayZ`, so the work drive falls back to it when the letter is gone.
    let paths = if paths.work_drive.is_dir() { paths } else {
        let fallback = PathBuf::from(r"D:\DayZ");
        println!("work drive missing: using {}", fallback.display());
        build::ToolPaths { work_drive: fallback, ..paths }
    };
    println!("tools: {:?}", paths);
    let job = Job::default();
    let t = Instant::now();

    // 1. Unpack the mod PBOs into the same cache the editor uses for linked mods.
    let cache = std::env::var_os("DZWE_LINKED_CACHE")
        .map(PathBuf::from)
        .unwrap_or_else(|| dirs_data().join("linked-pbos"));
    let mut linked = Vec::new();
    for m in &mods {
        job.stage(format!("Linking {}", m.display()));
        for pbo in linked_assets::archives(m)? {
            match linked_assets::cache_archive(&pbo, &cache, &paths.dayz_tools, &job) {
                Ok(root) => {
                    println!("linked {}", root.display());
                    if !linked.contains(&root) {
                        linked.push(root);
                    }
                }
                Err(e) => println!("WARN {}: {e:#}", pbo.display()),
            }
        }
    }

    // 2. Link folders that hold unpacked models, so the import can resolve them.
    let db = model_info::ModelDb::new(paths.work_drive.clone()).with_linked(linked.clone());
    let (assets, _) = asset_index(&paths.work_drive, &linked, &job);

    // 3. Build the map from the extracted source (ASC heightmap + WRP of the built map).
    let scan = import::scan_folder(&source);
    println!("scan: asc={:?} wrp={:?} layers={} shapes={}", scan.asc.len(), scan.wrp.len(), scan.layers.len(), scan.shapes.len());
    let mut plan = import::ImportPlan::from_scan(&source, &scan);
    plan.objects_from_wrp = false;
    plan.lists.clear();
    // The built map names its own size. A heightmap found beside it can be of another scale:
    // `source.pbo` of some maps ships a flat placeholder grid, so the size comes from the WRP.
    if let (Some(wrp), Some(asc)) = (&plan.wrp, plan.asc.clone()) {
        let size = wrp_world_size(wrp)?;
        let cells = import::read_asc(&asc)?.map;
        let cell = size / cells.cols as f32;
        println!("WRP {:.0} m over {} cells: {:.3} m per cell (heightmap says {:.1} m)", size, cells.cols, cell, cells.cell);
        plan.size_override = Some(size);
    }
    let mut world = import::import_plan(&plan, &assets, &db, &job)?;
    println!("map {} m, {} cells, objects from WRP {}", world.meta.size_m(), world.meta.terrain_size, world.objects.len());
    world.meta.asset_sources = mods.clone();

    // 4. Read the mapping once without the flat-map bounds, to learn where it lies.
    job.stage("Reading the DayZ Editor mapping");
    let bytes = std::fs::read(&dze)?;
    let classes = paths.work_drive.is_dir().then(|| mission::classes::ClassIndex::scan_work_drive(&paths.work_drive));
    let (min, max, count) = mapping_extent(&bytes, &db, classes.as_ref(), &mut world)?;
    println!("mapping X {:.1}..{:.1}  Z {:.1}..{:.1}  objects {count}", min[0], max[0], min[2], max[2]);
    println!("map {:.1} m", world.meta.size_m());

    let imported = dayz_editor::parse_dayz_objects(&bytes, &mut world, &assets, classes.as_ref())?;
    let side = world.meta.size_m();
    let outside: Vec<_> = imported.objects.iter().filter(|o| o.x < 0.0 || o.z < 0.0 || o.x >= side || o.z >= side).collect();
    println!("outside the {side:.0} m map: {} of {}", outside.len(), imported.objects.len());
    for o in outside.iter().take(8) {
        println!("  OUT {:.1} {:.1} {}", o.x, o.z, world.objects.model_path(o));
    }
    println!("db lookup: {:?}", db.file(r"ap_hnd_gore\data\gore\bone_pile1.p3d"));
    let notes: Vec<String> = imported.warnings().collect();
    let unresolved = imported.unresolved.clone();
    let objects = imported.objects.len();
    let layer_name = dze.file_stem().unwrap_or_default().to_string_lossy().to_string();
    imported.add_layer(&mut world, &layer_name);
    for n in &notes {
        println!("NOTE {n}");
    }
    println!("imported {objects} objects, unresolved {}", unresolved.len());
    if !unresolved.is_empty() {
        for name in unresolved.iter().take(20) {
            println!("UNRESOLVED {name}");
        }
    }

    // 5. Drop objects whose model is on no disk, so the map check is clean. A model that is
    // neither on the work drive nor in a linked mod would be a missing-object error in game.
    let missing = imported_missing(&world, &db);
    println!("models without a file: {}", missing.len());
    for m in missing.iter().take(20) {
        println!("MISSING {m}");
    }
    if !missing.is_empty() {
        let absent: std::collections::HashSet<String> = missing.iter().cloned().collect();
        let doomed: Vec<_> = world.objects.iter().filter(|(_, o)| absent.contains(world.objects.model_path(o))).map(|(id, _)| id).collect();
        for id in &doomed {
            world.objects.remove(*id);
        }
        println!("removed {} objects of models that are on no disk", doomed.len());
    }

    // 6. Save the project and export the WRP in one go.
    job.stage("Saving the project");
    std::fs::create_dir_all(&project)?;
    project::save(&world, &project, project::SaveParts::ALL)?;
    println!("saved {}", project.display());

    job.stage("Exporting the WRP");
    // The build packs `P:\<id>` into PBOs, so the export goes to the work drive the same way
    // the editor does, and the project folder keeps its copy for the editor.
    let report = export::run(&world, &db, &export::ExportOptions { root: paths.work_drive.clone(), layers: true, world: true, config: true, source: false }, &job)?;
    println!("exported {:?}", report);
    let mut copy = Vec::new();
    for (name, dest) in [("world", project.join(&world.meta.map_id).join("world")), ("data", project.join(&world.meta.map_id).join("data"))] {
        let _ = std::fs::create_dir_all(dest.parent().unwrap_or(&project));
        let _ = std::fs::copy(report.folder.join(name).join("config.cpp"), dest.join("config.cpp")).map(|_| copy.push(name));
    }
    println!("also copied configs to the project: {copy:?}");

    job.stage("Building the PBO");
    match build::build_pbo(&paths, &world.meta.map_id, &world.meta.build_folders, &job) {
        Ok(mod_dir) => {
            println!("built into {}", mod_dir.display());
            for e in std::fs::read_dir(mod_dir.join("Addons")).into_iter().flatten().flatten() {
                let m = e.metadata().ok();
                println!("  {}  {:.1} MB", e.file_name().to_string_lossy(), m.map_or(0.0, |m| m.len() as f64 / 1_048_576.0));
            }
        }
        Err(e) => println!("BUILD FAILED: {e:#}"),
    }
    for l in job.take_log() {
        println!("LOG {l}");
    }
    println!("done in {:?}", t.elapsed());

    // 7. What the editor's own map check says about the result.
    job.stage("Checking the map");
    let issues = check::check(&world, &db, Some(&paths.work_drive), &job);
    let (errors, warnings) = (issues.iter().filter(|i| i.level() == check::Level::Error).count(), issues.iter().filter(|i| i.level() == check::Level::Warning).count());
    println!("check: {errors} errors, {warnings} warnings");
    for i in issues.iter().filter(|i| i.level() == check::Level::Error).take(10) {
        println!("ERROR {:?} {} x{}", i.kind, i.name, i.count);
    }
    let mut by_kind: std::collections::BTreeMap<String, usize> = Default::default();
    for i in issues.iter().filter(|i| i.level() == check::Level::Warning) {
        *by_kind.entry(format!("{:?}", i.kind)).or_default() += 1;
    }
    for (kind, n) in by_kind {
        println!("WARNING {kind} x{n}");
    }
    Ok(())
}

/// Where the placements of a mapping lie, read into a world of their own so the bounds of the
/// real map do not reject anything.
fn mapping_extent(bytes: &[u8], db: &model_info::ModelDb, classes: Option<&mission::classes::ClassIndex>, world: &mut world::World) -> anyhow::Result<([f32; 3], [f32; 3], usize)> {
    let assets = assets::AssetIndex::default();
    let _ = db;
    let mut scratch = world::World::new(world::WorldMeta::new("extent", 64, 1000.0), 0.0);
    let imported = dayz_editor::parse_dayz_objects(bytes, &mut scratch, &assets, classes)?;
    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];
    for o in &imported.objects {
        min[0] = min[0].min(o.x);
        max[0] = max[0].max(o.x);
        min[2] = min[2].min(o.z);
        max[2] = max[2].max(o.z);
    }
    Ok((min, max, imported.objects.len()))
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

/// Model files of the world that the work drive and the linked roots do not have.
fn imported_missing(w: &world::World, db: &model_info::ModelDb) -> Vec<String> {
    w.objects.iter().map(|(_, o)| w.objects.model_path(o)).collect::<std::collections::BTreeSet<_>>()
        .into_iter().filter(|p| !db.file(p).is_file()).map(str::to_string).collect()
}

/// The list of models of the work drive plus the linked roots, for name lookups.
fn asset_index(root: &Path, linked: &[PathBuf], job: &Job) -> (assets::AssetIndex, ()) {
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
    (index, ())
}
