#![forbid(unsafe_code)]

mod address;
mod chrome;
mod input;
mod profile;
mod settings;
mod suggestions;
mod window;

use std::env;
use std::error::Error;
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn Error>> {
    let mut arguments = env::args_os().skip(1).peekable();
    if arguments
        .peek()
        .is_some_and(|argument| argument == "--delete-profile")
    {
        arguments.next();
        let path = arguments
            .next()
            .ok_or("--delete-profile requires a directory")?;
        if arguments.next().is_some() || path.to_string_lossy().starts_with("--") {
            return Err("use --delete-profile DIRECTORY by itself".into());
        }
        profile::delete_profile(&PathBuf::from(path))?;
        println!("Deleted saved browsing data from the SaoLa profile.");
        return Ok(());
    }
    let mut capture = None;
    let mut profile = None;
    loop {
        match arguments.peek().and_then(|argument| argument.to_str()) {
            Some("--capture") if capture.is_none() => {
                arguments.next();
                capture = Some(PathBuf::from(
                    arguments.next().ok_or("--capture requires a PNG path")?,
                ));
            }
            Some("--profile") if profile.is_none() => {
                arguments.next();
                profile = Some(PathBuf::from(
                    arguments.next().ok_or("--profile requires a directory")?,
                ));
            }
            Some("--help") => {
                println!(
                    "Usage: saola-desktop [--profile DIRECTORY] [--capture PATH.png] [URL]\n       saola-desktop --delete-profile DIRECTORY\n       saola-desktop --version"
                );
                return Ok(());
            }
            Some("--version") => {
                println!("SaoLa {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            Some(flag) if flag.starts_with("--") => {
                return Err("unknown or repeated option; use --help".into());
            }
            _ => break,
        }
    }
    let url = arguments
        .next()
        .map(|arg| arg.into_string().map_err(|_| "URL must be valid UTF-8"))
        .transpose()?
        .unwrap_or_else(|| String::from("about:blank"));
    if arguments.next().is_some() {
        return Err("provide one web address; use --help for options".into());
    }
    window::run(
        address::parse(&url)?,
        capture,
        profile::Profile::open(profile)?,
    )
}
