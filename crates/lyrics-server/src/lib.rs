pub mod auth;
pub mod config;
pub mod error;
pub mod network;
pub mod routes;
pub mod state;

use std::collections::HashMap;
use std::io::ErrorKind;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use lyrics_core::chat::{
    ChatClientSnapshot, ChatError, ChatMessage, ChatRecipient, ChatRole, ChatState, REGIE_USER_ID,
};
use lyrics_core::live::{LiveState, QueueProposal};
use lyrics_core::users::{MasterSigningKey, UserStore};
use tokio::net::{TcpListener, lookup_host};
use tokio::sync::{broadcast, oneshot, watch};

pub use config::{ClientUrls, ServerConfig, format_base_url, format_host_for_url};
pub use error::ServerError;
pub use network::{LocalNetworkAddress, LocalNetworkInfo};
pub use state::{LibrarySongListItem, LibrarySongSnapshot};

use state::{ChatBroadcastEvent, ServerAuthPolicy, ServerSharedState, now_unix_ms};

pub struct LiveServerHandle {
    config: ServerConfig,
    bound_addr: SocketAddr,
    live_state_tx: watch::Sender<LiveState>,
    library_tx: watch::Sender<Vec<LibrarySongSnapshot>>,
    queue_proposals: Arc<Mutex<Vec<QueueProposal>>>,
    user_store: Arc<Mutex<UserStore>>,
    auth_policy: Arc<Mutex<ServerAuthPolicy>>,
    chat_state: Arc<Mutex<ChatState>>,
    chat_events_tx: broadcast::Sender<ChatBroadcastEvent>,
    shutdown_tx: Option<oneshot::Sender<()>>,
    worker_thread: Option<JoinHandle<()>>,
}

impl LiveServerHandle {
    pub fn start(
        config: ServerConfig,
        initial_state: LiveState,
        initial_library: Vec<LibrarySongSnapshot>,
        initial_chat: ChatState,
        initial_users: UserStore,
        signing_key: MasterSigningKey,
    ) -> Result<Self, ServerError> {
        config.validate()?;

        let (live_state_tx, live_state_rx) = watch::channel(initial_state);
        let (library_tx, library_rx) = watch::channel(initial_library);
        let queue_proposals = Arc::new(Mutex::new(Vec::new()));
        let user_store = Arc::new(Mutex::new(initial_users));
        let auth_policy = Arc::new(Mutex::new(ServerAuthPolicy {
            require_audience_pin: config.require_audience_pin,
            require_projector_pin: config.require_projector_pin,
            audience_max_slots: config.audience_max_slots,
            show_cookie_notice: config.show_cookie_notice,
            cookie_notice_text: config.cookie_notice_text.clone(),
        }));
        let active_sessions = Arc::new(Mutex::new(HashMap::new()));
        let chat_state = Arc::new(Mutex::new(initial_chat));
        let (chat_events_tx, _) = broadcast::channel::<ChatBroadcastEvent>(256);
        let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
        let (startup_tx, startup_rx) = oneshot::channel::<Result<SocketAddr, ServerError>>();

        let shared = ServerSharedState {
            live_state_rx,
            library_rx,
            queue_proposals: Arc::clone(&queue_proposals),
            user_store: Arc::clone(&user_store),
            signing_key: Arc::new(signing_key),
            auth_policy: Arc::clone(&auth_policy),
            active_sessions,
            chat_state: Arc::clone(&chat_state),
            chat_events_tx: chat_events_tx.clone(),
        };
        let bind_host = config.normalized_bind_host();
        let port = config.port;

        let worker_thread = std::thread::Builder::new()
            .name("lyrics-live-server".to_owned())
            .spawn(move || {
                let runtime = match tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build()
                {
                    Ok(rt) => rt,
                    Err(error) => {
                        let _ = startup_tx.send(Err(ServerError::RuntimeInit(error.to_string())));
                        return;
                    }
                };

                runtime.block_on(async move {
                    let listener = match bind_listener(&bind_host, port).await {
                        Ok(listener) => listener,
                        Err(error) => {
                            let _ = startup_tx.send(Err(error));
                            return;
                        }
                    };

                    let bound_addr = match listener.local_addr() {
                        Ok(addr) => addr,
                        Err(error) => {
                            let _ = startup_tx.send(Err(ServerError::BindFailed {
                                addr: format!("{bind_host}:{port}"),
                                detail: error.to_string(),
                            }));
                            return;
                        }
                    };

                    let router = routes::build_router(shared);
                    let _ = startup_tx.send(Ok(bound_addr));

                    let _ = axum::serve(listener, router)
                        .with_graceful_shutdown(async move {
                            let _ = shutdown_rx.await;
                        })
                        .await;
                });
            })
            .map_err(|error| ServerError::RuntimeInit(error.to_string()))?;

        match startup_rx.blocking_recv() {
            Ok(Ok(bound_addr)) => Ok(Self {
                config,
                bound_addr,
                live_state_tx,
                library_tx,
                queue_proposals,
                user_store,
                auth_policy,
                chat_state,
                chat_events_tx,
                shutdown_tx: Some(shutdown_tx),
                worker_thread: Some(worker_thread),
            }),
            Ok(Err(error)) => {
                let _ = worker_thread.join();
                Err(error)
            }
            Err(_) => {
                let _ = worker_thread.join();
                Err(ServerError::RuntimeInit(
                    "server thread exited before binding".to_owned(),
                ))
            }
        }
    }

