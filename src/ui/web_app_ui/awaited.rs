//! A launch waiting for an answer, with the window that asked for it.
use super::PendingOpen;
use crate::ui::chat_window::WindowKey;
use quill::ids::RequestId;

/// A launch waiting for an answer, with the window that asked for it: the
/// answer's notes and boxes show there, whatever flow started since (the
/// poll keeps no one window for them all).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Awaited {
    /// The request whose answer this waits for: only that answer counts.
    pub(super) request: RequestId,
    pub(super) then: PendingOpen,
    pub(super) window: WindowKey,
}
