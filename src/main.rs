use anyhow::{Context, Result, ensure};
use screentrans_ocr::Engine;
use serde_json::json;
use std::{path::Path, time::Instant};
fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.
}
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().collect();
    ensure!(
        args.len() >= 3,
        "usage: screentrans-ocr MODEL_PREFIX image.png ..."
    );
    let start = Instant::now();
    let mut engine = Engine::new(&args[1])?;
    println!("{}", json!({"load_ms":ms(start)}));
    for path in &args[2..] {
        let img = image::open(path).with_context(|| path.clone())?.to_rgb8();
        let now = Instant::now();
        let result = engine.read(&img)?;
        let latency = ms(now);
        let clean = screentrans_ocr::text::clean(&result);
        let language = screentrans_ocr::language::detect(&clean);
        let review = screentrans_ocr::text::needs_review(&result);
        let lines: Vec<_> = result.into_iter().map(|l| l.text).collect();
        println!(
            "{}",
            json!({"file":Path::new(path).file_name().unwrap().to_str(),"lines":lines,"ms":latency,"language":language.name(),"review":review})
        );
    }
    Ok(())
}
