use std::sync::{
    Arc, Mutex,
    mpsc::{self, Receiver, Sender},
};
use std::thread;

use fidget::render::CancelToken;

use crate::render::compositor::{RenderScene, render_scene_rgba};

pub struct RenderResult {
    pub generation: u64,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

struct RenderJob {
    generation: u64,
    scene: RenderScene,
    cancel: CancelToken,
}

/// Asynchronous background worker that rasterizes Fidget scenes without blocking the `egui` thread.
pub struct RenderWorker {
    tx: Sender<RenderJob>,
    rx: Receiver<RenderResult>,
    active_cancel: Arc<Mutex<Option<CancelToken>>>,
    next_generation: u64,
}

impl RenderWorker {
    pub fn spawn(repaint_ctx: Option<eframe::egui::Context>) -> Self {
        let (job_tx, job_rx) = mpsc::channel::<RenderJob>();
        let (res_tx, res_rx) = mpsc::channel::<RenderResult>();
        let active_cancel: Arc<Mutex<Option<CancelToken>>> = Arc::new(Mutex::new(None));

        thread::spawn(move || {
            while let Ok(mut job) = job_rx.recv() {
                // Drain queued jobs and only process the most recent one
                while let Ok(newer) = job_rx.try_recv() {
                    job.cancel.cancel();
                    job = newer;
                }
                if job.cancel.is_cancelled() {
                    continue;
                }
                if let Some(rgba) = render_scene_rgba(&job.scene, &job.cancel) {
                    let _ = res_tx.send(RenderResult {
                        generation: job.generation,
                        width: job.scene.width,
                        height: job.scene.height,
                        rgba,
                    });
                    if let Some(ref ctx) = repaint_ctx {
                        ctx.request_repaint();
                    }
                }
            }
        });

        Self {
            tx: job_tx,
            rx: res_rx,
            active_cancel,
            next_generation: 1,
        }
    }

    /// Cancels any in-flight frame and queues a new render job.
    pub fn submit(&mut self, scene: RenderScene) -> u64 {
        if let Ok(mut guard) = self.active_cancel.lock() {
            if let Some(prev) = guard.take() {
                prev.cancel();
            }
            let cancel = CancelToken::new();
            *guard = Some(cancel.clone());
            let generation = self.next_generation;
            self.next_generation += 1;
            let _ = self.tx.send(RenderJob {
                generation,
                scene,
                cancel,
            });
            generation
        } else {
            0
        }
    }

    /// Polls for the most recent completed frame.
    pub fn poll(&self) -> Option<RenderResult> {
        let mut latest = None;
        while let Ok(res) = self.rx.try_recv() {
            latest = Some(res);
        }
        latest
    }
}
