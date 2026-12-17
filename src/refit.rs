//! Refits the remaining games when a player quits.
//!
//! The KWin script already enlarges the remaining Gamescope windows, but the game inside keeps
//! its old split-screen resolution and ends up centered with empty space around it. Here we tell
//! each remaining Gamescope to switch its game to the resolution its window now has.

use std::error::Error;
use std::process::Child;
use std::time::Duration;

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, PropMode};
use x11rb::wrapper::ConnectionExt as _;

use crate::instance::*;
use crate::launch::Game;
use crate::monitor::Monitor;

struct Running<'a> {
    child: Child,
    inst: Instance,
    game: &'a Game,
}

/// Waits until every instance has exited, refitting the others whenever one does.
pub fn wait_and_refit(
    handles: Vec<Child>,
    instances: &[Instance],
    games: &[Game],
    monitors: &Vec<Monitor>,
) -> std::io::Result<()> {
    let mut running: Vec<Running> = handles
        .into_iter()
        .zip(instances.iter().cloned())
        .zip(games)
        .map(|((child, inst), game)| Running { child, inst, game })
        .collect();

    while !running.is_empty() {
        let before = running.len();
        let mut i = 0;
        while i < running.len() {
            match running[i].child.try_wait()? {
                Some(_) => drop(running.remove(i)),
                None => i += 1,
            }
        }
        if running.len() < before && !running.is_empty() {
            refit_remaining(&mut running, monitors);
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    Ok(())
}

fn refit_remaining(running: &mut [Running], monitors: &Vec<Monitor>) {
    let mut resized: Vec<Instance> = running.iter().map(|r| r.inst.clone()).collect();
    let cfgs: Vec<_> = running.iter().map(|r| &r.game.cfg).collect();
    size_instances(&mut resized, monitors, &cfgs);

    for (Running { child, inst, game }, new) in running.iter_mut().zip(resized) {
        // Games with a fixed resolution are already scaled to fit by Gamescope, and without the
        // KWin script the windows never change size
        if !game.cfg.enable_kwin_script || game.handler.game_resolution.is_some() {
            continue;
        }
        if (inst.width, inst.height) == (new.width, new.height) {
            continue;
        }
        // Failing here only means the game keeps its old size, so never stop the session for it
        match set_game_resolution(child.id(), new.width, new.height) {
            Ok(()) => println!(
                "[partydeck] Refit {} from {}x{} to {}x{}",
                inst.profname, inst.width, inst.height, new.width, new.height
            ),
            Err(e) => println!("[partydeck] Couldn't refit {}: {}", inst.profname, e),
        }
        *inst = new;
    }
}

/// Switches the display inside a running Gamescope to a new resolution.
fn set_game_resolution(gamescope_pid: u32, w: u32, h: u32) -> Result<(), Box<dyn Error>> {
    let display = inner_display(gamescope_pid).ok_or("couldn't find its Gamescope display")?;
    let (conn, screen) = x11rb::connect(Some(&display))?;
    let root = conn.setup().roots[screen].root;
    let atom = conn
        .intern_atom(false, b"GAMESCOPE_XWAYLAND_MODE_CONTROL")?
        .reply()?
        .atom;
    // Xwayland server index, width, height, allow super resolution
    conn.change_property32(PropMode::REPLACE, root, atom, AtomEnum::CARDINAL, &[0, w, h, 0])?
        .check()?;
    Ok(())
}

/// Gamescope starts its game through "gamescopereaper", whose environment holds the inner DISPLAY.
fn inner_display(gamescope_pid: u32) -> Option<String> {
    let reaper = std::fs::read_dir("/proc")
        .ok()?
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.parse::<u32>().ok())
        .find(|&pid| {
            stat(pid).is_some_and(|(comm, _)| comm == "gamescopereaper")
                && descends_from(pid, gamescope_pid)
        })?;
    let environ = std::fs::read(format!("/proc/{reaper}/environ")).ok()?;
    environ
        .split(|&b| b == 0)
        .find_map(|var| var.strip_prefix(b"DISPLAY="))
        .map(|d| String::from_utf8_lossy(d).into_owned())
}

fn descends_from(mut pid: u32, ancestor: u32) -> bool {
    while let Some((_, parent)) = stat(pid) {
        if parent == ancestor {
            return true;
        }
        pid = parent;
    }
    false
}

/// Name and parent of a process
fn stat(pid: u32) -> Option<(String, u32)> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // "pid (name) state parent ..."; the name itself may contain spaces or parentheses
    let (start, end) = (stat.find('(')?, stat.rfind(')')?);
    let parent = stat[end + 1..].split_whitespace().nth(1)?.parse().ok()?;
    Some((stat[start + 1..end].to_string(), parent))
}
