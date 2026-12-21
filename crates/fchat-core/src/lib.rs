pub mod ads;
pub mod commands;
pub mod conversation;
pub mod session;
pub mod shared_state;

pub use ads::*;
pub use commands::*;
pub use conversation::*;
pub use session::*;
pub use shared_state::*;

use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SoundId {
    Attention,
    Login,
    Logout,
    ModAlert,
    NewNote,
    Silence,
    Chat,
    System,
}

#[derive(Debug, Clone)]
pub struct NotificationEvent {
    pub title: String,
    pub body: String,
    pub sound: SoundId,
    pub conversation_key: String,
    pub character_name: String,
    pub is_urgent: bool,
}

/// Cross-tab global ad coordinator matching Horizon's `AdCoordinatorHost` (minimum 7.5s spacing across all tabs).
#[derive(Clone)]
pub struct GlobalAdCoordinator {
    last_post: Arc<Mutex<Option<Instant>>>,
}

impl Default for GlobalAdCoordinator {
    fn default() -> Self {
        Self::new()
    }
}

impl GlobalAdCoordinator {
    pub const MIN_DISTANCE: Duration = Duration::from_millis(7500);

    pub fn new() -> Self {
        Self {
            last_post: Arc::new(Mutex::new(None)),
        }
    }

    pub fn try_claim_slot(&self) -> bool {
        if let Ok(mut guard) = self.last_post.try_lock() {
            let now = Instant::now();
            if let Some(prev) = *guard {
                if now.duration_since(prev) < Self::MIN_DISTANCE {
                    return false;
                }
            }
            *guard = Some(now);
            true
        } else {
            false
        }
    }
}
