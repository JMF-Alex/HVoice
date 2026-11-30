//! Hardware smoke test: lists devices, runs default mic -> chosen output for 3 s with the
//! master muted, and prints meters/status. `cargo run -p audio-engine --example smoke [output-id]`

use std::time::Duration;

use audio_engine::{Engine, EngineConfig, list_input_devices, list_output_devices};

fn main() {
    let inputs = list_input_devices().expect("enumerate inputs");
    let outputs = list_output_devices().expect("enumerate outputs");
    println!("inputs:");
    for d in &inputs {
        println!(
            "  {}{} [{}]",
            if d.is_default { "* " } else { "  " },
            d.name,
            d.id
        );
    }
    println!("outputs:");
    for d in &outputs {
        println!(
            "  {}{} [{}]",
            if d.is_default { "* " } else { "  " },
            d.name,
            d.id
        );
    }
    let output = std::env::args()
        .nth(1)
        .or_else(|| outputs.iter().find(|d| d.is_default).map(|d| d.id.clone()));

    let mut engine = Engine::new(EngineConfig {
        output_device: output,
        latency_ms: env_num("LATENCY_MS", 10),
        ..Default::default()
    });
    engine.set_master_gain(0.0);
    for _ in 0..env_num("SECONDS", 3) * 10 {
        std::thread::sleep(Duration::from_millis(100));
        engine.tick();
        let m = engine.meters();
        print!("\rin {:5.3}  out {:5.3}", m.input_peak, m.output_peak);
    }
    println!("\n{:#?}", engine.status());
}

/// Optional numeric env override, e.g. `LATENCY_MS=5 SECONDS=30 cargo run --example smoke`.
fn env_num(key: &str, default: u32) -> u32 {
    std::env::var(key)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}
