//! Client-visible generic error constants shared by response restoration and
//! HTTP restoration gateways. Never include rule names, matched plaintext, or
//! internal diagnostics here.

pub const CLIENT_PROCESSING_ERROR_MESSAGE: &str =
    "The local proxy could not process the request. Please retry.";

pub const CLIENT_PROCESSING_ERROR_CODE: &str = "proxy_processing_failed";
