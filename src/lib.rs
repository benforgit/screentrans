//! CPU OCR shared by the command-line benchmark and the Windows desktop.
pub mod interaction;
pub mod language;
pub mod text;
use anyhow::{Result, ensure};
use image::{
    RgbImage,
    imageops::{FilterType, crop_imm, resize},
};
use ort::{session::Session, value::Tensor};
use serde_json::Value;
#[cfg(test)]
use serde_json::json;
use std::{fs, path::Path};
use text::Line;

fn input(img: &RgbImage, w: u32, h: u32, padded: u32, det: bool) -> Result<Tensor<f32>> {
    let resized = resize(img, w, h, FilterType::Triangle);
    let (mean, std) = if det {
        ([0.485, 0.456, 0.406], [0.229, 0.224, 0.225])
    } else {
        ([0.5; 3], [0.5; 3])
    };
    let mut buf = vec![0.; (3 * h * padded) as usize];
    for (x, y, p) in resized.enumerate_pixels() {
        for c in 0..3 {
            buf[(c * h as usize + y as usize) * padded as usize + x as usize] =
                (p[2 - c] as f32 / 255. - mean[c]) / std[c];
        }
    }
    Ok(Tensor::from_array((
        [1, 3, h as usize, padded as usize],
        buf,
    ))?)
}

#[derive(Debug)]
struct Rect {
    left: u32,
    top: u32,
    right: u32,
    bottom: u32,
}

// Horizontal approximation to DB postprocessing: flood fill, score the
// bounding rectangle, then expand by area * unclip / perimeter.
fn regions(map: &[f32], w: usize, h: usize, cfg: &Value) -> Vec<Rect> {
    let thresh = cfg["thresh"].as_f64().unwrap() as f32;
    let min_score = cfg["box_thresh"].as_f64().unwrap() as f32;
    let ratio = cfg["unclip_ratio"].as_f64().unwrap() as f32;
    let mut mask: Vec<bool> = map.iter().map(|&v| v > thresh).collect();
    let mut boxes = vec![];
    for start in 0..mask.len() {
        if !mask[start] {
            continue;
        }
        mask[start] = false;
        let mut stack = vec![start];
        let (mut l, mut t, mut r, mut b) = (w, h, 0, 0);
        while let Some(i) = stack.pop() {
            let (x, y) = (i % w, i / w);
            l = l.min(x);
            t = t.min(y);
            r = r.max(x + 1);
            b = b.max(y + 1);
            for yy in y.saturating_sub(1)..=(y + 1).min(h - 1) {
                for xx in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                    let j = yy * w + xx;
                    if mask[j] {
                        mask[j] = false;
                        stack.push(j)
                    }
                }
            }
        }
        if r - l < 3 || b - t < 3 {
            continue;
        }
        let area = ((r - l) * (b - t)) as f32;
        let score = (t..b)
            .map(|y| map[y * w + l..y * w + r].iter().sum::<f32>())
            .sum::<f32>()
            / area;
        if score < min_score {
            continue;
        }
        let pad = (area * ratio / (2 * (r - l + b - t)) as f32).round() as usize;
        boxes.push(Rect {
            left: l.saturating_sub(pad) as u32,
            top: t.saturating_sub(pad) as u32,
            right: (r + pad).min(w) as u32,
            bottom: (b + pad).min(h) as u32,
        });
    }
    boxes.sort_by_key(|a| (a.top + a.bottom, a.left));
    boxes
}

fn decode(data: &[f32], dict: &[String]) -> (String, f32) {
    let (mut score, mut count) = (0.0, 0usize);
    let mut prev = 0;
    let mut text = String::new();
    for row in data.chunks_exact(dict.len()) {
        let mut i = 0;
        for j in 1..row.len() {
            if row[j] > row[i] {
                i = j
            }
        }
        if i != 0 && i != prev {
            text.push_str(&dict[i]);
            score += row[i];
            count += 1;
        }
        prev = i;
    }
    (text, score / count.max(1) as f32)
}

// Detect incomplete upgrades and accidentally mixed model/dictionary pairs.
// The adjacent manifest checks consistency, not publisher authenticity.
fn check_models(dir: &Path) -> Result<()> {
    use sha2::{Digest, Sha256};
    let manifest: Value = serde_json::from_slice(&fs::read(dir.join("sha256.json"))?)?;
    for suffix in ["det_cpu.onnx", "rec_cpu.onnx", "det.json", "rec.json"] {
        let name = format!("PP-OCRv6_small_{suffix}");
        let mut hash = Sha256::new();
        std::io::copy(&mut fs::File::open(dir.join(&name))?, &mut hash)?;
        ensure!(
            manifest[&name] == format!("{:x}", hash.finalize()),
            "mismatched model file {name}"
        );
    }
    Ok(())
}

