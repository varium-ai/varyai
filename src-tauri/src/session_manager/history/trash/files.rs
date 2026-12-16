//! A private directory on the same volume permits atomic, no-replace moves in both directions.
use super::*;
use std::path::Component;

const DIRECTORY: &str = ".varyai-session-trash";

#[derive(Serialize, Deserialize)]
pub(super) struct Manifest {
    #[serde(default)]
    pub task_scope: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(rename = "desktop_card")]
    pub(super) archive: Option<archive::Archive>,
    pub title: Option<String>,
    pub project: Option<String>,
    pub paths: Vec<PathBuf>,
    #[serde(default)]
    pub catalogs: Vec<catalog::Catalog>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workbuddy: Option<workbuddy::Native>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qoder: Option<super::qoder::Native>,
}

fn directory(parent: &Dir, name: &Path, create: bool) -> Result<Dir> {
    if !matches!(
        name.components().collect::<Vec<_>>().as_slice(),
        [Component::Normal(_)]
    ) {
        return Err(STALE);
    }
    if create
        && parent
            .symlink_metadata(name)
            .is_err_and(|e| e.kind() == ErrorKind::NotFound)
    {
        match handoff::pi::create_directory(parent, name) {
            Ok(()) => (),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => (),
            Err(_) => return Err(FAILED),
        }
    }
    sources::pi::child(parent, name)
}

fn bin_parent(home: &Dir, key: &str, create: bool) -> Result<Dir> {
    let device = store(&crate::config::get_device_config_dir())?;
    let central = directory(&device, Path::new("session-history-trash"), create)?;
    if central.symlink_metadata(key).is_ok() {
        return Ok(central);
    }
    if !create {
        return directory(home, Path::new(DIRECTORY), false);
    }
    // Try the central bin first. Test the volume boundary with an empty private file.
    let local = directory(home, Path::new(DIRECTORY), true)?;
    let probe = format!(".probe-{key}");
    let file = local
        .open_with(
            &probe,
            cap_std::fs::OpenOptions::new().write(true).create_new(true),
        )
        .map_err(|_| FAILED)?;
    drop(file);
    if handoff::grok::publish(&local, &probe, &central, &probe).is_ok() {
        central.remove_file(probe).map_err(|_| FAILED)?;
        Ok(central)
    } else {
        local.remove_file(probe).map_err(|_| FAILED)?;
        Ok(local)
    }
}

pub(super) fn bin(home: &Dir, key: &str, create: bool) -> Result<Dir> {
    let parent = bin_parent(home, key, create)?;
    directory(&parent, Path::new(key), create)
}

pub(super) fn remove_bin(home: &Dir, key: &str) -> Result<()> {
    let device = store(&crate::config::get_device_config_dir())?;
    for (base, name) in [(&device, "session-history-trash"), (home, DIRECTORY)] {
        match base.symlink_metadata(name) {
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            Ok(m) if m.is_dir() => (),
            _ => return Err(STALE),
        }
        let parent = directory(base, Path::new(name), false)?;
        match parent.remove_dir_all(key) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            Err(_) => return Err(FAILED),
        }
    }
    Ok(())
}

pub(in crate::session_manager::history) fn parent(
    home: &Dir,
    path: &Path,
) -> Result<(Dir, String)> {
    parent_dir(home, path, false)
}

fn parent_dir(home: &Dir, path: &Path, create: bool) -> Result<(Dir, String)> {
    let mut dir = home.try_clone().map_err(|_| FAILED)?;
    for c in path.parent().ok_or(STALE)?.components() {
        let Component::Normal(name) = c else {
            return Err(STALE);
        };
        dir = directory(&dir, Path::new(name), create)?;
    }
    let name = path.file_name().and_then(|n| n.to_str()).ok_or(STALE)?;
    Ok((dir, name.into()))
}

