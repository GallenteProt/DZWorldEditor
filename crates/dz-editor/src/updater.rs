//! Sprawdza nowe wydania na GitHubie i podmienia działający plik programu.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{bail, ensure, Context, Result};
use eframe::egui;
use serde::Deserialize;

use crate::i18n::{t, tf};

const REPOSITORY: &str = "GallenteProt/DZWorldEditor";
const USER_AGENT: &str = concat!("DayZWorldCraft-updater/", env!("CARGO_PKG_VERSION"));
/// Ustawienie tej zmiennej wyłącza automatyczne sprawdzanie przy starcie.
const SKIP_CHECK_ENV: &str = "DZWORLDEDITOR_NO_UPDATE_CHECK";
const API_ENV: &str = "DZWORLDEDITOR_UPDATE_API";
const GUI_ASSET_NAME: &str = "DayZWorldCraft.exe";
const APPIMAGE_ASSET_NAME: &str = "DayZWorldCraft-x86_64.AppImage";
const RELEASE_PREFIX: &str = "world-craft-v";

pub fn version() -> &'static str {
    // Cargo only knows three numbers, so a fourth one is written as build metadata.
    static VERSION: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| env!("CARGO_PKG_VERSION").replace('+', "."));
    &VERSION
}

#[derive(Deserialize, Clone, Debug)]
pub struct Release {
    pub tag_name: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub body: Option<String>,
    pub html_url: String,
    #[serde(default)]
    pub assets: Vec<Asset>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Asset {
    pub name: String,
    pub size: u64,
    pub browser_download_url: String,
}

/// Liczbowe części wersji, np. `v2.4.0` albo `2.5.0-beta`.
fn parse_version(text: &str) -> Option<Vec<u64>> {
    let text = text.trim();
    let text = text.strip_prefix(RELEASE_PREFIX).unwrap_or(text).trim_start_matches(['v', 'V']);
    let core = text.split(['-', '+']).next()?;
    core.split('.').map(|p| p.parse().ok()).collect()
}

pub fn is_newer(tag: &str, current: &str) -> bool {
    let (Some(mut a), Some(mut b)) = (parse_version(tag), parse_version(current)) else {
        return false;
    };
    let n = a.len().max(b.len());
    a.resize(n, 0);
    b.resize(n, 0);
    a > b
}

fn agent() -> Result<ureq::Agent> {
    let tls = native_tls::TlsConnector::new()
        .context("Could not set up the HTTPS connection")?;
    Ok(ureq::AgentBuilder::new()
        .tls_connector(Arc::new(tls))
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(60))
        .user_agent(USER_AGENT)
        .build())
}

/// Adres listy wydań. Zmienna środowiskowa pozwala użyć własnego lub testowego serwera.
fn releases_url() -> String {
    std::env::var(API_ENV).unwrap_or_else(|_| format!("https://api.github.com/repos/{REPOSITORY}/releases/latest"))
}

/// Najnowsze opublikowane wydanie (bez szkiców i wersji wstępnych).
fn latest() -> Result<Release> {
    if std::env::var_os(API_ENV).is_some() {
        let release = latest_from(&releases_url())?;
        ensure!(release.tag_name.starts_with(RELEASE_PREFIX), "No compatible World Craft release is published");
        return Ok(release);
    }
    let releases: Vec<Release> = agent()?.get(&format!("https://api.github.com/repos/{REPOSITORY}/releases?per_page=100"))
        .set("Accept", "application/vnd.github+json").call()?.into_json()?;
    releases.into_iter().filter(|r| r.tag_name.starts_with(RELEASE_PREFIX) && parse_version(&r.tag_name).is_some())
        .reduce(|a, b| if is_newer(&b.tag_name, &a.tag_name) { b } else { a })
        .context("No compatible World Craft release is published")
}

fn latest_from(url: &str) -> Result<Release> {
    agent()?
        .get(url)
        .set("Accept", "application/vnd.github+json")
        .call()
        .context("Could not connect to the release server")?
        .into_json()
        .context("The release server sent an invalid reply")
}

/// Plik do pobrania: nazwany jak działający program, program GUI albo jedyny `.exe`.
/// Wydanie zawiera też `dzwe-cli.exe`, więc samo „jedyny exe” by nie wystarczyło.
fn asset<'a>(release: &'a Release, _exe_name: &str) -> Option<&'a Asset> {
    if !release.tag_name.starts_with(RELEASE_PREFIX) { return None; }
    let name = if _exe_name.to_ascii_lowercase().ends_with(".appimage") { APPIMAGE_ASSET_NAME } else { GUI_ASSET_NAME };
    release.assets.iter().find(|a| a.name.eq_ignore_ascii_case(name))
}