#[test]
fn detect_mixed_dictionary() {
    let dir = std::env::temp_dir().join(format!("st-check-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let mut manifest = json!({});
    for suffix in ["det_cpu.onnx", "rec_cpu.onnx", "det.json", "rec.json"] {
        let name = format!("PP-OCRv6_small_{suffix}");
        fs::write(dir.join(&name), b"abc").unwrap();
        manifest[&name] = json!("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
    fs::write(dir.join("sha256.json"), manifest.to_string()).unwrap();
    check_models(&dir).unwrap();
    fs::write(dir.join("PP-OCRv6_small_rec.json"), b"acb").unwrap();
    assert!(check_models(&dir).is_err());
    fs::remove_dir_all(dir).unwrap();
}

pub struct Engine {
    det: Session,
    rec: Session,
    dict: Vec<String>,
    cfg: Value,
}
impl Engine {
    pub fn new(prefix: &str) -> Result<Self> {
        Self::load(prefix, ort::init())
    }

    pub fn portable(dir: &Path) -> Result<Self> {
        check_models(&dir.join("models"))?;
        let runtime = ort::init_from(dir.join("onnxruntime.dll"))?;
        let prefix = dir.join("models").join("PP-OCRv6_small");
        Self::load(
            prefix
                .to_str()
                .ok_or_else(|| anyhow::anyhow!("无效的模型路径"))?,
            runtime,
        )
    }

    fn load(prefix: &str, runtime: ort::environment::EnvironmentBuilder) -> Result<Self> {
        let env = runtime.with_telemetry(false).build()?;
        let load = |name: &str| -> Result<Session> {
            let mut builder = Session::builder(&env)?;
            // Compare allocator policies without changing model inputs or precision.
            if std::env::var_os("SCREENTRANS_NO_ARENA").is_some() {
                builder = builder
                    .with_execution_providers([ort::ep::CPU::default()
                        .with_arena_allocator(false)
                        .build()])
                    .map_err(|e| anyhow::anyhow!(e.to_string()))?;
            }
            Ok(builder
                .with_intra_threads(2)
                .map_err(|e| anyhow::anyhow!(e.to_string()))?
                .with_inter_threads(1)
                .map_err(|e| anyhow::anyhow!(e.to_string()))?
                .commit_from_file(format!("{prefix}_{name}_cpu.onnx"))?)
        };
        let cfg: Value = serde_json::from_slice(&fs::read(format!("{prefix}_det.json"))?)?;
        for key in ["thresh", "box_thresh", "unclip_ratio"] {
            ensure!(
                cfg[key].as_f64().is_some_and(|f| f > 0. && f <= 4.),
                "invalid {key}"
            );
        }
        let dict: Vec<String> = serde_json::from_slice(&fs::read(format!("{prefix}_rec.json"))?)?;
        ensure!(
            dict.len() > 1 && dict[0].is_empty(),
            "invalid OCR dictionary"
        );
        Ok(Self {
            det: load("det")?,
            rec: load("rec")?,
            dict,
            cfg,
        })
    }

    pub fn read(&mut self, img: &RgbImage) -> Result<Vec<Line>> {
        let (iw, ih) = img.dimensions();
        let scale = (960. / iw.max(ih) as f32).min(2.);
        let dim = |n: u32| ((n as f32 * scale / 32.).round() as u32).max(1) * 32;
        let (w, h) = (dim(iw), dim(ih));
        let output = self.det.run(ort::inputs![input(img, w, h, w, true)?])?;
        let (shape, map) = output[0].try_extract_tensor::<f32>()?;
        ensure!(
            **shape == [1, 1, h as i64, w as i64],
            "det output {shape:?}"
        );
        let boxes = regions(map, w as usize, h as usize, &self.cfg);
        let mut lines = vec![];
        for a in boxes {
            let (x, y) = (a.left * iw / w, a.top * ih / h);
            let crop = crop_imm(
                img,
                x,
                y,
                (a.right * iw).div_ceil(w) - x,
                (a.bottom * ih).div_ceil(h) - y,
            )
            .to_image();
            let width = (48 * crop.width()).div_ceil(crop.height()).clamp(1, 3200);
            let tensor = input(&crop, width, 48, width.max(320), false)?;
            let result = self.rec.run(ort::inputs![tensor])?;
            let (shape, scores) = result[0].try_extract_tensor::<f32>()?;
            ensure!(
                shape.len() == 3 && shape[2] as usize == self.dict.len(),
                "rec output {shape:?}"
            );
            let (line, confidence) = decode(scores, &self.dict);
            if !line.is_empty() {
                lines.push(Line {
                    text: line,
                    confidence,
                    left: a.left,
                    top: a.top,
                    bottom: a.bottom,
                })
            }
        }
        Ok(lines)
    }
}

#[test]
fn ctc_repeat_and_blank() {
    assert_eq!(
        decode(
            &[0., 1., 0., 1., 1., 0., 0., 1.],
            &[String::new(), "字".into()]
        ),
        ("字字".to_string(), 1.0)
    );
}

#[test]
fn horizontal_regions_keep_order_and_filter_noise() {
    let mut map = vec![0.0; 20 * 20];
    for y in (1..5).chain(13..17) {
        map[y * 20 + 1..y * 20 + 10].fill(0.9);
    }
    map[200] = 1.;
    let boxes = regions(
        &map,
        20,
        20,
        &json!({"thresh":0.3,"box_thresh":0.6,"unclip_ratio":1.5}),
    );
    assert_eq!(boxes.len(), 2);
    assert_eq!(boxes[0].left, 0);
    assert!(boxes[0].bottom < boxes[1].top);
}
pub mod translation;
