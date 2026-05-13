use clap::{Parser, Subcommand, ValueEnum};
use colored::Colorize;
use indicatif::{ProgressBar, ProgressStyle};
use serde::Deserialize;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

#[derive(Parser)]
#[command(
    name = "vidpress",
    about = "🎬 vidpress — Fast video compression powered by FFmpeg",
    version = "1.0.0"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Compress a video file
    Compress {
        #[arg(short, long)]
        input: PathBuf,
        #[arg(short, long)]
        output: Option<PathBuf>,
        #[arg(short, long, default_value = "medium")]
        preset: Preset,
        #[arg(short = 'c', long, default_value = "h264")]
        codec: Codec,
        #[arg(short, long)]
        resolution: Option<String>,
        #[arg(long)]
        crf: Option<u8>,
        #[arg(long)]
        bitrate: Option<String>,
        #[arg(long, default_value_t = false)]
        no_audio: bool,
    },
    /// Show media info for a video file
    Info {
        #[arg(short, long)]
        input: PathBuf,
    },
    /// Batch compress all videos in a directory
    Batch {
        #[arg(short, long)]
        dir: PathBuf,
        #[arg(short, long)]
        output_dir: Option<PathBuf>,
        #[arg(short, long, default_value = "medium")]
        preset: Preset,
        #[arg(short = 'c', long, default_value = "h264")]
        codec: Codec,
    },
}

#[derive(ValueEnum, Clone, Debug)]
enum Preset {
    Low,
    Medium,
    High,
    Lossless,
}

#[derive(ValueEnum, Clone, Debug)]
enum Codec {
    H264,
    H265,
    Vp9,
    Av1,
}

impl Codec {
    fn ffmpeg_name(&self) -> &str {
        match self {
            Codec::H264 => "libx264",
            Codec::H265 => "libx265",
            Codec::Vp9 => "libvpx-vp9",
            Codec::Av1 => "libaom-av1",
        }
    }
    fn default_crf(&self) -> u8 {
        match self {
            Codec::H264 => 23,
            Codec::H265 => 28,
            Codec::Vp9 => 33,
            Codec::Av1 => 35,
        }
    }
    fn preferred_ext(&self) -> &str {
        match self {
            Codec::H264 | Codec::H265 => "mp4",
            Codec::Vp9 | Codec::Av1 => "webm",
        }
    }
}

impl Preset {
    fn crf_offset(&self) -> i8 {
        match self {
            Preset::Low => 10,
            Preset::Medium => 0,
            Preset::High => -6,
            Preset::Lossless => -23,
        }
    }
    fn speed_preset(&self) -> &str {
        match self {
            Preset::Low => "veryfast",
            Preset::Medium => "medium",
            Preset::High => "slow",
            Preset::Lossless => "veryslow",
        }
    }
}

#[derive(Deserialize, Debug)]
struct ProbeFormat {
    filename: String,
    size: String,
    duration: Option<String>,
    bit_rate: Option<String>,
    format_long_name: String,
    nb_streams: u32,
}

#[derive(Deserialize, Debug)]
struct ProbeStream {
    codec_type: Option<String>,
    codec_name: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    r_frame_rate: Option<String>,
    bit_rate: Option<String>,
    sample_rate: Option<String>,
}

#[derive(Deserialize, Debug)]
struct ProbeOutput {
    format: ProbeFormat,
    streams: Vec<ProbeStream>,
}

fn check_ffmpeg() -> Result<(), String> {
    let status = Command::new("ffmpeg")
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    match status {
        Ok(s) if s.success() => Ok(()),
        _ => Err("FFmpeg not found. Install it: https://ffmpeg.org/download.html".to_string()),
    }
}

