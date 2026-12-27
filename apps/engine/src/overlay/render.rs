use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    path::PathBuf,
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::{self, JoinHandle},
};

use anyhow::Result;
use crosshair_core::{Asset, Id, Preset};
use crosshair_renderer::{AssetSource, Raster, Renderer};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Key {
    pub preset: Id,
    pub revision: u64,
    pub scale: u32,
}
impl Key {
    pub fn new(preset: &Preset, scale: f32) -> Self {
        Self {
            preset: preset.id,
            revision: preset.revision,
            scale: scale.to_bits(),
        }
    }
}

pub fn validate_preset_scales(
    renderer: &mut Renderer,
    preset: &Preset,
    scales: &BTreeSet<u32>,
    assets: &impl AssetSource,
) -> Result<()> {
    for &bits in scales {
        let scale = f32::from_bits(bits);
        validate_animation_bounds(renderer, preset, scale)?;
        renderer.render(preset, scale, assets)?;
        renderer.clear_raster_cache();
    }
    Ok(())
}

pub fn validate_animation_bounds(
    renderer: &mut Renderer,
    preset: &Preset,
    scale: f32,
) -> Result<()> {
    if preset
        .layers
        .iter()
        .any(|layer| !layer.animations.is_empty())
    {
        // Check every trigger combination; actual intermediate frames remain checked by render.
        for mask in 1..8 {
            let mut target = preset.clone();
            for layer in &mut target.layers {
                let animations = std::mem::take(&mut layer.animations);
                let base = layer.clone();
                for animation in animations {
                    let bit = match animation.trigger {
                        crosshair_core::AnimationTrigger::Aim => 1,
                        crosshair_core::AnimationTrigger::Fire => 2,
                        crosshair_core::AnimationTrigger::Movement => 4,
                    };
                    if mask & bit != 0 {
                        animation.target.add_to(layer, &base, 1.0);
                    }
                }
                crosshair_core::clamp_animated_layer(layer);
            }
            renderer.measure(&target, scale)?;
        }
    }
    Ok(())
}

pub struct Job {
    key: Key,
    frame: Option<(u64, u64)>,
    preset: Preset,
    assets: BTreeMap<Id, Asset>,
}

impl Job {
    pub fn new(
        key: Key,
        frame: Option<(u64, u64)>,
        preset: Preset,
        index: &BTreeMap<Id, Asset>,
    ) -> Self {
        let mut assets = BTreeMap::new();
        for layer in &preset.layers {
            if assets.len() == index.len() {
                break;
            }
            // Leave missing IDs for the worker to report if the renderer requests them.
            if let Some(id) = layer.content.asset_id()
                && let Some(asset) = index.get(&id)
            {
                assets.entry(id).or_insert_with(|| asset.clone());
            }
        }
        Self {
            key,
            frame,
            preset,
            assets,
        }
    }
}

pub struct Completed {
    pub key: Key,
    pub frame: Option<(u64, u64)>,
    pub result: Result<Arc<Raster>>,
}
struct Shared {
    pending: Mutex<Option<(u64, Job)>>,
    changed: Condvar,
    generation: AtomicU64,
    stopped: AtomicBool,
}
pub struct Worker {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Worker {
    pub fn start(root: PathBuf, notify: impl Fn(Completed) + Send + 'static) -> Result<Self> {
        let shared = Arc::new(Shared {
            pending: Mutex::new(None),
            changed: Condvar::new(),
            generation: AtomicU64::new(0),
            stopped: AtomicBool::new(false),
        });
        let work = shared.clone();
        let thread = thread::Builder::new()
            .name("crosshair rendering".into())
            .spawn(move || {
                let mut renderer = None;
                loop {
                    let (generation, job) = {
                        let mut pending = work.pending.lock().unwrap();
                        while pending.is_none() && !work.stopped.load(Ordering::Acquire) {
                            pending = work.changed.wait(pending).unwrap();
                        }
                        if work.stopped.load(Ordering::Acquire) {
                            break;
                        }
                        pending.take().unwrap()
                    };
                    let result = (|| -> Result<Arc<Raster>> {
                        if renderer.is_none() {
                            renderer = Some(Renderer::new()?);
                        }
                        let renderer = renderer.as_mut().unwrap();
                        let result = renderer.render_cancellable(
                            &job.preset,
                            f32::from_bits(job.key.scale),
                            &|id| crate::storage::read_asset_at(&root, &job.assets, id),
                            || {
                                work.generation.load(Ordering::Acquire) != generation
                                    || work.stopped.load(Ordering::Acquire)
                            },
                        );
                        renderer.clear_raster_cache();
                        result
                    })();
                    if work.generation.load(Ordering::Acquire) == generation
                        && !work.stopped.load(Ordering::Acquire)
                    {
                        notify(Completed {
                            key: job.key,
                            frame: job.frame,
                            result,
                        });
                    }
                }
            })?;
        Ok(Self {
            shared,
            thread: Some(thread),
        })
    }

