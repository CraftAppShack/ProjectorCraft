use std::fs;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::{App, Frame, NativeOptions, egui};
use lyrics_core::live::{AudiencePayload, LiveState};
use lyrics_server::LiveServerHandle;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::app::BeamerViewportState;
use crate::settings::PresentationStyle;
use crate::ui::render_beamer_viewport_contents;

pub(crate) const BEAMER_CLI_FLAG: &str = "--beamer";

/// Newline-delimited JSON messages sent from the Regie parent process to the standalone native
/// fallback Beamer process (`--beamer`).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub(crate) enum BeamerProcessMessage {
    Update {
        payload: AudiencePayload,
        style: PresentationStyle,
        hint_text: String,
        #[serde(default)]
        library_root: Option<PathBuf>,
    },
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BeamerSyncResult {
    Closed,
    ClosedByUser,
    RunningDetached,
    FallbackViewport,
}

/// Active local Beamer backend:
/// - `WebProjector` (preferred): invisible passwordless loopback-only (`127.0.0.1:0`) `/projector`
///   server opened in a clean chromeless browser app window (full GPU video/audio, CSS transitions,
///   text outline, identical to network `/projector`).
/// - `NativeChild` (fallback): detached `projectorcraft --beamer` `egui` child process when no
///   local browser launcher is available.
enum ActiveBeamerBackend {
    WebProjector {
        server: LiveServerHandle,
        child: Option<Child>,
        profile_dir: Option<PathBuf>,
        last_live_state: LiveState,
        last_library_root: Option<PathBuf>,
        launched_at: Instant,
        saw_ws_connection: bool,
        disconnected_since: Option<Instant>,
    },
    NativeChild {
        child: Child,
        stdin: Option<BufWriter<ChildStdin>>,
        last_sent: Option<(AudiencePayload, PresentationStyle, String, Option<PathBuf>)>,
    },
}

/// Manages the decoupled local Beamer display, preferring a passwordless local `/projector`
/// window backed by an invisible loopback-only server (`127.0.0.1:0`) and falling back cleanly
/// to the standalone native `--beamer` process if no compatible browser is installed.
#[derive(Default)]
pub(crate) struct BeamerProcessController {
    backend: Option<ActiveBeamerBackend>,
    spawn_failed: bool,
}

impl BeamerProcessController {
    pub(crate) fn is_running(&self) -> bool {
        self.backend.is_some()
    }

    pub(crate) fn sync(
        &mut self,
        open: bool,
        live_state: &LiveState,
        payload: &AudiencePayload,
        style: &PresentationStyle,
        hint_text: &str,
        library_root: Option<&Path>,
    ) -> BeamerSyncResult {
        if !open {
            self.close();
            self.spawn_failed = false;
            return BeamerSyncResult::Closed;
        }

        if let Some(backend) = self.backend.as_mut() {
            match backend {
                ActiveBeamerBackend::WebProjector {
                    server,
                    child,
                    launched_at,
                    saw_ws_connection,
                    disconnected_since,
                    ..
                } => {
                    let active_ws = server.active_projector_connections();
                    if active_ws > 0 {
                        *saw_ws_connection = true;
                        *disconnected_since = None;
                    }

                    if let Some(proc_child) = child.as_mut() {
                        match proc_child.try_wait() {
                            Ok(Some(_status)) => {
                                *child = None;
                                // If the browser stayed alive until user closed it (or already connected and disconnected),
                                // report closed immediately; if it exited almost instantly after handing off to an existing
                                // browser instance, fall through to WebSocket presence tracking.
                                if *saw_ws_connection && active_ws == 0 {
                                    self.close();
                                    return BeamerSyncResult::ClosedByUser;
                                }
                                if launched_at.elapsed() > Duration::from_secs(4) && active_ws == 0
                                {
                                    self.close();
                                    return BeamerSyncResult::ClosedByUser;
                                }
                            }
                            Ok(None) => {}
                            Err(_) => {
                                *child = None;
                            }
                        }
                    }

                    // For handed-off browser windows (no persistent child PID), detect window close
                    // once the projector WebSocket has connected and stayed disconnected for > 1.5s.
                    if child.is_none() && *saw_ws_connection {
                        if active_ws == 0 {
                            let since = *disconnected_since.get_or_insert_with(Instant::now);
                            if since.elapsed() >= Duration::from_millis(1500) {
                                self.close();
                                return BeamerSyncResult::ClosedByUser;
                            }
                        }
                    }
                }
                ActiveBeamerBackend::NativeChild { child, .. } => match child.try_wait() {
                    Ok(Some(_)) | Err(_) => {
                        self.close();
                        return BeamerSyncResult::ClosedByUser;
                    }
                    Ok(None) => {}
                },
            }
        }

        if self.backend.is_none() {
            if self.spawn_failed {
                return BeamerSyncResult::FallbackViewport;
            }
            if !self.launch_local_projector(live_state, library_root)
                && !self.launch_native_child()
            {
                self.spawn_failed = true;
                return BeamerSyncResult::FallbackViewport;
            }
        }

        let root_buf = library_root.map(Path::to_path_buf);
        match self.backend.as_mut() {
            Some(ActiveBeamerBackend::WebProjector {
                server,
                last_live_state,
                last_library_root,
                ..
            }) => {
                if *last_live_state != *live_state {
                    server.update_live_state(live_state.clone());
                    *last_live_state = live_state.clone();
                }
                if *last_library_root != root_buf {
                    server.update_library_root(root_buf.clone());
                    *last_library_root = root_buf;
                }
                BeamerSyncResult::RunningDetached
            }
            Some(ActiveBeamerBackend::NativeChild {
                stdin, last_sent, ..
            }) => {
                let needs_send = match last_sent {
                    Some((prev_payload, prev_style, prev_hint, prev_root)) => {
                        prev_payload != payload
                            || prev_style != style
                            || prev_hint != hint_text
                            || prev_root != &root_buf
                    }
                    None => true,
                };
                if needs_send {
                    let msg = BeamerProcessMessage::Update {
                        payload: payload.clone(),
                        style: style.clone(),
                        hint_text: hint_text.to_owned(),
                        library_root: root_buf.clone(),
                    };
                    if write_native_message(stdin.as_mut(), &msg).is_err() {
                        self.close();
                        return BeamerSyncResult::ClosedByUser;
                    }
                    *last_sent = Some((
                        payload.clone(),
                        style.clone(),
                        hint_text.to_owned(),
                        root_buf,
                    ));
                }
                BeamerSyncResult::RunningDetached
            }
            None => BeamerSyncResult::FallbackViewport,
        }
    }

