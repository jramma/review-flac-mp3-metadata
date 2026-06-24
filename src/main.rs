use colored::*;
use inquire::Text;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;
use walkdir::WalkDir;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Metadata {
    artist: Option<String>,
    title: Option<String>,
    album: Option<String>,
}

#[derive(Debug)]
struct AudioFile {
    path: PathBuf,
    metadata: Metadata,
    file_type: FileType,
}

#[derive(Debug, PartialEq)]
enum FileType {
    Flac,
    Mp3,
    Unknown,
}

impl FileType {
    fn from_path(path: &Path) -> Self {
        match path.extension().and_then(|ext| ext.to_str()) {
            Some("flac") => FileType::Flac,
            Some("mp3") => FileType::Mp3,
            _ => FileType::Unknown,
        }
    }
}

impl AudioFile {
    fn new(path: PathBuf) -> Self {
        let file_type = FileType::from_path(&path);
        let metadata = Self::extract_metadata(&path, &file_type);

        AudioFile {
            path,
            metadata,
            file_type,
        }
    }

    fn extract_metadata(path: &Path, file_type: &FileType) -> Metadata {
        let mut metadata = Metadata::default();

        // Use ffprobe to extract metadata
        let output = Command::new("ffprobe")
            .args([
                "-v",
                "quiet",
                "-show_entries",
                "format_tags=artist,title,album",
                "-of",
                "default=noprint_wrappers=1:nokey=1",
                path.to_str().unwrap_or(""),
            ])
            .output();

        if let Ok(output) = output {
            let stdout = String::from_utf8_lossy(&output.stdout);
            let lines: Vec<&str> = stdout.lines().collect();

            // ffprobe returns artist, title, album in order
            if lines.len() >= 3 {
                metadata.artist = Some(lines[0].trim().to_string()).filter(|s| !s.is_empty());
                metadata.title = Some(lines[1].trim().to_string()).filter(|s| !s.is_empty());
                metadata.album = Some(lines[2].trim().to_string()).filter(|s| !s.is_empty());
            }
        }

        // If ffprobe fails, try specific methods
        if metadata.artist.is_none() || metadata.title.is_none() || metadata.album.is_none() {
            let fallback = Self::extract_metadata_fallback(path, file_type);
            if metadata.artist.is_none() {
                metadata.artist = fallback.artist;
            }
            if metadata.title.is_none() {
                metadata.title = fallback.title;
            }
            if metadata.album.is_none() {
                metadata.album = fallback.album;
            }
        }

        metadata
    }

    fn extract_metadata_fallback(path: &Path, file_type: &FileType) -> Metadata {
        let mut metadata = Metadata::default();

        match file_type {
            FileType::Flac => {
                // Use metaflac for FLAC
                let output = Command::new("metaflac")
                    .args(["--list", path.to_str().unwrap_or("")])
                    .output();

                if let Ok(output) = output {
                    let stdout = String::from_utf8_lossy(&output.stdout);
                    let re_artist = Regex::new(r"ARTIST=(.+)").unwrap();
                    let re_title = Regex::new(r"TITLE=(.+)").unwrap();
                    let re_album = Regex::new(r"ALBUM=(.+)").unwrap();

                    if let Some(cap) = re_artist.captures(&stdout) {
                        metadata.artist = Some(cap[1].trim().to_string());
                    }
                    if let Some(cap) = re_title.captures(&stdout) {
                        metadata.title = Some(cap[1].trim().to_string());
                    }
                    if let Some(cap) = re_album.captures(&stdout) {
                        metadata.album = Some(cap[1].trim().to_string());
                    }
                }
            }
            FileType::Mp3 => {
                // TODO: Check other tools
            }
            _ => {}
        }

        metadata
    }

    fn write_metadata(&self) -> Result<(), String> {
        let artist = self.metadata.artist.as_deref().unwrap_or("");
        let title = self.metadata.title.as_deref().unwrap_or("");
        let album = self.metadata.album.as_deref().unwrap_or("");

        match self.file_type {
            FileType::Flac => {
                // Remove existing tags and set new ones
                let mut cmd = Command::new("metaflac");
                cmd.arg("--remove-tag=ARTIST")
                    .arg("--remove-tag=TITLE")
                    .arg("--remove-tag=ALBUM")
                    .arg(self.path.to_str().unwrap_or(""));

                if !artist.is_empty() {
                    cmd.arg("--set-tag").arg(format!("ARTIST={}", artist));
                }
                if !title.is_empty() {
                    cmd.arg("--set-tag").arg(format!("TITLE={}", title));
                }
                if !album.is_empty() {
                    cmd.arg("--set-tag").arg(format!("ALBUM={}", album));
                }

                let status = cmd.status();
                match status {
                    Ok(status) if status.success() => Ok(()),
                    _ => Err("ERROR writing FLAC metadata".to_string()),
                }
            }
            FileType::Mp3 => {
                // Try kid3-cli tool
                let mut cmd = Command::new("kid3-cli");
                cmd.arg("-c")
                    .arg(format!("set artist '{}'", artist))
                    .arg("-c")
                    .arg(format!("set title '{}'", title))
                    .arg("-c")
                    .arg(format!("set album '{}'", album))
                    .arg(self.path.to_str().unwrap_or(""));

                let status = cmd.status();
                match status {
                    Ok(status) if status.success() => Ok(()),
                    _ => {
                        // eyeD3 fallback
                        let mut cmd = Command::new("eyeD3");
                        if !artist.is_empty() {
                            cmd.arg("--artist").arg(artist);
                        }
                        if !title.is_empty() {
                            cmd.arg("--title").arg(title);
                        }
                        if !album.is_empty() {
                            cmd.arg("--album").arg(album);
                        }
                        cmd.arg(self.path.to_str().unwrap_or(""));

                        let status = cmd.status();
                        match status {
                            Ok(status) if status.success() => Ok(()),
                            _ => Err("Error writing MP3 metadata".to_string()),
                        }
                    }
                }
            }
            _ => Err("Unsupported file type".to_string()),
        }
    }