    pub fn submit(&self, job: Job) {
        let mut pending = self.shared.pending.lock().unwrap();
        let generation = self.shared.generation.fetch_add(1, Ordering::AcqRel) + 1;
        *pending = Some((generation, job));
        self.shared.changed.notify_one();
    }

    pub fn cancel(&self) {
        let mut pending = self.shared.pending.lock().unwrap();
        self.shared.generation.fetch_add(1, Ordering::AcqRel);
        *pending = None;
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        {
            let _pending = self.shared.pending.lock().unwrap();
            self.shared.stopped.store(true, Ordering::Release);
            self.shared.changed.notify_one();
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[derive(Default)]
pub struct Cache {
    entries: VecDeque<(Key, Arc<Raster>)>,
}
impl Cache {
    pub fn retain(&mut self, keys: &[Key]) {
        self.entries.retain(|(key, _)| keys.contains(key));
    }

    fn bytes(&self) -> usize {
        self.entries
            .iter()
            .map(|(_, raster)| raster.pixels.len())
            .sum()
    }

    pub fn warm(&mut self, key: Key, raster: Arc<Raster>) -> bool {
        let retained: usize = self
            .entries
            .iter()
            .filter(|(stored, _)| *stored != key)
            .map(|(_, raster)| raster.pixels.len())
            .sum();
        if retained + raster.pixels.len() > 32 * 1024 * 1024 {
            return false;
        }
        self.insert(key, raster);
        true
    }
    pub fn get(&mut self, key: Key) -> Option<Arc<Raster>> {
        let index = self.entries.iter().position(|(stored, _)| *stored == key)?;
        let entry = self.entries.remove(index)?;
        let raster = entry.1.clone();
        self.entries.push_back(entry);
        Some(raster)
    }
    pub fn insert(&mut self, key: Key, raster: Arc<Raster>) {
        if let Some(index) = self.entries.iter().position(|(stored, _)| *stored == key) {
            self.entries.remove(index);
        }
        self.entries.push_back((key, raster));
        let mut bytes = self.bytes();
        while bytes > 32 * 1024 * 1024 {
            if let Some((_, raster)) = self.entries.pop_front() {
                bytes -= raster.pixels.len();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crosshair_core::{ArmShape, AssetKind, Content, Crosshair, Image, Layer};

    #[test]
    fn job_snapshots_only_referenced_images_and_image_arms() {
        let image = Id::new_v4();
        let arm = Id::new_v4();
        let metadata = |hash: &str| Asset {
            sha256: hash.repeat(64),
            kind: AssetKind::Svg,
            source_bytes: 100,
            width: 32,
            height: 32,
        };
        let mut index = BTreeMap::from([
            (image, metadata("a")),
            (arm, metadata("b")),
            (Id::new_v4(), metadata("c")),
        ]);
        let mut preset = Preset::new("Image arms");
        let key = Key::new(&preset, 1.0);
        assert!(
            Job::new(key, None, preset.clone(), &index)
                .assets
                .is_empty()
        );

        preset.layers[0].content = Content::Crosshair(Crosshair {
            shape: ArmShape::Image(Image::new(arm, 8.0, 4.0)),
            ..Default::default()
        });
        preset.layers.push(preset.layers[0].duplicate());
        let mut hidden = Layer::new("Image", Content::Image(Image::new(image, 32.0, 32.0)));
        hidden.visible = false;
        preset.layers.push(hidden);

        let job = Job::new(key, Some((1, 17)), preset, &index);
        index.clear();
        assert_eq!(
            job.assets,
            BTreeMap::from([(image, metadata("a")), (arm, metadata("b"))])
        );
    }

    #[test]
    fn worker_reports_a_missing_image_only_when_requested() -> Result<()> {
        let root = tempfile::tempdir()?;
        let (send, receive) = std::sync::mpsc::channel();
        let worker = Worker::start(root.path().to_owned(), move |done| send.send(done).unwrap())?;
        let mut preset = Preset::new("Missing image");
        preset.layers.push(Layer::new(
            "Image",
            Content::Image(Image::new(Id::new_v4(), 32.0, 32.0)),
        ));
        for visible in [false, true] {
            preset.layers[1].visible = visible;
            preset.revision += 1;
            let key = Key::new(&preset, 1.0);
            worker.submit(Job::new(key, None, preset.clone(), &BTreeMap::new()));
            let done = receive.recv_timeout(std::time::Duration::from_secs(10))?;
            assert_eq!(done.key, key);
            if visible {
                assert_eq!(
                    done.result.unwrap_err().root_cause().to_string(),
                    "Image asset is not in this document"
                );
            } else {
                done.result?;
            }
        }
        Ok(())
    }

    #[test]
    fn a_transition_can_retain_two_versions_of_the_same_preset() {
        let mut cache = Cache::default();
        let mut preset = Preset::new("restored fixture");
        let old = Key::new(&preset, 1.0);
        preset.revision = 1;
        let next = Key::new(&preset, 1.5);
        let raster = Arc::new(Raster {
            width: 1,
            height: 1,
            origin: [0, 0],
            pixels: vec![0; 4],
        });
        cache.insert(old, raster.clone());
        cache.insert(next, raster);
        assert!(cache.get(old).is_some());
        assert!(cache.get(next).is_some());
        cache.retain(&[next]);
        assert!(cache.get(old).is_none());
        assert!(cache.get(next).is_some());
    }
    #[test]
    fn cache_is_bounded_and_keeps_most_recently_used_presets() {
        let mut cache = Cache::default();
        let presets: Vec<_> = (0..9).map(|_| Preset::new("cache fixture")).collect();
        for preset in &presets[..8] {
            cache.insert(
                Key::new(preset, 1.0),
                Arc::new(Raster {
                    width: 1024,
                    height: 1024,
                    origin: [0, 0],
                    pixels: vec![0; 4 * 1024 * 1024],
                }),
            );
        }
        assert!(cache.get(Key::new(&presets[0], 1.0)).is_some());
        cache.insert(
            Key::new(&presets[8], 1.0),
            Arc::new(Raster {
                width: 1024,
                height: 1024,
                origin: [0, 0],
                pixels: vec![0; 4 * 1024 * 1024],
            }),
        );
        assert!(cache.get(Key::new(&presets[1], 1.0)).is_none());
        assert!(cache.get(Key::new(&presets[0], 1.0)).is_some());
        assert_eq!(cache.bytes(), 32 * 1024 * 1024);
        let extra = Key::new(&Preset::new("uncached shortcut"), 1.0);
        assert!(!cache.warm(
            extra,
            Arc::new(Raster {
                width: 1,
                height: 1,
                origin: [0, 0],
                pixels: vec![0; 4]
            })
        ));
        assert!(cache.get(Key::new(&presets[0], 1.0)).is_some());
        cache.retain(&[Key::new(&presets[0], 1.0)]);
        assert_eq!(cache.bytes(), 4 * 1024 * 1024);
        assert!(cache.warm(
            extra,
            Arc::new(Raster {
                width: 1,
                height: 1,
                origin: [0, 0],
                pixels: vec![0; 4]
            })
        ));
    }
}
