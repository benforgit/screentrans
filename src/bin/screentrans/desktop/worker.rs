//! Keep at most one waiting crop. The UI owns all GDI objects.
use image::RgbImage;
use screentrans_ocr::{Engine, text};
use std::{
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, SyncSender},
    },
    time::Instant,
};

pub struct Output {
    pub id: u64,
    pub raw: String,
    pub clean: String,
    pub status: String,
    pub review: bool,
}
type Pending = Arc<Mutex<Option<(u64, RgbImage)>>>;
pub struct Worker {
    pending: Pending,
    wake: SyncSender<()>,
    pub results: Receiver<Output>,
}
impl Worker {
    pub fn start() -> std::io::Result<Self> {
        let pending: Pending = Arc::default();
        let jobs = pending.clone();
        let (wake, signals) = mpsc::sync_channel(1);
        let (tx, results) = mpsc::channel();
        std::thread::Builder::new()
            .name("ScreenTrans OCR".into())
            .spawn(move || {
                let mut engine = None;
                while signals.recv().is_ok() {
                    let job = jobs.lock().unwrap().take();
                    let Some((id, image)) = job else { continue };
                    let start = Instant::now();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                        || -> anyhow::Result<_> {
                            if engine.is_none() {
                                let exe = std::env::current_exe()?;
                                engine = Some(Engine::portable(exe.parent().unwrap())?);
                            }
                            engine.as_mut().unwrap().read(&image)
                        },
                    ));
                    let (raw, clean, status, review) = match result {
                        Ok(Ok(lines)) => {
                            let raw = lines
                                .iter()
                                .map(|l| l.text.as_str())
                                .collect::<Vec<_>>()
                                .join("\n");
                            let clean = text::clean(&lines);
                            let status = if clean.is_empty() {
                                "未识别到文字，可重新框选或直接输入".to_string()
                            } else {
                                format!(
                                    "本地识别完成   ·   {} 字符   ·   {} ms",
                                    clean.chars().count(),
                                    start.elapsed().as_millis()
                                )
                            };
                            let low = lines.iter().filter(|l| l.confidence < 0.75).count();
                            let status = if low > 0 {
                                format!("识别完成 · {low} 处低分，请校对原稿")
                            } else {
                                status
                            };
                            (raw, clean, status, text::needs_review(&lines))
                        }
                        _ => {
                            engine = None;
                            (
                                String::new(),
                                String::new(),
                                "识别失败，请检查 models 和 DLL 是否完整".to_string(),
                                false,
                            )
                        }
                    };
                    if tx
                        .send(Output {
                            id,
                            raw,
                            clean,
                            status,
                            review,
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            })?;
        Ok(Self {
            pending,
            wake,
            results,
        })
    }
    pub fn submit(&self, id: u64, image: RgbImage) -> bool {
        *self.pending.lock().unwrap() = Some((id, image));
        !matches!(
            self.wake.try_send(()),
            Err(mpsc::TrySendError::Disconnected(_))
        )
    }
    pub fn cancel(&self) {
        self.pending.lock().unwrap().take();
    }
}
