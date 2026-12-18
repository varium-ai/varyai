//! Descriptive registration facade re-exporting native protocol adapters from
//! `varyai-dlp-restoration` while keeping backend-integrated HTTP tests in place.

pub(super) mod anthropic {
    pub use varyai_dlp_restoration::protocol_adapters::anthropic::*;
    #[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
    #[path = "tests.rs"]
    mod tests;
}

pub(super) mod chat {
    pub use varyai_dlp_restoration::protocol_adapters::chat::*;
    #[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
    #[path = "tests.rs"]
    mod tests;
}

pub(super) mod gemini {
    pub use varyai_dlp_restoration::protocol_adapters::gemini::*;
    #[cfg(all(test, not(feature = "slim-macos-pr-tests")))]
    #[path = "tests.rs"]
    mod tests;
}

pub(super) mod responses;

#[allow(unused_imports)]
pub(super) use varyai_dlp_restoration::protocol_adapters::{registration, Registration};
