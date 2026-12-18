//! End-to-end session dual-delete (trash) regression suite executed against the
//! real per-Agent [`varyai_session_history::plugin::SessionTrashAdapter`] plugins
//! installed by `varyai_agents::ensure_installed()`.

use varyai_session_history::history::trash::{codex_pages_tests, kimi_tests, tests as trash_unit};
use varyai_session_history::history::trash_tests;

#[test]
fn unsupported_native_deletion_still_supports_recycle_restore_and_local_purge() {
    varyai_agents::ensure_installed();
    trash_tests::unsupported_native_deletion_still_supports_recycle_restore_and_local_purge();
}

#[test]
fn recycle_bin_with_disposable_grants() {
    varyai_agents::ensure_installed();
    trash_tests::recycle_bin_with_disposable_grants();
}

#[test]
fn grok_recycle_after_search_write_failure() {
    varyai_agents::ensure_installed();
    trash_tests::grok_recycle_after_search_write_failure();
}

#[test]
fn desktop_cleanup_across_granted_profiles() {
    varyai_agents::ensure_installed();
    trash_tests::desktop_cleanup_across_granted_profiles();
}

#[test]
fn workbuddy_editions_use_native_archive_restore_delete_and_keep_failed_receipts() {
    varyai_agents::ensure_installed();
    trash_tests::workbuddy_editions_use_native_archive_restore_delete_and_keep_failed_receipts();
}

#[test]
fn trae_and_trae_intl_hide_restore_and_purge_without_touching_logs() {
    varyai_agents::ensure_installed();
    trash_tests::trae_and_trae_intl_hide_restore_and_purge_without_touching_logs();
}

#[test]
fn trae_editions_select_confirmed_native_short_sessions_with_disposable_grants() {
    varyai_agents::ensure_installed();
    trash_tests::trae_editions_select_confirmed_native_short_sessions_with_disposable_grants();
}

#[test]
fn hermes_and_openclaw_cleanup_preserves_effects() {
    varyai_agents::ensure_installed();
    trash_tests::hermes_and_openclaw_cleanup_preserves_effects();
}

#[test]
fn opencode_cleanup_distinguishes_legacy_files_and_databases() {
    varyai_agents::ensure_installed();
    trash_tests::opencode_cleanup_distinguishes_legacy_files_and_databases();
}

#[test]
fn export_command_checks_consent_and_recycle_bin_in_disposable_homes() {
    varyai_agents::ensure_installed();
    trash_tests::export_command_checks_consent_and_recycle_bin_in_disposable_homes();
}

#[test]
fn journal_trash_titles_match_history() {
    varyai_agents::ensure_installed();
    trash_unit::journal_trash_titles_match_history();
}

#[test]
fn cleanup_effects_distinguish_native_files_from_shared_stores() {
    varyai_agents::ensure_installed();
    trash_unit::cleanup_effects_distinguish_native_files_from_shared_stores();
}

#[test]
fn legacy_opencode_recycles_owned_messages_parts_and_diff() {
    varyai_agents::ensure_installed();
    trash_unit::legacy_opencode_recycles_owned_messages_parts_and_diff();
}

#[test]
fn native_artifacts_and_catalogs_restore_by_identity() {
    varyai_agents::ensure_installed();
    trash_unit::native_artifacts_and_catalogs_restore_by_identity();
}

#[test]
fn zcode_cleanup_preserves_native_data_and_accepts_legacy_receipts() {
    varyai_agents::ensure_installed();
    trash_unit::zcode_cleanup_preserves_native_data_and_accepts_legacy_receipts();
}

#[test]
fn desktop_cleanup_preserves_the_native_card_and_its_owned_cowork_folder() {
    varyai_agents::ensure_installed();
    trash_unit::desktop_cleanup_preserves_the_native_card_and_its_owned_cowork_folder();
}

#[test]
fn vary_only_purge_restores_pre_upgrade_staged_files_without_deleting_native_data() {
    varyai_agents::ensure_installed();
    trash_unit::vary_only_purge_restores_pre_upgrade_staged_files_without_deleting_native_data();
}

#[test]
fn kimi_cleanup_archives_restores_and_purges_only_the_selected_session() {
    varyai_agents::ensure_installed();
    trash_unit::kimi_cleanup_archives_restores_and_purges_only_the_selected_session();
}

#[test]
fn codex_recycle_titles_preserve_native_card_names_and_recover_legacy_receipts() {
    varyai_agents::ensure_installed();
    trash_unit::codex_recycle_titles_preserve_native_card_names_and_recover_legacy_receipts();
}

#[test]
fn gemini_and_grok_never_downgrade_active_sessions_and_upgrade_legacy_receipts() {
    varyai_agents::ensure_installed();
    trash_unit::gemini_and_grok_never_downgrade_active_sessions_and_upgrade_legacy_receipts();
}

#[test]
fn kimi_trash_titles_survive_new_legacy_reload_and_restore() {
    varyai_agents::ensure_installed();
    kimi_tests::kimi_trash_titles_survive_new_legacy_reload_and_restore();
}

#[test]
fn kimi_purge_updates_session_index_and_dirty_markers_and_upgrades_legacy_receipts() {
    varyai_agents::ensure_installed();
    kimi_tests::kimi_purge_updates_session_index_and_dirty_markers_and_upgrades_legacy_receipts();
}

#[test]
fn paginated_codex_family_includes_compression_and_explicit_workers_but_not_forks() {
    varyai_agents::ensure_installed();
    codex_pages_tests::paginated_codex_family_includes_compression_and_explicit_workers_but_not_forks();
}

#[test]
fn paginated_codex_recycle_restore_and_purge_own_every_page_not_neighbor() {
    varyai_agents::ensure_installed();
    codex_pages_tests::paginated_codex_recycle_restore_and_purge_own_every_page_not_neighbor();
}
