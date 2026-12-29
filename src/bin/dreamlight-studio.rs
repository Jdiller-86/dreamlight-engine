#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
use clap::Parser;
use dreamlight::{desktop, scene::Quality};
use std::path::PathBuf;
#[derive(Parser)]
#[command(version, about = "Open Dreamlight Studio, a scene, or an exported game")]
struct Args {
    scene: Option<PathBuf>,
    #[arg(long)]
    play: bool,
    #[arg(long)]
    mute: bool,
    #[arg(long, default_value_t = 0)]
    smoke_frames: u64,
    #[arg(long, default_value = "High")]
    quality: String,
}
fn main() {
    let args = Args::parse();
    let result = (|| -> anyhow::Result<()> {
        let quality: Quality = serde_json::from_value(args.quality.into())?;
        desktop::launch(args.scene, args.play, quality, args.smoke_frames, args.mute)
    })();
    if let Err(e) = result {
        eprintln!("{e:#}");
        if args.smoke_frames == 0 {
            rfd::MessageDialog::new()
                .set_level(rfd::MessageLevel::Error)
                .set_title("Dreamlight")
                .set_description(format!("{e:#}"))
                .show();
        }
        std::process::exit(1);
    }
}