fn sibling(exe: &Path, suffix: &str) -> PathBuf {
    let mut name = exe.file_name().unwrap_or_default().to_os_string();
    name.push(suffix);
    exe.with_file_name(name)
}

fn previous(exe: &Path) -> PathBuf {
    sibling(exe, ".old")
}

/// Pobiera plik obok `exe` i podmienia program. Działający proces korzysta dalej
/// ze starego pliku (przemianowanego na `.old`) do czasu ponownego uruchomienia.
fn install_inner(asset: &Asset, exe: &Path, progress: &AtomicU64, expected: &str) -> Result<()> {
    let new = sibling(exe, ".new");
    let response = agent()?
        .get(&asset.browser_download_url)
        .call()
        .context("Could not download the new version")?;
    let mut reader = response.into_reader();
    let mut file = std::fs::File::create(&new)
        .with_context(|| format!("Cannot write file {}", new.display()))?;
    let mut buf = vec![0; 64 * 1024];
    let mut total = 0u64;
    let mut head = Vec::new();
    loop {
        let n = reader
            .read(&mut buf)
            .context("The download of the new version was interrupted")?;
        if n == 0 {
            break;
        }
        if head.len() < 12 {
            head.extend_from_slice(&buf[..n.min(12 - head.len())]);
        }
        ensure!(total.saturating_add(n as u64) <= asset.size, "Download exceeds expected size");
        file.write_all(&buf[..n])?;
        total += n as u64;
        progress.store(total, Ordering::Relaxed);
    }
    file.sync_all()?;
    drop(file);
    let check = || -> Result<()> {
        ensure!(
            total == asset.size,
            "Downloaded {} of {} bytes of the new version",
            total,
            asset.size
        );
        if asset.name.ends_with(".AppImage") {
            ensure!(head.starts_with(b"\x7fELF") && head.get(8..11) == Some(&b"AI\x02"[..]), "Invalid AppImage header");
        } else {
            ensure!(head.starts_with(b"MZ"), "The downloaded file is not a Windows program");
        }
        ensure!(file_sha256(&new)?.eq_ignore_ascii_case(expected), "SHA-256 verification failed");
        Ok(())
    };
    if let Err(e) = check() {
        let _ = std::fs::remove_file(&new);
        return Err(e);
    }
    #[cfg(unix)]
    if asset.name.ends_with(".AppImage") {
        std::fs::set_permissions(&new, std::fs::metadata(exe)?.permissions())?;
    }
    replace(exe, &new)
}

fn file_sha256(path: &Path) -> Result<String> {
    let output = if cfg!(windows) {
        let mut cmd = std::process::Command::new("powershell.exe");
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", "(Get-FileHash -LiteralPath $env:WC_HASH_FILE -Algorithm SHA256).Hash"])
            .env("WC_HASH_FILE", path);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        cmd.output()?
    } else {
        std::process::Command::new("sha256sum").arg("--").arg(path).output()?
    };
    ensure!(output.status.success(), "SHA-256 tool failed");
    let value = String::from_utf8(output.stdout)?;
    let hash = value.split_whitespace().next().context("Missing SHA-256 output")?;
    ensure!(hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()), "Invalid SHA-256 output");
    Ok(hash.to_ascii_lowercase())
}

fn release_hash(release: &Release, asset: &Asset) -> Result<String> {
    let checksums = release.assets.iter().find(|a| a.name == "SHA256SUMS.txt").context("Missing release checksum manifest")?;
    ensure!(checksums.size <= 64 * 1024, "Checksum manifest too large");
    let mut body = String::new();
    agent()?.get(&checksums.browser_download_url).call()?.into_reader().take(65537).read_to_string(&mut body)?;
    ensure!(body.len() as u64 == checksums.size, "Invalid checksum manifest size");
    for line in body.lines() {
        if let Some((hash, name)) = line.split_once("  ") {
            if name == asset.name && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Ok(hash.to_ascii_lowercase());
            }
        }
    }
    bail!("No SHA-256 for {}", asset.name)
}