    fn has_complete_metadata(&self) -> bool {
        self.metadata.artist.is_some()
            && self.metadata.title.is_some()
            && self.metadata.album.is_some()
            && !self.metadata.artist.as_deref().unwrap_or("").is_empty()
            && !self.metadata.title.as_deref().unwrap_or("").is_empty()
            && !self.metadata.album.as_deref().unwrap_or("").is_empty()
    }

    fn display_info(&self) {
        println!("\n{}", "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━".blue());
        println!(
            "{} {}",
            "📁 File:".yellow(),
            self.path.display().to_string().cyan()
        );
        println!("{}", "Current status:".green());
        println!(
            "  Artist: {}",
            self.metadata
                .artist
                .as_deref()
                .unwrap_or("<empty>")
                .yellow()
        );
        println!(
            "  Title:  {}",
            self.metadata.title.as_deref().unwrap_or("<empty>").yellow()
        );
        println!(
            "  Album:  {}",
            self.metadata.album.as_deref().unwrap_or("<empty>").yellow()
        );
    }

    fn prompt_for_missing(&mut self) -> bool {
        let mut updated = false;

        if self.metadata.artist.is_none()
            || self.metadata.artist.as_deref().unwrap_or("").is_empty()
        {
            println!("\n{}", "⚠️  Missing ARTIST".yellow());
            if let Ok(artist) = Text::new("Enter the artist:").prompt() {
                if !artist.is_empty() {
                    self.metadata.artist = Some(artist);
                    updated = true;
                }
            }
        }

        if self.metadata.title.is_none() || self.metadata.title.as_deref().unwrap_or("").is_empty()
        {
            println!("\n{}", "⚠️  Missing TITLE".yellow());
            if let Ok(title) = Text::new("Enter the title:").prompt() {
                if !title.is_empty() {
                    self.metadata.title = Some(title);
                    updated = true;
                }
            }
        }

        if self.metadata.album.is_none() || self.metadata.album.as_deref().unwrap_or("").is_empty()
        {
            println!("\n{}", "⚠️  Missing ALBUM".yellow());
            if let Ok(album) = Text::new("Enter the album:").prompt() {
                if !album.is_empty() {
                    self.metadata.album = Some(album);
                    updated = true;
                }
            }
        }

        updated
    }

    fn process(&mut self) -> Result<(), String> {
        self.display_info();

        if self.has_complete_metadata() {
            println!("{}", "✅ Done".green());
            return Ok(());
        }

        let updated = self.prompt_for_missing();

        if !updated {
            println!("{}", "⏭️  Skipping".yellow());
            return Ok(());
        }

        println!("\n{}", "📝 Changes to do:".blue());
        self.write_metadata()?;
        println!("{}", "✅ Metadata updated".green());

        Ok(())
    }
}

fn check_dependencies() -> Result<(), String> {
    let required = ["ffprobe", "metaflac", "kid3-cli"];
    let mut missing = Vec::new();

    for cmd in required.iter() {
        if !Command::new("which")
            .arg(cmd)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
        {
            missing.push(*cmd);
        }
    }

    if !missing.is_empty() {
        eprintln!(
            "{} Error: Missing dependencies: {}",
            "❌".red(),
            missing.join(", ").red()
        );
        eprintln!("\nInstall with:");
        eprintln!("  sudo apt install ffmpeg kid3-cli flac  # Debian/Ubuntu");
        eprintln!("  sudo yum install ffmpeg kid3 flac      # RHEL/CentOS");
        return Err("Missing dependencies".to_string());
    }

    Ok(())
}

fn scan_directory(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();

    for entry in WalkDir::new(dir)
        .follow_links(true)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        let path = entry.path();
        if path.is_file() {
            if let Some(ext) = path.extension() {
                let ext = ext.to_string_lossy().to_lowercase();
                if ext == "flac" || ext == "mp3" {
                    files.push(path.to_path_buf());
                }
            }
        }
    }

    files.sort();
    files
}

fn main() -> Result<(), String> {
    println!(
        "{}\n{}\n{}",
        "========================================".blue(),
        "   AUDIO METADATA VERIFIER              ".blue().bold(),
        "========================================".blue()
    );

    // Check dependencies
    check_dependencies()?;

    // Get directory to scan
    let search_dir = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));

    if !search_dir.exists() || !search_dir.is_dir() {
        return Err(format!(
            "The directory '{}' does not exist",
            search_dir.display()
        ));
    }

    println!(
        "\n{} {}\n{}",
        "🔍 Scanning:".green(),
        search_dir.display().to_string().cyan(),
        "📂 Looking for .flac or .mp3...".green()
    );

    let files = scan_directory(&search_dir);
    let total = files.len();

    if total == 0 {
        println!("{}", "No .flac or .mp3 files found".yellow());
        return Ok(());
    }

    println!("Found {} files to process", total);

    let mut processed = 0;
    for path in files {
        let mut audio_file = AudioFile::new(path);
        match audio_file.process() {
            Ok(_) => processed += 1,
            Err(e) => eprintln!("{} {}", "Error:".red(), e),
        }
    }

    println!(
        "\n{}\n{}",
        "========================================".blue(),
        format!("✅ Processed {} files", processed).green()
    );

    Ok(())
}
