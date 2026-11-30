use super::*;

fn file(path: &Path) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, "synthetic presence fixture; never execute").unwrap();
}

#[test]
fn every_desktop_has_presence_without_running_it_or_requiring_metadata() {
    for app in [
        "claude-desktop",
        "codex",
        "workbuddy",
        "workbuddy-ai",
        "qoder",
        "doubaowork",
        "trae",
        "trae-intl",
        "kimi",
        "zcode",
        "deepseek-harness",
        "t3code",
    ] {
        for (folder, executable) in layouts(app) {
            let root = tempfile::tempdir().unwrap();
            let snapshot = Snapshot {
                roots: vec![root.path().into()],
                ..Snapshot::default()
            };
            assert!(detect(app, &snapshot).is_none(), "{app}");
            file(&root.path().join(folder).join(executable));
            assert!(detect(app, &snapshot).is_some(), "{app}: {folder}");
        }
    }
}

#[test]
fn every_desktop_can_be_found_at_a_registered_custom_installation() {
    for app in [
        "claude-desktop",
        "codex",
        "workbuddy",
        "workbuddy-ai",
        "qoder",
        "doubaowork",
        "trae",
        "trae-intl",
        "kimi",
        "zcode",
        "deepseek-harness",
        "t3code",
    ] {
        let root = tempfile::tempdir().unwrap();
        let (name, executable) = layouts(app)[0];
        let path = root.path().join("Custom Apps").join(executable);
        file(&path);
        for source in ["location", "icon", "uninstall"] {
            let mut record = Registration {
                name: format!("{name} (User)"),
                version: "5.6.2".into(),
                ..Registration::default()
            };
            match source {
                "location" => {
                    record.location = path.parent().unwrap().to_string_lossy().into_owned()
                }
                "icon" => record.icon = format!("\"{}\",0", path.display()),
                _ => {
                    record.uninstall = format!(
                        "\"{}\" /currentuser",
                        path.parent().unwrap().join("Uninstall.exe").display()
                    )
                }
            }
            let snapshot = Snapshot {
                registrations: vec![record],
                ..Snapshot::default()
            };
            assert_eq!(
                detect(app, &snapshot).unwrap().version.as_deref(),
                Some("5.6.2"),
                "{app}: {source}"
            );
        }
    }
}

#[test]
fn stale_or_malformed_registrations_and_leftover_configuration_are_not_installations() {
    let root = tempfile::tempdir().unwrap();
    for (name, location, icon) in [
        ("TRAE CN (User)", root.path().to_str().unwrap(), ""),
        ("TRAE CN", "relative/path", "invalid"),
        ("Unrelated", root.path().to_str().unwrap(), ""),
    ] {
        let snapshot = Snapshot {
            registrations: vec![Registration {
                name: name.into(),
                location: location.into(),
                icon: icon.into(),
                ..Registration::default()
            }],
            ..Snapshot::default()
        };
        assert!(detect("trae", &snapshot).is_none());
    }
    std::fs::create_dir(root.path().join(".workbuddy")).unwrap();
    assert!(detect(
        "workbuddy",
        &Snapshot {
            roots: vec![root.path().into()],
            ..Snapshot::default()
        }
    )
    .is_none());
    assert!(registered_executable("not an executable").is_none());
    assert!(registered_executable("\"unterminated.exe").is_none());
}

#[test]
fn domestic_and_international_editions_never_substitute_for_each_other() {
    for (app, other) in [("workbuddy", "workbuddy-ai"), ("trae", "trae-intl")] {
        for (installed, absent) in [(app, other), (other, app)] {
            let root = tempfile::tempdir().unwrap();
            let (folder, executable) = layouts(installed)[0];
            file(&root.path().join(folder).join(executable));
            let snapshot = Snapshot {
                roots: vec![root.path().into()],
                registrations: vec![Registration {
                    name: folder.into(),
                    location: root.path().join(folder).to_string_lossy().into_owned(),
                    ..Registration::default()
                }],
                ..Snapshot::default()
            };
            assert!(detect(installed, &snapshot).is_some());
            assert!(detect(absent, &snapshot).is_none());
        }
    }
    assert!(!registration_matches("qoder", "Qoder"));
}