/// Windows pozwala zmienić nazwę działającego pliku, więc nie trzeba procesu pomocniczego.
fn replace(exe: &Path, new: &Path) -> Result<()> {
    let old = previous(exe);
    if let Err(error) = std::fs::remove_file(&old) {
        if error.kind() != std::io::ErrorKind::NotFound {
            return Err(error).with_context(|| format!("Cannot replace backup {}", old.display()));
        }
    }
    std::fs::rename(exe, &old)
        .with_context(|| format!("Cannot replace file {}", exe.display()))?;
    if let Err(e) = std::fs::rename(new, exe) {
        std::fs::rename(&old, exe).with_context(|| {
            format!("Cannot install update ({e}) or restore executable from {}", old.display())
        })?;
        bail!("Cannot replace file {}: {e}", exe.display());
    }
    Ok(())
}

enum State {
    Idle,
    Checking(Receiver<Result<Release>>),
    UpToDate,
    Failed(String),
    Available(Release),
    Downloading(Release, u64, Arc<AtomicU64>, Receiver<Result<()>>),
    Installed(Release),
}

/// Sprawdzanie wydań, okno z opisem zmian i aktualizacja w miejscu.
pub struct Updater {
    state: State,
    /// Ostatnie sprawdzenie uruchomił przycisk, więc jego wynik jest pokazywany.
    manual: bool,
    window: bool,
    error: Option<String>,
    restart: bool,
}

impl Default for Updater {
    fn default() -> Self {
        Self {
            state: State::Idle,
            manual: false,
            window: false,
            error: None,
            restart: false,
        }
    }
}

fn current_exe() -> Option<PathBuf> {
    if cfg!(target_os = "linux") {
        let path = PathBuf::from(std::env::var_os("APPIMAGE")?);
        return path.canonicalize().ok().filter(|p| p.is_file());
    }
    std::env::current_exe().ok()
}