fn check_ffprobe() -> bool {
    Command::new("ffprobe")
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn format_bytes(bytes: u64) -> String {
    const UNITS: &[&str] = &["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit_idx = 0;
    while value >= 1024.0 && unit_idx < UNITS.len() - 1 {
        value /= 1024.0;
        unit_idx += 1;
    }
    format!("{:.2} {}", value, UNITS[unit_idx])
}

fn parse_duration_str(s: &str) -> f64 {
    s.parse::<f64>().unwrap_or(0.0)
}

fn format_duration(secs: f64) -> String {
    let h = (secs / 3600.0) as u64;
    let m = ((secs % 3600.0) / 60.0) as u64;
    let s = (secs % 60.0) as u64;
    if h > 0 {
        format!("{:02}:{:02}:{:02}", h, m, s)
    } else {
        format!("{:02}:{:02}", m, s)
    }
}

fn default_output(input: &Path, codec: &Codec) -> PathBuf {
    let stem = input.file_stem().unwrap_or_default().to_string_lossy();
    let filename = format!("{}_compressed.{}", stem, codec.preferred_ext());
    input.parent().unwrap_or(Path::new(".")).join(filename)
}

fn probe_file(input: &Path) -> Option<ProbeOutput> {
    if !check_ffprobe() {
        return None;
    }
    let out = Command::new("ffprobe")
        .args([
            "-v",
            "quiet",
            "-print_format",
            "json",
            "-show_format",
            "-show_streams",
        ])
        .arg(input)
        .output()
        .ok()?;
    serde_json::from_slice(&out.stdout).ok()
}

fn compress_video(
    input: &Path,
    output: &Path,
    preset: &Preset,
    codec: &Codec,
    resolution: Option<&str>,
    crf_override: Option<u8>,
    bitrate: Option<&str>,
    no_audio: bool,
) -> Result<(), String> {
    let base_crf = crf_override.unwrap_or(codec.default_crf());
    let crf = ((base_crf as i16 + preset.crf_offset() as i16)
        .max(0)
        .min(51)) as u8;

    println!(
        "\n{} {} → {}",
        "Compressing:".bold().cyan(),
        input.display().to_string().yellow(),
        output.display().to_string().green()
    );
    println!(
        "  {} {} │ {} {} │ {} {}",
        "Codec:".dimmed(),
        codec.ffmpeg_name().bold(),
        "Speed:".dimmed(),
        preset.speed_preset().bold(),
        "CRF:".dimmed(),
        crf.to_string().bold()
    );
    if let Some(res) = resolution {
        println!("  {} {}", "Resolution:".dimmed(), res.bold());
    }
    if let Some(br) = bitrate {
        println!("  {} {}", "Bitrate:".dimmed(), br.bold());
    }
    println!();

    let duration_secs = probe_file(input)
        .and_then(|p| p.format.duration)
        .map(|d| parse_duration_str(&d))
        .unwrap_or(0.0);

    let mut args: Vec<String> = vec![
        "-y".into(),
        "-i".into(),
        input.to_string_lossy().into_owned(),
        "-c:v".into(),
        codec.ffmpeg_name().into(),
    ];

    if let Some(br) = bitrate {
        args.push("-b:v".into());
        args.push(br.into());
    } else {
        args.push("-crf".into());
        args.push(crf.to_string());
    }

    match codec {
        Codec::H264 | Codec::H265 => {
            args.push("-preset".into());
            args.push(preset.speed_preset().into());
        }
        Codec::Vp9 | Codec::Av1 => {
            let cpu_used = match preset {
                Preset::Low => "6",
                Preset::Medium => "4",
                Preset::High => "2",
                Preset::Lossless => "0",
            };
            args.push("-cpu-used".into());
            args.push(cpu_used.into());
        }
    }

    if let Some(res) = resolution {
        args.push("-vf".into());
        args.push(format!("scale={}", res.replace('x', ":")));
    }

    args.push("-an".into());
    args.push("-progress".into());
    args.push("pipe:2".into());
    args.push("-nostats".into());
    args.push(output.to_string_lossy().into_owned());

    let pb = if duration_secs > 0.0 {
        let pb = ProgressBar::new(duration_secs as u64);
        pb.set_style(
            ProgressStyle::with_template(
                "{spinner:.green} [{bar:45.cyan/blue}] {pos}s / {len}s  (ETA {eta})",
            )
            .unwrap()
            .progress_chars("█▓░"),
        );
        pb.enable_steady_tick(Duration::from_millis(120));
        Some(pb)
    } else {
        let pb = ProgressBar::new_spinner();
        pb.set_style(
            ProgressStyle::with_template("{spinner:.cyan} {msg}")
                .unwrap()
                .tick_strings(&["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"]),
        );
        pb.set_message("Encoding...");
        pb.enable_steady_tick(Duration::from_millis(80));
        Some(pb)
    };

    let mut child = Command::new("ffmpeg")
        .args(&args)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed to start ffmpeg: {}", e))?;

    if let Some(stderr) = child.stderr.take() {
        let reader = BufReader::new(stderr);
        for line in reader.lines().flatten() {
            if line.starts_with("out_time_ms=") {
                if let Ok(ms) = line["out_time_ms=".len()..].parse::<u64>() {
                    let secs = ms / 1_000_000;
                    if let Some(ref pb) = pb {
                        if duration_secs > 0.0 {
                            pb.set_position(secs.min(duration_secs as u64));
                        } else {
                            pb.set_message(format!("Encoded {}s...", secs));
                        }
                    }
                }
            }
        }
    }

    let status = child.wait().map_err(|e| format!("ffmpeg error: {}", e))?;
    if let Some(pb) = pb {
        pb.finish_and_clear();
    }
    if !status.success() {
        return Err(format!("ffmpeg exited with status {}", status));
    }

    if let (Ok(in_meta), Ok(out_meta)) = (std::fs::metadata(input), std::fs::metadata(output)) {
        let in_sz = in_meta.len();
        let out_sz = out_meta.len();
        let ratio = if in_sz > 0 {
            (1.0 - out_sz as f64 / in_sz as f64) * 100.0
        } else {
            0.0
        };
        println!(
            "  {} {} → {} ({:.1}% smaller)",
            "✔".green().bold(),
            format_bytes(in_sz).yellow(),
            format_bytes(out_sz).green(),
            ratio
        );
    }
    println!(
        "  {} {}\n",
        "Output:".dimmed(),
        output.display().to_string().green().bold()
    );
    Ok(())
}

fn run_compress(
    input: PathBuf,
    output: Option<PathBuf>,
    preset: Preset,
    codec: Codec,
    resolution: Option<String>,
    crf: Option<u8>,
    bitrate: Option<String>,
    no_audio: bool,
) -> Result<(), String> {
    if !input.exists() {
        return Err(format!("Input file not found: {}", input.display()));
    }
    let output_path = output.unwrap_or_else(|| default_output(&input, &codec));
    if let Some(parent) = output_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Cannot create output directory: {}", e))?;
        }
    }
    compress_video(
        &input,
        &output_path,
        &preset,
        &codec,
        resolution.as_deref(),
        crf,
        bitrate.as_deref(),
        no_audio,
    )
}