    pub fn config(&self) -> &ServerConfig {
        &self.config
    }

    pub fn bound_addr(&self) -> SocketAddr {
        self.bound_addr
    }

    pub fn client_urls(&self) -> ClientUrls {
        self.config.client_urls()
    }

    pub fn update_live_state(&self, state: LiveState) {
        let _ = self.live_state_tx.send(state);
    }

    pub fn update_library(&self, songs: Vec<LibrarySongSnapshot>) {
        let _ = self.library_tx.send(songs);
    }

    pub fn update_users(&self, store: UserStore) {
        if let Ok(mut guard) = self.user_store.lock() {
            *guard = store;
        }
    }

    pub fn update_auth_policy(
        &self,
        require_audience_pin: bool,
        require_projector_pin: bool,
        audience_max_slots: Option<usize>,
        show_cookie_notice: bool,
        cookie_notice_text: Option<String>,
    ) {
        if let Ok(mut policy) = self.auth_policy.lock() {
            policy.require_audience_pin = require_audience_pin;
            policy.require_projector_pin = require_projector_pin;
            policy.audience_max_slots = audience_max_slots;
            policy.show_cookie_notice = show_cookie_notice;
            policy.cookie_notice_text = cookie_notice_text;
        }
    }

    pub fn queue_proposals(&self) -> Vec<QueueProposal> {
        self.queue_proposals
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }

    pub fn remove_queue_proposal(&self, id: &str) {
        if let Ok(mut queue) = self.queue_proposals.lock() {
            queue.retain(|item| item.id != id);
        }
    }

    pub fn clear_queue(&self) {
        if let Ok(mut queue) = self.queue_proposals.lock() {
            queue.clear();
        }
    }

    pub fn chat_snapshot_for_regie(&self) -> ChatClientSnapshot {
        self.chat_state
            .lock()
            .map(|chat| chat.snapshot_for_client(ChatRole::Regie, REGIE_USER_ID))
            .unwrap_or_else(|_| {
                ChatState::default().snapshot_for_client(ChatRole::Regie, REGIE_USER_ID)
            })
    }

    pub fn send_regie_chat_message(
        &self,
        recipient: ChatRecipient,
        text: &str,
    ) -> Result<ChatMessage, ChatError> {
        let message = {
            let Ok(mut chat) = self.chat_state.lock() else {
                return Err(ChatError::ChatPaused);
            };
            let regie_name = chat.regie_display_name.clone();
            chat.send_message(
                REGIE_USER_ID,
                &regie_name,
                ChatRole::Regie,
                recipient,
                text,
                now_unix_ms(),
                None,
            )?
        };
        let _ = self
            .chat_events_tx
            .send(ChatBroadcastEvent::Message(message.clone()));
        Ok(message)
    }

    pub fn set_chat_plugin_enabled(&self, enabled: bool) {
        if let Ok(mut chat) = self.chat_state.lock() {
            chat.set_plugin_enabled(enabled);
        }
        let _ = self.chat_events_tx.send(ChatBroadcastEvent::StateChanged);
    }

    pub fn set_chat_enabled(&self, enabled: bool) {
        if let Ok(mut chat) = self.chat_state.lock() {
            chat.set_enabled(enabled);
        }
        let _ = self.chat_events_tx.send(ChatBroadcastEvent::StateChanged);
    }

    pub fn set_chat_regie_name(&self, name: &str) {
        if let Ok(mut chat) = self.chat_state.lock() {
            chat.set_regie_display_name(name);
        }
        let _ = self.chat_events_tx.send(ChatBroadcastEvent::StateChanged);
    }

    pub fn set_chat_user_muted(&self, user_id: &str, muted: bool) {
        if let Ok(mut chat) = self.chat_state.lock() {
            chat.set_user_muted(user_id, muted);
        }
        let _ = self.chat_events_tx.send(ChatBroadcastEvent::StateChanged);
    }

    pub fn stop(mut self) {
        self.shutdown_internal();
    }

