//! Remembers what each player picked last time, so a new session starts with the same setup.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

use crate::handler::Handler;
use crate::instance::Instance;
use crate::paths::PATH_PARTY;

/// One player's choices. Kept in the order the players joined.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlayerChoice {
    /// None for a guest
    pub profile: Option<String>,
    /// Folder name of the game's handler, since its place in the list can change
    pub game: String,
    /// Audio output, or None for the default
    pub audio: Option<String>,
}

fn file() -> PathBuf {
    PATH_PARTY.join("last_players.json")
}

/// Last session's choices. Empty if there are none or the file can't be read.
pub fn load() -> Vec<PlayerChoice> {
    std::fs::read_to_string(file())
        .ok()
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default()
}

/// Failing to save only means the choices aren't remembered, so it never stops a launch.
pub fn save(choices: &[PlayerChoice]) {
    let result = serde_json::to_string_pretty(choices)
        .map_err(std::io::Error::from)
        .and_then(|json| std::fs::write(file(), json));
    if let Err(e) = result {
        println!("[partydeck] Couldn't remember the players' choices: {e}");
    }
}

pub fn choices_of(instances: &[Instance], handlers: &[Handler]) -> Vec<PlayerChoice> {
    instances
        .iter()
        .map(|inst| PlayerChoice {
            profile: inst.profile.clone(),
            game: handlers
                .get(inst.game)
                .map(|h| h.handler_dir_name().to_string())
                .unwrap_or_default(),
            audio: inst.audio.clone(),
        })
        .collect()
}

/// The choices to keep after a session. Players who sat this one out keep theirs, so playing alone
/// doesn't forget player 2.
pub fn merge(mut now: Vec<PlayerChoice>, last: &[PlayerChoice]) -> Vec<PlayerChoice> {
    for choice in last.iter().skip(now.len()) {
        if choice.profile.is_some() && !now.iter().any(|c| c.profile == choice.profile) {
            now.push(choice.clone());
        }
    }
    now
}

/// Fills in a player who just joined, from the choices of last session's player in the same place.
pub fn fill_in(
    new: &mut Instance,
    last: &[PlayerChoice],
    joined: &[Instance],
    profiles: &[String],
    handlers: &[Handler],
) {
    let in_use = |p: &String| joined.iter().any(|i| i.profile.as_ref() == Some(p));
    // Someone who left and rejoined is in a different place now, so look for a profile that's free
    let choice = match last.get(joined.len()) {
        Some(c) if c.profile.as_ref().is_some_and(in_use) => {
            last.iter().find(|c| c.profile.as_ref().is_some_and(|p| !in_use(p)))
        }
        other => other,
    };
    let Some(choice) = choice else {
        return;
    };

    new.profile = choice.profile.clone().filter(|p| profiles.contains(p) && !in_use(p));
    new.audio = choice.audio.clone();

    // Opening a game that wasn't played last time means everyone wants to play that one
    let opened = handlers.get(new.game).map(|h| h.handler_dir_name());
    if last.iter().any(|c| Some(c.game.as_str()) == opened)
        && let Some(game) = handlers.iter().position(|h| h.handler_dir_name() == choice.game)
    {
        new.game = game;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inst(game: usize) -> Instance {
        Instance {
            devices: vec![], game, profname: String::new(), profile: None, monitor: 0,
            audio: None, width: 0, height: 0,
        }
    }

    fn choice(profile: &str, game: &str, audio: Option<&str>) -> PlayerChoice {
        PlayerChoice {
            profile: Some(profile.into()), game: game.into(), audio: audio.map(str::to_string),
        }
    }

    fn setup() -> (Vec<Handler>, Vec<String>, Vec<PlayerChoice>) {
        let handlers = ["Celeste", "Katana", "Roblox"]
            .map(|n| Handler { path_handler: n.into(), ..Default::default() });
        let last = vec![choice("Britton", "Katana", None), choice("Phoebe", "Roblox", Some("airpods"))];
        (handlers.into(), vec!["Britton".into(), "Phoebe".into()], last)
    }

    /// Joins players one after another with `game` opened
    fn join(joined: &mut Vec<Instance>, game: usize) {
        let (handlers, profiles, last) = setup();
        let mut new = inst(game);
        fill_in(&mut new, &last, joined, &profiles, &handlers);
        joined.push(new);
    }

    #[test]
    fn same_setup_comes_back_and_survives_saving() {
        let (handlers, _, last) = setup();
        let mut joined = vec![];
        (0..3).for_each(|_| join(&mut joined, 1));
        assert_eq!(choices_of(&joined[..2], &handlers), last);
        // A third player is new, so they start as a guest in the opened game
        assert_eq!((joined[2].game, &joined[2].profile), (1, &None));

        let json = serde_json::to_string(&last).unwrap();
        assert_eq!(serde_json::from_str::<Vec<PlayerChoice>>(&json).unwrap(), last);
    }

    #[test]
    fn opening_another_game_gives_it_to_everyone() {
        let mut joined = vec![];
        (0..2).for_each(|_| join(&mut joined, 0));
        assert!(joined.iter().all(|i| i.game == 0));
        assert_eq!(joined[1].profile.as_deref(), Some("Phoebe"));
    }

    #[test]
    fn rejoining_never_shares_a_profile() {
        let mut joined = vec![];
        (0..2).for_each(|_| join(&mut joined, 1));
        joined.remove(0);
        join(&mut joined, 1);
        assert_eq!(joined[0].profile.as_deref(), Some("Phoebe"));
        assert_eq!(joined[1].profile.as_deref(), Some("Britton"));
    }

    #[test]
    fn playing_alone_keeps_the_other_players_choices() {
        let (_, _, last) = setup();
        let alone = choice("Britton", "Roblox", None);
        assert_eq!(merge(vec![alone.clone()], &last), vec![alone, last[1].clone()]);
        // If Phoebe is the one playing alone, they aren't listed twice
        assert_eq!(merge(vec![last[1].clone()], &last), vec![last[1].clone()]);
    }

    #[test]
    fn deleted_profiles_and_games_are_skipped() {
        let (handlers, _, last) = setup();
        let mut new = inst(0);
        fill_in(&mut new, &last, &[], &[], &handlers[..1]);
        assert_eq!((new.game, new.profile), (0, None));
    }
}