#[test]
fn workbuddy_china_accepts_versioned_or_branded_registration_names() {
    let root = tempfile::tempdir().unwrap();
    let executable = root.path().join("Custom Apps").join("WorkBuddy.exe");
    file(&executable);
    for name in [
        "WorkBuddy 1.0.0",
        "WorkBuddy (CN)",
        "WorkBuddy China (User)",
        "WorkBuddy (System)",
    ] {
        let snapshot = Snapshot {
            registrations: vec![Registration {
                name: name.into(),
                icon: format!("\"{}\",0", executable.display()),
                ..Registration::default()
            }],
            ..Snapshot::default()
        };
        assert!(detect("workbuddy", &snapshot).is_some(), "{name}");
        assert!(detect("workbuddy-ai", &snapshot).is_none(), "{name}");
    }
}

#[test]
fn workbuddy_editions_are_found_in_their_local_appdata_roots() {
    let root = tempfile::tempdir().unwrap();
    file(&root.path().join("WorkBuddy").join("WorkBuddy.exe"));
    file(&root.path().join("WorkBuddy AI").join("WorkBuddy.exe"));
    let snapshot = Snapshot {
        local: Some(root.path().into()),
        ..Snapshot::default()
    };
    assert!(detect("workbuddy", &snapshot).is_some());
    assert!(detect("workbuddy-ai", &snapshot).is_some());
}

#[test]
fn store_packages_require_the_main_product_and_valid_version() {
    let snapshot = Snapshot {
        packages: vec![
            "OpenAI.Codex_26.928.2636.0_x64__2p2nqsd0c76g0".into(),
            "OpenAI.Codex_26.1002.7124.0_arm64__2p2nqsd0c76g0".into(),
            "OpenAI.Codex_99.0.0.0_x64__wrong-publisher".into(),
            "OpenAI.Codex_99.0.0.0_neutral_split.scale-125_2p2nqsd0c76g0".into(),
            "OpenAI.Codex_bad_x64__2p2nqsd0c76g0".into(),
            "OpenAI.ChatGPT_99.0.0.0_x64__2p2nqsd0c76g0".into(),
        ],
        ..Snapshot::default()
    };
    assert_eq!(
        detect("codex", &snapshot).unwrap().version.as_deref(),
        Some("26.1002.7124.0")
    );
    assert!(detect("claude-desktop", &snapshot).is_none());
    for name in ["Claude", "AnthropicPBC.Claude"] {
        assert!(detect(
            "claude-desktop",
            &Snapshot {
                packages: vec![format!("{name}_1.2.3.4_x64__synthetic")],
                ..Snapshot::default()
            }
        )
        .is_some());
    }
}

#[test]
fn squirrel_claude_is_found_without_its_launcher_and_never_confused_with_cli() {
    let root = tempfile::tempdir().unwrap();
    let snapshot = Snapshot {
        local: Some(root.path().into()),
        ..Snapshot::default()
    };
    file(&root.path().join("AnthropicClaude/app-1.2.3/claude.exe"));
    assert!(detect("claude-desktop", &snapshot).is_some());
    for app in [
        "claude",
        "gemini",
        "grokbuild",
        "opencode",
        "openclaw",
        "hermes",
        "pi",
        "qwen",
        "unknown",
    ] {
        assert!(!supported(app));
        assert!(detect(app, &snapshot).is_none());
    }
}

#[test]
fn workbuddy_ai_uses_its_own_executable_at_registered_custom_locations() {
    let root = tempfile::tempdir().unwrap();
    let install_dir = root.path().join("Custom Install/wb/WorkBuddyAI");
    let executable = install_dir.join("WorkBuddyAI.exe");
    for (location, icon, uninstall) in [
        (
            install_dir.to_string_lossy().into_owned(),
            String::new(),
            String::new(),
        ),
        (
            String::new(),
            format!("\"{}\",0", executable.display()),
            String::new(),
        ),
        (
            String::new(),
            String::new(),
            format!(
                "\"{}\" /S",
                install_dir.join("Uninstall WorkBuddyAI.exe").display()
            ),
        ),
    ] {
        let snapshot = Snapshot {
            registrations: vec![Registration {
                name: "WorkBuddy AI 5.11.7".into(),
                location,
                icon,
                uninstall,
                version: "5.11.7".into(),
            }],
            ..Snapshot::default()
        };
        assert!(detect("workbuddy-ai", &snapshot).is_none());
        file(&executable);
        assert_eq!(
            detect("workbuddy-ai", &snapshot)
                .and_then(|install| install.version)
                .as_deref(),
            Some("5.11.7")
        );
        assert!(detect("workbuddy", &snapshot).is_none());
        std::fs::remove_file(&executable).unwrap();
    }
}