pub(in crate::session_manager::history) fn exists(dir: &Dir, path: &Path) -> Result<bool> {
    match dir.symlink_metadata(path) {
        Ok(m) if m.is_file() || m.is_dir() => Ok(true),
        Ok(_) => Err(STALE),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(_) => Err(FAILED),
    }
}

pub(super) fn check_idle(dir: &Dir, path: &Path, budget: &mut usize) -> Result<()> {
    if *budget == 0 {
        return Err("sessionHistory.limit");
    }
    *budget -= 1;
    let meta = dir.symlink_metadata(path).map_err(|_| STALE)?;
    if !meta.is_file() && !meta.is_dir() {
        return Err(STALE);
    }
    if now().saturating_sub(sources::pi::modified(&meta)) < 60 {
        return Err("sessionHistory.nativeActive");
    }
    if meta.is_dir() {
        let child = directory(dir, path, false)?;
        for item in child.entries().map_err(|_| FAILED)? {
            check_idle(
                &child,
                item.map_err(|_| FAILED)?.file_name().as_ref(),
                budget,
            )?;
        }
    }
    Ok(())
}

pub(super) fn plan(
    home: &Dir,
    root: &Path,
    agent: Agent,
    f: &FileEntry,
    row: Row,
) -> Result<Manifest> {
    let mut paths = Vec::new();
    let mut ids = Vec::new();
    let mut archive = None;
    let mut workbuddy = None;
    if agent == Agent::Hermes && super::effect(agent, root, f) != super::Effect::NativeRecycle {
        return Err(STALE);
    }
    if matches!(agent, Agent::Workbuddy | Agent::WorkbuddyAi) {
        workbuddy = Some(super::workbuddy::capture(root, &f.id)?);
    } else if agent == Agent::Opencode {
        paths = sources::opencode::recycle_paths(root, home, f)?;
    } else if agent == Agent::ClaudeDesktop {
        let (owned, card) = claude_desktop::artifacts(home, f)?;
        paths = owned;
        archive = card.map(archive::Archive::Claude);
    } else if agent == Agent::Kimi {
        (paths, archive) = archive::Archive::kimi(home, f)?;
    } else if agent != Agent::Zcode {
        let logical = compression::logical(&f.path);
        let parent = logical.parent().ok_or(STALE)?;
        let id = &f.id;
        if Path::new(id).file_name().and_then(|n| n.to_str()) != Some(id)
            || id.contains(['/', '\\', ':'])
        {
            return Err(STALE);
        }
        let family = if agent == Agent::Codex {
            codex::owned(home, root, f)?
        } else if matches!(agent, Agent::DeepseekHarness | Agent::Grok) {
            family::owned(home, root, agent, f)?
        } else {
            vec![(id.clone(), f.path.clone())]
        };
        let mut optional = Vec::new();
        for (member, path) in &family {
            paths.push(path.clone());
            if agent == Agent::DeepseekHarness {
                optional.push(
                    Path::new("storages/session_projcache/sessions").join(format!("{member}.json")),
                );
            }
            if !matches!(agent, Agent::DeepseekHarness | Agent::Grok | Agent::Codex) {
                for suffix in ["", ".gz", ".zst", ".zstd"] {
                    let mut name = compression::logical(path).as_os_str().to_owned();
                    name.push(suffix);
                    let twin = PathBuf::from(name);
                    if twin != *path {
                        optional.push(twin);
                    }
                }
            }
        }
        ids = family.into_iter().map(|(id, _)| id).collect();
        ids.sort();
        ids.dedup();
        if matches!(
            agent,
            Agent::Claude
                | Agent::Omp
                | Agent::Qoder
                | Agent::Workbuddy
                | Agent::WorkbuddyAi
                | Agent::Qwen
        ) {
            optional.push(logical.with_extension(""));
        }
        if agent == Agent::Claude {
            optional.extend([
                Path::new("file-history").join(id),
                Path::new("session-env").join(id),
            ]);
            if exists(home, Path::new("todos"))? {
                let todos = directory(home, Path::new("todos"), false)?;
                for entry in todos.entries().map_err(|_| FAILED)? {
                    let name = entry.map_err(|_| FAILED)?.file_name();
                    if name
                        .to_str()
                        .is_some_and(|s| s.starts_with(&format!("{id}-")) && s.ends_with(".json"))
                    {
                        optional.push(Path::new("todos").join(name));
                    }
                }
            }
        }
        if agent == Agent::Qwen {
            for suffix in ["title.json", "worktree.json", "pr.json", "ledger.jsonl"] {
                optional.push(parent.join(format!("{id}.{suffix}")));
            }
            for suffix in ["lock", "maintenance"] {
                let name = format!("{id}.jsonl.{suffix}");
                if exists(home, &parent.join(name))? {
                    return Err("sessionHistory.nativeActive");
                }
            }
        }
        if agent == Agent::Gemini {
            let project = parent.parent().ok_or(STALE)?;
            optional.push(project.join("logs").join(format!("session-{id}.jsonl")));
            optional.push(project.join("tool-outputs").join(format!("session-{id}")));
            if canonical_id(id) {
                let subdir = parent.join(id);
                if exists(home, &subdir)? {
                    let (dir, name) = self::parent(home, &subdir)?;
                    let children = directory(&dir, Path::new(&name), false)?;
                    for entry in children.entries().map_err(|_| FAILED)?.take(100_001) {
                        let entry = entry.map_err(|_| FAILED)?;
                        let filename = PathBuf::from(entry.file_name());
                        if entry.file_type().map_err(|_| FAILED)?.is_file()
                            && matches!(
                                filename.extension().and_then(|n| n.to_str()),
                                Some("json" | "jsonl")
                            )
                        {
                            if let Some(child) = filename
                                .file_stem()
                                .and_then(|n| n.to_str())
                                .filter(|s| canonical_id(s))
                            {
                                optional.push(
                                    project.join("logs").join(format!("session-{child}.jsonl")),
                                );
                                optional.push(
                                    project
                                        .join("tool-outputs")
                                        .join(format!("session-{child}")),
                                );
                                optional.push(project.join(child));
                            }
                        }
                    }
                    optional.push(subdir);
                }
                optional.push(project.join(id));
            }
        }
        for path in optional {
            if exists(home, &path)? && !paths.contains(&path) {
                paths.push(path);
            }
        }
    }
    let mut budget = 100_000;
    for path in &paths {
        let (dir, name) = parent(home, path)?;
        check_idle(&dir, Path::new(&name), &mut budget)?;
    }
    let qoder = if agent == Agent::Qoder {
        let native = super::qoder::capture(root, &f.id, row.project.as_deref().ok_or(STALE)?)?;
        native.run("probe", false)?;
        Some(native)
    } else {
        None
    };
    Ok(Manifest {
        archive,
        workbuddy,
        qoder,
        task_scope: if agent == Agent::Zcode {
            zcode::scope(root, &f.id)?
        } else {
            String::new()
        },
        catalogs: catalog::capture(agent, root, &ids)?,
        title: row.title,
        project: row.project,
        paths,
    })
}

