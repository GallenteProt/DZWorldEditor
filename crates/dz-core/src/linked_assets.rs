use crate::Job;
use anyhow::{ensure, Context, Result};
use std::path::{Path, PathBuf};
use std::process::Command;

fn is_pbo(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("pbo")) && path.is_file()
}

pub fn archives(source: &Path) -> Result<Vec<PathBuf>> {
    let mut files = if source.is_file() {
        vec![source.to_owned()]
    } else {
        let addons = source.join("Addons");
        let folder = if addons.is_dir() { &addons } else { source };
        std::fs::read_dir(folder)?
            .collect::<std::io::Result<Vec<_>>>()?
            .into_iter().map(|entry| entry.path()).collect()
    };
    files.retain(|p| is_pbo(p));
    files.sort();
    ensure!(!files.is_empty(), "No PBO files found in {}", source.display());
    Ok(files)
}

/// Finds DayZ mods in a folder or immediately below it. An Addons folder
/// selected directly resolves to its parent, which DayZ can load as a mod.
pub fn discover_mods(root: &Path) -> Vec<PathBuf> {
    let is_mod = |folder: &Path| {
        std::fs::read_dir(folder.join("Addons")).ok().is_some_and(|files| {
            files.flatten().any(|entry| is_pbo(&entry.path()))
        })
    };
    if root.file_name().is_some_and(|name| name.eq_ignore_ascii_case("Addons")) {
        if let Some(parent) = root.parent().filter(|parent| is_mod(parent)) {
            return vec![parent.to_owned()];
        }
    }
    if is_mod(root) {
        return vec![root.to_owned()];
    }
    let Ok(entries) = std::fs::read_dir(root) else { return Vec::new() };
    let mut mods: Vec<_> = entries.flatten().map(|entry| entry.path()).filter(|path| is_mod(path)).collect();
    mods.sort();
    mods
}

fn safe_archive_path(path: &str) -> bool {
    !path.is_empty() && path.split(['\\', '/']).all(|part| {
        let base = part.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
        // `COM1` is a device, `comp` is an ordinary folder of a mod.
        let numbered = |prefix: &str| base.strip_prefix(prefix).is_some_and(|rest| rest.len() == 1 && rest.as_bytes()[0].is_ascii_digit());
        let device = matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
            || numbered("COM") || numbered("LPT");
        !part.is_empty() && !part.ends_with(['.', ' ']) && !device
            && !part.contains([':', '*', '?', '"', '<', '>', '|'])
            && !part.chars().any(|c| c.is_control() || matches!(c, '¹' | '²' | '³'))
    })
}