fn exe_name() -> String {
    current_exe()
        .and_then(|e| e.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_default()
}

impl Updater {
    /// Porządki po poprzedniej aktualizacji i automatyczne sprawdzenie przy starcie.
    pub fn startup(&mut self) {
        if current_exe().is_some() && std::env::var_os(SKIP_CHECK_ENV).is_none() {
            self.check(false);
        }
    }

    fn check(&mut self, manual: bool) {
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(latest());
        });
        self.manual = manual;
        self.state = State::Checking(rx);
    }

    fn found(&mut self, release: Release) {
        self.state = if release.tag_name.starts_with(RELEASE_PREFIX) && is_newer(&release.tag_name, version()) {
            // Nowe wydanie otwiera opis raz; później wraca do niego przycisk na pasku.
            self.window = true;
            State::Available(release)
        } else {
            State::UpToDate
        };
    }

    pub fn tick(&mut self, ctx: &egui::Context) {
        match &self.state {
            State::Checking(rx) => match rx.try_recv() {
                Ok(Ok(release)) => self.found(release),
                Ok(Err(e)) => self.state = State::Failed(format!("{e:#}")),
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.state = State::Failed("The update check was interrupted".into())
                }
            },
            State::Downloading(release, _, _, rx) => match rx.try_recv() {
                Ok(Ok(())) => self.state = State::Installed(release.clone()),
                Ok(Err(e)) => {
                    self.error = Some(format!("{e:#}"));
                    self.state = State::Available(release.clone());
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.state = State::Available(release.clone())
                }
            },
            _ => {}
        }
        if matches!(self.state, State::Checking(_) | State::Downloading(..)) {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
    }

    fn install(&mut self) {
        if !cfg!(any(target_os = "windows", target_os = "linux")) {
            self.error = Some("In-place updates are unsupported on this platform.".into());
            return;
        }
        let State::Available(release) = &self.state else {
            return;
        };
        let Some(exe) = current_exe() else {
            self.error = Some("Cannot find the program path".into());
            return;
        };
        let Some(asset) = asset(release, &exe_name()).cloned() else {
            return;
        };
        let progress = Arc::new(AtomicU64::new(0));
        let (tx, rx) = channel();
        let shared = progress.clone();
        let size = asset.size;
        let manifest = release.clone();
        std::thread::spawn(move || {
            let result = release_hash(&manifest, &asset).and_then(|hash| install_inner(&asset, &exe, &shared, &hash));
            if result.is_err() { let _ = std::fs::remove_file(sibling(&exe, ".new")); }
            let _ = tx.send(result);
        });
        self.error = None;
        self.state = State::Downloading(release.clone(), size, progress, rx);
    }

    /// Pozycja na pasku stanu (układ od prawej do lewej).
    pub fn bar(&mut self, ui: &mut egui::Ui) {
        let mut check = false;
        match &self.state {
            State::Checking(_) => {
                ui.spinner();
                if self.manual {
                    ui.label(t("Checking for updates..."));
                }
            }
            State::Available(release) => {
                let text = egui::RichText::new(tf("New version {0}", &[&release.tag_name]))
                    .color(egui::Color32::BLACK);
                if ui
                    .add(egui::Button::new(text).fill(egui::Color32::from_rgb(232, 196, 92)))
                    .clicked()
                {
                    self.window = true;
                }
            }
            State::Downloading(release, size, progress, _) => {
                let done = progress.load(Ordering::Relaxed) as f32 / (*size).max(1) as f32;
                let bar = egui::ProgressBar::new(done.min(1.0))
                    .desired_width(160.0)
                    .text(tf("Downloading {0}", &[&release.tag_name]));
                if ui.add(bar).clicked() {
                    self.window = true;
                }
            }
            State::Installed(release) => {
                let text = egui::RichText::new(tf("Restart to use {0}",
                    &[&release.tag_name],
                ))
                .color(egui::Color32::BLACK);
                if ui
                    .add(egui::Button::new(text).fill(egui::Color32::from_rgb(120, 200, 140)))
                    .clicked()
                {
                    self.window = true;
                }
            }
            State::Idle | State::UpToDate | State::Failed(_) => {
                let mut button = ui.small_button(t("Check for updates"));
                match &self.state {
                    State::Failed(e) => {
                        button = button.on_hover_text(e.as_str());
                        if self.manual {
                            ui.colored_label(
                                crate::theme::pal().danger,
                                t("Could not check for updates"),
                            )
                            .on_hover_text(e.as_str());
                        }
                    }
                    State::UpToDate if self.manual => {
                        ui.weak(t("You have the latest version"));
                    }
                    _ => {}
                }
                check = button.clicked();
            }
        }
        if check {
            self.check(true);
        }
    }

    pub fn window(&mut self, ctx: &egui::Context) {
        let release = match &self.state {
            State::Available(r) | State::Downloading(r, ..) | State::Installed(r) => r.clone(),
            _ => return,
        };
        if !self.window {
            return;
        }
        let mut open = true;
        let mut start_install = false;
        let mut later = false;
        let mut restart = false;
        let download = asset(&release, &exe_name()).cloned();
        egui::Window::new(t("Program update"))
            .id(egui::Id::new("update-window"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(560.0)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.screen_rect().center())
            .show(ctx, |ui| {
                ui.heading(tf("Version {0} is available", &[&release.tag_name]));
                ui.label(tf("Your version: {0}", &[version()]));
                if let Some(name) = release
                    .name
                    .as_deref()
                    .filter(|n| !n.trim().is_empty() && *n != release.tag_name)
                {
                    ui.strong(name);
                }
                ui.separator();
                egui::ScrollArea::vertical().max_height(340.0).show(ui, |ui| {
                    let notes = release
                        .body
                        .as_deref()
                        .unwrap_or("")
                        .replace("**", "")
                        .replace('\r', "");
                    if notes.trim().is_empty() {
                        ui.weak(t("No release notes"));
                    } else {
                        ui.label(notes);
                    }
                });
                ui.separator();
                if let Some(e) = &self.error {
                    ui.colored_label(crate::theme::pal().danger, e.as_str());
                }
                ui.horizontal(|ui| match &self.state {
                    State::Available(_) => {
                        if let Some(download) = download.as_ref().filter(|_| current_exe().is_some()) {
                            let size = format!("{:.1}", download.size as f64 / 1_048_576.0);
                            if ui
                                .button(tf("Download and install ({0} MB)", &[&size]))
                                .on_hover_text(t("The download replaces the current file; the previous one stays as .old until the next update.",
                                ))
                                .clicked()
                            {
                                start_install = true;
                            }
                        } else {
                            ui.weak(t("The release has no .exe to download"));
                        }
                        if ui.button(t("Release page")).clicked() {
                            ctx.open_url(egui::OpenUrl::new_tab(&release.html_url));
                        }
                        if ui.button(t("Later")).clicked() {
                            later = true;
                        }
                    }
                    State::Downloading(_, size, progress, _) => {
                        let done = progress.load(Ordering::Relaxed);
                        ui.add(
                            egui::ProgressBar::new((done as f32 / (*size).max(1) as f32).min(1.0))
                                .show_percentage()
                                .desired_width(300.0),
                        );
                        ui.label(format!(
                            "{:.1} / {:.1} MB",
                            done as f64 / 1_048_576.0,
                            *size as f64 / 1_048_576.0
                        ));
                    }
                    State::Installed(_) => {
                        ui.label(t("Installed. The new version starts after a restart.",
                        ));
                        if ui.button(t("Restart")).clicked() {
                            restart = true;
                        }
                    }
                    _ => {}
                });
            });
        if !open || later {
            self.window = false;
        }
        if start_install {
            self.install();
        }
        if restart {
            self.restart = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    /// Uruchamia nowy program, gdy okno faktycznie się zamknęło.
    pub fn on_exit(&self) {
        if self.restart && matches!(self.state, State::Installed(_)) {
            if let Some(exe) = current_exe() {
                let mut cmd = std::process::Command::new(exe);
                if cfg!(target_os = "linux") { for key in ["APPIMAGE", "APPDIR", "OWD", "ARGV0"] { cmd.env_remove(key); } }
                let _ = cmd.spawn();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn install(asset: &Asset, exe: &Path, progress: &AtomicU64, contents: &[u8]) -> Result<()> {
        let expected = tempfile::NamedTempFile::new()?;
        std::fs::write(expected.path(), contents)?;
        install_inner(asset, exe, progress, &file_sha256(expected.path())?)
    }

    /// Minimal release server: one JSON document and one file.
    fn serve(requests: usize, json: String, file: Vec<u8>) -> String {
        use std::io::{BufRead, BufReader};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for _ in 0..requests {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                loop {
                    let mut h = String::new();
                    reader.read_line(&mut h).unwrap();
                    if h.trim().is_empty() {
                        break;
                    }
                }
                let body = if line.contains("/latest") { json.clone().into_bytes() } else { file.clone() };
                write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).unwrap();
                stream.write_all(&body).unwrap();
            }
        });
        base
    }

    #[test]
    fn checks_downloads_and_replaces_the_program() {
        let new_exe = b"MZ new version".to_vec();
        let listener_probe = serve(1, String::new(), new_exe.clone());
        let json = format!(
            r#"{{"tag_name":"world-craft-v9.9.9","html_url":"x","body":"notes","assets":[{{"name":"DayZWorldCraft.exe","size":{},"browser_download_url":"{listener_probe}/DZWorldEditor.exe"}}]}}"#,
            new_exe.len()
        );
        let api = serve(1, json, Vec::new());
        let release = latest_from(&format!("{api}/releases/latest")).unwrap();
        assert!(is_newer(&release.tag_name, version()));
        let d = tempfile::tempdir().unwrap();
        let exe = d.path().join("DZWorldEditor.exe");
        std::fs::write(&exe, b"MZ old").unwrap();
        let progress = AtomicU64::new(0);
        install(asset(&release, "DZWorldEditor.exe").unwrap(), &exe, &progress, &new_exe).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), new_exe);
        assert_eq!(std::fs::read(previous(&exe)).unwrap(), b"MZ old");
        assert_eq!(progress.load(Ordering::Relaxed), new_exe.len() as u64);
    }

    #[test]
    fn broken_download_leaves_the_program_alone() {
        let base = serve(1, String::new(), b"<html>not a program".to_vec());
        let a = Asset { name: "x.exe".into(), size: 19, browser_download_url: format!("{base}/x.exe") };
        let d = tempfile::tempdir().unwrap();
        let exe = d.path().join("x.exe");
        std::fs::write(&exe, b"MZ old").unwrap();
        assert!(install(&a, &exe, &AtomicU64::new(0), b"").is_err());
        assert_eq!(std::fs::read(&exe).unwrap(), b"MZ old");
        assert!(!sibling(&exe, ".new").exists());
    }

    fn release(names: &[&str]) -> Release {
        Release {
            tag_name: "2.5.0".into(),
            name: None,
            body: None,
            html_url: String::new(),
            assets: names
                .iter()
                .map(|n| Asset {
                    name: (*n).into(),
                    size: 1,
                    browser_download_url: String::new(),
                })
                .collect(),
        }
    }

    #[test]
    fn versions_compare_numerically() {
        assert!(is_newer("2.10.0", "2.9.3"));
        assert!(is_newer("v2.5", "2.4.9"));
        assert!(is_newer("3", "2.99.99"));
        assert!(!is_newer("2.4.0", "2.4.0"));
        assert!(!is_newer("2.4", "2.4.0"));
        assert!(!is_newer("2.3.9", "2.4.0"));
        assert!(!is_newer("2.5.0-beta", "2.5.0"));
        assert!(!is_newer("Release", "0.1.0"), "obecny tag repozytorium nie jest wersją");
    }

    #[test]
    fn picks_the_gui_executable() {
        let mut r = release(&["DZWorldEditor.exe", "DayZWorldCraft.exe"]);
        assert!(asset(&r, "DayZWorldCraft.exe").is_none());
        r.tag_name = "world-craft-v2.5.0".into();
        assert_eq!(asset(&r, "renamed.exe").unwrap().name, "DayZWorldCraft.exe");
        r.assets.retain(|a| a.name != "DayZWorldCraft.exe");
        assert!(asset(&r, "DZWorldEditor.exe").is_none());
        assert!(is_newer("world-craft-v2.5.0", "2.4.0"));
    }

    #[test]
    fn failed_replacement_restores_the_original_executable() {
        let dir = std::env::temp_dir().join(format!("forest-update-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("app.exe");
        std::fs::write(&exe, b"MZold").unwrap();
        let new = sibling(&exe, ".new");
        std::fs::write(&new, b"MZnew").unwrap();
        replace(&exe, &new).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"MZnew");
        assert_eq!(std::fs::read(previous(&exe)).unwrap(), b"MZold");
        assert!(!new.exists());
        assert!(replace(&exe, &new).is_err());
        assert_eq!(std::fs::read(&exe).unwrap(), b"MZnew");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Serwuje `body` jednemu klientowi przez HTTP i zwraca adres pliku.
    fn serve_once(body: Vec<u8>) -> String {
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/DZWorldEditor.exe", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0u8; 2048];
            let _ = stream.read(&mut request);
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(head.as_bytes()).unwrap();
            stream.write_all(&body).unwrap();
        });
        url
    }

    fn install_dir(name: &str) -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("forest-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("DZWorldEditor.exe");
        std::fs::write(&exe, b"MZold").unwrap();
        (dir, exe)
    }

    #[test]
    fn download_replaces_the_program_and_reports_progress() {
        let (dir, exe) = install_dir("install");
        let body = b"MZnew-program".to_vec();
        let asset = Asset {
            name: "DZWorldEditor.exe".into(),
            size: body.len() as u64,
            browser_download_url: serve_once(body.clone()),
        };
        let progress = AtomicU64::new(0);
        install(&asset, &exe, &progress, &body).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), body);
        assert_eq!(std::fs::read(previous(&exe)).unwrap(), b"MZold");
        assert_eq!(progress.load(Ordering::Relaxed), asset.size);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn broken_downloads_leave_the_program_untouched() {
        for (name, body, size) in [
            ("not-exe", b"<html>nope</html>".to_vec(), 17u64),
            ("truncated", b"MZshort".to_vec(), 999u64),
            ("wrong-checksum", b"MZtampered".to_vec(), 10u64),
        ] {
            let (dir, exe) = install_dir(name);
            let asset = Asset {
                name: "DZWorldEditor.exe".into(),
                size,
                browser_download_url: serve_once(body),
            };
            assert!(install(&asset, &exe, &AtomicU64::new(0), b"MZexpected").is_err(), "{name}");
            assert_eq!(std::fs::read(&exe).unwrap(), b"MZold", "{name}");
            assert!(!sibling(&exe, ".new").exists(), "{name}");
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }

    /// Łączy się z GitHubem: `cargo test -p DZWorldEditor -- --ignored latest_release`.
    #[test]
    #[ignore]
    fn latest_release_parses() {
        let release = latest().unwrap();
        println!("{} {:?}", release.tag_name, release.assets);
        assert!(!release.html_url.is_empty());
    }

    #[test]
    fn found_release_opens_the_window_only_when_newer() {
        let mut updater = Updater::default();
        let mut r = release(&["DZWorldEditor.exe"]);
        r.tag_name = "v0.0.1".into();
        updater.found(r.clone());
        assert!(matches!(updater.state, State::UpToDate));
        assert!(!updater.window);
        r.tag_name = "world-craft-v999.0.0".into();
        updater.found(r);
        assert!(matches!(updater.state, State::Available(_)));
        assert!(updater.window);
    }
}
