//! The Newsfeed domain (TDLib 1.8.73): the account's settings, the
//! chronological channel feed, the recommended feed with its search, automatic
//! translation and hidden channels, interest categories, the feed's sponsored
//! messages, and hiding channels from the chat lists.
mod apply;
mod error;
mod hidden;
mod purpose;
mod query;
mod state;
mod translate;

pub use hidden::*;
pub use purpose::*;
pub use state::*;
pub use translate::{NewsfeedTranslations, PostKey, PostText, PostTranslation};
