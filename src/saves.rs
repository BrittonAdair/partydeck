//! Copies game saves between PartyDeck profiles and the normal Steam save location.
//!
//! Both sides are a Windows user folder ("AppData", "Documents", ...): Steam keeps one per game
//! in compatdata, PartyDeck keeps one per profile in "windata". Steam Cloud leaves a
//! steam_autocloud.vdf marker in each folder it syncs, which tells us where a game's saves are.
//!
//! Everything a copy replaces is backed up first, and can be put back with `undo_last`.

use std::error::Error;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::handler::Handler;
use crate::paths::*;
use crate::util::walk_dir;

type Res<T> = Result<T, Box<dyn Error>>;

const MARKER: &str = "steam_autocloud.vdf";
/// A 64-bit Steam ID is this plus the account number
const STEAM64_BASE: u64 = 76561197960265728;

#[derive(Clone, Copy, PartialEq)]
pub enum Direction {
    FromSteam,
    ToSteam,
}

/// One side of a copy: a Windows user folder and the account number games see there
struct Side {
    user_dir: PathBuf,
    account: u64,
}

/// Describes a backup, saved next to the files as backup.json
#[derive(Serialize, Deserialize)]
struct Backup {
    description: String,
    /// Folders that were replaced, and whether they existed before
    folders: Vec<(PathBuf, bool)>,
}

/// Copies this game's save between Steam and a profile. Returns a message for the user.
pub fn copy_save(h: &Handler, profile: &str, dir: Direction) -> Res<String> {
    let appid = h.steam_appid.ok_or("This only works for Steam games.")?;
    if !h.win() {
        return Err("This only works for Windows games so far.".into());
    }
    ensure_not_running(h)?;

    let steam_dir = steam_user_dir(appid)?;
    let folders = find_save_folders(&steam_dir)?;
    let marker = std::fs::read_to_string(steam_dir.join(&folders[0]).join(MARKER))?;
    let steam = Side {
        account: parse_marker(&marker).ok_or("Couldn't read the Steam account of this save.")?,
        user_dir: steam_dir,
    };
    let path_prof = PATH_PARTY.join("profiles").join(profile);
    let ini = std::fs::read_to_string(path_prof.join("steam/settings/configs.user.ini"))?;
    let prof = Side {
        account: parse_profile_account(&ini)
            .ok_or_else(|| format!("Play this game once as {profile} first, then try again."))?,
        user_dir: path_prof.join("windata"),
    };

    let (from, to, description) = match dir {
        Direction::FromSteam => (&steam, &prof, format!("Steam to {profile}")),
        Direction::ToSteam => (&prof, &steam, format!("{profile} to Steam")),
    };
    transfer(&folders, from, to, &backup_root(h), &description)?;
    Ok(format!("Copied the save from {description}."))
}

/// What "undo" would revert, if anything
pub fn last_copy(h: &Handler) -> Option<String> {
    latest_backup(&backup_root(h)).map(|(_, b)| b.description)
}

pub fn undo_last(h: &Handler) -> Res<String> {
    ensure_not_running(h)?;
    let description = undo(&backup_root(h))?;
    Ok(format!("Undid the copy from {description}."))
}

fn backup_root(h: &Handler) -> PathBuf {
    PATH_PARTY.join("save_backups").join(h.handler_dir_name())
}

/// The Windows user folder Steam uses for this game
fn steam_user_dir(appid: u32) -> Res<PathBuf> {
    let (_, library) = steamlocate::SteamDir::locate()?
        .find_app(appid)?
        .ok_or("This game isn't installed in Steam.")?;
    let dir = library
        .path()
        .join(format!("steamapps/compatdata/{appid}/pfx/drive_c/users/steamuser"));
    match dir.is_dir() {
        true => Ok(dir),
        false => Err("Steam has no save for this game yet. Play it once from Steam first.".into()),
    }
}

/// Finds save folders by their Steam Cloud marker, relative to the user folder
fn find_save_folders(user_dir: &Path) -> Res<Vec<PathBuf>> {
    let mut found: Vec<PathBuf> = walk_dir(&user_dir.to_path_buf())?
        .iter()
        .filter(|p| p.file_name().is_some_and(|n| n == MARKER))
        .filter_map(|p| p.parent()?.strip_prefix(user_dir).ok().map(Path::to_path_buf))
        // Proton keeps old copies here
        .filter(|p| !p.starts_with("Local Settings"))
        .collect();
    found.sort();
    let all = found.clone();
    found.retain(|p| !all.iter().any(|q| q != p && p.starts_with(q)));

    // Never replace a folder that other programs share
    let shared = ["", "Documents", "Saved Games", "Desktop", "AppData", "AppData/Local",
        "AppData/LocalLow", "AppData/Roaming"];
    if found.iter().any(|p| shared.iter().any(|s| p == Path::new(s))) {
        return Err("This game keeps its saves in a shared folder, which isn't supported.".into());
    }
    if found.is_empty() {
        return Err("Couldn't find where this game keeps its saves.".into());
    }
    Ok(found)
}

