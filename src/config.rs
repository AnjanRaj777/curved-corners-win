use std::env;
use std::fs;
use std::io;
use std::path::PathBuf;

use crate::render::{CornerMask, CurveShape, OverlayStyle};

pub const MIN_RADIUS_PX: i32 = 2;
pub const MAX_RADIUS_PX: i32 = 128;
const MAX_CONFIG_BYTES: u64 = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AppConfig {
    pub style: OverlayStyle,
    pub hide_in_fullscreen: bool,
}

pub fn config_path() -> Option<PathBuf> {
    let appdata = env::var_os("APPDATA")?;
    Some(
        PathBuf::from(appdata)
            .join("curved-corners")
            .join("config.json"),
    )
}

pub fn load() -> AppConfig {
    let Some(path) = config_path() else {
        return AppConfig::default();
    };
    // Guard against unbounded memory allocation from a corrupted/oversized config file.
    let Ok(file) = fs::File::open(&path) else {
        return AppConfig::default();
    };
    let mut contents = String::new();
    let mut reader = io::Read::take(file, MAX_CONFIG_BYTES);
    if io::Read::read_to_string(&mut reader, &mut contents).is_err() {
        return AppConfig::default();
    }
    parse_json(&contents)
}

pub fn save(cfg: &AppConfig) -> io::Result<()> {
    let Some(path) = config_path() else {
        return Ok(());
    };
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, to_json(cfg))?;
    fs::rename(&tmp, &path)
}

pub fn format_hex_color(rgb: (u8, u8, u8)) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb.0, rgb.1, rgb.2)
}

pub fn parse_hex_color(val: &str) -> Option<(u8, u8, u8)> {
    let hex = val.trim().trim_start_matches('#');
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some((r, g, b))
}

pub fn to_json(cfg: &AppConfig) -> String {
    let shape = match cfg.style.shape {
        CurveShape::Circle => "circle",
        CurveShape::Squircle => "squircle",
    };
    let c = cfg.style.enabled_corners;
    format!(
        "{{\n  \"radius\": {},\n  \"shape\": \"{}\",\n  \"color\": \"{}\",\n  \"opacity\": {},\n  \"top_left\": {},\n  \"top_right\": {},\n  \"bottom_left\": {},\n  \"bottom_right\": {},\n  \"hide_in_fullscreen\": {}\n}}\n",
        cfg.style.logical_radius.clamp(MIN_RADIUS_PX, MAX_RADIUS_PX),
        shape,
        format_hex_color(cfg.style.color),
        cfg.style.opacity,
        c.top_left,
        c.top_right,
        c.bottom_left,
        c.bottom_right,
        cfg.hide_in_fullscreen
    )
}

/// Minimal dependency-free parser for flat JSON config objects.
/// Falls back to defaults for missing or invalid fields.
pub fn parse_json(text: &str) -> AppConfig {
    let mut cfg = AppConfig::default();
    let trimmed = text.trim();
    let inner = trimmed
        .strip_prefix('{')
        .and_then(|s| s.strip_suffix('}'))
        .unwrap_or(trimmed);

    for entry in inner.split(',') {
        let Some((raw_key, raw_val)) = entry.split_once(':') else {
            continue;
        };
        let key = raw_key.trim().trim_matches('"');
        let val = raw_val.trim();

        match key {
            "radius" => {
                if let Ok(r) = val.parse::<i32>() {
                    cfg.style.logical_radius = r.clamp(MIN_RADIUS_PX, MAX_RADIUS_PX);
                }
            }
            "shape" => match val.trim_matches('"').to_ascii_lowercase().as_str() {
                "squircle" => cfg.style.shape = CurveShape::Squircle,
                "circle" => cfg.style.shape = CurveShape::Circle,
                _ => {}
            },
            "color" => {
                if let Some(rgb) = parse_hex_color(val.trim_matches('"')) {
                    cfg.style.color = rgb;
                }
            }
            "opacity" => {
                if let Ok(op) = val.parse::<u8>() {
                    cfg.style.opacity = op;
                }
            }
            "top_left" => {
                if let Some(b) = parse_bool(val) {
                    cfg.style.enabled_corners.top_left = b;
                }
            }
            "top_right" => {
                if let Some(b) = parse_bool(val) {
                    cfg.style.enabled_corners.top_right = b;
                }
            }
            "bottom_left" => {
                if let Some(b) = parse_bool(val) {
                    cfg.style.enabled_corners.bottom_left = b;
                }
            }
            "bottom_right" => {
                if let Some(b) = parse_bool(val) {
                    cfg.style.enabled_corners.bottom_right = b;
                }
            }
            "hide_in_fullscreen" => {
                if let Some(b) = parse_bool(val) {
                    cfg.hide_in_fullscreen = b;
                }
            }
            _ => {}
        }
    }

    cfg
}

fn parse_bool(val: &str) -> Option<bool> {
    match val {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

#[allow(dead_code)]
pub fn all_corners_disabled(mask: CornerMask) -> bool {
    !mask.top_left && !mask.top_right && !mask.bottom_left && !mask.bottom_right
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_round_trip() {
        let original = AppConfig {
            style: OverlayStyle {
                logical_radius: 36,
                shape: CurveShape::Squircle,
                color: (0x12, 0xAB, 0xEF),
                opacity: 180,
                enabled_corners: CornerMask {
                    top_left: true,
                    top_right: false,
                    bottom_left: true,
                    bottom_right: false,
                },
            },
            hide_in_fullscreen: true,
        };

        let encoded = to_json(&original);
        let decoded = parse_json(&encoded);
        assert_eq!(original, decoded);
    }

    #[test]
    fn invalid_and_out_of_range_values_fall_back_safely() {
        let parsed = parse_json(
            r#"{ "radius": 9999, "shape": "triangle", "color": "oops", "opacity": 255, "unknown": 123 }"#,
        );
        assert_eq!(parsed.style.logical_radius, MAX_RADIUS_PX);
        assert_eq!(parsed.style.shape, CurveShape::Circle);
        assert_eq!(parsed.style.color, (0, 0, 0));
        assert_eq!(parsed.style.opacity, 255);
        assert!(!parsed.hide_in_fullscreen);
    }
}
