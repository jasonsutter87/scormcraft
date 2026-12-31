//! `cargo run -p scormcraft-capture --example record <seconds> <folder>`:
//! record the main screen, and write the pictures to the folder.

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let seconds = args.next().and_then(|s| s.parse().ok()).unwrap_or(5);
    let folder = args.next().ok_or("name a folder for the pictures")?;
    println!("allowed: {}", scormcraft_capture::allowed());
    let sources = scormcraft_capture::sources()?;
    println!("{} screens and windows", sources.len());
    let recording = scormcraft_capture::Recording::start(sources[0].target)?;
    std::thread::sleep(std::time::Duration::from_secs(seconds));
    for (i, shot) in recording.stop(false)?.iter().enumerate() {
        println!("{i}: {}x{} {:?}", shot.width, shot.height, shot.click);
        std::fs::write(format!("{folder}/{i}.png"), &shot.png).map_err(|e| e.to_string())?;
    }
    Ok(())
}