fn parse_marker(vdf: &str) -> Option<u64> {
    let line = vdf.lines().find(|l| l.contains("\"accountid\""))?;
    line.split('"').nth(3)?.parse().ok()
}

fn parse_profile_account(ini: &str) -> Option<u64> {
    let id = ini.lines().find_map(|l| l.trim().strip_prefix("account_steamid="))?;
    id.trim().parse::<u64>().ok()?.checked_sub(STEAM64_BASE)
}

fn ensure_not_running(h: &Handler) -> Res<()> {
    let exe = Path::new(&h.exec).file_name().ok_or("This game has no executable set.")?;
    let exe = exe.to_string_lossy();
    for entry in std::fs::read_dir("/proc")?.flatten() {
        if let Ok(cmdline) = std::fs::read(entry.path().join("cmdline"))
            && String::from_utf8_lossy(&cmdline).contains(&*exe)
        {
            return Err("The game is still running. Close it first.".into());
        }
    }
    Ok(())
}

/// Replaces each folder on the `to` side with the one from the `from` side
fn transfer(folders: &[PathBuf], from: &Side, to: &Side, root: &Path, description: &str) -> Res<()> {
    let present: Vec<&PathBuf> =
        folders.iter().filter(|f| has_files(&from.user_dir.join(f))).collect();
    if present.is_empty() {
        return Err("There is no save to copy yet.".into());
    }

    // Some games put the account number in file names
    let rename = |name: &str| {
        name.replace(&(from.account + STEAM64_BASE).to_string(), &(to.account + STEAM64_BASE).to_string())
            .replace(&from.account.to_string(), &to.account.to_string())
    };

    // 1. Back up what is about to be replaced
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis();
    let backup_dir = root.join(stamp.to_string());
    std::fs::create_dir_all(&backup_dir)?;
    let mut backup = Backup { description: description.to_string(), folders: Vec::new() };
    for (i, f) in present.iter().enumerate() {
        let dest = to.user_dir.join(f);
        if dest.exists() {
            copy_tree(&dest, &backup_dir.join(i.to_string()), |n| n.to_string())?;
        }
        backup.folders.push((dest.clone(), dest.exists()));
    }

    // 2. Prepare the new folders beside the old ones
    for f in &present {
        let dest = to.user_dir.join(f);
        let stage = sibling(&dest, "new");
        remove_if_exists(&stage)?;
        copy_tree(&from.user_dir.join(f), &stage, rename)?;
        // The marker belongs to the account, not to the save
        remove_if_exists(&stage.join(MARKER))?;
        if dest.join(MARKER).exists() {
            std::fs::copy(dest.join(MARKER), stage.join(MARKER))?;
        }
    }

    // 3. Swap them in. backup.json goes first so that even a half-finished swap can be undone
    std::fs::write(backup_dir.join("backup.json"), serde_json::to_string_pretty(&backup)?)?;
    for f in &present {
        let dest = to.user_dir.join(f);
        swap_in(&sibling(&dest, "new"), &dest)?;
    }
    println!("[partydeck] Copied save: {description}, backup in {}", backup_dir.display());
    Ok(())
}

/// Puts the latest backup back. The save it replaces is kept in the same backup folder.
fn undo(root: &Path) -> Res<String> {
    let (dir, backup) = latest_backup(root).ok_or("There is nothing to undo.")?;
    for (i, (dest, existed)) in backup.folders.iter().enumerate() {
        if dest.exists() {
            let keep = dir.join(format!("undone-{i}"));
            remove_if_exists(&keep)?;
            copy_tree(dest, &keep, |n| n.to_string())?;
        }
        if *existed {
            let stage = sibling(dest, "new");
            remove_if_exists(&stage)?;
            copy_tree(&dir.join(i.to_string()), &stage, |n| n.to_string())?;
            swap_in(&stage, dest)?;
        } else {
            remove_if_exists(dest)?;
        }
    }
    // Without backup.json it no longer counts as the latest backup
    std::fs::rename(dir.join("backup.json"), dir.join("undone.json"))?;
    Ok(backup.description)
}

fn latest_backup(root: &Path) -> Option<(PathBuf, Backup)> {
    std::fs::read_dir(root)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let stamp: u128 = e.file_name().to_str()?.parse().ok()?;
            let json = std::fs::read_to_string(e.path().join("backup.json")).ok()?;
            Some((stamp, e.path(), serde_json::from_str(&json).ok()?))
        })
        .max_by_key(|(stamp, _, _)| *stamp)
        .map(|(_, path, backup)| (path, backup))
}

/// Does this folder hold anything besides the Steam Cloud marker?
fn has_files(dir: &Path) -> bool {
    walk_dir(&dir.to_path_buf()).is_ok_and(|files| {
        files.iter().any(|p| p.is_file() && p.file_name().is_some_and(|n| n != MARKER))
    })
}

fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(format!(".partydeck-{suffix}"));
    PathBuf::from(name)
}