fn run_info(input: PathBuf) -> Result<(), String> {
    if !input.exists() {
        return Err(format!("File not found: {}", input.display()));
    }
    println!(
        "\n{} {}\n",
        "Media Info:".bold().cyan(),
        input.display().to_string().yellow()
    );
    let probe = probe_file(&input).ok_or("ffprobe not found. Install FFmpeg for media info.")?;
    let fmt = &probe.format;
    let size_bytes: u64 = fmt.size.parse().unwrap_or(0);
    let duration = fmt
        .duration
        .as_deref()
        .map(parse_duration_str)
        .unwrap_or(0.0);
    let bitrate: u64 = fmt
        .bit_rate
        .as_deref()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    println!("  {} {}", "Format:".bold(), fmt.format_long_name);
    println!(
        "  {} {}",
        "File Size:".bold(),
        format_bytes(size_bytes).green()
    );
    println!(
        "  {} {}",
        "Duration:".bold(),
        format_duration(duration).cyan()
    );
    println!("  {} {} kbps", "Bitrate:".bold(), bitrate / 1000);
    println!("  {} {}", "Streams:".bold(), fmt.nb_streams);
    for (i, stream) in probe.streams.iter().enumerate() {
        let ctype = stream.codec_type.as_deref().unwrap_or("unknown");
        let cname = stream.codec_name.as_deref().unwrap_or("unknown");
        match ctype {
            "video" => println!(
                "\n  {} [{}] {} │ {}x{} │ {} fps",
                "Video:".bold().magenta(),
                i,
                cname.bold(),
                stream.width.unwrap_or(0),
                stream.height.unwrap_or(0),
                stream.r_frame_rate.as_deref().unwrap_or("?")
            ),
            "audio" => println!(
                "  {} [{}] {} │ {}Hz",
                "Audio:".bold().blue(),
                i,
                cname.bold(),
                stream.sample_rate.as_deref().unwrap_or("?")
            ),
            _ => {}
        }
    }
    println!();
    Ok(())
}

