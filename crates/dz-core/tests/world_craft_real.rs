use std::path::PathBuf;

use anyhow::{Context, Result};
use dz_core::assets::AssetIndex;
use dz_core::dayz_editor::{
    parse_dayz_objects, parse_flat_mapping, to_dayz_transform, MappingImport,
};
use dz_core::export::{self, ExportOptions};
use dz_core::model_info::ModelDb;
use dz_core::project::{self, SaveParts};
use dz_core::world::{World, WorldMeta};
use dz_core::wrp::Wrp;
use dz_core::Job;

fn placed(world: &World, imported: &MappingImport, db: &ModelDb) -> Vec<(String, [f32; 3], [f32; 3], f32)> {
    imported
        .objects
        .iter()
        .map(|object| {
            let (position, orientation) = to_dayz_transform(object, world, db);
            (
                world.objects.model_path(object).to_owned(),
                position,
                orientation,
                object.scale,
            )
        })
        .collect()
}

fn location(name: &str) -> Result<PathBuf> {
    std::env::var_os(name)
        .map(PathBuf::from)
        .with_context(|| format!("Set {name}"))
}

#[test]
#[ignore = "requires real DZE fixtures and locally installed assets"]
fn real_dze_and_flat_wrp() -> Result<()> {
    let samples = location("DZWORLDCRAFT_TEST_DZE")?;
    let root = location("DZWORLDCRAFT_TEST_ASSETS")?;
    let work = tempfile::Builder::new()
        .prefix("world-craft-p0-")
        .tempdir_in(&root)?;
    let db = ModelDb::new(&root);
    let assets = AssetIndex::default();
    let mut comparison = World::new(WorldMeta::new("Comparison", 64, 10.0), 50.0);
    let mut pairs = 0;
    for entry in std::fs::read_dir(&samples)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(stem) = name
            .to_str()
            .and_then(|name| name.strip_suffix(".reference.json"))
        else {
            continue;
        };
        let bytes = std::fs::read(samples.join(format!("{stem}.dze")))?;
        let binary = parse_dayz_objects(&bytes, &mut comparison, &assets, None, &db)?;
        let text = parse_dayz_objects(
            &std::fs::read(entry.path())?,
            &mut comparison,
            &assets,
            None,
            &db,
        )?;
        assert!(binary.unresolved.is_empty());
        assert!(!binary.objects.is_empty());
        assert_eq!(
            placed(&comparison, &binary, &db),
            placed(&comparison, &text, &db),
            "{stem}"
        );
        assert!(
            parse_dayz_objects(&bytes[..bytes.len() - 1], &mut comparison, &assets, None, &db).is_err()
        );
        pairs += 1;
        println!("{stem}: {} placements match JSON", binary.objects.len());
    }
    assert!(pairs > 0, "No binary/JSON pairs in {}", samples.display());

    let binary = std::fs::read(samples.join("add_tree.dze"))?;
    let editor_only = std::fs::read(samples.join("add_tree_tick_all.dze"))?;
    let deleted = std::fs::read(samples.join("delete.dze"))?;
    let json = br#"{"Objects":[{"name":"dz/plants_bliss/tree/t_malusdomestica_3s_summer.p3d",
        "pos":[4000,72.25,9000],"ypr":[15,-8,2.5],"scale":1.25}]}"#;

    for (cell, newer) in [(7.5, false), (10.0, true)] {
        let id = if newer { "wcp0_20480" } else { "wcp0_15360" };
        let mut meta = WorldMeta::new(id, 2048, cell);
        meta.write_underground_flag = newer;
        let mut world = World::new(meta, 50.0);
        let result = parse_flat_mapping(&binary, &mut world, &assets, None, &db)?;
        let transforms = placed(&world, &result, &db);
        assert_eq!(transforms[0].1, [4134.939, 223.92044, 10927.966]);
        assert_eq!(transforms[0].2, [99.00134, 1.2299999, 4.5599995]);
        assert!(result.missing_files(&world, &db).is_empty());
        let excluded = parse_flat_mapping(&editor_only, &mut world, &assets, None, &db)?;
        assert_eq!((excluded.objects.len(), excluded.editor_only), (0, 1));
        let ignored = parse_flat_mapping(&deleted, &mut world, &assets, None, &db)?;
        assert_eq!((ignored.objects.len(), ignored.ignored_deletions), (0, 1));
        result.add_layer(&mut world, "EditorBinned");
        parse_flat_mapping(json, &mut world, &assets, None, &db)?
            .add_layer(&mut world, "Object Spawner");

        let project_path = work.path().join(id);
        project::save(&world, &project_path, SaveParts::ALL)?;
        let reopened = project::load(&project_path)?;
        assert_eq!(reopened.object_layers.len(), 3);
        let placements: Vec<_> = world
            .objects
            .iter()
            .map(|(_, object)| {
                (
                    to_dayz_transform(object, &world, &db),
                    object.scale,
                    object.layer(),
                )
            })
            .collect();
        let loaded: Vec<_> = reopened
            .objects
            .iter()
            .map(|(_, object)| {
                (
                    to_dayz_transform(object, &reopened, &db),
                    object.scale,
                    object.layer(),
                )
            })
            .collect();
        assert_eq!(placements, loaded);
        assert_eq!(reopened.height.sample(100.0, 100.0), 50.0);

        let job = Job::default();
        let export_root = if std::env::var_os("DZWORLDCRAFT_TEST_PBO").is_some() {
            &root
        } else {
            work.path()
        };
        let opts = ExportOptions {
            root: export_root.to_owned(),
            layers: true,
            world: true,
            config: true,
            source: false,
        };
        let report = export::run(&reopened, &db, &opts, &job)?;
        let bytes = std::fs::read(report.folder.join("world").join(format!("{id}.wrp")))?;
        assert_eq!(&bytes[..4], if newer { b"1WZD" } else { b"8WVR" });
        let wrp = Wrp::parse(&bytes)?;
        assert!(
            report.missing_models.is_empty(),
            "{:?}",
            report.missing_models
        );
        assert_eq!(wrp.cell(), cell);
        assert_eq!(wrp.objects.len(), 2);
        let (expected, _) = export::wrp_objects(&reopened, &db);
        assert_eq!(wrp.objects, expected);
        println!(
            "{id}: 2048 x {cell} m, 50 m elevation, {} placements in {}",
            wrp.objects.len(),
            report.folder.display()
        );

        if std::env::var_os("DZWORLDCRAFT_TEST_PBO").is_some() {
            let mut tools = dz_core::build::detect();
            tools.work_drive.clone_from(&root);
            let result = dz_core::build::build_pbo(&tools, id, &[], &[], &job);
            for line in job.take_log() {
                println!("{line}");
            }
            println!("{id}: {}", result?.display());
        }
    }
    Ok(())
}
