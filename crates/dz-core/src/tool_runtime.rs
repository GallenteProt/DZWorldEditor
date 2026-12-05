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
    let prefix = std::env::var_os("DAYZ_WINE_PREFIX").filter(|p| !p.is_empty())
        .map(PathBuf::from).context("Set DAYZ_WINE_PREFIX to a dedicated initialized Wine prefix")?;
    ensure!(prefix.is_absolute() && prefix.join("system.reg").is_file(), "Wine prefix is not initialized: {}", prefix.display());
    let exe = exe.canonicalize()?;
    let mut command = Command::new(wine);
    command.env("WINEPREFIX", prefix).arg(exe);
    Ok(command)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_tool_is_rejected() {
        let d = tempfile::tempdir().unwrap();
        assert!(windows_command(&d.path().join("missing.exe"), &[]).is_err());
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
