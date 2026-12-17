use super::*;

#[test]
fn hermes_desktop_classic_and_registered_msix_are_distinct_from_cli_and_light() {
    let root = tempfile::tempdir().unwrap();
    for (folder, exe) in [
        ("Hermes", "Hermes.exe"),
        ("Hermes Agent", "Hermes Agent.exe"),
    ] {
        let binary = root.path().join(folder).join(exe);
        file(&binary);
        let snapshot = Snapshot {
            roots: vec![root.path().into()],
            ..Default::default()
        };
        assert!(detect("hermes", &snapshot).is_some());
        std::fs::remove_file(binary).unwrap();
    }
    for package in [
        "NousResearch.HermesBundled_0.27.1.2_x64__e60prshbsznhj",
        "NousResearchInc.HermesAgent_0.27.1.2_arm64__sznbd6dv1j3v4",
    ] {
        let snapshot = Snapshot {
            packages: vec![package.into()],
            ..Default::default()
        };
        assert_eq!(
            detect("hermes", &snapshot).unwrap().version.as_deref(),
            Some("0.27.1.2")
        );
    }
    for package in [
        "NousResearch.HermesBundled_0.27.1.2_x64__wrong",
        "NousResearch.HermesLight_0.27.1.2_x64__e60prshbsznhj",
        "NousResearch.HermesBundledCanary_0.27.1.2_x64__e60prshbsznhj",
    ] {
        assert!(detect(
            "hermes",
            &Snapshot {
                packages: vec![package.into()],
                ..Default::default()
            }
        )
        .is_none());
    }
    let custom = root.path().join("custom");
    file(&custom.join("Hermes Agent.exe"));
    let mut snapshot = Snapshot {
        registrations: vec![Registration {
            name: "Hermes Agent 0.27.1".into(),
            location: custom.to_string_lossy().into(),
            version: "0.27.1".into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    assert_eq!(
        registered_executables("hermes", &snapshot),
        vec![custom.join("Hermes Agent.exe")]
    );
    snapshot.registrations[0].name = "Hermes Light".into();
    assert!(detect("hermes", &snapshot).is_none());
}

fn file(path: &Path) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, "synthetic presence fixture; never execute").unwrap();
}

#[test]
fn bosagent_discovers_the_split_windows_executables() {
    for (folder, executable, display) in [
        ("bosagent-cn", "BosAgentCN.exe", "BosAgent-AI智能助手 0.3.6"),
        ("bosagent-global", "BosAgentGlobal.exe", "BosAgent 0.3.6"),
        ("BosAgent", "BosAgent.exe", "BosAgent 0.3.3"),
    ] {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join(folder);
        let executable = directory.join(executable);
        file(&executable);
        let snapshot = Snapshot {
            roots: vec![root.path().to_path_buf()],
            ..Snapshot::default()
        };
        assert!(detect("bosagent", &snapshot).is_some(), "{folder}");
        assert_eq!(bosagent_executable(&snapshot).as_ref(), Some(&executable));
        let snapshot = Snapshot {
            registrations: vec![Registration {
                name: display.into(),
                location: directory.to_string_lossy().into_owned(),
                ..Registration::default()
            }],
            ..Snapshot::default()
        };
        assert_eq!(
            registered_executables("bosagent", &snapshot),
            vec![executable]
        );
    }
    let root = tempfile::tempdir().unwrap();
    let global = root.path().join("bosagent-global/BosAgentGlobal.exe");
    let domestic = root.path().join("bosagent-cn/BosAgentCN.exe");
    file(&global);
    file(&domestic);
    let snapshot = Snapshot {
        roots: vec![root.path().into()],
        ..Snapshot::default()
    };
    assert_eq!(bosagent_executable(&snapshot), Some(domestic));
}

#[test]
fn t3code_nightly_is_detected_in_default_and_versioned_registered_locations() {
    let root = tempfile::tempdir().unwrap();
    for folder in ["t3code", "T3 Code (Nightly)"] {
        let snapshot = Snapshot {
            roots: vec![root.path().into()],
            ..Snapshot::default()
        };
        let executable = root.path().join(folder).join("T3 Code (Nightly).exe");
        file(&executable);
        assert!(detect("t3code", &snapshot).is_some(), "{folder}");
        std::fs::remove_file(executable).unwrap();
    }

    let custom = root.path().join("Custom Apps");
    let executable = custom.join("T3 Code (Nightly).exe");
    file(&executable);
    let mut snapshot = Snapshot {
        registrations: vec![Registration {
            name: "T3 Code (Nightly) 0.1.16-nightly.20261210.5992".into(),
            location: custom.to_string_lossy().into_owned(),
            ..Registration::default()
        }],
        ..Snapshot::default()
    };
    assert!(detect("t3code", &snapshot).is_some());
    assert_eq!(
        registered_executables("t3code", &snapshot),
        vec![executable]
    );
    assert!(registration_matches("t3code", "T3 Code 0.1.15"));
    snapshot.registrations[0].name = "T3 Code Helper 0.1.16".into();
    assert!(detect("t3code", &snapshot).is_none());
    assert!(registered_executables("t3code", &snapshot).is_empty());
}

#[test]
fn doubaowork_shell_registration_requires_the_installed_work_executable() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("Custom Location").join("Application");
    let exe = dir.join("DoubaoWork.exe");
    file(&exe);
    let mut snapshot = Snapshot::default();
    for path in [dir.join("Doubao.exe"), dir.join("DoubaoWork Browser.exe")] {
        file(&path);
        snapshot.collect_doubaowork_app_path(|_, _| Some(path.display().to_string()));
        assert!(detect("doubaowork", &snapshot).is_none());
    }
    snapshot.collect_doubaowork_app_path(|key, field| {
        assert!(key.ends_with(r"App Paths\DoubaoWork.exe"));
        assert!(field.is_empty());
        Some(format!("\"{}\"", exe.display()))
    });
    assert!(detect("doubaowork", &snapshot).is_some());
    assert_eq!(
        registered_executables("doubaowork", &snapshot),
        std::slice::from_ref(&exe)
    );
    std::fs::remove_file(exe).unwrap();
    assert!(detect("doubaowork", &snapshot).is_none());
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
        "qwen",
        "zcode",
        "deepseek-harness",
        "t3code",
        "bosagent",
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
        "qwen",
        "zcode",
        "deepseek-harness",
        "t3code",
        "bosagent",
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
    assert!(detect("hermes", &snapshot).is_none());
    for app in [
        "claude",
        "gemini",
        "grokbuild",
        "opencode",
        "openclaw",
        "pi",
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

#[test]
fn registered_executables_cover_all_desktops_and_reject_symlinks_and_wrong_editions() {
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
        "qwen",
        "zcode",
        "deepseek-harness",
        "t3code",
    ] {
        let root = tempfile::tempdir().unwrap();
        let (name, executable) = layouts(app)[0];
        let install_dir = root.path().join("Custom").join(app);
        let exe_path = install_dir.join(executable);
        file(&exe_path);

        let snapshot = Snapshot {
            registrations: vec![
                Registration {
                    name: format!("{name} (User)"),
                    location: install_dir.to_string_lossy().into_owned(),
                    ..Registration::default()
                },
                Registration {
                    name: format!("{name} (User)"),
                    icon: format!("\"{}\",0", exe_path.display()),
                    uninstall: format!("\"{}\" /S", install_dir.join("Uninstall.exe").display()),
                    ..Registration::default()
                },
            ],
            ..Snapshot::default()
        };
        let found = registered_executables(app, &snapshot);
        assert_eq!(found, vec![exe_path], "{app} deduplicates registered paths");
    }

    let root = tempfile::tempdir().unwrap();
    let nsis_dir = root.path().join("CustomWorkBuddyAI");
    let nsis_exe = nsis_dir.join(WORKBUDDY_AI_EXE);
    file(&nsis_exe);
    file(&nsis_dir.join("WorkBuddy.exe"));
    let mut nsis_snapshot = Snapshot {
        workbuddy_ai_locations: vec![PathBuf::from("relative/path"), nsis_dir.clone()],
        ..Snapshot::default()
    };
    assert_eq!(
        registered_executables("workbuddy-ai", &nsis_snapshot),
        vec![nsis_exe.clone()]
    );
    assert!(registered_executables("workbuddy", &nsis_snapshot).is_empty());

    let missing_dir = root.path().join("MissingDir");
    let as_dir = root.path().join("DirNamedExe");
    std::fs::create_dir_all(as_dir.join(WORKBUDDY_AI_EXE)).unwrap();
    nsis_snapshot.workbuddy_ai_locations.push(missing_dir);
    nsis_snapshot.workbuddy_ai_locations.push(as_dir);
    assert_eq!(
        registered_executables("workbuddy-ai", &nsis_snapshot),
        vec![nsis_exe]
    );
    assert!(registered_executables("unknown", &nsis_snapshot).is_empty());

    #[cfg(unix)]
    {
        let sym_root = tempfile::tempdir().unwrap();
        let target = sym_root.path().join("real.exe");
        file(&target);
        let sym_dir = sym_root.path().join("Symlinked");
        std::fs::create_dir_all(&sym_dir).unwrap();
        let alias = sym_dir.join("WorkBuddyAI.exe");
        std::os::unix::fs::symlink(&target, &alias).unwrap();
        let snapshot = Snapshot {
            workbuddy_ai_locations: vec![sym_dir],
            ..Snapshot::default()
        };
        assert!(registered_executables("workbuddy-ai", &snapshot).is_empty());
    }
}

#[test]
fn qwen_code_desktop_is_detected_without_matching_consumer_qwen_app() {
    for (folder, executable) in [
        ("Qwen Code Desktop", "qwen-code-desktop.exe"),
        ("Qwen Code Desktop", "Qwen Code Desktop.exe"),
        ("Qwen Code", "qwen-code-desktop.exe"),
    ] {
        let local = tempfile::tempdir().unwrap();
        let snapshot = Snapshot {
            local: Some(local.path().into()),
            ..Snapshot::default()
        };
        assert!(detect("qwen", &snapshot).is_none());
        file(&local.path().join(folder).join(executable));
        assert!(
            detect("qwen", &snapshot).is_some(),
            "{folder}/{executable} should detect qwen"
        );
    }

    for display_name in [
        "Qwen Code Desktop",
        "Qwen Code Desktop 0.28.4",
        "Qwen Code Desktop (User)",
        "Qwen Code (x64)",
    ] {
        let root = tempfile::tempdir().unwrap();
        let install_dir = root.path().join("Custom").join("QwenCodeDesktop");
        let exe = install_dir.join("qwen-code-desktop.exe");
        file(&exe);
        let snapshot = Snapshot {
            registrations: vec![Registration {
                name: display_name.into(),
                location: install_dir.to_string_lossy().into_owned(),
                version: "0.28.4".into(),
                ..Registration::default()
            }],
            ..Snapshot::default()
        };
        assert_eq!(
            detect("qwen", &snapshot)
                .and_then(|install| install.version)
                .as_deref(),
            Some("0.28.4"),
            "{display_name} should detect qwen"
        );
    }

    for invalid_name in ["Qwen", "Qwen 1.0.3", "Qwen Studio", "Qwen Chat"] {
        assert!(
            !registration_matches("qwen", invalid_name),
            "consumer name {invalid_name} must not match qwen"
        );
    }

    let root = tempfile::tempdir().unwrap();
    let consumer_dir = root.path().join("D_install").join("qwen");
    file(&consumer_dir.join("Qwen.exe"));
    let consumer_snapshot = Snapshot {
        registrations: vec![Registration {
            name: "Qwen".into(),
            icon: format!("\"{}\",0", consumer_dir.join("Qwen.exe").display()),
            uninstall: format!(
                "\"{}\" /allusers",
                consumer_dir.join("Uninstall Qwen.exe").display()
            ),
            version: "1.0.3".into(),
            ..Registration::default()
        }],
        ..Snapshot::default()
    };
    assert!(detect("qwen", &consumer_snapshot).is_none());
    assert!(registered_executables("qwen", &consumer_snapshot).is_empty());
}

#[test]
fn nsis_fallback_registrations_detect_qoder_cn_qwen_code_and_deepseek_without_cross_matching() {
    let root = tempfile::tempdir().unwrap();
    let qoder_dir = root.path().join("Custom").join("Qoder CN");
    let qoder_exe = qoder_dir.join("Qoder CN.exe");
    file(&qoder_exe);

    let qwen_dir = root.path().join("Custom").join("Qwen Code Desktop");
    let qwen_exe = qwen_dir.join("qwen-code-desktop.exe");
    file(&qwen_exe);

    let deepseek_dir = root.path().join("Custom").join("DeepSeek Harness");
    let deepseek_exe = deepseek_dir.join("DeepSeek Harness.exe");
    file(&deepseek_exe);

    let mut invalid = Snapshot::default();
    invalid.collect_nsis_registrations(|_, _| Some("relative/path".into()));
    invalid.collect_nsis_registrations(|_, _| Some("   ".into()));
    assert!(invalid.registrations.is_empty());

    let mut snapshot = Snapshot::default();
    snapshot.collect_nsis_registrations(|key, field| {
        assert_eq!(field, "InstallLocation");
        match key {
            r"Software\f160a86b-5726-553b-9fff-d78743c4373f" => {
                Some(format!("  \"{}\"  ", qoder_dir.display()))
            }
            r"Software\821b18a9-7c63-5bb4-9e20-51ba63d5ecc3" => {
                Some(format!("\"{}\"", qwen_dir.display()))
            }
            r"Software\1bf39983-50d0-5fe0-9ef4-cece76f67c5e" => {
                Some(deepseek_dir.to_string_lossy().into_owned())
            }
            _ => None,
        }
    });

    assert!(detect("qoder", &snapshot).is_some());
    assert!(detect("qwen", &snapshot).is_some());
    assert!(detect("deepseek-harness", &snapshot).is_some());
    assert_eq!(
        registered_executables("qoder", &snapshot),
        vec![qoder_exe.clone()]
    );
    assert_eq!(registered_executables("qwen", &snapshot), vec![qwen_exe]);
    assert_eq!(
        registered_executables("deepseek-harness", &snapshot),
        vec![deepseek_exe]
    );

    // Uninstall entry placed ahead of NSIS fallback retains DisplayVersion.
    let mut versioned = Snapshot {
        registrations: vec![Registration {
            name: "Qoder CN".into(),
            location: qoder_dir.to_string_lossy().into_owned(),
            version: "0.5.21".into(),
            ..Registration::default()
        }],
        ..Snapshot::default()
    };
    versioned.collect_nsis_registrations(|key, _| {
        (key == r"Software\f160a86b-5726-553b-9fff-d78743c4373f")
            .then(|| qoder_dir.to_string_lossy().into_owned())
    });
    assert_eq!(
        detect("qoder", &versioned)
            .and_then(|install| install.version)
            .as_deref(),
        Some("0.5.21")
    );

    // International Qoder.exe or consumer Qwen.exe in those directories must not match.
    let wrong_root = tempfile::tempdir().unwrap();
    let intl_qoder_dir = wrong_root.path().join("Qoder");
    file(&intl_qoder_dir.join("Qoder.exe"));
    let consumer_qwen_dir = wrong_root.path().join("Qwen");
    file(&consumer_qwen_dir.join("Qwen.exe"));
    let mut wrong_snapshot = Snapshot::default();
    wrong_snapshot.collect_nsis_registrations(|key, _| match key {
        r"Software\f160a86b-5726-553b-9fff-d78743c4373f" => {
            Some(intl_qoder_dir.to_string_lossy().into_owned())
        }
        r"Software\821b18a9-7c63-5bb4-9e20-51ba63d5ecc3" => {
            Some(consumer_qwen_dir.to_string_lossy().into_owned())
        }
        _ => None,
    });
    assert!(detect("qoder", &wrong_snapshot).is_none());
    assert!(detect("qwen", &wrong_snapshot).is_none());
}

#[test]
fn doubaowork_detects_application_subdir_local_appdata_and_chinese_registrations() {
    // 1. Default %LOCALAPPDATA%\DoubaoWork\Application\DoubaoWork.exe
    let local_root = tempfile::tempdir().unwrap();
    let local_app_exe = local_root
        .path()
        .join("DoubaoWork")
        .join("Application")
        .join("DoubaoWork.exe");
    let local_snapshot = Snapshot {
        local: Some(local_root.path().into()),
        ..Snapshot::default()
    };
    assert!(detect("doubaowork", &local_snapshot).is_none());
    file(&local_app_exe);
    assert!(detect("doubaowork", &local_snapshot).is_some());

    // 2. Flat %LOCALAPPDATA%\DoubaoWork\DoubaoWork.exe and %ProgramFiles%\DoubaoWork\Application\DoubaoWork.exe
    let local_flat = tempfile::tempdir().unwrap();
    file(&local_flat.path().join("DoubaoWork").join("DoubaoWork.exe"));
    assert!(detect(
        "doubaowork",
        &Snapshot {
            local: Some(local_flat.path().into()),
            ..Snapshot::default()
        }
    )
    .is_some());

    let program_files = tempfile::tempdir().unwrap();
    file(
        &program_files
            .path()
            .join("DoubaoWork")
            .join("Application")
            .join("DoubaoWork.exe"),
    );
    assert!(detect(
        "doubaowork",
        &Snapshot {
            roots: vec![program_files.path().into()],
            ..Snapshot::default()
        }
    )
    .is_some());

    // 3. Chinese/English Uninstall registrations with Application subdir and icon-index quoting
    let custom_root = tempfile::tempdir().unwrap();
    let install_dir = custom_root.path().join("D_Install").join("DoubaoWork");
    let app_dir = install_dir.join("Application");
    let exe_path = app_dir.join("DoubaoWork.exe");
    file(&exe_path);

    for display_name in [
        "豆包工作",
        "豆包工作 2.39.13",
        "豆包工作：你的工作型 AI 助手",
        "豆包工作版",
        "DoubaoWork",
        "DoubaoWork 2.39.13 (User)",
        "Doubao Work",
        "Doubao-Work (x64)",
    ] {
        for record in [
            Registration {
                name: display_name.into(),
                location: install_dir.to_string_lossy().into_owned(),
                version: "2.39.13".into(),
                ..Registration::default()
            },
            Registration {
                name: display_name.into(),
                icon: format!("\"{}\",0", exe_path.display()),
                version: "2.39.13".into(),
                ..Registration::default()
            },
            Registration {
                name: display_name.into(),
                icon: format!("\"{},0\"", exe_path.display()),
                version: "2.39.13".into(),
                ..Registration::default()
            },
            Registration {
                name: display_name.into(),
                icon: format!("{},0", exe_path.display()),
                version: "2.39.13".into(),
                ..Registration::default()
            },
            Registration {
                name: display_name.into(),
                uninstall: format!(
                    "\"{}\" --command=run_uninstall",
                    install_dir.join("uninstall.exe").display()
                ),
                version: "2.39.13".into(),
                ..Registration::default()
            },
        ] {
            let snapshot = Snapshot {
                registrations: vec![record],
                ..Snapshot::default()
            };
            let detected = detect("doubaowork", &snapshot)
                .unwrap_or_else(|| panic!("doubaowork should match registration {display_name}"));
            assert_eq!(detected.version.as_deref(), Some("2.39.13"));
            assert_eq!(
                registered_executables("doubaowork", &snapshot),
                vec![exe_path.clone()],
                "doubaowork registered_executables for {display_name}"
            );
        }
    }

    // 4. Reject standard consumer Doubao app and stale registrations
    for invalid_name in [
        "豆包",
        "豆包 1.5.0",
        "Doubao",
        "Doubao 1.5.0",
        "Doubao Chat",
    ] {
        assert!(
            !registration_matches("doubaowork", invalid_name),
            "doubaowork must reject consumer name {invalid_name}"
        );
    }

    let consumer_root = tempfile::tempdir().unwrap();
    let consumer_dir = consumer_root.path().join("Doubao").join("Application");
    file(&consumer_dir.join("Doubao.exe"));
    let consumer_snapshot = Snapshot {
        local: Some(consumer_root.path().into()),
        roots: vec![consumer_root.path().into()],
        registrations: vec![Registration {
            name: "豆包".into(),
            location: consumer_dir.to_string_lossy().into_owned(),
            icon: format!("\"{}\",0", consumer_dir.join("Doubao.exe").display()),
            version: "1.5.0".into(),
            ..Registration::default()
        }],
        ..Snapshot::default()
    };
    assert!(detect("doubaowork", &consumer_snapshot).is_none());
    assert!(registered_executables("doubaowork", &consumer_snapshot).is_empty());

    let missing_dir = tempfile::tempdir().unwrap();
    let stale_snapshot = Snapshot {
        registrations: vec![Registration {
            name: "豆包工作".into(),
            location: missing_dir.path().to_string_lossy().into_owned(),
            version: "2.39.13".into(),
            ..Registration::default()
        }],
        ..Snapshot::default()
    };
    assert!(detect("doubaowork", &stale_snapshot).is_none());
}