    fn launch_local_projector(
        &mut self,
        initial_state: &LiveState,
        library_root: Option<&Path>,
    ) -> bool {
        let root_buf = library_root.map(Path::to_path_buf);
        let Ok(server) = LiveServerHandle::start_local_projector(
            initial_state.clone(),
            root_buf.clone(),
        ) else {
            return false;
        };
        let url = server.local_projector_url();
        let Some((child, profile_dir)) = spawn_local_projector_browser(&url) else {
            server.stop();
            return false;
        };

        self.backend = Some(ActiveBeamerBackend::WebProjector {
            server,
            child: Some(child),
            profile_dir,
            last_live_state: initial_state.clone(),
            last_library_root: root_buf,
            launched_at: Instant::now(),
            saw_ws_connection: false,
            disconnected_since: None,
        });
        true
    }

    fn launch_native_child(&mut self) -> bool {
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        let mut cmd = Command::new(exe);
        cmd.arg(BEAMER_CLI_FLAG)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::inherit());
        let Ok(mut child) = cmd.spawn() else {
            return false;
        };
        let Some(stdin) = child.stdin.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return false;
        };
        self.backend = Some(ActiveBeamerBackend::NativeChild {
            child,
            stdin: Some(BufWriter::new(stdin)),
            last_sent: None,
        });
        true
    }

    pub(crate) fn close(&mut self) {
        let Some(backend) = self.backend.take() else {
            return;
        };
        match backend {
            ActiveBeamerBackend::WebProjector {
                server,
                mut child,
                profile_dir,
                ..
            } => {
                // Ask projector.html to close gracefully first before shutting down the loopback server.
                server.notify_projector_close();
                if let Some(mut proc_child) = child.take() {
                    let deadline = Instant::now() + Duration::from_millis(300);
                    loop {
                        match proc_child.try_wait() {
                            Ok(Some(_)) => break,
                            Ok(None) if Instant::now() < deadline => {
                                std::thread::sleep(Duration::from_millis(15));
                            }
                            _ => {
                                let _ = proc_child.kill();
                                let _ = proc_child.wait();
                                break;
                            }
                        }
                    }
                }
                server.stop();
                if let Some(dir) = profile_dir {
                    let _ = fs::remove_dir_all(dir);
                }
            }
            ActiveBeamerBackend::NativeChild {
                mut child,
                mut stdin,
                ..
            } => {
                let _ = write_native_message(stdin.as_mut(), &BeamerProcessMessage::Close);
                drop(stdin);
                let deadline = Instant::now() + Duration::from_millis(200);
                loop {
                    match child.try_wait() {
                        Ok(Some(_)) => break,
                        Ok(None) if Instant::now() < deadline => {
                            std::thread::sleep(Duration::from_millis(15));
                        }
                        _ => {
                            let _ = child.kill();
                            let _ = child.wait();
                            break;
                        }
                    }
                }
            }
        }
    }
}

