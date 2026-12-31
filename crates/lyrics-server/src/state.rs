use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use lyrics_core::chat::{ChatMessage, ChatState};
use lyrics_core::live::{DisplayRole, LiveState, QueueProposal};
use lyrics_core::users::{MasterSigningKey, UserRole, UserStore};
use serde::{Deserialize, Serialize};
use tokio::sync::{broadcast, watch};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct LibrarySongSnapshot {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub artist: String,
    pub key: String,
    pub language: String,
    pub chordpro: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct LibrarySongListItem {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub artist: String,
    pub key: String,
    pub language: String,
}

impl From<&LibrarySongSnapshot> for LibrarySongListItem {
    fn from(song: &LibrarySongSnapshot) -> Self {
        Self {
            id: song.id.clone(),
            title: song.title.clone(),
            subtitle: song.subtitle.clone(),
            artist: song.artist.clone(),
            key: song.key.clone(),
            language: song.language.clone(),
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) enum ChatBroadcastEvent {
    StateChanged,
    Message(ChatMessage),
}

#[derive(Clone, Debug)]
pub(crate) struct ServerAuthPolicy {
    pub(crate) require_audience_pin: bool,
    pub(crate) require_projector_pin: bool,
    pub(crate) audience_max_slots: Option<usize>,
    pub(crate) show_cookie_notice: bool,
    pub(crate) cookie_notice_text: Option<String>,
}

/// Verified session identity extracted from the technical `pc_session` cookie.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AuthenticatedSession {
    pub(crate) session_id: String,
    pub(crate) user_id: String,
    pub(crate) username: String,
    pub(crate) display_name: String,
    pub(crate) role: UserRole,
}

#[derive(Clone, Debug)]
pub(crate) struct ActiveWsSession {
    pub(crate) user_id: Option<String>,
    pub(crate) display_role: DisplayRole,
}

#[derive(Clone)]
pub(crate) struct ServerSharedState {
    pub(crate) live_state_rx: watch::Receiver<LiveState>,
    pub(crate) library_rx: watch::Receiver<Vec<LibrarySongSnapshot>>,
    pub(crate) queue_proposals: Arc<Mutex<Vec<QueueProposal>>>,
    pub(crate) user_store: Arc<Mutex<UserStore>>,
    pub(crate) signing_key: Arc<MasterSigningKey>,
    pub(crate) auth_policy: Arc<Mutex<ServerAuthPolicy>>,
    pub(crate) active_sessions: Arc<Mutex<HashMap<String, ActiveWsSession>>>,
    pub(crate) chat_state: Arc<Mutex<ChatState>>,
    pub(crate) chat_events_tx: broadcast::Sender<ChatBroadcastEvent>,
    pub(crate) projector_close_tx: broadcast::Sender<()>,
    pub(crate) library_root: Arc<Mutex<Option<PathBuf>>>,
}

impl ServerSharedState {
    pub(crate) fn count_sessions_for_user(&self, user_id: &str) -> usize {
        self.active_sessions
            .lock()
            .map(|map| {
                map.values()
                    .filter(|s| s.user_id.as_deref() == Some(user_id))
                    .count()
            })
            .unwrap_or(0)
    }

    pub(crate) fn count_audience_sessions(&self) -> usize {
        self.active_sessions
            .lock()
            .map(|map| {
                map.values()
                    .filter(|s| s.display_role == DisplayRole::Audience)
                    .count()
            })
            .unwrap_or(0)
    }
}

pub(crate) fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
