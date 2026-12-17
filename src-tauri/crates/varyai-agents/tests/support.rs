#![allow(dead_code, unused_imports)]
use varyai_backend::proxy::intent::Menu;
use serde_json::json;

pub fn init_plugins() {
    varyai_agents::ensure_installed();
}

pub fn fixture_menu() -> varyai_backend::proxy::intent::Menu {
    use varyai_backend::{
        proxy::intent::{MenuModel, Session, Target},
        services::intent_routing::RoutingGroup,
    };
    use std::{collections::HashMap, sync::Arc, time::Instant};
    let group: RoutingGroup = serde_json::from_value(json!({
        "id":"fixture","name":"Fixture","revision":0,"enabled":true,"members":[],
        "defaultMemberId":"a","fallbackMemberIds":[],"intentRecognitionEnabled":false,
        "classifierTarget":null,"classificationBudgetMs":2000,"rules":[]
    }))
    .expect("fixture group");
    let alias = group.alias();
    let target = Target {
        provider_id: "fixture".into(),
        model: "exact".into(),
        upstream: None,
        effort: Default::default(),
        url: "http://127.0.0.1:1/responses".parse().expect("fixture url"),
        headers: Default::default(),
        official: false,
        credentials: None,
        scheduling: Arc::default(),
        fixed_effort: None,
    };
    Menu {
        token: String::new(),
        models: HashMap::from([(
            alias.clone(),
            MenuModel {
                alias: alias.clone(),
                label: "Fixture".into(),
                description: "VaryAI routing group",
                order: 0,
            },
        )]),
        default_model: Some(alias.clone()),
        omitted_entries: 0,
        context_settings: Default::default(),
        groups: HashMap::from([(
            alias,
            Arc::new(Session {
                group,
                targets: vec![target],
                classifier: None,
                client: reqwest::Client::new(),
                created: Instant::now(),
                bindings: Arc::default(),
            }),
        )]),
    }
}

