//! Builds the PBO of an exported map with the same code the editor runs, from the command line.
use dz_core::*;
use std::path::PathBuf;

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let work = PathBuf::from(args.get(1).cloned().unwrap_or_else(|| r"P:\".into()));
    let id = args.get(2).cloned().unwrap_or_else(|| "LastRayMap".into());
    let cache = PathBuf::from(args.get(3).cloned().unwrap_or_else(|| {
        format!("{}\\DayZWorldCraft\\linked-pbos", std::env::var("LOCALAPPDATA").unwrap_or_default())
    }));
    let mut paths = build::detect();
    paths.work_drive = work;
    let unpacked: Vec<PathBuf> = std::fs::read_dir(&cache)?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    let job = Job::default();
    let start = std::time::Instant::now();
    let result = build::build_pbo(&paths, &id, &[], &unpacked, &job);
    for line in job.take_log() { println!("{line}"); }
    println!("{:?} in {:.1} s", result.map(|p| p.display().to_string()), start.elapsed().as_secs_f64());
    Ok(())
}
