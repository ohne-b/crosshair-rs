#[cfg(target_os = "linux")]
pub mod linux;
pub mod render;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
pub use linux::DesktopOverlay;
#[cfg(windows)]
pub use windows::{DesktopOverlay, enumerate_monitors, widget};

#[derive(Clone, Debug, serde::Serialize)]
pub struct Monitor {
    pub id: String,
    pub name: String,
    pub bounds: [i32; 4],
    pub primary: bool,
}

#[cfg(windows)]
impl Monitor {
    pub fn center(&self) -> [i32; 2] {
        [
            self.bounds[0] + (self.bounds[2] - self.bounds[0]) / 2,
            self.bounds[1] + (self.bounds[3] - self.bounds[1]) / 2,
        ]
    }
}

#[cfg(any(windows, test))]
/// Match physical pixel placement for odd and even extents on every output.
pub fn centered_origin(center: [i32; 2], size: [u32; 2]) -> [i32; 2] {
    [
        center[0] - (size[0] / 2) as i32,
        center[1] - (size[1] / 2) as i32,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn odd_and_even_bounds_preserve_one_pixel_alignment() {
        assert_eq!(centered_origin([960, 540], [32, 32]), [944, 524]);
        assert_eq!(centered_origin([960, 540], [33, 33]), [944, 524]);
        assert_eq!(centered_origin([-960, 540], [33, 33]), [-976, 524]);
    }
}
