//! Limit proxy exclusions to loopback and to the launched client. Never change
//! the system proxy, login environment, or the gateway's upstream transport.
use serde_json::Value;
use std::collections::HashSet;

pub const KEYS: [&str; 2] = ["NO_PROXY", "no_proxy"];
const HOSTS: [&str; 3] = ["127.0.0.1", "localhost", "::1"];

fn merge<'a>(lists: impl IntoIterator<Item = &'a str>) -> String {
    let mut seen = HashSet::new();
    lists
        .into_iter()
        .flat_map(|list| list.split(','))
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .chain(HOSTS)
        .filter(|part| seen.insert(part.to_ascii_lowercase()))
        .collect::<Vec<_>>()
        .join(",")
}

pub fn exclusions<'a>(local: impl IntoIterator<Item = &'a str>) -> String {
    let inherited = KEYS.map(std::env::var);
    let inherited = inherited
        .iter()
        .filter_map(|item| item.as_deref().ok())
        .filter(|value| !value.chars().any(char::is_control));
    let local = local.into_iter().collect::<Vec<_>>().join(",");
    merge(std::iter::once(local.as_str()).chain(inherited))
}

/// Claude settings, Gemini dotenv and OpenClaw environment projections are
/// tracked by the same field-level receipt as the corresponding provider.
pub fn project(env: &mut Value) {
    let Some(map) = env.as_object_mut() else {
        return;
    };
    if KEYS
        .iter()
        .any(|key| map.get(*key).is_some_and(|v| !v.is_string()))
    {
        return;
    }
    let value = exclusions(KEYS.iter().filter_map(|key| map.get(*key)?.as_str()));
    for name in KEYS {
        map.insert(name.to_owned(), Value::String(value.clone()));
    }
}

#[cfg(any(target_os = "macos", windows, test))]
pub(crate) fn applies_to_desktop(app: &str) -> bool {
    super::desktop::supports_restart(app)
        && (super::APPS.contains(&app) || matches!(app, "trae" | "trae-intl"))
}

#[cfg(any(target_os = "macos", windows, test))]
pub(crate) fn for_child(command: &mut std::process::Command, app: &str) {
    if applies_to_desktop(app) {
        let merged = exclusions([]);
        for key in KEYS {
            command.env(key, &merged);
        }
    }
}

#[cfg(any(target_os = "macos", test))]
pub(crate) fn for_open(command: &mut std::process::Command, app: &str) {
    if applies_to_desktop(app) {
        let merged = exclusions([]);
        // Launch Services does not necessarily inherit /usr/bin/open's own env.
        for key in KEYS {
            command.arg("--env").arg(format!("{key}={merged}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn loopback_merge_is_additive_and_idempotent() {
        let list = merge([
            "A.test,10.0.0.0/8,localhost",
            "a.TEST, [::1],127.0.0.1:8000, ",
        ]);
        assert_eq!(
            list,
            "A.test,10.0.0.0/8,localhost,[::1],127.0.0.1:8000,127.0.0.1,::1"
        );
        assert_eq!(merge([list.as_str()]), list);
        assert_eq!(merge(["*"]), "*,127.0.0.1,localhost,::1");
        let mut map = serde_json::json!({"NO_PROXY":"first.test","no_proxy":"second.test","OTHER":"unchanged"});
        project(&mut map);
        for key in KEYS {
            let list = map[key].as_str().unwrap();
            for host in ["127.0.0.1", "localhost", "::1", "first.test", "second.test"] {
                assert_eq!(list.split(',').filter(|item| *item == host).count(), 1);
            }
        }
        let before = map.clone();
        project(&mut map);
        assert!(before == map);
        assert_eq!(map["OTHER"], "unchanged");
    }
    #[test]
    fn verified_launch_builders_cover_every_desktop_identity_without_system_edits() {
        for spec in varyai_agent_spec::all_specs() {
            let app = spec.id.as_str();
            let eligible = spec.capabilities.desktop_restart && app != "doubaowork";
            let mut child = std::process::Command::new("synthetic");
            for_child(&mut child, app);
            let mut open = std::process::Command::new("/usr/bin/open");
            for_open(&mut open, app);
            assert_eq!(
                open.get_args().count(),
                if eligible { 4 } else { 0 },
                "{app}"
            );
            assert_eq!(child.get_envs().count() > 0, eligible, "{app}");
            for (_, value) in child.get_envs() {
                let value = value.unwrap().to_str().unwrap();
                assert!(HOSTS
                    .iter()
                    .all(|host| value.split(',').any(|item| item == *host)));
            }
        }
    }
}
