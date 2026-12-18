//! A private directory on the same volume permits atomic, no-replace moves in both directions.
use super::*;
use std::path::Component;

const DIRECTORY: &str = ".varyai-session-trash";

#[derive(Serialize, Deserialize)]
pub(crate) struct Manifest {
    #[serde(default)]
    pub task_scope: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(rename = "desktop_card")]
    pub(crate) archive: Option<archive::Archive>,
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
    let device = store(&varyai_backend::config::get_device_config_dir())?;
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

// A completed recovery may have removed its directory before the final index write.
// Check both storage locations and propagate access errors or ambiguous ownership.
pub(super) fn legacy_bin(home: &Dir, key: &str) -> Result<Option<Dir>> {
    let device = store(&varyai_backend::config::get_device_config_dir())?;
    let mut found = None;
    for (base, name) in [(&device, "session-history-trash"), (home, DIRECTORY)] {
        if !exists(base, Path::new(name))? {
            continue;
        }
        let parent = directory(base, Path::new(name), false)?;
        if exists(&parent, Path::new(key))? {
            if found.is_some() {
                return Err(STALE);
            }
            found = Some(directory(&parent, Path::new(key), false)?);
        }
    }
    Ok(found)
}

pub(super) fn remove_bin(home: &Dir, key: &str) -> Result<()> {
    let device = store(&varyai_backend::config::get_device_config_dir())?;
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

pub(crate) fn open_regular_at(home: &Dir, rel: &Path) -> Result<cap_std::fs::File> {
    let (dir, name) = parent(home, rel)?;
    sources::pi::regular(&dir, Path::new(&name))
}

pub(crate) fn parent(home: &Dir, path: &Path) -> Result<(Dir, String)> {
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

pub(crate) fn open_subdir(home: &Dir, rel: &Path) -> Result<Dir> {
    let mut dir = home.try_clone().map_err(|_| FAILED)?;
    for c in rel.components() {
        let Component::Normal(name) = c else {
            return Err(STALE);
        };
        dir = directory(&dir, Path::new(name), false)?;
    }
    Ok(dir)
}

pub(crate) fn exists(dir: &Dir, path: &Path) -> Result<bool> {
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
    let adapter = super::adapter(agent);
    if adapter.is_vary_only() {
        return Err(UNSUPPORTED);
    }
    let ctx = crate::plugin::TrashPlanContext {
        agent,
        home,
        root,
        file: f,
    };
    let planned = adapter.plan_artifacts(&ctx)?;
    let mut budget = 100_000;
    for path in &planned.paths {
        let (dir, name) = parent(home, path)?;
        check_idle(&dir, Path::new(&name), &mut budget)?;
    }
    Ok(Manifest {
        archive: planned.archive.map(|a| a.0),
        workbuddy: None,
        qoder: None,
        task_scope: String::new(),
        catalogs: planned.catalogs.into_iter().map(|c| c.0).collect(),
        title: row.title,
        project: row.project,
        paths: planned.paths,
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

pub(crate) fn purge_recreated_identical_paths(
    home: &Dir,
    bin: &Dir,
    plan: &Manifest,
    matches: impl Fn(&Path) -> bool,
) -> Result<()> {
    for (i, path) in plan.paths.iter().enumerate() {
        if !matches(path) {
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

pub(super) fn transfer(
    home: &Dir,
    bin: &Dir,
    plan: &Manifest,
    restore: bool,
    allow_recreated_identical: impl Fn(&Path) -> bool,
) -> Result<()> {
    let mut moves = Vec::new();
    for (i, path) in plan.paths.iter().enumerate() {
        let slot = format!("item-{i}");
        let (dir, name) = parent_dir(home, path, restore && exists(bin, Path::new(&slot))?)?;
        let source = exists(&dir, Path::new(&name))?;
        let stored = exists(bin, Path::new(&slot))?;
        if restore && source && stored && allow_recreated_identical(path) {
            // A native restart can recreate a derived cache while its session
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
