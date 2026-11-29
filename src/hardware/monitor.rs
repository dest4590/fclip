use crate::utils::run_system_cmd;

#[derive(Clone, PartialEq, Debug)]
pub struct MonitorDevice {
    pub name: String,
    pub resolution: String,
    pub card_name: String,
}

pub fn get_monitors() -> Vec<MonitorDevice> {
    let mut monitors = Vec::new();

    if let Ok(entries) = std::fs::read_dir("/sys/class/drm") {
        for entry in entries.flatten() {
            let path = entry.path();
            let fname = entry.file_name().to_string_lossy().to_string();
            if !fname.contains('-') || fname.starts_with("render") || fname.starts_with("version") {
                continue;
            }

            let status_file = path.join("status");
            if let Ok(status) = std::fs::read_to_string(status_file) {
                if status.trim() == "connected" {
                    let (card_str, connector_name) = if let Some(idx) = fname.find('-') {
                        (fname[..idx].to_string(), fname[idx + 1..].to_string())
                    } else {
                        ("card0".to_string(), fname.clone())
                    };

                    let mut res = "Native".to_string();
                    let modes_file = path.join("modes");
                    if let Ok(modes) = std::fs::read_to_string(modes_file) {
                        if let Some(first_mode) = modes.lines().next() {
                            if !first_mode.trim().is_empty() {
                                res = first_mode.trim().to_string();
                            }
                        }
                    }

                    if !monitors
                        .iter()
                        .any(|m: &MonitorDevice| m.name == connector_name)
                    {
                        monitors.push(MonitorDevice {
                            name: connector_name,
                            resolution: res,
                            card_name: card_str,
                        });
                    }
                }
            }
        }
    }

    if let Some(output) = run_system_cmd("gpu-screen-recorder", &["--list-monitors"]) {
        let stdout = String::from_utf8_lossy(&output.stdout);
        for line in stdout.lines() {
            let parts: Vec<&str> = line.splitn(2, '|').collect();
            if parts.len() == 2 {
                let name = parts[0].trim().to_string();
                let resolution = parts[1].trim().to_string();
                if let Some(existing) = monitors.iter_mut().find(|m| m.name == name) {
                    if existing.resolution == "Native" || existing.resolution.is_empty() {
                        existing.resolution = resolution;
                    }
                } else if !name.is_empty() {
                    monitors.push(MonitorDevice {
                        name,
                        resolution,
                        card_name: "card0".into(),
                    });
                }
            }
        }
    }

    monitors.sort_by(|a, b| {
        a.card_name
            .cmp(&b.card_name)
            .then_with(|| a.name.cmp(&b.name))
    });
    monitors
}

pub fn connected_count() -> usize {
    let Ok(dir) = std::fs::read_dir("/sys/class/drm") else {
        return 0;
    };
    dir.flatten()
        .filter(|e| {
            std::fs::read_to_string(e.path().join("status")).is_ok_and(|s| s.trim() == "connected")
        })
        .count()
}

/// False only when the system lists the connector and nothing is plugged into it. Names
/// it doesn't know ("focused", some X11 drivers' own) count as connected.
pub fn connector_connected(name: &str) -> bool {
    let Ok(dir) = std::fs::read_dir("/sys/class/drm") else {
        return true;
    };
    let states: Vec<bool> = dir
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .split_once('-')
                .is_some_and(|(_, connector)| connector == name)
        })
        .filter_map(|e| std::fs::read_to_string(e.path().join("status")).ok())
        .map(|status| status.trim() != "disconnected")
        .collect();
    states.is_empty() || states.contains(&true)
}
