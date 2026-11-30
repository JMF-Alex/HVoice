# Voice Studio

Windows 10/11 virtual-microphone mixer: microphone + voice effects + soundboard, sent to a virtual
audio cable so Discord, OBS, games etc. can use it as a mic.

## Setup

1. Install [VB-CABLE](https://vb-audio.com/Cable/) and reboot.
2. Start Voice Studio. On first run it picks **CABLE Input** as its output automatically.
3. In the other app, choose **CABLE Output** as the microphone.

## Develop

```sh
npm install
npx tauri dev          # app with hot reload
cargo test --workspace # engine + backend tests
npx tauri build        # release exe + NSIS installer in target/release/bundle
cargo run -p audio-engine --example smoke   # engine-only hardware check
```

## Layout

| Layer | Path | Notes |
|---|---|---|
| Audio engine | `crates/audio-engine` | Plain Rust library, no Tauri. CPAL streams, mixer, effects, decoding. |
| App backend | `src-tauri` | Tauri commands, JSON config, hotkeys, tray, autostart, logging. |
| Frontend | `src` | React + Vite + Tailwind. |

### Real-time path

The mic callback pushes samples into an `rtrb` SPSC ring. The output callback pulls from that ring
through a jitter buffer, renders the `Mixer`, and writes the result to every output channel. Control
reaches the audio thread through a lock-free command ring. Buffers the audio thread drops go back
through a garbage ring, so nothing is allocated, freed, or locked inside a callback. Gains, mutes,
meters, and counters are atomics.

The engine runs at the mic's native rate. WASAPI output auto-converts, so no resampler runs live.
Sound files are decoded and resampled once, on import or on first play.

### Output abstraction and a future native driver

The engine's only dependency on the output device is "an output device id". VB-CABLE is just a WASAPI
render endpoint. A native virtual mic (a WDK/ACX audio driver exposing a capture endpoint) could be
added in either of two ways:

- **Render endpoint (simplest):** the driver exposes a hidden render endpoint, the same way VB-CABLE
  does. No engine changes are needed; select the driver's device id.
- **Shared-memory sink:** replace the CPAL output stream in `engine.rs::start` with a writer into the
  driver's ring buffer. `Mixer::render` already produces mono f32 blocks and doesn't care where
  they go.

The MVP ships no kernel driver.

## Known limitations

- Restarting the engine (device change, latency change, or recovery) stops playing sounds.
- Clock drift between the mic and the output is corrected by dropping or re-priming buffered
  samples, not by adaptive resampling. This can cause a rare tiny click.
- The pitch shifter is a low-latency delay-line design. Extreme shifts (±12 st) sound grainy compared
  to offline phase-vocoder quality.
- Without an output device selected, the engine is stopped on purpose, so your mic is never routed
  to your speakers by accident.

## Files

- Config: `%APPDATA%\com.voicestudio.desktop\config.json`. A corrupt file is kept as
  `config.invalid.json` and defaults are loaded.
- Imported sounds: `%APPDATA%\com.voicestudio.desktop\sounds\`
- Log: `%LOCALAPPDATA%\com.voicestudio.desktop\logs\Voice Studio.log`