#[test]
fn workbuddy_ai_standard_location_does_not_need_an_uninstall_registration() {
    let root = tempfile::tempdir().unwrap();
    file(&root.path().join("WorkBuddyAI/WorkBuddyAI.exe"));
    for snapshot in [
        Snapshot {
            roots: vec![root.path().into()],
            ..Snapshot::default()
        },
        Snapshot {
            local: Some(root.path().into()),
            ..Snapshot::default()
        },
    ] {
        let installation = detect("workbuddy-ai", &snapshot).unwrap();
        assert!(installation.version.is_none());
        assert!(detect("workbuddy", &snapshot).is_none());
    }
}

#[test]
fn workbuddy_ai_installer_key_is_an_edition_specific_presence_fallback() {
    let root = tempfile::tempdir().unwrap();
    let install_dir = root.path().join("Custom Install/wb/WorkBuddyAI");
    let executable = install_dir.join("WorkBuddyAI.exe");
    let mut snapshot = Snapshot::default();
    for value in [
        None,
        Some(String::new()),
        Some("relative/path".into()),
        Some(root.path().join("stale").to_string_lossy().into_owned()),
        Some(format!("  \"{}\"  ", install_dir.display())),
    ] {
        snapshot.collect_workbuddy_ai_location(|key, name| {
            assert_eq!(key, r"Software\C02C88CB-5DAE-4330-AEC1-572CFD048A59");
            assert_eq!(name, "InstallLocation");
            value
        });
    }

    assert!(detect("workbuddy-ai", &snapshot).is_none());
    file(&install_dir.join("WorkBuddy.exe"));
    file(&install_dir.join("models.json"));
    std::fs::create_dir(&executable).unwrap();
    assert!(detect("workbuddy-ai", &snapshot).is_none());
    std::fs::remove_dir(&executable).unwrap();
    file(&executable);
    assert!(detect("workbuddy-ai", &snapshot).unwrap().version.is_none());
    for app in [
        "claude",
        "claude-desktop",
        "codex",
        "gemini",
        "grokbuild",
        "opencode",
        "openclaw",
        "hermes",
        "pi",
        "workbuddy",
        "qoder",
        "doubaowork",
        "trae",
        "trae-intl",
        "kimi",
        "qwen",
        "zcode",
        "deepseek-harness",
        "glm",
        "t3code",
    ] {
        assert!(detect(app, &snapshot).is_none(), "{app}");
    }
    std::fs::remove_file(&executable).unwrap();
    assert!(detect("workbuddy-ai", &snapshot).is_none());
}

#[test]
fn workbuddy_ai_installer_key_does_not_override_normal_version_reporting() {
    let root = tempfile::tempdir().unwrap();
    let install_dir = root.path().join("WorkBuddyAI");
    file(&install_dir.join("WorkBuddyAI.exe"));
    let mut snapshot = Snapshot {
        registrations: vec![Registration {
            name: "WorkBuddy AI".into(),
            location: install_dir.to_string_lossy().into_owned(),
            version: "1.2.3".into(),
            ..Registration::default()
        }],
        ..Snapshot::default()
    };
    snapshot.collect_workbuddy_ai_location(|_, _| Some(install_dir.to_string_lossy().into_owned()));
    assert_eq!(
        detect("workbuddy-ai", &snapshot)
            .unwrap()
            .version
            .as_deref(),
        Some("1.2.3")
    );
    snapshot.registrations[0].name.clear();
    assert!(detect("workbuddy-ai", &snapshot).unwrap().version.is_none());
}