pub(super) fn all_at_source(home: &Dir, plan: &Manifest) -> bool {
    plan.paths
        .iter()
        .all(|p| parent(home, p).and_then(|(dir, name)| exists(&dir, Path::new(&name))) == Ok(true))
}

pub(super) fn require_staged(bin: &Dir, plan: &Manifest) -> Result<()> {
    for i in 0..plan.paths.len() {
        if !exists(bin, Path::new(&format!("item-{i}")))? {
            return Err(STALE);
        }
    }
    Ok(())
}

pub(super) fn purge_recreated_projection_cache(
    home: &Dir,
    bin: &Dir,
    plan: &Manifest,
) -> Result<()> {
    for (i, path) in plan.paths.iter().enumerate() {
        if path.parent() != Some(Path::new("storages/session_projcache/sessions"))
            || !path.extension().is_some_and(|ext| ext == "json")
        {
            continue;
        }
        let (dir, name) = parent(home, path)?;
        let staged = format!("recreated-{i}");
        if exists(&dir, Path::new(&name))? {
            handoff::grok::publish(&dir, &name, bin, &staged)?;
        }
        if !exists(bin, Path::new(&staged))? {
            continue;
        }
        let original = format!("item-{i}");
        let same: Result<bool> = (|| {
            let left = sources::pi::regular(bin, Path::new(&original))?;
            let right = sources::pi::regular(bin, Path::new(&staged))?;
            let (left, left_whole) = compression::prefix(left, Path::new(&original), 1 << 20)?;
            let (right, right_whole) = compression::prefix(right, Path::new(&staged), 1 << 20)?;
            Ok(left_whole && right_whole && left == right)
        })();
        if same != Ok(true) {
            handoff::grok::publish(bin, &staged, &dir, &name)?;
            return Err(STALE);
        }
        bin.remove_file(&staged).map_err(|_| FAILED)?;
    }
    Ok(())
}

