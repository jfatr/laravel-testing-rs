//! The test programs that Cargo leaves behind. Each choice of test files is another set of dependencies, so another
//! hash and another program of hundreds of MB, and Cargo deletes none.
use std::fs;
use std::path::{Path, PathBuf};

/// The package and the test of `suite rust`.
const PACKAGE: &str = "laravel-test-rust-backend";
const TEST: &str = "suite-";
/// This choice and the one before, for whoever goes back and forth between two.
const KEPT: usize = 2;

/// Removes the programs of earlier choices but the last ones used, after a build that worked. The caller holds the
/// lock of the run: no other one has a program of this folder open.
pub(super) fn clean(target: &Path, program: &Path) {
    // `CARGO_BUILD_BUILD_DIR` may put the programs of several projects in one folder, and those are not ours.
    let (Ok(target), Ok(program)) = (target.canonicalize(), program.canonicalize()) else {
        return;
    };
    if !program.starts_with(&target) {
        return;
    }
    let Some(own) = hash(&program) else { return };
    let used = target.join("programs.txt");
    let known = fs::read_to_string(&used).unwrap_or_default();
    let known: Vec<&str> = known.lines().collect();
    let mut others = programs(&program);
    others.retain(|(name, _)| *name != own);
    // The last used first; then those of before there was a list, the last built first.
    others.sort_by_cached_key(|(name, path)| {
        let built = fs::metadata(path).and_then(|file| file.modified()).ok();
        (
            known
                .iter()
                .position(|known| known == name)
                .unwrap_or(usize::MAX),
            std::cmp::Reverse(built),
        )
    });
    let old = others.split_off(others.len().min(KEPT - 1));
    let list = std::iter::once(own).chain(others.into_iter().map(|(name, _)| name));
    let _ = fs::write(&used, list.collect::<Vec<_>>().join("\n"));
    for (name, path) in old {
        if let Err(error) = remove(&name, &path) {
            eprintln!("Cannot remove the old {}: {error}", path.display());
        }
    }
}

/// The hash in the name of a program of `suite rust`: `suite-87caa90e358c4940`.
fn hash(program: &Path) -> Option<String> {
    let name = program.file_name()?.to_str()?;
    let name = name.strip_suffix(std::env::consts::EXE_SUFFIX)?;
    let hash = name.strip_prefix(TEST)?;
    (hash.len() == 16 && hash.bytes().all(|byte| byte.is_ascii_hexdigit())).then(|| hash.to_owned())
}

/// The programs in the place of this one: `build/PACKAGE/HASH/out/suite-HASH`, or `deps/suite-HASH` in an older Cargo.
fn programs(program: &Path) -> Vec<(String, PathBuf)> {
    let entries = |dir: &Path| fs::read_dir(dir).into_iter().flatten().flatten();
    let paths: Vec<PathBuf> = match of_package(program) {
        Some(package) => entries(package)
            .filter_map(|entry| {
                let name = format!(
                    "out/{TEST}{}{}",
                    entry.file_name().to_str()?,
                    std::env::consts::EXE_SUFFIX
                );
                Some(entry.path().join(name))
            })
            .collect(),
        None => program
            .parent()
            .map(|dir| entries(dir).map(|entry| entry.path()).collect())
            .unwrap_or_default(),
    };
    paths
        .into_iter()
        .filter(|path| path.is_file())
        .filter_map(|path| Some((hash(&path)?, path)))
        .collect()
}

/// The folder with one folder for each hash of the package.
fn of_package(program: &Path) -> Option<&Path> {
    let package = program.parent()?.parent()?.parent()?;
    package.ends_with(PACKAGE).then_some(package)
}