fn remove_if_exists(path: &Path) -> std::io::Result<()> {
    if path.is_dir() {
        std::fs::remove_dir_all(path)
    } else if path.exists() {
        std::fs::remove_file(path)
    } else {
        Ok(())
    }
}

fn swap_in(stage: &Path, dest: &Path) -> std::io::Result<()> {
    let old = sibling(dest, "old");
    remove_if_exists(&old)?;
    if dest.exists() {
        std::fs::rename(dest, &old)?;
    }
    if let Err(e) = std::fs::rename(stage, dest) {
        let _ = std::fs::rename(&old, dest);
        return Err(e);
    }
    remove_if_exists(&old)
}

fn copy_tree(src: &Path, dest: &Path, rename: impl Fn(&str) -> String) -> Res<()> {
    std::fs::create_dir_all(dest)?;
    for entry in walk_dir(&src.to_path_buf())? {
        let rel: PathBuf = entry
            .strip_prefix(src)?
            .components()
            .map(|c| rename(&c.as_os_str().to_string_lossy()))
            .collect();
        let target = dest.join(rel);
        if entry.is_dir() && !entry.is_symlink() {
            std::fs::create_dir_all(target)?;
        } else if entry.is_file() {
            std::fs::copy(&entry, target)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const SAVE: &str = "AppData/Local/Game";

    /// Steam side with progress, profile side with a fresh save
    fn setup(name: &str) -> (PathBuf, Side, Side) {
        let tmp = std::env::temp_dir().join(format!("partydeck-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let steam = Side { user_dir: tmp.join("steam"), account: 111 };
        let prof = Side { user_dir: tmp.join("prof"), account: 222 };
        fs::create_dir_all(steam.user_dir.join(SAVE)).unwrap();
        fs::create_dir_all(prof.user_dir.join(SAVE)).unwrap();
        let s = steam.user_dir.join(SAVE);
        fs::write(s.join("Save111.zero"), "progress").unwrap();
        fs::write(s.join("Save.zero"), "progress").unwrap();
        fs::write(s.join(MARKER), "\"steam_autocloud.vdf\"\n{\n\t\"accountid\"\t\t\"111\"\n}").unwrap();
        fs::write(prof.user_dir.join(SAVE).join("Save222.zero"), "fresh").unwrap();
        (tmp, steam, prof)
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(dir).unwrap().flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }

    #[test]
    fn steam_to_profile_renames_and_undoes() {
        let (tmp, steam, prof) = setup("from");
        let folders = find_save_folders(&steam.user_dir).unwrap();
        assert_eq!(folders, [PathBuf::from(SAVE)]);
        transfer(&folders, &steam, &prof, &tmp.join("b"), "x").unwrap();
        let p = prof.user_dir.join(SAVE);
        assert_eq!(names(&p), ["Save.zero", "Save222.zero"]);
        assert_eq!(fs::read_to_string(p.join("Save222.zero")).unwrap(), "progress");
        assert_eq!(names(p.parent().unwrap()), ["Game"]);

        undo(&tmp.join("b")).unwrap();
        assert_eq!(names(&p), ["Save222.zero"]);
        assert_eq!(fs::read_to_string(p.join("Save222.zero")).unwrap(), "fresh");
        assert!(undo(&tmp.join("b")).is_err());
        fs::remove_dir_all(tmp).unwrap();
    }

    #[test]
    fn profile_to_steam_keeps_cloud_marker() {
        let (tmp, steam, prof) = setup("to");
        transfer(&[SAVE.into()], &prof, &steam, &tmp.join("b"), "x").unwrap();
        let s = steam.user_dir.join(SAVE);
        assert_eq!(names(&s), ["Save111.zero", MARKER]);
        assert_eq!(fs::read_to_string(s.join("Save111.zero")).unwrap(), "fresh");
        undo(&tmp.join("b")).unwrap();
        assert_eq!(names(&s), ["Save.zero", "Save111.zero", MARKER]);
        fs::remove_dir_all(tmp).unwrap();
    }

    #[test]
    fn empty_source_never_replaces_a_save() {
        let (tmp, steam, prof) = setup("empty");
        fs::remove_dir_all(prof.user_dir.join(SAVE)).unwrap();
        assert!(transfer(&[SAVE.into()], &prof, &steam, &tmp.join("b"), "x").is_err());
        assert_eq!(names(&steam.user_dir.join(SAVE)).len(), 3);
        // A profile that never had a save goes back to having none
        transfer(&[SAVE.into()], &steam, &prof, &tmp.join("b"), "x").unwrap();
        undo(&tmp.join("b")).unwrap();
        assert!(!prof.user_dir.join(SAVE).exists());
        fs::remove_dir_all(tmp).unwrap();
    }

    #[test]
    fn reads_account_numbers() {
        assert_eq!(parse_marker("\"a\"\n{\n\t\"accountid\"\t\t\"42\"\n}"), Some(42));
        assert_eq!(parse_profile_account("[user::general]\naccount_steamid=76561197960265770\n"), Some(42));
        assert_eq!(parse_profile_account("account_name=X"), None);
    }
}