pub(super) fn transfer(home: &Dir, bin: &Dir, plan: &Manifest, restore: bool) -> Result<()> {
    let mut moves = Vec::new();
    for (i, path) in plan.paths.iter().enumerate() {
        let slot = format!("item-{i}");
        let (dir, name) = parent_dir(home, path, restore && exists(bin, Path::new(&slot))?)?;
        let source = exists(&dir, Path::new(&name))?;
        let stored = exists(bin, Path::new(&slot))?;
        if restore
            && source
            && stored
            && path.parent() == Some(Path::new("storages/session_projcache/sessions"))
            && path.extension().is_some_and(|ext| ext == "json")
        {
            // A native restart can recreate this derived cache while its session
            // is recycled. Keep it only when both regular files match exactly.
            let left = sources::pi::regular(&dir, Path::new(&name))?;
            let right = sources::pi::regular(bin, Path::new(&slot))?;
            let (left, left_whole) = compression::prefix(left, path, 1 << 20)?;
            let (right, right_whole) = compression::prefix(right, Path::new(&slot), 1 << 20)?;
            if left_whole && right_whole && left == right {
                continue;
            }
        }
        if source == stored {
            return Err(STALE);
        }
        if source == restore {
            continue;
        } // A previously interrupted operation already moved it.
        moves.push((dir, name, slot));
    }
    let move_one = |(dir, name, slot): &(Dir, String, String), restore| {
        if restore {
            handoff::grok::publish(bin, slot, dir, name)
        } else {
            handoff::grok::publish(dir, name, bin, slot)
        }
    };
    for (i, item) in moves.iter().enumerate() {
        if let Err(e) = move_one(item, restore) {
            for back in moves[..i].iter().rev() {
                move_one(back, !restore)?;
            }
            return Err(e);
        }
    }
    Ok(())
}

pub(super) fn save(bin: &Dir, plan: &Manifest) -> Result<String> {
    use std::io::Write;
    let bytes = serde_json::to_vec(plan).map_err(|_| FAILED)?;
    let mut file = bin
        .open_with(
            "manifest.json",
            cap_std::fs::OpenOptions::new().write(true).create_new(true),
        )
        .map_err(|_| FAILED)?;
    file.write_all(&bytes)
        .and_then(|_| file.sync_all())
        .map_err(|_| FAILED)?;
    Ok(digest(&bytes))
}
pub(super) fn read(bin: &Dir, hash: &str) -> Result<Manifest> {
    let bytes = bin.read("manifest.json").map_err(|_| FAILED)?;
    if digest(&bytes) != hash {
        return Err(STALE);
    }
    serde_json::from_slice(&bytes).map_err(|_| FAILED)
}