    fn shutdown_internal(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        if let Some(handle) = self.worker_thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for LiveServerHandle {
    fn drop(&mut self) {
        self.shutdown_internal();
    }
}

async fn bind_listener(host: &str, port: u16) -> Result<TcpListener, ServerError> {
    let resolved: Vec<SocketAddr> = lookup_host((host, port))
        .await
        .map_err(|error| ServerError::ResolveFailed {
            host: host.to_owned(),
            detail: error.to_string(),
        })?
        .collect();

    if resolved.is_empty() {
        return Err(ServerError::ResolveFailed {
            host: host.to_owned(),
            detail: "no addresses returned".to_owned(),
        });
    }

    let mut last_error: Option<(SocketAddr, std::io::Error)> = None;
    for addr in resolved {
        match TcpListener::bind(addr).await {
            Ok(listener) => return Ok(listener),
            Err(error) => last_error = Some((addr, error)),
        }
    }

    let (addr, error) = last_error.expect("resolved list was non-empty");
    let addr_text = addr.to_string();
    match error.kind() {
        ErrorKind::AddrInUse => Err(ServerError::AddressInUse { addr: addr_text }),
        ErrorKind::PermissionDenied => Err(ServerError::PermissionDenied { addr: addr_text }),
        _ => Err(ServerError::BindFailed {
            addr: addr_text,
            detail: error.to_string(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lyrics_core::live::DisplayRole;
    use lyrics_core::users::UserRole;

    #[test]
    fn role_serializer_enforces_prompter_isolation() {
        let state = LiveState {
            title: "Test Song".to_owned(),
            lines: vec!["Line A".to_owned()],
            full_chordpro: Some("[C]Line A".to_owned()),
            prompter_message: Some("Private cue".to_owned()),
            ..LiveState::default()
        };

        let audience = routes::serialize_for_role(&state, DisplayRole::Audience)
            .expect("audience serialization should succeed");
        assert!(!audience.contains("Private cue"));
        assert!(!audience.contains("[C]Line A"));

        let projector = routes::serialize_for_role(&state, DisplayRole::Projector)
            .expect("projector serialization should succeed");
        assert!(!projector.contains("Private cue"));
        assert!(!projector.contains("[C]Line A"));

        let musician = routes::serialize_for_role(&state, DisplayRole::Musician)
            .expect("musician serialization should succeed");
        assert!(!musician.contains("Private cue"));
        assert!(musician.contains("[C]Line A"));

        let prompter = routes::serialize_for_role(&state, DisplayRole::Prompter)
            .expect("prompter serialization should succeed");
        assert!(prompter.contains("Private cue"));
        assert!(!prompter.contains("[C]Line A"));

        let stream = routes::serialize_for_role(&state, DisplayRole::Stream)
            .expect("stream serialization should succeed");
        assert!(!stream.contains("Private cue"));
        assert!(!stream.contains("[C]Line A"));
    }

    #[test]
    fn signed_session_cookie_enforces_role_access() {
        let key = MasterSigningKey::ephemeral();
        let mut store = UserStore::default();
        let max_id = store
            .add_user("max", "Max Gitarre", "1234", UserRole::Musician, None)
            .unwrap()
            .id
            .clone();

        let token = key.sign_session_token("sess-1", &max_id, UserRole::Musician);
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(
            axum::http::header::COOKIE,
            axum::http::HeaderValue::from_str(&format!("pc_session={token}")).unwrap(),
        );

        let musician_session =
            auth::verify_session_for_display(&headers, &key, &store, DisplayRole::Musician);
        assert!(musician_session.is_some());
        assert_eq!(musician_session.unwrap().display_name, "Max Gitarre");

        // Musician session must NOT grant access to /prompter, /audience, or /projector.
        assert!(
            auth::verify_session_for_display(&headers, &key, &store, DisplayRole::Prompter)
                .is_none()
        );
        assert!(
            auth::verify_session_for_display(&headers, &key, &store, DisplayRole::Audience)
                .is_none()
        );
        assert!(
            auth::verify_session_for_display(&headers, &key, &store, DisplayRole::Projector)
                .is_none()
        );

        // Projector session grants access ONLY to /projector.
        let beamer_id = store
            .add_user("beamer1", "Saal Beamer", "9876", UserRole::Projector, None)
            .unwrap()
            .id
            .clone();
        let beamer_token = key.sign_session_token("sess-2", &beamer_id, UserRole::Projector);
        let mut beamer_headers = axum::http::HeaderMap::new();
        beamer_headers.insert(
            axum::http::header::COOKIE,
            axum::http::HeaderValue::from_str(&format!("pc_session={beamer_token}")).unwrap(),
        );
        assert!(
            auth::verify_session_for_display(&beamer_headers, &key, &store, DisplayRole::Projector)
                .is_some()
        );
        assert!(
            auth::verify_session_for_display(&beamer_headers, &key, &store, DisplayRole::Musician)
                .is_none()
        );
    }

    #[test]
    fn login_page_renders_cookie_notice_only_when_enabled() {
        let without_notice =
            auth::render_login_page(DisplayRole::Musician, "/musician", None, false, None);
        assert!(!without_notice.0.contains("<div class=\"cookie-notice\">"));
        assert!(!without_notice.0.contains("HttpOnly"));

        let with_notice =
            auth::render_login_page(DisplayRole::Musician, "/musician", None, true, None);
        assert!(with_notice.0.contains("<div class=\"cookie-notice\">"));
        assert!(with_notice.0.contains("HttpOnly"));

        let custom = auth::render_login_page(
            DisplayRole::Musician,
            "/musician",
            None,
            true,
            Some("Eigener Datenschutz-Hinweis <Test>"),
        );
        assert!(custom.0.contains("Eigener Datenschutz-Hinweis &lt;Test&gt;"));
    }
}
