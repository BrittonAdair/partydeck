//! Lets each player hear their game on a different output, e.g. the TV and Bluetooth headphones.
//!
//! SteamOS plays sound through PipeWire, where every output is a "sink" with a fixed name. Sound
//! libraries read that name from environment variables, so a game can be sent to a sink at launch.

use crate::instance::Instance;
use std::process::Command;

#[derive(Clone, Debug, PartialEq)]
pub struct AudioOutput {
    /// The name PipeWire knows it by
    pub sink: String,
    /// A short name to show the player
    pub label: String,
    /// Where sound goes when nothing else is chosen
    pub is_default: bool,
}

fn pactl(args: &[&str]) -> Option<String> {
    let out = Command::new("pactl").args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Every output connected right now. Empty if the sound system can't be reached.
pub fn scan_audio_outputs() -> Vec<AudioOutput> {
    let default = pactl(&["get-default-sink"]).unwrap_or_default();
    pactl(&["-f", "json", "list", "sinks"])
        .map(|json| parse_sinks(&json, default.trim()))
        .unwrap_or_default()
}

fn parse_sinks(json: &str, default: &str) -> Vec<AudioOutput> {
    let sinks: Vec<serde_json::Value> = serde_json::from_str(json).unwrap_or_default();
    sinks
        .iter()
        .filter_map(|s| {
            let sink = s["name"].as_str()?.to_string();
            let label = short_label(s["description"].as_str().unwrap_or(&sink));
            Some(AudioOutput { is_default: sink == default, sink, label })
        })
        .collect()
}

/// TVs are called things like "HDMI / DisplayPort Digital Stereo (HDMI) [SAMSUNG]"; keep "SAMSUNG".
fn short_label(description: &str) -> String {
    let name = description
        .rsplit_once('[')
        .and_then(|(_, rest)| rest.strip_suffix(']'))
        .filter(|n| !n.is_empty())
        .unwrap_or(description);
    match name.chars().count() > 22 {
        true => name.chars().take(21).chain(['…']).collect(),
        false => name.to_string(),
    }
}

/// The text for a player's current choice, where None follows the system's default output.
pub fn choice_label(choice: &Option<String>, outputs: &[AudioOutput]) -> String {
    match choice {
        Some(sink) => match outputs.iter().find(|o| &o.sink == sink) {
            Some(o) => o.label.clone(),
            None => "(Disconnected)".to_string(),
        },
        None => match outputs.iter().find(|o| o.is_default) {
            Some(o) => format!("Default: {}", o.label),
            None => "Default".to_string(),
        },
    }
}

/// The choice after `current`, going round through the default and every output.
pub fn next_choice(current: &Option<String>, outputs: &[AudioOutput]) -> Option<String> {
    match current {
        None => outputs.first(),
        Some(sink) => {
            let pos = outputs.iter().position(|o| &o.sink == sink)?;
            outputs.get(pos + 1)
        }
    }
    .map(|o| o.sink.clone())
}

/// Was this choice missing from `before`, and is it there now?
pub fn just_connected(choice: &Option<String>, before: &[AudioOutput], now: &[AudioOutput]) -> bool {
    let has = |outs: &[AudioOutput]| outs.iter().any(|o| Some(&o.sink) == choice.as_ref());
    has(now) && !has(before)
}

/// Settles where each instance plays before launch.
///
/// Connecting headphones can make them the default output. So once anyone has picked an output,
/// players on "Default" are pinned to what it is now, or they would be pulled along.
pub fn settle_outputs(instances: &mut [Instance], outputs: &[AudioOutput]) {
    for inst in instances.iter_mut() {
        if let Some(sink) = &inst.audio
            && !outputs.iter().any(|o| &o.sink == sink)
        {
            println!("[partydeck] Audio output {sink} is gone, using the default for {}", inst.profname);
            inst.audio = None;
        }
    }
    if instances.iter().any(|i| i.audio.is_some()) {
        let default = outputs.iter().find(|o| o.is_default).map(|o| o.sink.clone());
        for inst in instances.iter_mut().filter(|i| i.audio.is_none()) {
            inst.audio = default.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SINKS: &str = r#"[
        {"name":"hdmi","description":"HDMI / DisplayPort Digital Stereo (HDMI) [SAMSUNG]"},
        {"name":"bluez_output.1","description":"Headphones"}]"#;

    fn inst(audio: Option<&str>) -> Instance {
        Instance {
            devices: vec![], game: 0, profname: String::new(), profile: None, monitor: 0,
            audio: audio.map(str::to_string), width: 0, height: 0,
        }
    }

    #[test]
    fn reads_outputs_and_cycles_through_them() {
        let outs = parse_sinks(SINKS, "hdmi");
        assert_eq!(outs[0].label, "SAMSUNG");
        assert_eq!(choice_label(&None, &outs), "Default: SAMSUNG");
        let first = next_choice(&None, &outs);
        let second = next_choice(&first, &outs);
        assert_eq!((first.as_deref(), second.as_deref()), (Some("hdmi"), Some("bluez_output.1")));
        assert_eq!(next_choice(&second, &outs), None);
        assert!(just_connected(&second, &outs[..1], &outs));
        assert!(!just_connected(&second, &outs, &outs) && !just_connected(&None, &[], &outs));
        assert!(parse_sinks("not json", "").is_empty());
    }

    #[test]
    fn default_players_are_pinned_only_when_someone_chose() {
        let outs = parse_sinks(SINKS, "hdmi");
        let mut picked = [inst(None), inst(Some("bluez_output.1"))];
        settle_outputs(&mut picked, &outs);
        assert_eq!(picked[0].audio.as_deref(), Some("hdmi"));
        assert_eq!(picked[1].audio.as_deref(), Some("bluez_output.1"));

        let mut nobody = [inst(None), inst(None)];
        settle_outputs(&mut nobody, &outs);
        assert!(nobody.iter().all(|i| i.audio.is_none()));

        // Headphones that were unplugged before launch fall back to the default
        let mut gone = [inst(None), inst(Some("unplugged"))];
        settle_outputs(&mut gone, &outs);
        assert!(gone.iter().all(|i| i.audio.is_none()));
    }
}
