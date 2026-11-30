//! sigma-user — SigmaOS user and group manager CLI
#![forbid(unsafe_code)]
//! User/group database backed by `sigmaos_user_manager`.
//! State persists as JSON under `$XDG_STATE_HOME/sigmaos/user-manager.json`.

use sigmaos_user_manager::{Group, User, UserDb};
use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::exit;

#[derive(serde::Serialize, serde::Deserialize, Default)]
struct State {
    users: Vec<User>,
    groups: Vec<Group>,
}

fn state_path() -> PathBuf {
    let base = env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let mut p = env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("/tmp"));
            p.push(".local/state");
            p
        });
    base.join("sigmaos/user-manager.json")
}

fn load() -> UserDb {
    let mut db = UserDb::new();
    if let Ok(text) = fs::read_to_string(state_path()) {
        if let Ok(state) = serde_json::from_str::<State>(&text) {
            for g in state.groups {
                let _ = db.add_group(g);
            }
            for u in state.users {
                let _ = db.add_user(u);
            }
            // Re-sync bidirectional membership (idempotent).
            for u in db.users() {
                for g in u.groups.clone() {
                    let _ = db.add_user_to_group(&u.username, &g);
                }
            }
        }
    }
    db
}

fn save(db: &UserDb) -> Result<(), String> {
    let state = State {
        users: db.users(),
        groups: db.groups(),
    };
    let path = state_path();
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    }
    let text = serde_json::to_string_pretty(&state).map_err(|e| e.to_string())?;
    fs::write(&path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

fn usage() -> ! {
    eprintln!("usage: sigma-user <command> [args]");
    eprintln!("commands:");
    eprintln!("  list                                  list users and groups");
    eprintln!("  user-add <name> <uid> [--shell S] [--home H]   add user");
    eprintln!("  group-add <name> <gid>               add group");
    eprintln!("  join <user> <group>                  add user to group");
    eprintln!("  remove <user>                        remove user");
    eprintln!("  groups [user]                        list groups (or one user's groups)");
    eprintln!("  status                                counts and state path");
    exit(2);
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        usage();
    }
    let mut db = load();
    let result: Result<(), String> = (|| {
        match args[0].as_str() {
            "list" => {
                let users = db.users();
                if users.is_empty() {
                    println!("no users");
                } else {
                    println!("users:");
                    for u in &users {
                        println!(
                            "  {} uid={} shell={} home={} groups={}",
                            u.username,
                            u.uid,
                            u.shell,
                            u.home,
                            u.groups.iter().cloned().collect::<Vec<_>>().join(",")
                        );
                    }
                }
                let groups = db.groups();
                if !groups.is_empty() {
                    println!("groups:");
                    for g in &groups {
                        println!(
                            "  {} gid={} members={}",
                            g.name,
                            g.gid,
                            g.members.iter().cloned().collect::<Vec<_>>().join(",")
                        );
                    }
                }
            }
            "user-add" => {
                if args.len() < 3 {
                    return Err(
                        "usage: sigma-user user-add <name> <uid> [--shell S] [--home H]".into(),
                    );
                }
                let uid: u32 = args[2].parse().map_err(|_| "invalid uid".to_string())?;
                let mut shell = "/bin/sh".to_string();
                let mut home = format!("/home/{}", args[1]);
                let mut i = 3;
                while i < args.len() {
                    match args[i].as_str() {
                        "--shell" => {
                            i += 1;
                            if i >= args.len() {
                                return Err("--shell requires a value".into());
                            }
                            shell = args[i].clone();
                        }
                        "--home" => {
                            i += 1;
                            if i >= args.len() {
                                return Err("--home requires a value".into());
                            }
                            home = args[i].clone();
                        }
                        other => return Err(format!("unknown option: {other}")),
                    }
                    i += 1;
                }
                db.add_user(User {
                    username: args[1].clone(),
                    uid,
                    groups: BTreeSet::new(),
                    shell,
                    home,
                })
                .map_err(|e| e.to_string())?;
                save(&db)?;
                println!("added user {}", args[1]);
            }
            "group-add" => {
                if args.len() != 3 {
                    return Err("usage: sigma-user group-add <name> <gid>".into());
                }
                let gid: u32 = args[2].parse().map_err(|_| "invalid gid".to_string())?;
                db.add_group(Group {
                    name: args[1].clone(),
                    gid,
                    members: BTreeSet::new(),
                })
                .map_err(|e| e.to_string())?;
                save(&db)?;
                println!("added group {}", args[1]);
            }
            "join" => {
                if args.len() != 3 {
                    return Err("usage: sigma-user join <user> <group>".into());
                }
                db.add_user_to_group(&args[1], &args[2])
                    .map_err(|e| e.to_string())?;
                save(&db)?;
                println!("{} joined {}", args[1], args[2]);
            }
            "remove" => {
                if args.len() != 2 {
                    return Err("usage: sigma-user remove <user>".into());
                }
                db.remove_user(&args[1]).map_err(|e| e.to_string())?;
                save(&db)?;
                println!("removed user {}", args[1]);
            }
            "groups" => {
                if args.len() == 1 {
                    for g in db.groups() {
                        println!(
                            "{} gid={} members={}",
                            g.name,
                            g.gid,
                            g.members.iter().cloned().collect::<Vec<_>>().join(",")
                        );
                    }
                } else {
                    let u = db.get_user(&args[1]).map_err(|e| e.to_string())?;
                    println!(
                        "{}: {}",
                        u.username,
                        u.groups.iter().cloned().collect::<Vec<_>>().join(", ")
                    );
                }
            }
            "status" => {
                println!("users: {}", db.user_count());
                println!("groups: {}", db.group_count());
                println!("state: {}", state_path().display());
            }
            other => return Err(format!("unknown command: {other}")),
        }
        Ok(())
    })();
    match result {
        Ok(()) => {}
        Err(e) => {
            eprintln!("sigma-user: {e}");
            if e.starts_with("unknown command") {
                usage();
            }
            exit(1);
        }
    }
}
