use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::time::Duration;

use eframe::{Frame, egui};
use lyrics_core::plugin::{BUILTIN_IMPORT_OPENSONG_ID, PluginId};

/// Requests for OS-native file/folder dialogs that run asynchronously without blocking
/// the main `winit`/`eframe` event loop (preventing Wayland/Win32/macOS "Not Responding"
/// alerts while preserving native parent-window modality).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum NativeDialogRequest {
    OpenLibraryFolder {
        title: String,
    },
    PickNewLibraryParent {
        title: String,
    },
    ImportFiles {
        title: String,
        filter_name: String,
        extensions: Vec<String>,
        plugin_id: PluginId,
        library_path: PathBuf,
    },
    OpenSong {
        title: String,
        filter_name: String,
    },
    SaveSongAs {
        title: String,
        filter_name: String,
        default_file_name: String,
    },
    ExportFile {
        title: String,
        filter_name: String,
        extensions: Vec<String>,
        default_file_name: String,
        plugin_id: PluginId,
    },
    PickBackgroundImage {
        title: String,
        filter_name: String,
        template_id: String,
    },
    PickModuleMediaFile {
        title: String,
        filter_name: String,
        extensions: Vec<String>,
        module_id: String,
    },
}

/// Completed result from an OS-native dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum NativeDialogOutcome {
    OpenLibraryFolder(Option<PathBuf>),
    PickNewLibraryParent(Option<PathBuf>),
    ImportFiles {
        plugin_id: PluginId,
        library_path: PathBuf,
        paths: Option<Vec<PathBuf>>,
    },
    OpenSong(Option<PathBuf>),
    SaveSongAs(Option<PathBuf>),
    ExportFile {
        plugin_id: PluginId,
        path: Option<PathBuf>,
    },
    PickBackgroundImage {
        template_id: String,
        path: Option<PathBuf>,
    },
    PickModuleMediaFile {
        module_id: String,
        path: Option<PathBuf>,
    },
}

type DialogFuture = Pin<Box<dyn Future<Output = NativeDialogOutcome>>>;

/// Coordinates at most one active OS-native modal file dialog at a time.
///
/// Dialog futures are created with [`rfd::AsyncFileDialog::set_parent`] on the main thread
/// (required for native modal sheets on macOS, `HWND` parent locking on Windows, and
/// `xdg-desktop-portal` `zxdg_exporter_v2` / XID attachment on Linux) and polled lazily
/// from `eframe::App::ui` via an [`egui::Context`] waker so the window event loop stays
/// responsive to Wayland `xdg_wm_base::ping`, Win32 messages, and macOS run-loop ticks.
#[derive(Default)]
pub(crate) struct NativeDialogController {
    queued: Option<NativeDialogRequest>,
    active: Option<DialogFuture>,
}

impl NativeDialogController {
    /// Returns `true` while a native dialog is queued or currently open.
    pub(crate) fn is_open(&self) -> bool {
        self.queued.is_some() || self.active.is_some()
    }

    /// Returns `true` when a newly requested dialog is waiting to be launched on this frame.
    pub(crate) fn has_queued(&self) -> bool {
        self.queued.is_some()
    }

    /// Queues a native dialog if none is currently open.
    /// Returns `false` if another native dialog is already active or queued.
    pub(crate) fn request(&mut self, request: NativeDialogRequest) -> bool {
        if self.is_open() {
            return false;
        }
        self.queued = Some(request);
        true
    }

    /// Launches a queued native dialog attached to `frame` and polls the active dialog future.
    pub(crate) fn step(
        &mut self,
        ctx: &egui::Context,
        frame: &Frame,
    ) -> Option<NativeDialogOutcome> {
        if self.active.is_none() {
            if let Some(request) = self.queued.take() {
                self.active = Some(spawn_dialog_future(request, frame));
            }
        }
        self.poll_active(ctx)
    }

