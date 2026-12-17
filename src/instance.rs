use crate::monitor::Monitor;
use crate::app::PartyConfig;
use crate::profiles::GUEST_NAMES;

#[derive(Clone)]
pub struct Instance {
    pub devices: Vec<usize>,
    /// Index of the handler this player launches
    pub game: usize,
    pub profname: String,
    /// Selected saved profile, or None for a guest
    pub profile: Option<String>,
    pub monitor: usize,
    /// Audio output this player's game uses, or None for the system's default
    pub audio: Option<String>,
    pub width: u32,
    pub height: u32,
}

pub fn set_instance_resolutions(
    instances: &mut Vec<Instance>,
    primary_monitor: &Monitor,
    cfg: &PartyConfig,
) {
    let (basewidth, baseheight) = (primary_monitor.width(), primary_monitor.height());
    let playercount = instances.len();

    for instance in instances {
        let (mut w, mut h) = match playercount {
            1 => (basewidth, baseheight),
            2 => {
                if cfg.vertical_two_player {
                    (basewidth / 2, baseheight)
                } else {
                    (basewidth, baseheight / 2)
                }
            }
            _ => (basewidth / 2, baseheight / 2),
        };
        if h < 600 && cfg.gamescope_fix_lowres {
            let ratio = w as f32 / h as f32;
            h = 600;
            w = (h as f32 * ratio) as u32;
        }
        instance.width = w;
        instance.height = h;
    }
}

pub fn set_instance_resolutions_multimonitor(
    instances: &mut Vec<Instance>,
    monitors: &Vec<Monitor>,
    cfg: &PartyConfig,
) {
    let mut mon_playercounts: Vec<usize> = vec![0; monitors.len()];
    for instance in instances.iter() {
        let mon = instance.monitor;
        mon_playercounts[mon] += 1;
    }

    for instance in instances.iter_mut() {
        let playercount = mon_playercounts[instance.monitor];
        let (basewidth, baseheight) = (
            monitors[instance.monitor].width(),
            monitors[instance.monitor].height(),
        );

        let (mut w, mut h) = match playercount {
            1 => (basewidth, baseheight),
            2 => {
                if cfg.vertical_two_player {
                    (basewidth / 2, baseheight)
                } else {
                    (basewidth, baseheight / 2)
                }
            }
            _ => (basewidth / 2, baseheight / 2),
        };
        if h < 600 && cfg.gamescope_fix_lowres {
            let ratio = w as f32 / h as f32;
            h = 600;
            w = (h as f32 * ratio) as u32;
        }
        instance.width = w;
        instance.height = h;
    }
}

/// Sizes every instance for the shared screen, using each game's own settings (one per instance).
pub fn size_instances(instances: &mut Vec<Instance>, monitors: &Vec<Monitor>, cfgs: &[&PartyConfig]) {
    let sized: Vec<Instance> = cfgs
        .iter()
        .enumerate()
        .map(|(i, cfg)| {
            let mut all = instances.clone();
            if cfg.gamescope_sdl_backend {
                set_instance_resolutions_multimonitor(&mut all, monitors, cfg);
            } else {
                set_instance_resolutions(&mut all, &monitors[0], cfg);
            }
            all.swap_remove(i)
        })
        .collect();
    *instances = sized;
}

/// Saved profiles picked by every player except `inst`
pub fn profiles_in_use(instances: &[Instance], inst: usize) -> Vec<String> {
    instances
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != inst)
        .filter_map(|(_, other)| other.profile.clone())
        .collect()
}

pub fn set_instance_names(instances: &mut Vec<Instance>) {
    let mut guests = GUEST_NAMES.to_vec();

    for instance in instances {
        instance.profname = match &instance.profile {
            Some(name) => name.clone(),
            None => {
                let i = fastrand::usize(..guests.len());
                format!(".{}", guests.swap_remove(i))
            }
        };
    }
}