/// Makes `dest` show what is in `target` without copying anything: a junction on Windows,
/// a directory link elsewhere. Fails when `dest` is already there.
pub fn link_dir(dest: &Path, target: &Path) -> Result<()> {
    ensure!(!dest.exists(), "{} already exists", dest.display());
    #[cfg(windows)]
    {
        let output = super::build::hidden(&mut std::process::Command::new("powershell.exe"))
            .args(["-NoProfile", "-NonInteractive", "-Command",
                "New-Item -ItemType Junction -Path $env:DZWE_LINK -Target $env:DZWE_LINK_TARGET -ErrorAction Stop | Out-Null"])
            .env("DZWE_LINK", dest)
            .env("DZWE_LINK_TARGET", target)
            .output()?;
        ensure!(
            output.status.success(),
            "Could not link {} to {}: {}",
            dest.display(),
            target.display(),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    #[cfg(not(windows))]
    {
        std::os::unix::fs::symlink(target, dest)
            .with_context(|| format!("Could not link {} to {}", dest.display(), target.display()))?;
    }
    Ok(())
}

/// Removes a link made by [`link_dir`], leaving what it points to alone.
pub fn unlink_dir(path: &Path) {
    #[cfg(windows)]
    let _ = std::fs::remove_dir(path);
    #[cfg(not(windows))]
    let _ = std::fs::remove_file(path);
}

fn bank(bankrev: &Path, args: &[&std::ffi::OsStr]) -> Result<String> {
    let mut process = Command::new(bankrev);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        process.creation_flags(0x0800_0000);
    }
    let output = process.args(args).output().context("Start DayZ Tools BankRev")?;
    ensure!(output.status.success(), "BankRev failed: {}", String::from_utf8_lossy(&output.stderr));
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

pub fn cache_archive(path: &Path, cache: &Path, tools: &Path, job: &Job) -> Result<PathBuf> {
    job.check()?;
    let path = path.canonicalize()?;
    // BankRev expects a normal DOS path.
    let path = PathBuf::from(path.to_string_lossy().trim_start_matches(r"\\?\").to_owned());
    let meta = path.metadata()?;
    let key = sha1_smol::Sha1::from(format!("v1|{}|{}|{:?}", path.display(), meta.len(), meta.modified()?).as_bytes()).digest().to_string();
    let dest = cache.join(key);
    if dest.is_dir() { return Ok(dest); }

    let bankrev = tools.join("Bin/PboUtils/BankRev.exe");
    ensure!(bankrev.is_file(), "Set the DayZ Tools folder to unpack PBO files");
    // Check both the prefix and entries before allowing the external extractor to write.
    let prefix = bank(&bankrev, &["-p".as_ref(), path.as_os_str()])?;
    let prefix = prefix.lines().filter_map(|s| s.split_once('=')).find(|(k, _)| k.trim().eq_ignore_ascii_case("prefix"))
        .map(|(_, v)| v.trim().trim_end_matches(['\\', '/'])).context("PBO has no prefix")?;
    ensure!(safe_archive_path(prefix), "Invalid PBO prefix: {prefix}");
    let listing = bank(&bankrev, &["-lf".as_ref(), path.as_os_str()])?;
    ensure!(!listing.trim().is_empty() && listing.lines().all(safe_archive_path), "Invalid PBO file paths");
    job.check()?;
    std::fs::create_dir_all(cache)?;
    let stage = tempfile::tempdir_in(cache)?;
    bank(&bankrev, &["-prefix".as_ref(), "-f".as_ref(), stage.path().as_os_str(), path.as_os_str()])?;
    ensure!(stage.path().join(prefix.replace('\\', "/")).is_dir(), "BankRev did not extract {prefix}");
    job.check()?;
    if let Err(error) = std::fs::rename(stage.path(), &dest) {
        if !dest.is_dir() { return Err(error.into()); }
    }
    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovery_lists_loadable_mods_and_accepts_a_selected_mod_folder() -> Result<()> {
        let library = tempfile::tempdir()?;
        let mod_path = library.path().join("@Models");
        let addons = mod_path.join("Addons");
        std::fs::create_dir_all(&addons)?;
        std::fs::write(addons.join("Models.PBO"), [])?;
        std::fs::create_dir_all(library.path().join("@Empty/Addons"))?;
        std::fs::create_dir_all(library.path().join("@Fake/Addons/models.pbo"))?;
        std::fs::write(library.path().join("loose.pbo"), [])?;

        assert_eq!(discover_mods(library.path()), [mod_path.clone()]);
        assert_eq!(discover_mods(&mod_path), [mod_path.clone()]);
        assert_eq!(discover_mods(&addons), [mod_path]);
        Ok(())
    }

    #[test]
    fn archive_paths_stay_under_the_cache() {
        assert!(safe_archive_path(r"mod\models\wall 01.p3d"));
        // A mod folder named `comp` is not the `COM` device.
        assert!(safe_archive_path(r"Mod\comp\data\wall.p3d"));
        assert!(safe_archive_path(r"Mod\com\wall.p3d"));
        for invalid in [r"..\wall.p3d", "mod/../wall.p3d", "C:/file.p3d", "/a.p3d", "mod/NUL.txt", "mod/dir. /wall.p3d", r"mod\COM1\wall.p3d", r"mod\lpt9.txt"] {
            assert!(!safe_archive_path(invalid), "{invalid}");
        }
    }

    #[test]
    #[ignore = "requires DayZ Tools and a locally installed vanilla archive"]
    fn published_prefix_is_available_to_the_model_loader() -> Result<()> {
        let archive = PathBuf::from(std::env::var("DZWORLDCRAFT_ASSET_TEST_PBO")?);
        let tools = PathBuf::from(std::env::var("DZWORLDCRAFT_ASSET_TEST_TOOLS")?);
        let working = tempfile::tempdir()?;
        let cache = working.path().join("cache");
        let folder = archive.parent().context("missing archive folder")?;
        assert!(archives(folder)?.contains(&archive));
        let root = cache_archive(&archive, &cache, &tools, &Job::default())?;
        assert_eq!(cache_archive(&archive, &cache, &tools, &Job::default())?, root);
        let model = r"dz\plants_bliss\tree\t_malusdomestica_3s_summer.p3d";
        let db = crate::model_info::ModelDb::new(working.path().join("base")).with_linked(vec![root.clone()]);
        assert!(db.get(model).known);
        let mesh = forest_core::model3d::load_model_with_assets(&db.file(model), db.root(), db.linked_roots(), 256, 0, 0)
            .map_err(anyhow::Error::msg)?;
        assert!(!mesh.indices.is_empty());
        assert!(!mesh.textures.is_empty());
        Ok(())
    }
}