    fn poll_active(&mut self, ctx: &egui::Context) -> Option<NativeDialogOutcome> {
        let future = self.active.as_mut()?;
        let waker = Waker::from(Arc::new(RepaintWaker(ctx.clone())));
        let mut task_ctx = Context::from_waker(&waker);
        match future.as_mut().poll(&mut task_ctx) {
            Poll::Ready(outcome) => {
                self.active = None;
                ctx.request_repaint();
                Some(outcome)
            }
            Poll::Pending => {
                // Lightweight fallback repaint in case a platform backend delays waker delivery.
                ctx.request_repaint_after(Duration::from_millis(250));
                None
            }
        }
    }
}

struct RepaintWaker(egui::Context);

impl Wake for RepaintWaker {
    fn wake(self: Arc<Self>) {
        self.0.request_repaint();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.0.request_repaint();
    }
}

fn spawn_dialog_future(request: NativeDialogRequest, frame: &Frame) -> DialogFuture {
    match request {
        NativeDialogRequest::OpenLibraryFolder { title } => {
            let fut = rfd::AsyncFileDialog::new()
                .set_parent(frame)
                .set_title(title)
                .pick_folder();
            Box::pin(async move {
                NativeDialogOutcome::OpenLibraryFolder(
                    fut.await.map(|handle| handle.path().to_path_buf()),
                )
            })
        }
        NativeDialogRequest::PickNewLibraryParent { title } => {
            let fut = rfd::AsyncFileDialog::new()
                .set_parent(frame)
                .set_title(title)
                .pick_folder();
            Box::pin(async move {
                NativeDialogOutcome::PickNewLibraryParent(
                    fut.await.map(|handle| handle.path().to_path_buf()),
                )
            })
        }
        NativeDialogRequest::ImportFiles {
            title,
            filter_name,
            extensions,
            plugin_id,
            library_path,
        } => {
            let mut dialog = rfd::AsyncFileDialog::new()
                .set_parent(frame)
                .set_title(title);
            if plugin_id.as_str() == BUILTIN_IMPORT_OPENSONG_ID {
                // OpenSong single-song files conventionally have no file extension, so expose
                // All Files first while still offering the dedicated .osb/.xml/.ons filter.
                dialog = dialog.add_filter("All files", &["*"]);
                if !extensions.is_empty() {
                    let ext_refs: Vec<&str> = extensions.iter().map(String::as_str).collect();
                    dialog = dialog.add_filter(&filter_name, &ext_refs);
                }
            } else if !extensions.is_empty() {
                let ext_refs: Vec<&str> = extensions.iter().map(String::as_str).collect();
                dialog = dialog
                    .add_filter(&filter_name, &ext_refs)
                    .add_filter("All files", &["*"]);
            }
            let fut = dialog.pick_files();
            Box::pin(async move {
                let paths = fut.await.map(|handles| {
                    handles
                        .into_iter()
                        .map(|handle| handle.path().to_path_buf())
                        .collect()
                });
                NativeDialogOutcome::ImportFiles {
                    plugin_id,
                    library_path,
                    paths,
                }
            })
        }
        NativeDialogRequest::OpenSong { title, filter_name } => {
            let fut = rfd::AsyncFileDialog::new()
                .set_parent(frame)
                .set_title(title)
                .add_filter(filter_name, &["json"])
                .pick_file();
            Box::pin(async move {
                NativeDialogOutcome::OpenSong(fut.await.map(|handle| handle.path().to_path_buf()))
            })
        }
        NativeDialogRequest::SaveSongAs {
            title,
            filter_name,
            default_file_name,
        } => {
            let fut = rfd::AsyncFileDialog::new()
                .set_parent(frame)
                .set_title(title)
                .add_filter(filter_name, &["json"])
                .set_file_name(default_file_name)
                .save_file();
            Box::pin(async move {
                NativeDialogOutcome::SaveSongAs(fut.await.map(|handle| handle.path().to_path_buf()))
            })
        }
        NativeDialogRequest::ExportFile {
            title,
            filter_name,
            extensions,
            default_file_name,
            plugin_id,
        } => {
            let mut dialog = rfd::AsyncFileDialog::new()
                .set_parent(frame)
                .set_title(title)
                .set_file_name(default_file_name);
            if !extensions.is_empty() {
                let ext_refs: Vec<&str> = extensions.iter().map(String::as_str).collect();
                dialog = dialog.add_filter(&filter_name, &ext_refs);
            }
            let fut = dialog.save_file();
            Box::pin(async move {
                NativeDialogOutcome::ExportFile {
                    plugin_id,
                    path: fut.await.map(|handle| handle.path().to_path_buf()),
                }
            })
        }
        NativeDialogRequest::PickBackgroundImage {
            title,
            filter_name,
            template_id,
        } => {
            let fut = rfd::AsyncFileDialog::new()
                .set_parent(frame)
                .set_title(title)
                .add_filter(
                    filter_name,
                    lyrics_core::media::SUPPORTED_IMAGE_EXTENSIONS,
                )
                .pick_file();
            Box::pin(async move {
                NativeDialogOutcome::PickBackgroundImage {
                    template_id,
                    path: fut.await.map(|handle| handle.path().to_path_buf()),
                }
            })
        }
        NativeDialogRequest::PickModuleMediaFile {
            title,
            filter_name,
            extensions,
            module_id,
        } => {
            let mut dialog = rfd::AsyncFileDialog::new()
                .set_parent(frame)
                .set_title(title);
            if !extensions.is_empty() {
                let ext_refs: Vec<&str> = extensions.iter().map(String::as_str).collect();
                dialog = dialog.add_filter(&filter_name, &ext_refs);
            }
            let fut = dialog.pick_file();
            Box::pin(async move {
                NativeDialogOutcome::PickModuleMediaFile {
                    module_id,
                    path: fut.await.map(|handle| handle.path().to_path_buf()),
                }
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct ManualFuture {
        state: Arc<Mutex<(Option<NativeDialogOutcome>, Option<Waker>)>>,
    }

    impl Future for ManualFuture {
        type Output = NativeDialogOutcome;

        fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
            let mut guard = self.state.lock().expect("lock manual future");
            if let Some(outcome) = guard.0.take() {
                Poll::Ready(outcome)
            } else {
                guard.1 = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }

    #[test]
    fn controller_prevents_duplicate_dialogs_and_resolves_asynchronously() {
        let ctx = egui::Context::default();
        let mut controller = NativeDialogController::default();
        assert!(!controller.is_open());

        assert!(controller.request(NativeDialogRequest::OpenLibraryFolder {
            title: "Open Library".to_owned(),
        }));
        assert!(controller.is_open());
        // Second request while one is queued/open must be ignored to keep modality intact.
        assert!(!controller.request(NativeDialogRequest::OpenSong {
            title: "Open Song".to_owned(),
            filter_name: "Song".to_owned(),
        }));

        // Swap queued request for a manual async future to verify non-blocking poll lifecycle.
        controller.queued = None;
        let shared = Arc::new(Mutex::new((None, None)));
        controller.active = Some(Box::pin(ManualFuture {
            state: Arc::clone(&shared),
        }));

        assert!(controller.poll_active(&ctx).is_none());
        assert!(controller.is_open());

        // Complete the dialog from outside and wake the egui repaint waker.
        {
            let mut guard = shared.lock().expect("lock shared state");
            guard.0 = Some(NativeDialogOutcome::OpenLibraryFolder(Some(PathBuf::from(
                "/tmp/my-library",
            ))));
            if let Some(waker) = guard.1.take() {
                waker.wake();
            }
        }

        let outcome = controller.poll_active(&ctx);
        assert_eq!(
            outcome,
            Some(NativeDialogOutcome::OpenLibraryFolder(Some(PathBuf::from(
                "/tmp/my-library"
            ))))
        );
        assert!(!controller.is_open());
    }
}
