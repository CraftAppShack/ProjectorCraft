use std::io::{BufRead, BufReader, BufWriter, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::{App, Frame, NativeOptions, egui};
use lyrics_core::live::AudiencePayload;
use serde::{Deserialize, Serialize};

use crate::app::BeamerViewportState;
use crate::settings::PresentationStyle;
use crate::ui::render_beamer_viewport_contents;

pub(crate) const BEAMER_CLI_FLAG: &str = "--beamer";

/// Newline-delimited JSON messages sent from the Regie parent process to the standalone Beamer process.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub(crate) enum BeamerProcessMessage {
    Update {
        payload: AudiencePayload,
        style: PresentationStyle,
        hint_text: String,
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

/// Manages a decoupled child OS process (`lyrics-app --beamer`) for the local Beamer display,
/// isolating projection rendering and animations from the Regie main thread and event loop.
#[derive(Default)]
pub(crate) struct BeamerProcessController {
    child: Option<Child>,
    stdin: Option<BufWriter<ChildStdin>>,
    last_sent: Option<(AudiencePayload, PresentationStyle, String)>,
    spawn_failed: bool,
}

impl BeamerProcessController {
    pub(crate) fn is_running(&self) -> bool {
        self.child.is_some()
    }

    pub(crate) fn sync(
        &mut self,
        open: bool,
        payload: &AudiencePayload,
        style: &PresentationStyle,
        hint_text: &str,
    ) -> BeamerSyncResult {
        if !open {
            self.close();
            self.spawn_failed = false;
            return BeamerSyncResult::Closed;
        }

        if let Some(child) = self.child.as_mut() {
            match child.try_wait() {
                Ok(Some(_status)) => {
                    self.cleanup_dead_child();
                    return BeamerSyncResult::ClosedByUser;
                }
                Ok(None) => {}
                Err(_) => {
                    self.cleanup_dead_child();
                    return BeamerSyncResult::ClosedByUser;
                }
            }
        }

        if self.child.is_none() {
            if self.spawn_failed {
                return BeamerSyncResult::FallbackViewport;
            }
            if !self.spawn_child() {
                self.spawn_failed = true;
                return BeamerSyncResult::FallbackViewport;
            }
        }

        let needs_send = match &self.last_sent {
            Some((prev_payload, prev_style, prev_hint)) => {
                prev_payload != payload || prev_style != style || prev_hint != hint_text
            }
            None => true,
        };

        if needs_send {
            let msg = BeamerProcessMessage::Update {
                payload: payload.clone(),
                style: style.clone(),
                hint_text: hint_text.to_owned(),
            };
            if self.write_message(&msg).is_err() {
                self.cleanup_dead_child();
                return BeamerSyncResult::ClosedByUser;
            }
            self.last_sent = Some((payload.clone(), style.clone(), hint_text.to_owned()));
        }

        BeamerSyncResult::RunningDetached
    }

    fn spawn_child(&mut self) -> bool {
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
        self.child = Some(child);
        self.stdin = Some(BufWriter::new(stdin));
        self.last_sent = None;
        true
    }

    fn write_message(&mut self, msg: &BeamerProcessMessage) -> std::io::Result<()> {
        let Some(writer) = self.stdin.as_mut() else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::BrokenPipe,
                "beamer stdin closed",
            ));
        };
        let line = serde_json::to_string(msg)
            .map_err(|err| std::io::Error::other(err.to_string()))?;
        writer.write_all(line.as_bytes())?;
        writer.write_all(b"\n")?;
        writer.flush()
    }

    fn cleanup_dead_child(&mut self) {
        self.stdin = None;
        if let Some(mut child) = self.child.take() {
            let _ = child.try_wait();
        }
        self.last_sent = None;
    }

    pub(crate) fn close(&mut self) {
        if self.child.is_none() {
            self.stdin = None;
            self.last_sent = None;
            return;
        }
        let _ = self.write_message(&BeamerProcessMessage::Close);
        // Dropping stdin sends EOF so the child exits promptly.
        self.stdin = None;
        self.last_sent = None;

        if let Some(mut child) = self.child.take() {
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

impl Drop for BeamerProcessController {
    fn drop(&mut self) {
        self.close();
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

/// Runs the standalone Beamer display process (`--beamer`), reading live state updates over stdin.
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
                    }) => {
                        if let Ok(mut state) = reader_shared.lock() {
                            state.open = true;
                            state.payload = payload;
                            state.style = style;
                            state.hint_text = hint_text;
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
        Box::new(move |_cc| {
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
