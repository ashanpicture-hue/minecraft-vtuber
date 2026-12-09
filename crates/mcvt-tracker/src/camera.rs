use nokhwa::{
    pixel_format::RgbFormat,
    utils::{CameraIndex, RequestedFormat, RequestedFormatType},
    Camera,
};

#[derive(Debug, Clone)]
pub struct CameraDeviceInfo {
    pub index: u32,
    pub name: String,
    pub description: String,
}

#[derive(Debug, Clone, Copy)]
pub struct CaptureConfig {
    pub index: u32,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
}

impl Default for CaptureConfig {
    fn default() -> Self {
        Self {
            index: 0,
            width: 640,
            height: 480,
            fps: 60,
        }
    }
}

/// Enumerate webcams using the native OS backend:
/// - Windows: Media Foundation
/// - macOS: AVFoundation
/// - Linux: Video4Linux2 (V4L2)
pub fn list_cameras() -> Result<Vec<CameraDeviceInfo>, String> {
    let backend = nokhwa::native_api_backend().ok_or("no native camera backend available")?;
    let devices = nokhwa::query(backend).map_err(|e| format!("camera query failed: {e}"))?;
    Ok(devices
        .into_iter()
        .enumerate()
        .map(|(i, info)| {
            let idx = match info.index() {
                CameraIndex::Index(n) => *n,
                CameraIndex::String(_) => i as u32,
            };
            CameraDeviceInfo {
                index: idx,
                name: info.human_name().to_string(),
                description: info.description().to_string(),
            }
        })
        .collect())
}

pub fn open_camera(cfg: CaptureConfig) -> Result<Camera, String> {
    let index = CameraIndex::Index(cfg.index);
    let req = RequestedFormat::new::<RgbFormat>(RequestedFormatType::None);
    let mut cam =
        Camera::new(index, req).map_err(|e| format!("failed to open camera {}: {e}", cfg.index))?;
    cam.open_stream()
        .map_err(|e| format!("failed to start camera stream: {e}"))?;
    Ok(cam)
}