fn run_batch(
    dir: PathBuf,
    output_dir: Option<PathBuf>,
    preset: Preset,
    codec: Codec,
) -> Result<(), String> {
    if !dir.exists() {
        return Err(format!("Directory not found: {}", dir.display()));
    }
    let out_dir = output_dir.unwrap_or_else(|| dir.join("compressed"));
    std::fs::create_dir_all(&out_dir)
        .map_err(|e| format!("Cannot create output directory: {}", e))?;
    let video_exts = [
        "mp4", "mkv", "mov", "avi", "webm", "flv", "m4v", "wmv", "ts",
    ];
    let entries: Vec<PathBuf> = std::fs::read_dir(&dir)
        .map_err(|e| format!("Cannot read directory: {}", e))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .map(|e| video_exts.contains(&e.to_lowercase().as_str()))
                    .unwrap_or(false)
        })
        .collect();
    if entries.is_empty() {
        println!("{}", "No video files found in directory.".yellow());
        return Ok(());
    }
    println!(
        "\n{} {} video files in {}\n",
        "Batch compressing".bold().cyan(),
        entries.len().to_string().yellow(),
        dir.display()
    );
    let (mut ok, mut errs) = (0usize, 0usize);
    for (i, input) in entries.iter().enumerate() {
        println!("{} ({}/{})", "File".dimmed(), i + 1, entries.len());
        let output = out_dir.join(format!(
            "{}.{}",
            input.file_stem().unwrap_or_default().to_string_lossy(),
            codec.preferred_ext()
        ));
        match compress_video(input, &output, &preset, &codec, None, None, None, false) {
            Ok(_) => ok += 1,
            Err(e) => {
                eprintln!("  {} {}: {}", "✗".red(), input.display(), e);
                errs += 1;
            }
        }
    }
    println!(
        "\n{} Batch complete: {} succeeded, {} failed\n",
        "✔".green().bold(),
        ok.to_string().green(),
        errs.to_string().red()
    );
    Ok(())
}

fn main() {
    let cli = Cli::parse();
    if let Err(e) = check_ffmpeg() {
        eprintln!("{} {}", "Error:".red().bold(), e);
        std::process::exit(1);
    }
    let result = match cli.command {
        Commands::Compress {
            input,
            output,
            preset,
            codec,
            resolution,
            crf,
            bitrate,
            no_audio,
        } => run_compress(
            input, output, preset, codec, resolution, crf, bitrate, no_audio,
        ),
        Commands::Info { input } => run_info(input),
        Commands::Batch {
            dir,
            output_dir,
            preset,
            codec,
        } => run_batch(dir, output_dir, preset, codec),
    };
    if let Err(e) = result {
        eprintln!("\n{} {}\n", "✗ Error:".red().bold(), e);
        std::process::exit(1);
    }
}
