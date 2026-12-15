#![forbid(unsafe_code)]
//! SigmaOS-boot-entry — manage systemd-boot style .conf entries.
//!
//! Commands:
//!   boot-entry list                     List entries
//!   boot-entry show FILE                Show one entry
//!   boot-entry create FILE TITLE LINUX [INITRD...] [--options OPTS]
//!   boot-entry remove FILE              Delete an entry
//!
//! Entries dir: `SIGMAOS_BOOT_ENTRIES_DIR`, else /boot/loader/entries.
//! Mutating commands need write access (typically root for the ESP).

use std::process::ExitCode;

use boot_entry::{render_entry, BootEntry, Entry};

fn fail(msg: impl std::fmt::Display) -> ExitCode {
    eprintln!("sigmaos-boot-entry: {msg}");
    ExitCode::FAILURE
}

const USAGE: &str = "usage: sigmaos-boot-entry <command>\n\
         \n\
         commands:\n\
         \x20 list\n\
         \x20 show FILE.conf\n\
         \x20 create FILE.conf TITLE LINUX [INITRD...] [--options OPTS]\n\
         \x20 remove FILE.conf\n\
         \n\
         dir: $SIGMAOS_BOOT_ENTRIES_DIR or /boot/loader/entries";

fn usage() -> ! {
    eprintln!("{USAGE}");
    std::process::exit(2);
}

fn help() -> ! {
    println!("{USAGE}");
    std::process::exit(0);
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args[0] == "-h" || args[0] == "--help" {
        help();
    }
    let store = BootEntry::new();
    match args[0].as_str() {
        "list" => match store.list() {
            Ok(entries) => {
                for (path, e) in entries {
                    println!("{}", path.file_name().unwrap().to_string_lossy());
                    println!("  title:   {}", e.title);
                    println!("  linux:   {}", e.linux);
                    for i in &e.initrds {
                        println!("  initrd:  {i}");
                    }
                    if !e.options.is_empty() {
                        println!("  options: {}", e.options);
                    }
                    if let Some(v) = &e.version {
                        println!("  version: {v}");
                    }
                }
                ExitCode::SUCCESS
            }
            Err(e) => fail(e),
        },
        "show" => {
            let Some(name) = args.get(1) else { usage() };
            match store.load(name) {
                Ok(e) => {
                    print!("{}", render_entry(&e));
                    ExitCode::SUCCESS
                }
                Err(e) => fail(e),
            }
        }
        "create" => {
            let Some(name) = args.get(1) else { usage() };
            let Some(title) = args.get(2) else { usage() };
            let Some(linux) = args.get(3) else { usage() };
            let mut initrds = Vec::new();
            let mut options = String::new();
            let mut i = 4;
            while i < args.len() {
                if args[i] == "--options" {
                    if let Some(v) = args.get(i + 1) {
                        options = v.clone();
                        i += 2;
                    } else {
                        return fail("--options needs a value");
                    }
                } else {
                    initrds.push(args[i].clone());
                    i += 1;
                }
            }
            let entry = Entry {
                title: title.clone(),
                linux: linux.clone(),
                initrds,
                options,
                version: None,
            };
            match store.create(name, &entry) {
                Ok(p) => {
                    println!("created {}", p.display());
                    ExitCode::SUCCESS
                }
                Err(e) => fail(e),
            }
        }
        "remove" => {
            let Some(name) = args.get(1) else { usage() };
            match store.remove(name) {
                Ok(()) => {
                    println!("removed {name}");
                    ExitCode::SUCCESS
                }
                Err(e) => fail(e),
            }
        }
        _ => usage(),
    }
}
