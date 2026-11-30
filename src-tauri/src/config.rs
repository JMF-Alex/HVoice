//! Persistent settings (`config.json` in the app config dir).

use std::path::Path;

use audio_engine::{EffectConfig, EffectSlot, PlayMode};
use serde::{Deserialize, Serialize};

pub const CONFIG_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct AppConfig {
    pub version: u32,
    pub input_device: Option<String>,
    pub output_device: Option<String>,
    pub latency_ms: u32,
    pub mic_gain: f32,
    pub mic_muted: bool,
    pub sounds_gain: f32,
    pub sounds_muted: bool,
    pub master_gain: f32,
    pub effects: Vec<EffectSlot>,
    pub active_preset: Option<String>,
    pub presets: Vec<Preset>,
    pub sounds: Vec<Sound>,
    pub stop_all_hotkey: Option<String>,
    pub minimize_to_tray: bool,
    /// Set after the first launch has auto-selected devices.
    pub initialized: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            input_device: None,
            output_device: None,
            latency_ms: 10,
            mic_gain: 1.0,
            mic_muted: false,
            sounds_gain: 0.8,
            sounds_muted: false,
            master_gain: 1.0,
            effects: default_effects(),
            active_preset: None,
            presets: Vec::new(),
            sounds: Vec::new(),
            stop_all_hotkey: None,
            minimize_to_tray: true,
            initialized: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Preset {
    pub name: String,
    pub effects: Vec<EffectSlot>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Sound {
    pub id: u32,
    pub name: String,
    /// File name inside the app's sounds directory.
    pub file: String,
    pub category: String,
    pub gain: f32,
    pub looped: bool,
    pub mode: PlayMode,
    pub hotkey: Option<String>,
}

impl Default for Sound {
    fn default() -> Self {
        Self {
            id: 0,
            name: String::new(),
            file: String::new(),
            category: "General".into(),
            gain: 1.0,
            looped: false,
            mode: PlayMode::Restart,
            hotkey: None,
        }
    }
}

/// The canonical chain: every effect once, in a sensible processing order, all off.
/// Presets only toggle and tune these slots.
pub fn default_effects() -> Vec<EffectSlot> {
    use EffectConfig::*;
    let off = |config| EffectSlot {
        enabled: false,
        config,
    };
    vec![
        off(NoiseGate {
            threshold_db: -50.0,
            attack_ms: 1.0,
            release_ms: 150.0,
        }),
        off(PitchShift { semitones: 0.0 }),
        off(Robot {
            frequency_hz: 60.0,
            mix: 1.0,
        }),
        off(Distortion {
            drive_db: 12.0,
            mix: 0.6,
        }),
        off(Equalizer {
            low_db: 0.0,
            mid_db: 0.0,
            high_db: 0.0,
        }),
        off(Compressor {
            threshold_db: -24.0,
            ratio: 3.0,
            attack_ms: 5.0,
            release_ms: 120.0,
            makeup_db: 6.0,
        }),
        off(Chorus {
            rate_hz: 1.2,
            depth_ms: 3.0,
            mix: 0.5,
        }),
        off(Echo {
            delay_ms: 280.0,
            feedback: 0.35,
            mix: 0.35,
        }),
        off(Reverb {
            room_size: 0.6,
            damping: 0.5,
            mix: 0.3,
        }),
    ]
}

/// Built-in voice presets, derived from the canonical chain.
pub fn builtin_presets() -> Vec<Preset> {
    use EffectConfig::*;
    let make = |name: &str, changes: &[EffectConfig]| {
        let mut effects = default_effects();
        // Keep the gate on in every preset: effects make background noise more obvious.
        effects[0].enabled = true;
        for change in changes {
            if let Some(slot) = effects.iter_mut().find(|s| s.config.same_kind(change)) {
                slot.enabled = true;
                slot.config = *change;
            }
        }
        Preset {
            name: name.into(),
            effects,
        }
    };
    vec![
        make(
            "Clean",
            &[Compressor {
                threshold_db: -24.0,
                ratio: 3.0,
                attack_ms: 5.0,
                release_ms: 120.0,
                makeup_db: 6.0,
            }],
        ),
        make(
            "Deep Voice",
            &[
                PitchShift { semitones: -5.0 },
                Equalizer {
                    low_db: 4.0,
                    mid_db: 0.0,
                    high_db: -2.0,
                },
            ],
        ),
        make(
            "High-Pitched",
            &[
                PitchShift { semitones: 7.0 },
                Equalizer {
                    low_db: -4.0,
                    mid_db: 0.0,
                    high_db: 2.0,
                },
            ],
        ),
        make(
            "Robot",
            &[
                Robot {
                    frequency_hz: 55.0,
                    mix: 1.0,
                },
                Chorus {
                    rate_hz: 0.8,
                    depth_ms: 1.5,
                    mix: 0.4,
                },
            ],
        ),
        make(
            "Radio",
            &[
                Equalizer {
                    low_db: -14.0,
                    mid_db: 7.0,
                    high_db: -12.0,
                },
                Distortion {
                    drive_db: 10.0,
                    mix: 0.4,
                },
                Compressor {
                    threshold_db: -30.0,
                    ratio: 6.0,
                    attack_ms: 2.0,
                    release_ms: 80.0,
                    makeup_db: 10.0,
                },
            ],
        ),
        make(
            "Monster",
            &[
                PitchShift { semitones: -9.0 },
                Distortion {
                    drive_db: 14.0,
                    mix: 0.5,
                },
                Reverb {
                    room_size: 0.5,
                    damping: 0.6,
                    mix: 0.25,
                },
            ],
        ),
        make(
            "Cave",
            &[
                Echo {
                    delay_ms: 350.0,
                    feedback: 0.45,
                    mix: 0.4,
                },
                Reverb {
                    room_size: 0.9,
                    damping: 0.3,
                    mix: 0.5,
                },
            ],
        ),
    ]
}

impl AppConfig {
    /// Loads the config. A missing file gives defaults; a corrupt one is moved aside (so the
    /// user's data is not destroyed) and defaults are used.
    pub fn load(path: &Path) -> Self {
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Self::default(),
            Err(e) => {
                log::error!("cannot read {}: {e}; using defaults", path.display());
                return Self::default();
            }
        };
        match serde_json::from_str::<Self>(&text) {
            Ok(mut cfg) => {
                cfg.repair();
                cfg
            }
            Err(e) => {
                let backup = path.with_extension("invalid.json");
                log::error!(
                    "config is invalid ({e}); moved to {} and using defaults",
                    backup.display()
                );
                if let Err(e) = std::fs::rename(path, &backup) {
                    log::error!("could not back up invalid config: {e}");
                }
                Self::default()
            }
        }
    }

    /// Fixes values a hand-edited or older file may get wrong.
    fn repair(&mut self) {
        let defaults = default_effects();
        // Exactly the canonical chain, in order, keeping saved settings per kind.
        self.effects = defaults
            .iter()
            .map(|d| {
                *self
                    .effects
                    .iter()
                    .find(|s| s.config.same_kind(&d.config))
                    .unwrap_or(d)
            })
            .collect();
        for g in [
            &mut self.mic_gain,
            &mut self.sounds_gain,
            &mut self.master_gain,
        ] {
            if !g.is_finite() {
                *g = 1.0;
            }
            *g = g.clamp(0.0, 4.0);
        }
        self.latency_ms = self.latency_ms.clamp(5, 200);
        let mut seen = std::collections::HashSet::new();
        self.sounds.retain(|s| s.id != 0 && seen.insert(s.id));
        self.version = CONFIG_VERSION;
    }

    /// Atomic save: write a temp file, then rename over the old one.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(&tmp, path)
    }

    pub fn next_sound_id(&self) -> u32 {
        self.sounds.iter().map(|s| s.id).max().unwrap_or(0) + 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("voice-studio-test-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("config.json")
    }

    #[test]
    fn round_trip() {
        let path = temp("roundtrip");
        let cfg = AppConfig {
            master_gain: 0.5,
            sounds: vec![Sound {
                id: 3,
                name: "Airhorn".into(),
                file: "3-airhorn.mp3".into(),
                hotkey: Some("Ctrl+Alt+1".into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        cfg.save(&path).unwrap();
        assert_eq!(AppConfig::load(&path), cfg);
    }

    #[test]
    fn missing_file_gives_defaults() {
        let path = temp("missing");
        assert_eq!(AppConfig::load(&path), AppConfig::default());
    }

    #[test]
    fn corrupt_file_is_backed_up_not_lost() {
        let path = temp("corrupt");
        std::fs::write(&path, "{ not json").unwrap();
        assert_eq!(AppConfig::load(&path), AppConfig::default());
        let backup = path.with_extension("invalid.json");
        assert_eq!(std::fs::read_to_string(backup).unwrap(), "{ not json");
    }

    #[test]
    fn partial_file_is_repaired() {
        let path = temp("partial");
        std::fs::write(
            &path,
            r#"{"masterGain": 99, "effects": [{"enabled": true, "config": {"type": "pitchShift", "semitones": 4}}],
               "sounds": [{"id": 1, "name": "a"}, {"id": 1, "name": "dup"}, {"id": 0}]}"#,
        )
        .unwrap();
        let cfg = AppConfig::load(&path);
        assert_eq!(cfg.master_gain, 4.0);
        assert_eq!(cfg.effects.len(), default_effects().len());
        let pitch = cfg.effects[1];
        assert!(pitch.enabled);
        assert_eq!(pitch.config, EffectConfig::PitchShift { semitones: 4.0 });
        assert_eq!(cfg.sounds.len(), 1);
        assert_eq!(cfg.sounds[0].category, "General");
    }

    #[test]
    fn presets_only_use_canonical_slots() {
        for p in builtin_presets() {
            assert_eq!(p.effects.len(), default_effects().len(), "{}", p.name);
        }
    }
}
