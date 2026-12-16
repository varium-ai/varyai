//! Lightweight database-change notification hooks registered by `varyai-ops`
//! (`webdav_auto_sync` and `s3_auto_sync`) at application startup.

use std::sync::OnceLock;

type DbChangedHook = fn(&str);

static WEBDAV_NOTIFY: OnceLock<DbChangedHook> = OnceLock::new();
static S3_NOTIFY: OnceLock<DbChangedHook> = OnceLock::new();

pub fn register_webdav_notify(hook: DbChangedHook) {
    let _ = WEBDAV_NOTIFY.set(hook);
}

pub fn register_s3_notify(hook: DbChangedHook) {
    let _ = S3_NOTIFY.set(hook);
}

pub fn notify_webdav_db_changed(table: &str) {
    if let Some(hook) = WEBDAV_NOTIFY.get() {
        hook(table);
    }
}

pub fn notify_s3_db_changed(table: &str) {
    if let Some(hook) = S3_NOTIFY.get() {
        hook(table);
    }
}
