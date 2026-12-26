use std::{
    fs::File,
    os::{fd::AsFd, unix::fs::FileExt},
};

use anyhow::Result;
use crosshair_renderer::Raster;
use rustix::fs::{MemfdFlags, memfd_create};
use wayland_client::{
    Connection, Dispatch, QueueHandle,
    protocol::{wl_buffer, wl_shm},
};

use super::{super::copy_bgra, Desktop};

pub(super) struct Placement {
    pub margin: [i32; 2],
    pub logical_size: [i32; 2],
    size: [usize; 2],
    padding: [usize; 2],
}

impl Placement {
    pub fn new(origin: [i32; 2], raster: &Raster, scale: i32) -> Self {
        // Align both surface edges to whole physical AND logical pixels.
        // For 125% scaling, every 5 physical pixels span 4 logical pixels.
        // Transparent edge padding preserves exact one-pixel strokes.
        let (mut a, mut b) = (scale, 120);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        let physical = scale / a;
        let logical = 120 / a;
        let padding = origin.map(|x| x.rem_euclid(physical) as usize);
        let margin = origin.map(|x| x.div_euclid(physical) * logical);
        let size = [
            raster.width as usize + padding[0],
            raster.height as usize + padding[1],
        ]
        .map(|v| v.next_multiple_of(physical as usize));
        Self {
            margin,
            logical_size: size.map(|v| v as i32 / physical * logical),
            size,
            padding,
        }
    }

    fn paint(&self, raster: Option<&Raster>, pixels: &mut Vec<u8>) {
        let [w, h] = self.size;
        let [left, top] = self.padding;
        pixels.clear();
        pixels.resize(w * h * 4, 0);
        let Some(raster) = raster else { return };
        let source_stride = raster.width as usize * 4;
        for (src, dst) in raster
            .pixels
            .chunks_exact(source_stride)
            .zip(pixels.chunks_exact_mut(w * 4).skip(top))
        {
            copy_bgra(src, &mut dst[left * 4..][..source_stride]);
        }
    }
}

struct Buffer {
    file: File,
    object: wl_buffer::WlBuffer,
    size: [usize; 2],
    busy: bool,
}

impl Drop for Buffer {
    fn drop(&mut self) {
        self.object.destroy();
    }
}

#[derive(Default)]
pub(super) struct Buffers {
    slots: [Option<Buffer>; 2],
    pixels: Vec<u8>,
}

impl Buffers {
    pub fn write(
        &mut self,
        shm: &wl_shm::WlShm,
        qh: &QueueHandle<Desktop>,
        placement: &Placement,
        raster: Option<&Raster>,
    ) -> Result<Option<&wl_buffer::WlBuffer>> {
        let Some(slot) = self
            .slots
            .iter_mut()
            .find(|s| s.as_ref().is_none_or(|b| !b.busy))
        else {
            return Ok(None);
        };
        placement.paint(raster, &mut self.pixels);
        if slot.as_ref().is_none_or(|b| b.size != placement.size) {
            let file = File::from(memfd_create(c"crosshair", MemfdFlags::CLOEXEC)?);
            file.set_len(self.pixels.len() as u64)?;
            let pool = shm.create_pool(file.as_fd(), self.pixels.len() as i32, qh, ());
            let [w, h] = placement.size.map(|n| n as i32);
            let object = pool.create_buffer(0, w, h, w * 4, wl_shm::Format::Argb8888, qh, ());
            pool.destroy();
            *slot = Some(Buffer {
                file,
                object,
                size: placement.size,
                busy: false,
            });
        }
        let buffer = slot.as_mut().unwrap();
        buffer.file.write_all_at(&self.pixels, 0)?;
        buffer.busy = true;
        Ok(Some(&buffer.object))
    }
}

impl Dispatch<wl_buffer::WlBuffer, ()> for Desktop {
    fn event(
        state: &mut Self,
        object: &wl_buffer::WlBuffer,
        _: wl_buffer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        for buffer in state.buffers.slots.iter_mut().flatten() {
            if buffer.object == *object {
                buffer.busy = false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dot() -> Raster {
        Raster {
            width: 1,
            height: 1,
            origin: [0; 2],
            pixels: vec![8, 4, 2, 10],
        }
    }

    #[test]
    fn one_pixel_stays_on_target_at_fractional_and_integer_scales() {
        for scale in [90, 120, 150, 160, 180, 210, 240, 300, 360] {
            for origin in [[0, 0], [960, 540], [959, 541], [-4, -1]] {
                let p = Placement::new(origin, &dot(), scale);
                for (i, start) in origin.into_iter().enumerate() {
                    assert_eq!(p.logical_size[i] * scale, p.size[i] as i32 * 120);
                    assert_eq!(p.margin[i] * scale + p.padding[i] as i32 * 120, start * 120);
                }
                let mut pixels = vec![255; 256];
                p.paint(Some(&dot()), &mut pixels);
                let offset = (p.padding[0] + p.padding[1] * p.size[0]) * 4;
                assert_eq!(&pixels[offset..offset + 4], &[2, 4, 8, 10]);
                assert_eq!(pixels.iter().filter(|v| **v != 0).count(), 4);
                p.paint(None, &mut pixels);
                assert_eq!(pixels, vec![0; p.size[0] * p.size[1] * 4]);
            }
        }
    }
}
