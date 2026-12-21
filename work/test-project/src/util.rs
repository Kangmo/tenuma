//! Utilities
pub fn double(x: f64) -> f64 { x * 2.0 }

pub async fn fetch(url: &str) -> Result<Vec<u8>, String> {
    Ok(vec![url.len() as u8])
}
