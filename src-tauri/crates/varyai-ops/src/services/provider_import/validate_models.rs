//! Validate CC Switch imported models against the provider's live `/models` catalog.
use super::Selected;
use futures::stream::{self, StreamExt};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    time::Duration,
};
use varyai_backend::services::{
    model_fetch::{fetch_models, FetchedModel},
    routing_upstreams::{model_id, RoutingUpstream, UpstreamSource},
};

const VALIDATION_TIMEOUT: Duration = Duration::from_secs(8);
const VALIDATION_CONCURRENCY: usize = 4;
const MAX_CATALOG_MODELS: usize = 4096;

fn valid_catalog_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 200
        && id == id.trim()
        && !id.chars().any(char::is_control)
        && !id.starts_with("vary-auto/")
        && !id.starts_with("vary-provider/")
}

fn fetched_model_row(model: &FetchedModel) -> Value {
    let mut row = json!({ "model": model.id });
    if let Some(display_name) = &model.display_name {
        if !display_name.is_empty() {
            row["displayName"] = json!(display_name);
        }
    }
    if let Some(kind) = &model.kind {
        row["kind"] = json!(kind);
    }
    if let Some(output_modalities) = &model.output_modalities {
        row["outputModalities"] = json!(output_modalities);
    }
    if let Some(reasoning_levels) = &model.reasoning_levels {
        row["reasoningLevels"] = json!(reasoning_levels);
    }
    if let Some(reasoning) = model.reasoning {
        row["reasoning"] = json!(reasoning);
    }
    if let Some(input_modalities) = &model.input_modalities {
        row["inputModalities"] = json!(input_modalities);
    }
    if let Some(context_window) = model.context.context_window {
        row["contextWindow"] = json!(context_window);
        row["contextSource"] = json!("vendor");
    }
    if let Some(max_context_window) = model.context.max_context_window {
        row["max_context_window"] = json!(max_context_window);
    }
    if let Some(percent) = model.context.effective_context_window_percent {
        row["effective_context_window_percent"] = json!(percent);
    }
    if let Some(limit) = model.context.auto_compact_token_limit {
        row["auto_compact_token_limit"] = json!(limit);
    }
    row
}

fn fetched_catalog_rows(fetched: &[FetchedModel]) -> Vec<Value> {
    let mut seen = HashSet::new();
    let mut rows = Vec::new();
    for model in fetched {
        if rows.len() >= MAX_CATALOG_MODELS {
            break;
        }
        if !valid_catalog_id(&model.id) || !seen.insert(model.id.as_str()) {
            continue;
        }
        rows.push(fetched_model_row(model));
    }
    rows
}

fn is_valid_candidate(record: &RoutingUpstream) -> bool {
    if record.id.is_empty() {
        let mut check = record.clone();
        check.id = "imported".into();
        check.validate().is_ok()
    } else {
        record.validate().is_ok()
    }
}

pub(super) fn reconcile_against_vendor(
    record: &mut RoutingUpstream,
    fetched: &[FetchedModel],
) -> Vec<String> {
    let vendor_rows = fetched_catalog_rows(fetched);
    if vendor_rows.is_empty() {
        return vec![];
    }
    let vendor_by_id: HashMap<&str, &Value> = vendor_rows
        .iter()
        .filter_map(|row| model_id(row).map(|id| (id, row)))
        .collect();

    let mut updated = record.clone();
    let mut removed = Vec::new();
    let mut removed_seen = HashSet::new();

    if let UpstreamSource::Api {
        models, catalog, ..
    } = &mut updated.source
    {
        if !models.is_empty() {
            let mut kept = Vec::with_capacity(models.len());
            for row in models.iter() {
                let Some(id) = model_id(row) else {
                    continue;
                };
                if let Some(vendor_row) = vendor_by_id.get(id) {
                    let mut merged = (*vendor_row).clone();
                    if let (Some(merged_obj), Some(existing_obj)) =
                        (merged.as_object_mut(), row.as_object())
                    {
                        for (key, value) in existing_obj {
                            if key == "modelPreferences"
                                || key == "defaultReasoningLevel"
                                || !merged_obj.contains_key(key)
                            {
                                merged_obj.insert(key.clone(), value.clone());
                            }
                        }
                    }
                    kept.push(merged);
                } else if removed_seen.insert(id.to_owned()) {
                    removed.push(id.to_owned());
                }
            }
            *models = kept;
        }
        *catalog = vendor_rows;
    } else {
        return vec![];
    }

    if !is_valid_candidate(&updated) {
        if let UpstreamSource::Api { catalog, .. } = &mut updated.source {
            let compact: Vec<Value> = catalog
                .iter()
                .filter_map(|row| model_id(row).map(|id| json!({ "model": id })))
                .collect();
            *catalog = compact;
        }
    }
    if !is_valid_candidate(&updated) {
        if let UpstreamSource::Api {
            models, catalog, ..
        } = &mut updated.source
        {
            *catalog = models.clone();
        }
    }
    if is_valid_candidate(&updated) {
        *record = updated;
        removed
    } else {
        vec![]
    }
}

