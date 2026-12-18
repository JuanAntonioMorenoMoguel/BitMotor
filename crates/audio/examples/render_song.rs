//! Renders a .bitmusic song once to raw stereo f32 samples (48000 Hz, interleaved):
//!     cargo run -p bitmotor-audio --example render_song -- song.bitmusic out.raw
fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: render_song song.bitmusic out.raw");
        std::process::exit(2);
    }
    let text = std::fs::read_to_string(&args[1]).expect("cannot read the song");
    let song = bitmotor_audio::Song::parse(&text, &args[1]).expect("not a song");
    let samples = song.render(1, 0);
    let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
    std::fs::write(&args[2], bytes).expect("cannot write");
    println!("{}", samples.len());
}
