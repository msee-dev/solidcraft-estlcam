//! CAM for Estlcam inside SolidCraft: setups, operations, simulation and G-code.

pub mod adaptive;
pub mod app;
pub mod auto;
pub mod cam;
pub mod drop;
pub mod geom;
pub mod job;
pub mod library;
pub mod model;
pub mod post;
pub mod review;
pub mod sheet;
pub mod sim;
pub mod smooth;
pub mod under;

#[cfg(target_arch = "wasm32")]
mod guest;

use serde_json::Value;

/// A number from a form, checked against its range.
pub fn number(p: &Value, key: &str, default: f64, min: f64, max: f64) -> Result<f64, String> {
    let v = if p[key].is_null() { default } else { p[key].as_f64().unwrap_or(f64::NAN) };
    if (min..=max).contains(&v) {
        Ok(v)
    } else {
        Err(format!("{key}: muss zwischen {min} und {max} liegen"))
    }
}

pub fn text<'a>(p: &'a Value, key: &str, default: &'a str) -> &'a str {
    p[key].as_str().unwrap_or(default)
}

pub fn flag(p: &Value, key: &str, default: bool) -> bool {
    p[key].as_bool().unwrap_or(default)
}

/// The beginning of a text, no longer than so many bytes. The host ends a run that logs more than
/// 1024 bytes at once.
pub fn clipped(text: &str, bytes: usize) -> &str {
    let end = text.char_indices().map(|(i, c)| i + c.len_utf8()).take_while(|n| *n <= bytes).last().unwrap_or(0);
    &text[..end]
}