impl Drop for BeamerProcessController {
    fn drop(&mut self) {
        self.close();
    }
}

fn write_native_message(
    stdin: Option<&mut BufWriter<ChildStdin>>,
    msg: &BeamerProcessMessage,
) -> std::io::Result<()> {
    let Some(writer) = stdin else {
        return Err(std::io::Error::new(
            std::io::ErrorKind::BrokenPipe,
            "beamer stdin closed",
        ));
    };
    let line =
        serde_json::to_string(msg).map_err(|err| std::io::Error::other(err.to_string()))?;
    writer.write_all(line.as_bytes())?;
    writer.write_all(b"\n")?;
    writer.flush()
}

/// Launches a clean chromeless `/projector` app window using an installed Chromium-family browser
/// (Edge, Chrome, Chromium, Brave) with an isolated temporary profile so we own the exact window
/// lifecycle and enable automatic video/audio playback without requiring an initial user gesture.
/// Falls back to Firefox `--new-window` when no Chromium-family browser is installed.
fn spawn_local_projector_browser(url: &str) -> Option<(Child, Option<PathBuf>)> {
    let profile_dir = std::env::temp_dir().join(format!(
        "projectorcraft-beamer-profile-{}",
        Uuid::new_v4().simple()
    ));

    for candidate in chromium_app_candidates() {
        let mut cmd = Command::new(&candidate);
        cmd.arg(format!("--app={url}"))
            .arg(format!("--user-data-dir={}", profile_dir.display()))
            .arg("--window-size=960,540")
            .arg("--autoplay-policy=no-user-gesture-required")
            .arg("--no-first-run")
            .arg("--no-default-browser-check")
            .arg("--disable-extensions")
            .arg("--disable-sync")
            .arg("--class=ProjectorCraft-Beamer")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Ok(child) = cmd.spawn() {
            return Some((child, Some(profile_dir)));
        }
    }

    // Linux Flatpak Chromium/Chrome/Brave fallback (uses Flatpak's own sandbox profile).
    #[cfg(target_os = "linux")]
    for app_id in [
        "com.google.Chrome",
        "com.brave.Browser",
        "org.chromium.Chromium",
        "com.microsoft.Edge",
    ] {
        if flatpak_app_installed(app_id) {
            let mut cmd = Command::new("flatpak");
            cmd.args(["run", app_id])
                .arg(format!("--app={url}"))
                .arg("--window-size=960,540")
                .arg("--autoplay-policy=no-user-gesture-required")
                .arg("--no-first-run")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            if let Ok(child) = cmd.spawn() {
                return Some((child, None));
            }
        }
    }

    // Firefox fallback (`--new-window`).
    for ff in firefox_candidates() {
        let mut cmd = Command::new(&ff);
        cmd.args(["--new-window", url])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Ok(child) = cmd.spawn() {
            return Some((child, None));
        }
    }

    None
}

