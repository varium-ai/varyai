use super::Model;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy)]
enum PickerIds {
    Retained,
    SourceQualified,
    CurrentLabels,
    PiLabels,
    Stable,
}

pub fn named_catalog(
    catalog: &[Model],
    selected: &str,
    model_map: &mut BTreeMap<String, String>,
) -> (Vec<Model>, String) {
    catalog_names(catalog, selected, model_map, PickerIds::Retained)
}

pub fn current_catalog(
    catalog: &[Model],
    selected: &str,
    model_map: &mut BTreeMap<String, String>,
) -> (Vec<Model>, String) {
    catalog_names(catalog, selected, model_map, PickerIds::CurrentLabels)
}

pub fn pi_catalog(
    catalog: &[Model],
    selected: &str,
    model_map: &mut BTreeMap<String, String>,
) -> (Vec<Model>, String) {
    catalog_names(catalog, selected, model_map, PickerIds::PiLabels)
}

pub fn stable_catalog(
    catalog: &[Model],
    selected: &str,
    model_map: &mut BTreeMap<String, String>,
) -> (Vec<Model>, String) {
    catalog_names(catalog, selected, model_map, PickerIds::Stable)
}

pub fn source_qualified_catalog(
    catalog: &[Model],
    selected: &str,
    model_map: &mut BTreeMap<String, String>,
) -> (Vec<Model>, String) {
    catalog_names(catalog, selected, model_map, PickerIds::SourceQualified)
}

fn catalog_names(
    catalog: &[Model],
    selected: &str,
    model_map: &mut BTreeMap<String, String>,
    picker_ids: PickerIds,
) -> (Vec<Model>, String) {
    let mut projected = catalog.to_vec();
    let mut chosen = selected.to_owned();
    let reserved = catalog
        .iter()
        .map(|model| model.id.clone())
        .collect::<BTreeSet<_>>();
    let labels = catalog
        .iter()
        .map(|model| &model.name)
        .collect::<BTreeSet<_>>();
    let reserved_labels = labels
        .iter()
        .map(|label| label.to_lowercase())
        .collect::<BTreeSet<_>>();
    let mut label_counts: std::collections::BTreeMap<String, usize> =
        std::collections::BTreeMap::new();
    for model in &projected {
        *label_counts.entry(model.name.to_lowercase()).or_default() += 1;
    }
    let mut displayed = BTreeSet::new();
    let mut order = (0..projected.len()).collect::<Vec<_>>();
    order.sort_by(|a, b| catalog[*a].id.cmp(&catalog[*b].id));
    for index in order {
        let model = &mut projected[index];
        let internal = model.id.clone();
        if matches!(picker_ids, PickerIds::Stable) {
            model_map.insert(internal.clone(), internal);
        } else {
            let previous = super::model_wire(model_map, None, &internal);
            // Label edits keep an existing ID that already identifies its source.
            let has_source = previous
                .to_lowercase()
                .contains(&format!(" · {}", model.group.to_lowercase()));
            let base = if previous == internal
                || matches!(picker_ids, PickerIds::CurrentLabels | PickerIds::PiLabels)
                || (matches!(picker_ids, PickerIds::SourceQualified) && !has_source)
            {
                &model.name
            } else {
                previous
            }
            .to_owned();
            let mut name = base.clone();
            let mut duplicate = 2;
            while model_map.get(&name).is_some_and(|alias| {
                alias != &internal
                    && (reserved.contains(alias) || !matches!(picker_ids, PickerIds::CurrentLabels))
            }) || (reserved.contains(&name) && name != internal)
                || (name != base && labels.contains(&name))
            {
                name = format!("{base} ({duplicate})");
                duplicate += 1;
            }
            if internal == selected {
                chosen = name.clone();
            }
            model_map.insert(name.clone(), internal);
            model.id = name;
            // Pi prints both fields when they differ. Historical IDs stay in the
            // routing map, never as picker rows or IDs reusable by another supplier.
            if matches!(picker_ids, PickerIds::PiLabels) {
                model.name.clone_from(&model.id);
                continue;
            }
        }
        let label = model.name.clone();
        let is_duplicate_label = label_counts
            .get(&label.to_lowercase())
            .is_some_and(|&count| count > 1);
        let mut display = if is_duplicate_label {
            if let Some(native) = model.native_model.as_deref() {
                let candidate =
                    if let Some(prefix) = label.strip_suffix(&format!(" · {}", model.group)) {
                        format!("{prefix} ({native}) · {}", model.group)
                    } else {
                        format!("{label} ({native})")
                    };
                if !displayed.contains(&candidate.to_lowercase())
                    && !reserved_labels.contains(&candidate.to_lowercase())
                {
                    candidate
                } else {
                    label.clone()
                }
            } else {
                label.clone()
            }
        } else {
            label.clone()
        };
        let mut duplicate = 2;
        while displayed.contains(&display.to_lowercase())
            || (display != label && reserved_labels.contains(&display.to_lowercase()))
        {
            display = format!("{label} ({duplicate})");
            duplicate += 1;
        }
        displayed.insert(display.to_lowercase());
        model.name = display;
    }
    (projected, chosen)
}

pub fn wire_id(alias: &str) -> String {
    use sha2::{Digest, Sha256};
    format!("vary-{:x}", Sha256::digest(alias.as_bytes()))
}

pub fn client_config(catalog: &[Model], base: &str, token: &str, selected: &str) -> Value {
    let mut rows = catalog
        .iter()
        .map(|m| {
            let mut row = json!({"model":m.id,"displayName":m.name});
            if let Some(w) = m.context_window {
                row["contextWindow"] = json!(w);
            }
            if let Some(tokens) = super::output_limit(m) {
                row["maxOutputTokens"] = json!(tokens);
            }
            row
        })
        .collect::<Vec<_>>();
    rows.sort_by_key(|m| m["model"].as_str() != Some(selected));
    json!({"baseUrl":format!("{base}/v1"),"apiKey":token,"protocol":"openai","models":rows})
}