fn fetch_headers_for_upstream(
    record: &RoutingUpstream,
    key: &str,
    api_format: &str,
    auth_type: Option<&str>,
) -> BTreeMap<String, String> {
    let header = if api_format == "gemini_native" {
        "x-goog-api-key"
    } else if api_format == "anthropic" && auth_type == Some("api-key") {
        "x-api-key"
    } else {
        "Authorization"
    };
    let mut headers: BTreeMap<String, String> = record
        .transport
        .as_ref()
        .and_then(|transport| transport.headers.as_ref())
        .map(|custom| {
            custom
                .iter()
                .filter(|(name, _)| {
                    http::HeaderName::from_bytes(name.as_bytes()).is_ok_and(|name| {
                        !varyai_backend::proxy::is_protected_local_proxy_override_header(&name)
                    })
                })
                .map(|(name, value)| (name.clone(), value.clone()))
                .collect()
        })
        .unwrap_or_default();
    headers.insert(
        header.into(),
        if header == "Authorization" {
            format!("Bearer {key}")
        } else {
            key.to_owned()
        },
    );
    if api_format == "anthropic" && auth_type == Some("both") {
        headers.insert("x-api-key".into(), key.to_owned());
    }
    headers
}

async fn fetch_vendor_catalog(record: &RoutingUpstream) -> Option<Vec<FetchedModel>> {
    let UpstreamSource::Api {
        base_url,
        api_key: Some(key),
        api_format,
        models,
        auth_type,
        ..
    } = &record.source
    else {
        return None;
    };
    if models.is_empty() || base_url.trim().is_empty() || key.trim().is_empty() {
        return None;
    }
    let is_full_url = record.transport.as_ref().is_some_and(|t| t.full_url);
    let headers = fetch_headers_for_upstream(record, key, api_format, auth_type.as_deref());
    match tokio::time::timeout(
        VALIDATION_TIMEOUT,
        fetch_models(
            base_url,
            "",
            is_full_url,
            None,
            None,
            Some(api_format),
            Some(&headers),
        ),
    )
    .await
    {
        Ok(Ok(fetched)) if !fetched.is_empty() => {
            log::info!(
                "[ProviderImport] cc_switch vendor catalog fetched url={} api_format={api_format} count={}",
                varyai_backend::url_for_log(base_url),
                fetched.len()
            );
            Some(fetched)
        }
        Ok(Ok(_)) => {
            log::info!(
                "[ProviderImport] cc_switch vendor catalog empty url={} api_format={api_format}",
                varyai_backend::url_for_log(base_url)
            );
            None
        }
        Ok(Err(err)) => {
            log::warn!(
                "[ProviderImport] cc_switch vendor catalog fetch failed url={} api_format={api_format} err={err}",
                varyai_backend::url_for_log(base_url)
            );
            None
        }
        Err(_) => {
            log::warn!(
                "[ProviderImport] cc_switch vendor catalog fetch timed out url={} api_format={api_format} timeout_secs={}",
                varyai_backend::url_for_log(base_url),
                VALIDATION_TIMEOUT.as_secs()
            );
            None
        }
    }
}

pub(super) async fn filter_cc_switch_selections(
    selected: &mut [Selected],
    cc_switch_indices: &[usize],
) {
    let tasks: Vec<(usize, RoutingUpstream)> = cc_switch_indices
        .iter()
        .copied()
        .filter_map(|index| {
            let record = selected.get(index)?.record.clone();
            matches!(&record.source, UpstreamSource::Api { models, .. } if !models.is_empty())
                .then_some((index, record))
        })
        .collect();
    if tasks.is_empty() {
        return;
    }

    let results: Vec<(usize, Option<Vec<FetchedModel>>)> = stream::iter(tasks)
        .map(|(index, record)| async move {
            let fetched = fetch_vendor_catalog(&record).await;
            (index, fetched)
        })
        .buffer_unordered(VALIDATION_CONCURRENCY)
        .collect()
        .await;

    for (index, fetched) in results {
        let Some(fetched) = fetched else {
            continue;
        };
        if let Some(entry) = selected.get_mut(index) {
            entry.filtered_models = reconcile_against_vendor(&mut entry.record, &fetched);
        }
    }
}