#[cfg(target_os = "linux")]
fn flatpak_app_installed(app_id: &str) -> bool {
    Command::new("flatpak")
        .args(["info", app_id])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

fn chromium_app_candidates() -> Vec<String> {
    #[cfg(target_os = "windows")]
    {
        let mut list = Vec::new();
        for env_key in ["PROGRAMFILES", "PROGRAMFILES(X86)", "LOCALAPPDATA"] {
            if let Ok(base) = std::env::var(env_key) {
                for rel in [
                    r"Microsoft\Edge\Application\msedge.exe",
                    r"Google\Chrome\Application\chrome.exe",
                    r"BraveSoftware\Brave-Browser\Application\brave.exe",
                ] {
                    let p = PathBuf::from(&base).join(rel);
                    if p.is_file() {
                        list.push(p.to_string_lossy().into_owned());
                    }
                }
            }
        }
        list.extend(["msedge.exe", "chrome.exe", "brave.exe"].map(str::to_owned));
        list
    }
    #[cfg(target_os = "macos")]
    {
        let mut list = Vec::new();
        for path in [
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
            "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
            "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
            "/Applications/Chromium.app/Contents/MacOS/Chromium",
        ] {
            if Path::new(path).is_file() {
                list.push(path.to_owned());
            }
        }
        list
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        [
            "google-chrome",
            "google-chrome-stable",
            "chromium",
            "chromium-browser",
            "brave-browser",
            "brave-browser-stable",
            "microsoft-edge",
            "microsoft-edge-stable",
            "vivaldi",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect()
    }
}

fn firefox_candidates() -> Vec<String> {
    #[cfg(target_os = "windows")]
    {
        let mut list = Vec::new();
        for env_key in ["PROGRAMFILES", "PROGRAMFILES(X86)"] {
            if let Ok(base) = std::env::var(env_key) {
                let p = PathBuf::from(&base).join(r"Mozilla Firefox\firefox.exe");
                if p.is_file() {
                    list.push(p.to_string_lossy().into_owned());
                }
            }
        }
        list.push("firefox.exe".to_owned());
        list
    }
    #[cfg(target_os = "macos")]
    {
        let path = "/Applications/Firefox.app/Contents/MacOS/firefox";
        if Path::new(path).is_file() {
            vec![path.to_owned()]
        } else {
            Vec::new()
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        vec!["firefox".to_owned()]
    }
}

struct StandaloneBeamerApp {
    shared: Arc<Mutex<BeamerViewportState>>,
    shutdown: Arc<AtomicBool>,
    ctx_slot: Arc<Mutex<Option<egui::Context>>>,
}

impl App for StandaloneBeamerApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut Frame) {
        if let Ok(mut slot) = self.ctx_slot.lock() {
            if slot.is_none() {
                *slot = Some(ui.ctx().clone());
            }
        }
        if self.shutdown.load(Ordering::Relaxed) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        render_beamer_viewport_contents(ui, &self.shared);
    }
}

/// Runs the standalone native fallback Beamer process (`--beamer`), reading live updates over stdin.
pub(crate) fn run_standalone_beamer(icon: egui::IconData) -> eframe::Result {
    let shared = Arc::new(Mutex::new(BeamerViewportState {
        open: true,
        ..BeamerViewportState::default()
    }));
    let shutdown = Arc::new(AtomicBool::new(false));
    let ctx_slot: Arc<Mutex<Option<egui::Context>>> = Arc::new(Mutex::new(None));

    let reader_shared = Arc::clone(&shared);
    let reader_shutdown = Arc::clone(&shutdown);
    let reader_ctx = Arc::clone(&ctx_slot);
    std::thread::Builder::new()
        .name("beamer-ipc-reader".to_owned())
        .spawn(move || {
            let stdin = std::io::stdin();
            let reader = BufReader::new(stdin.lock());
            for line in reader.lines() {
                let Ok(line) = line else {
                    break;
                };
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                match serde_json::from_str::<BeamerProcessMessage>(trimmed) {
                    Ok(BeamerProcessMessage::Update {
                        payload,
                        style,
                        hint_text,
                        library_root,
                    }) => {
                        if let Ok(mut state) = reader_shared.lock() {
                            state.open = true;
                            state.payload = payload;
                            state.style = style;
                            state.hint_text = hint_text;
                            state.library_root = library_root;
                        }
                        if let Ok(slot) = reader_ctx.lock() {
                            if let Some(ctx) = slot.as_ref() {
                                ctx.request_repaint();
                            }
                        }
                    }
                    Ok(BeamerProcessMessage::Close) => {
                        break;
                    }
                    Err(_) => {}
                }
            }
            reader_shutdown.store(true, Ordering::Relaxed);
            if let Ok(slot) = reader_ctx.lock() {
                if let Some(ctx) = slot.as_ref() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    ctx.request_repaint();
                }
            }
        })
        .ok();

    let options = NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([800.0, 450.0])
            .with_title("ProjectorCraft — Beamer")
            .with_app_id("ProjectorCraft-Beamer")
            .with_decorations(true)
            .with_resizable(true)
            .with_icon(icon),
        ..Default::default()
    };

    eframe::run_native(
        "ProjectorCraft — Beamer",
        options,
        Box::new(move |cc| {
            egui_extras::install_image_loaders(&cc.egui_ctx);
            Ok(Box::new(StandaloneBeamerApp {
                shared,
                shutdown,
                ctx_slot,
            }))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use lyrics_core::live::LiveState;

    #[test]
    fn beamer_process_message_roundtrips_json_lines() {
        let mut live = LiveState::default();
        live.title = "Sample Song".to_owned();
        live.lines = vec!["Line 1".to_owned(), "Line 2".to_owned()];
        let msg = BeamerProcessMessage::Update {
            payload: live.to_beamer_payload(),
            style: PresentationStyle::dark_default(),
            hint_text: "Double-click for fullscreen".to_owned(),
            library_root: Some(PathBuf::from("/tmp/library")),
        };

        let line = serde_json::to_string(&msg).expect("message should serialize to single line");
        assert!(!line.contains('\n'));

        let decoded: BeamerProcessMessage =
            serde_json::from_str(&line).expect("message should deserialize");
        assert_eq!(decoded, msg);

        let close_line =
            serde_json::to_string(&BeamerProcessMessage::Close).expect("close should serialize");
        let close_decoded: BeamerProcessMessage =
            serde_json::from_str(&close_line).expect("close should deserialize");
        assert_eq!(close_decoded, BeamerProcessMessage::Close);
    }
}
