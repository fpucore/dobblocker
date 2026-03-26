use std::fs;
use std::path::Path;
use std::process::Command;
use std::io::{self, Write};

fn run_cmd(cmd: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(cmd).args(args).output().ok()?;
    Some(String::from_utf8_lossy(&output.stdout).to_string())
}

fn run_cmd_status(cmd: &str, args: &[&str]) -> bool {
    Command::new(cmd).args(args).status().map(|s| s.success()).unwrap_or(false)
}

fn test_homed() -> bool {
    println!("\n=== Testing for systemd-homed usage ===");

    let active = run_cmd_status("systemctl", &["is-active", "systemd-homed.service"]);
    if active {
        println!("systemd-homed.service is ACTIVE -> your system likely uses homed or is configured for it.");
    } else {
        println!("systemd-homed.service is not active (inactive/unknown) -> typical non-homed setup.");
    }

    let homectl_available = run_cmd_status("homectl", &["--version"]);
    if homectl_available {
        println!("homectl is available. Listing homed users (if any):");
        if let Some(out) = run_cmd("homectl", &["list", "--no-pager"]) {
            if out.trim().is_empty() {
                println!("No homed users found.");
            } else {
                println!("{}", out);
            }
        }
    } else {
        println!("homectl not found or not functional -> strong sign you are not using systemd-homed.");
    }

    let user = whoami::username();
    let userdbctl_available = run_cmd_status("userdbctl", &["--version"]);
    if userdbctl_available {
        println!("\nInspecting userdb record for {} via userdbctl:", user);
        if let Some(out) = run_cmd("userdbctl", &["user", &user, "--no-pager"]) {
            println!("{}", out);
        }
    } else {
        println!("userdbctl not available; skipping detailed record inspection.");
    }

    println!("\nInterpretation:");
    println!("- If systemd-homed.service is inactive, homectl shows no users, and your regular users live in /etc/passwd, you are effectively NON-HOMED.");
    println!("- In that case, masking systemd-userdbd is generally safe for logins/home directories.");
    println!("- If you see active systemd-homed OR homed users, be cautious. If you are unsure, then test changes in a VM first.");

    active && homectl_available
}

fn scrub_birthdate_for_homed_users() {
    println!("\n=== Scrubbing birthDate for homed users (experimental) ===");

    let homectl_available = run_cmd_status("homectl", &["--version"]);
    let userdbctl_available = run_cmd_status("userdbctl", &["--version"]);

    if !homectl_available || !userdbctl_available {
        eprintln!("homectl and/or userdbctl not available. This option is only for homed setups.");
        return;
    }

    let users_out = run_cmd("homectl", &["list", "--no-pager"]).unwrap_or_default();
    let mut homed_users = Vec::new();
    for line in users_out.lines() {
        if line.trim().is_empty() || line.starts_with("NAME") || line.starts_with("─") {
            continue;
        }
        let name = line.split_whitespace().next().unwrap_or("");
        if !name.is_empty() {
            homed_users.push(name.to_string());
        }
    }

    if homed_users.is_empty() {
        println!("No homed users found; nothing to scrub.");
        return;
    }

    for user in homed_users {
        println!("Checking userdb record for {}...", user);
        if let Some(out) = run_cmd("userdbctl", &["user", &user, "--no-pager"]) {
            if out.contains("birthDate") || out.contains("birthdate") {
                println!("  birthDate present for {} -> attempting to scrub via homectl update", user);
                let ok = run_cmd_status("homectl", &["update", &user, "--birth-date="]);
                if ok {
                    println!("  Scrubbed birthDate for {}.", user);
                } else {
                    eprintln!("  Failed to scrub birthDate for {}.", user);
                }
            } else {
                println!("  No birthDate field found for {}.", user);
            }
        } else {
            eprintln!("  Failed to query userdb for {}.", user);
        }
    }

    println!("Done. Re-run the homed test option to confirm birthDate has been scrubbed.");
}

fn print_banner() {
    println!(r#"  
    =============================================================
           DOBBlocker v1.1.2 - Harmonious Platform Systems
                  systemd-userdbd age-privacy tool.
    =============================================================
    "#);
}

fn main() {
    print_banner();

    println!("DOBBlocker – systemd-userdbd / age-privacy tool for Linux");
    println!("=============================================================");
    println!("");
    println!("1. Disable (mask) systemd-userdbd");
    println!("2. Enable (unmask and restore)");
    println!("3. Test if system is homed / non-homed");
    println!("4. Scrub birthDate for homed users (experimental)");
    println!("0. Exit");
    println!("");
    print!("Choose: ");
    io::stdout().flush().unwrap();

    let mut input = String::new();
    io::stdin().read_line(&mut input).unwrap();
    let choice: u32 = input.trim().parse().unwrap_or(0);

    let socket_symlink = "/etc/systemd/system/sockets.target.wants/systemd-userdbd.socket";
    let backup_symlink = "/etc/systemd/system/sockets.target.wants/systemd-userdbd.socket.bak";

    match choice {
        1 => {
            println!("Disabling systemd-userdbd...");
            run_cmd_status("systemctl", &["stop", "systemd-userdbd.service", "systemd-userdbd.socket"]);
            run_cmd_status("systemctl", &["disable", "systemd-userdbd.service", "systemd-userdbd.socket"]);

            if Path::new(socket_symlink).exists() {
                if fs::rename(socket_symlink, backup_symlink).is_ok() {
                    println!("Backed up {} to {}", socket_symlink, backup_symlink);
                }
            }

            if !run_cmd_status("systemctl", &["mask", "systemd-userdbd.service", "systemd-userdbd.socket"]) {
                eprintln!("Failed to mask systemd-userdbd.");
                return;
            }
            run_cmd_status("systemctl", &["daemon-reload"]);

            println!("Verification:");
            if let Some(out) = run_cmd("systemctl", &["is-enabled", "systemd-userdbd.service"]) {
                print!("{}", out);
            }
            if let Some(out) = run_cmd("systemctl", &["is-enabled", "systemd-userdbd.socket"]) {
                print!("{}", out);
            }
            println!("Done. Reboot recommended.");
        }
        2 => {
            println!("Enabling systemd-userdbd...");
            run_cmd_status("systemctl", &["unmask", "systemd-userdbd.service", "systemd-userdbd.socket"]);
            run_cmd_status("systemctl", &["daemon-reload"]);

            if Path::new(backup_symlink).exists() {
                if fs::rename(backup_symlink, socket_symlink).is_ok() {
                    println!("Restored {} from backup", socket_symlink);
                }
            }

            run_cmd_status("systemctl", &["enable", "--now", "systemd-userdbd.socket"]);

            println!("Verification:");
            if let Some(out) = run_cmd("systemctl", &["is-enabled", "systemd-userdbd.service"]) {
                print!("{}", out);
            }
            if let Some(out) = run_cmd("systemctl", &["is-enabled", "systemd-userdbd.socket"]) {
                print!("{}", out);
            }
            println!("Done.");
        }
        3 => {
            test_homed();
        }
        4 => {
            let homed_active = test_homed();
            if !homed_active {
                println!("\nIt does not look like you are actively using systemd-homed. Option 4 is intended for homed setups.");
            } else {
                scrub_birthdate_for_homed_users();
            }
        }
        _ => {
            println!("Exiting.");
        }
    }
}
