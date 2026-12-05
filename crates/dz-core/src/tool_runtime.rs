//! Native port of selected runtime discovery ideas from DayZ-Asset-Workbench.
//! MIT attribution: see docs/third-party/asset-workbench-MIT.txt.
use anyhow::{ensure, Context, Result};
use std::path::{Path, PathBuf};
use std::process::Command;

fn executable(path: &Path) -> bool {
    if !path.is_file() { return false; }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        path.metadata().is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    { true }
}

fn candidates(common: &Path) -> Vec<PathBuf> {
    let mut found: Vec<_> = std::fs::read_dir(common).into_iter().flatten().flatten()
        .filter(|e| e.file_name().to_string_lossy().to_ascii_lowercase().starts_with("proton"))
        .map(|e| e.path().join("files/bin/wine")).filter(|p| executable(p)).collect();
    found.sort();
    found.reverse();
    found
}

pub fn discover_wine(libraries: &[PathBuf]) -> Result<PathBuf> {
    if let Some(value) = std::env::var_os("DAYZ_WINE_PATH").filter(|p| !p.is_empty()) {
        let path = PathBuf::from(value);
        ensure!(executable(&path), "DAYZ_WINE_PATH is not executable: {}", path.display());
        return Ok(path);
    }
    for lib in libraries {
        if let Some(path) = candidates(&lib.join("steamapps/common")).into_iter().next() {
            return Ok(path);
        }
    }
    if let Some(path) = std::env::var_os("PATH").into_iter().flat_map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
        .map(|p| p.join("wine")).find(|p| executable(p)) {
        return Ok(path);
    }
    anyhow::bail!("Wine/Proton wine not found; set DAYZ_WINE_PATH")
}

/// Launch a Windows tool with an explicitly configured Wine prefix on Linux.
/// The prefix must already exist; never modify the user's drive mappings.
pub fn windows_command(exe: &Path, libraries: &[PathBuf]) -> Result<Command> {
    ensure!(exe.is_file(), "Tool not found: {}", exe.display());
    if cfg!(windows) { return Ok(Command::new(exe)); }
    ensure!(cfg!(target_os = "linux"), "Windows tool execution is supported only on Windows and Linux");
    let wine = discover_wine(libraries)?;
    let prefix = wine_prefix()?;
    let exe = exe.canonicalize()?;
    let mut command = Command::new(wine);
    command.env("WINEPREFIX", prefix).arg(exe);
    Ok(command)
}

fn wine_prefix() -> Result<PathBuf> {
    let prefix = std::env::var_os("DAYZ_WINE_PREFIX").filter(|p| !p.is_empty())
        .map(PathBuf::from).context("Set DAYZ_WINE_PREFIX to a dedicated initialized Wine prefix")?;
    ensure!(prefix.is_absolute() && prefix.join("system.reg").is_file(), "Wine prefix is not initialized: {}", prefix.display());
    Ok(prefix)
}

/// Convert host paths to the actual existing Wine drive mappings. Never change the prefix.
pub struct ToolPathMap {
    drives: Vec<(char, PathBuf)>,
}

impl ToolPathMap {
    pub fn new(work_drive: &Path) -> Result<Self> {
        if cfg!(windows) { return Ok(Self { drives: Vec::new() }); }
        ensure!(cfg!(target_os = "linux"), "Windows build tools require Windows or Linux/Wine");
        Self::from_prefix(&wine_prefix()?, work_drive)
    }

    fn from_prefix(prefix: &Path, work_drive: &Path) -> Result<Self> {
        let work = work_drive.canonicalize().context("Work drive does not exist")?;
        let devices = prefix.join("dosdevices");
        let p = devices.join("p:").canonicalize().context("Wine prefix needs P: mapped to the configured work drive")?;
        ensure!(p == work, "Wine P: maps to {}, not the configured work drive {}", p.display(), work.display());
        let mut drives = Vec::new();
        for entry in std::fs::read_dir(&devices)? {
            let entry = entry?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let b = name.as_bytes();
            if b.len() != 2 || !b[0].is_ascii_alphabetic() || b[1] != b':' { continue; }
            if let Ok(root) = entry.path().canonicalize() {
                if root.is_dir() { drives.push(((b[0] as char).to_ascii_uppercase(), root)); }
            }
        }
        // Prefer P: for all work-drive paths; otherwise use the most specific mapping.
        drives.sort_by(|a, b| (b.0 == 'P').cmp(&(a.0 == 'P'))
            .then_with(|| b.1.components().count().cmp(&a.1.components().count()))
            .then_with(|| a.0.cmp(&b.0)));
        Ok(Self { drives })
    }

    pub fn convert(&self, path: &Path) -> Result<String> {
        if cfg!(windows) {
            return path.to_str().map(str::to_owned).context("Tool path is not representable as text");
        }
        let absolute = path.canonicalize().with_context(|| format!("Tool path does not exist: {}", path.display()))?;
        for (letter, root) in &self.drives {
            if let Ok(relative) = absolute.strip_prefix(root) {
                let relative = relative.to_str().context("Tool path is not UTF-8")?;
                ensure!(!relative.contains('\\'), "Host path contains a literal backslash");
                return Ok(format!("{letter}:\\{}", relative.replace('/', "\\")));
            }
        }
        anyhow::bail!("No Wine drive maps {}; configure a drive for this path", absolute.display())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_tool_is_rejected() {
        let d = tempfile::tempdir().unwrap();
        assert!(windows_command(&d.path().join("missing.exe"), &[]).is_err());
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn wine_paths_follow_real_mappings() {
        use std::os::unix::fs::symlink;
        let d = tempfile::tempdir().unwrap();
        let work = d.path().join("work");
        let tools = d.path().join("DayZ Tools");
        let devices = d.path().join("prefix/dosdevices");
        let source = work.join("map/world");
        std::fs::create_dir_all(&source).unwrap();
        std::fs::create_dir_all(&tools).unwrap();
        std::fs::create_dir_all(&devices).unwrap();
        symlink(&work, devices.join("p:")).unwrap();
        symlink(&tools, devices.join("t:")).unwrap();
        symlink(d.path(), devices.join("z:")).unwrap();
        let m = ToolPathMap::from_prefix(&d.path().join("prefix"), &work).unwrap();
        assert_eq!(m.convert(&source).unwrap(), r"P:\map\world");
        assert_eq!(m.convert(&tools).unwrap(), "T:\\");
        assert_eq!(m.convert(&work).unwrap(), "P:\\");
        assert!(ToolPathMap::from_prefix(&d.path().join("prefix"), &tools).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn discovers_executable_proton_wine_only() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("Proton Test/files/bin/wine");
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, b"test").unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(candidates(d.path()), vec![p]);
    }
}