#[test]
fn zcode_kimi_and_qoder_accept_versioned_and_variant_custom_registrations() {
    let cases: &[(&str, &[&str], &[&str])] = &[
        (
            "zcode",
            &["ZCode.exe", "Z-Code.exe"],
            &["ZCode 4.0.0", "ZCode (64-bit) (User)", "Z-Code 4.1.0"],
        ),
        (
            "kimi",
            &["Kimi Code.exe", "KimiCode.exe"],
            &[
                "Kimi Code 1.2.1",
                "KimiCode 1.2.1",
                "Kimi Code Desktop (User)",
                "Kimi-Code (x64)",
            ],
        ),
        (
            "qoder",
            &["Qoder CN.exe", "QoderCN.exe"],
            &[
                "Qoder CN 0.2.15",
                "QoderCN 0.2.15 (User)",
                "Qoder-CN (System)",
            ],
        ),
    ];

    for (app, executables, names) in cases {
        for executable_name in *executables {
            for display_name in *names {
                let root = tempfile::tempdir().unwrap();
                let install_dir = root.path().join("D_Install").join("CustomApp");
                let exe_path = install_dir.join(executable_name);
                file(&exe_path);

                for source in ["location", "icon", "uninstall"] {
                    let mut record = Registration {
                        name: (*display_name).into(),
                        version: "1.2.3".into(),
                        ..Registration::default()
                    };
                    match source {
                        "location" => {
                            record.location = install_dir.to_string_lossy().into_owned();
                        }
                        "icon" => {
                            record.icon = format!("\"{}\",0", exe_path.display());
                        }
                        _ => {
                            record.uninstall =
                                format!("\"{}\" /S", install_dir.join("Uninstall.exe").display());
                        }
                    }
                    let snapshot = Snapshot {
                        registrations: vec![record],
                        ..Snapshot::default()
                    };
                    assert_eq!(
                        detect(app, &snapshot)
                            .and_then(|install| install.version)
                            .as_deref(),
                        Some("1.2.3"),
                        "{app} ({executable_name} / {display_name} / {source})"
                    );
                }

                std::fs::remove_file(&exe_path).unwrap();
                let stale_snapshot = Snapshot {
                    registrations: vec![Registration {
                        name: (*display_name).into(),
                        location: install_dir.to_string_lossy().into_owned(),
                        version: "1.2.3".into(),
                        ..Registration::default()
                    }],
                    ..Snapshot::default()
                };
                assert!(
                    detect(app, &stale_snapshot).is_none(),
                    "stale {app} registration should not detect"
                );
            }
        }
    }
}

#[test]
fn qoder_zcode_and_kimi_reject_unrelated_or_international_registrations() {
    for (app, invalid_names) in [
        (
            "qoder",
            &["Qoder", "Qoder 1.2.3", "Qoder International"][..],
        ),
        ("zcode", &["ZCoder", "Code 1.0"][..]),
        ("kimi", &["Kimi", "Kimi Chat 1.0"][..]),
    ] {
        for name in invalid_names {
            assert!(!registration_matches(app, name), "{app} must reject {name}");
        }
    }

    let root = tempfile::tempdir().unwrap();
    let qoder_intl = root.path().join("Qoder").join("Qoder.exe");
    file(&qoder_intl);
    let snapshot = Snapshot {
        roots: vec![root.path().into()],
        registrations: vec![Registration {
            name: "Qoder 1.2.3".into(),
            location: qoder_intl.parent().unwrap().to_string_lossy().into_owned(),
            ..Registration::default()
        }],
        ..Snapshot::default()
    };
    assert!(detect("qoder", &snapshot).is_none());
}

#[test]
fn zcode_kimi_and_qoder_are_found_in_local_appdata_roots() {
    for (app, folder, executable) in [
        ("zcode", "ZCode", "ZCode.exe"),
        ("kimi", "KimiCode", "KimiCode.exe"),
        ("qoder", "QoderCN", "QoderCN.exe"),
    ] {
        let root = tempfile::tempdir().unwrap();
        let snapshot = Snapshot {
            local: Some(root.path().into()),
            ..Snapshot::default()
        };
        assert!(detect(app, &snapshot).is_none());
        file(&root.path().join(folder).join(executable));
        assert!(detect(app, &snapshot).is_some(), "{app} local root");
    }
}