/// All that Cargo keeps of a program, so that a build of that choice starts from nothing: first what says that it is good.
fn remove(name: &str, program: &Path) -> std::io::Result<()> {
    if of_package(program).is_some() {
        let Some(folder) = program.parent().and_then(Path::parent) else {
            return Ok(());
        };
        remove_folder(&folder.join("fingerprint"))?;
        return remove_folder(folder);
    }
    let Some(deps) = program.parent() else {
        return Ok(());
    };
    if let Some(profile) = deps.parent() {
        remove_folder(
            &profile
                .join(".fingerprint")
                .join(format!("{PACKAGE}-{name}")),
        )?;
    }
    let files = format!("{TEST}{name}");
    for entry in fs::read_dir(deps)?.flatten() {
        let is_its = entry
            .file_name()
            .to_str()
            .and_then(|file| file.strip_prefix(&files))
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'));
        if !is_its {
            continue;
        }
        if entry.file_type()?.is_dir() {
            fs::remove_dir_all(entry.path())?;
        } else {
            fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

fn remove_folder(folder: &Path) -> std::io::Result<()> {
    match fs::remove_dir_all(folder) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    /// `suite-` and a hash of only this digit, built this many minutes ago.
    fn program(dir: &Path, digit: char, minutes: u64) -> PathBuf {
        let hash = digit.to_string().repeat(16);
        let out = if dir.ends_with(PACKAGE) {
            fs::create_dir_all(dir.join(&hash).join("fingerprint")).unwrap();
            dir.join(&hash).join("out")
        } else {
            let known = dir.parent().unwrap().join(".fingerprint");
            fs::create_dir_all(known.join(format!("{PACKAGE}-{hash}"))).unwrap();
            fs::create_dir_all(dir).unwrap();
            fs::write(dir.join(format!("{TEST}{hash}.d")), "").unwrap();
            dir.to_owned()
        };
        fs::create_dir_all(&out).unwrap();
        let path = out.join(format!("{TEST}{hash}{}", std::env::consts::EXE_SUFFIX));
        let file = fs::File::create(&path).unwrap();
        file.set_modified(SystemTime::now() - Duration::from_secs(60 * minutes))
            .unwrap();
        path
    }

    fn left(all: &[&PathBuf]) -> Vec<bool> {
        all.iter().map(|path| path.exists()).collect()
    }

    #[test]
    fn the_last_two_programs_used_stay() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("target");
        for place in ["debug/build/laravel-test-rust-backend", "old/debug/deps"] {
            let place = target.join(place);
            let _ = fs::remove_file(target.join("programs.txt"));
            let [a, b, c] = [('a', 30), ('b', 20), ('c', 10)]
                .map(|(digit, minutes)| program(&place, digit, minutes));
            clean(&target, &b);
            assert_eq!(left(&[&a, &b, &c]), [false, true, true]);
            // Used again, and nothing built: it is the last one all the same.
            let d = program(&place, 'd', 0);
            clean(&target, &c);
            clean(&target, &b);
            assert_eq!(left(&[&b, &c, &d]), [true, true, false]);
            let e = program(&place, 'e', 0);
            clean(&target, &e);
            assert_eq!(left(&[&b, &c, &e]), [true, false, true]);
            // Nothing says that a removed one is still good.
            let gone = "c".repeat(16);
            let known = place.parent().unwrap().join(".fingerprint");
            assert!(!known.join(format!("{PACKAGE}-{gone}")).exists());
            assert!(!place.join(&gone).exists());
            assert!(!place.join(format!("{TEST}{gone}.d")).exists());
        }
    }

    #[test]
    fn what_is_not_a_program_of_this_folder_stays() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("target");
        let place = target.join("debug/build").join(PACKAGE);
        let own = program(&place, 'a', 0);
        let last = program(&place, 'b', 1);
        // The library of the same package, another package, and a test of the project.
        let library = place.join("c".repeat(16)).join("out/liblaravel.rlib");
        let package = target.join("debug/build/app/dddddddddddddddd/out/suite-dddddddddddddddd");
        let named = place.join("notes/out/suite-notes");
        for path in [&library, &package, &named] {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "").unwrap();
        }
        clean(&target, &own);
        assert_eq!(left(&[&own, &last, &library, &package, &named]), [true; 5]);
        // A folder that other projects build in too.
        let shared = dir.path().join("shared").join(PACKAGE);
        let all = ['a', 'b', 'c', 'd'].map(|digit| program(&shared, digit, 5));
        clean(&target, &all[0]);
        assert_eq!(left(&all.each_ref()), [true; 4]);
    }
}
