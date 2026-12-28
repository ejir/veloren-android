use crate::hud::{AutoPressBehavior, PressBehavior};
use serde::{Deserialize, Serialize};

/// `GameplaySettings` contains sensitivity and gameplay options.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct GameplaySettings {
    pub pan_sensitivity: u32,
    pub zoom_sensitivity: u32,
    pub camera_clamp_angle: u32,
    pub walking_speed: f32,
    pub zoom_inversion: bool,
    pub mouse_y_inversion: bool,
    pub smooth_pan_enable: bool,
    pub free_look_behavior: PressBehavior,
    pub auto_walk_behavior: PressBehavior,
    pub walking_speed_behavior: PressBehavior,
    pub camera_clamp_behavior: PressBehavior,
    pub zoom_lock_behavior: AutoPressBehavior,
    pub stop_auto_walk_on_input: bool,
    pub auto_camera: bool,
    pub bow_zoom: bool,
    pub zoom_lock: bool,
    pub aim_offset_x: f32,
    pub aim_offset_y: f32,
    pub show_all_recipes: bool,
    pub touch: TouchSettings,
}

impl Default for GameplaySettings {
    fn default() -> Self {
        Self {
            pan_sensitivity: 100,
            zoom_sensitivity: 100,
            camera_clamp_angle: 45,
            walking_speed: 0.35,
            zoom_inversion: false,
            mouse_y_inversion: false,
            smooth_pan_enable: false,
            free_look_behavior: PressBehavior::Toggle,
            auto_walk_behavior: PressBehavior::Toggle,
            walking_speed_behavior: PressBehavior::Toggle,
            camera_clamp_behavior: PressBehavior::Toggle,
            zoom_lock_behavior: AutoPressBehavior::Auto,
            stop_auto_walk_on_input: true,
            auto_camera: false,
            bow_zoom: true,
            zoom_lock: false,
            aim_offset_x: 0.6,
            aim_offset_y: 0.0,
            show_all_recipes: false,
            touch: TouchSettings::default(),
        }
    }
}

/// Touch overlay appearance and camera sensitivity options for phones.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct TouchSettings {
    /// Base opacity multiplier (0.25..=0.90).
    pub opacity: f32,
    /// Button size multiplier (0.85..=1.15).
    pub size_scale: f32,
    /// Extra multiplier on touch camera look sensitivity (0.4..=2.5).
    pub look_sensitivity: f32,
}

impl Default for TouchSettings {
    fn default() -> Self {
        Self {
            opacity: 0.55,
            size_scale: 1.0,
            look_sensitivity: 1.0,
        }
    }
}
