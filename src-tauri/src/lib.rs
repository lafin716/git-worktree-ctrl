use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use std::process::Command;
use std::sync::Mutex;
use tauri::State;

// Database state
struct AppState {
    db: Mutex<Connection>,
}

// Data models
#[derive(Debug, Serialize, Deserialize)]
struct Folder {
    id: i64,
    path: String,
    name: String,
    created_at: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct Worktree {
    path: String,
    head: String,
    branch: Option<String>,
    is_bare: bool,
    is_main: bool,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
struct FolderSettings {
    folder_id: i64,
    branch_format: String,
    base_branch: String,
    path_format: String,
    ide_path: Option<String>,
}

// Helper: Run git command
fn run_git_command(cwd: &str, args: &[&str]) -> Result<String, String> {
    let output = Command::new("git")
        .args(args)
        .current_dir(cwd)
        .output()
        .map_err(|e| format!("Failed to execute git: {}", e))?;

    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).to_string())
    }
}

// Helper: Check if path is a git repository
fn is_git_repo(path: &str) -> bool {
    run_git_command(path, &["rev-parse", "--git-dir"]).is_ok()
}

// Helper: Parse git worktree list --porcelain output
fn parse_worktree_list(output: &str, main_path: &str) -> Vec<Worktree> {
    let mut worktrees = Vec::new();
    let mut current_path: Option<String> = None;
    let mut current_head: Option<String> = None;
    let mut current_branch: Option<String> = None;
    let mut is_bare = false;

    for line in output.lines() {
        if line.starts_with("worktree ") {
            // Save previous worktree if exists
            if let (Some(path), Some(head)) = (current_path.take(), current_head.take()) {
                let normalized_path = path.replace('\\', "/");
                let normalized_main = main_path.replace('\\', "/");
                worktrees.push(Worktree {
                    is_main: normalized_path == normalized_main,
                    path,
                    head,
                    branch: current_branch.take(),
                    is_bare,
                });
                is_bare = false;
            }
            current_path = Some(line[9..].to_string());
        } else if line.starts_with("HEAD ") {
            current_head = Some(line[5..].to_string());
        } else if line.starts_with("branch ") {
            current_branch = Some(line[7..].to_string());
        } else if line == "bare" {
            is_bare = true;
        }
    }

    // Don't forget the last worktree
    if let (Some(path), Some(head)) = (current_path, current_head) {
        let normalized_path = path.replace('\\', "/");
        let normalized_main = main_path.replace('\\', "/");
        worktrees.push(Worktree {
            is_main: normalized_path == normalized_main,
            path,
            head,
            branch: current_branch,
            is_bare,
        });
    }

    worktrees
}

// Initialize database
fn init_db(conn: &Connection) -> Result<(), rusqlite::Error> {
    conn.execute(
        "CREATE TABLE IF NOT EXISTS folders (
            id INTEGER PRIMARY KEY,
            path TEXT NOT NULL UNIQUE,
            name TEXT NOT NULL,
            created_at TEXT DEFAULT CURRENT_TIMESTAMP
        )",
        [],
    )?;
    conn.execute(
        "CREATE TABLE IF NOT EXISTS folder_settings (
            folder_id INTEGER PRIMARY KEY,
            branch_format TEXT NOT NULL DEFAULT 'feature/{name}',
            base_branch TEXT NOT NULL DEFAULT 'origin/develop',
            path_format TEXT NOT NULL DEFAULT '../{folder}_{name}',
            FOREIGN KEY(folder_id) REFERENCES folders(id) ON DELETE CASCADE
        )",
        [],
    )?;
    conn.execute(
        "CREATE TABLE IF NOT EXISTS global_settings (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL
        )",
        [],
    )?;

    // Migration: Add ide_path column to folder_settings if it doesn't exist
    let _ = conn.execute(
        "ALTER TABLE folder_settings ADD COLUMN ide_path TEXT",
        [],
    );

    Ok(())
}

// Tauri Commands

#[tauri::command]
fn add_folder(state: State<AppState>, path: String) -> Result<Folder, String> {
    // Check if it's a git repository
    if !is_git_repo(&path) {
        return Err("Not a valid Git repository".to_string());
    }

    // Extract folder name from path
    let name = std::path::Path::new(&path)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path.clone());

    let db = state.db.lock().map_err(|e| e.to_string())?;

    db.execute(
        "INSERT INTO folders (path, name) VALUES (?1, ?2)",
        params![path, name],
    )
    .map_err(|e| {
        if e.to_string().contains("UNIQUE constraint failed") {
            "Folder already registered".to_string()
        } else {
            e.to_string()
        }
    })?;

    let id = db.last_insert_rowid();

    let folder: Folder = db
        .query_row(
            "SELECT id, path, name, created_at FROM folders WHERE id = ?1",
            params![id],
            |row| {
                Ok(Folder {
                    id: row.get(0)?,
                    path: row.get(1)?,
                    name: row.get(2)?,
                    created_at: row.get(3)?,
                })
            },
        )
        .map_err(|e| e.to_string())?;

    Ok(folder)
}

#[tauri::command]
fn list_folders(state: State<AppState>) -> Result<Vec<Folder>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;

    let mut stmt = db
        .prepare("SELECT id, path, name, created_at FROM folders ORDER BY name")
        .map_err(|e| e.to_string())?;

    let folders = stmt
        .query_map([], |row| {
            Ok(Folder {
                id: row.get(0)?,
                path: row.get(1)?,
                name: row.get(2)?,
                created_at: row.get(3)?,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    Ok(folders)
}

#[tauri::command]
fn remove_folder(state: State<AppState>, id: i64) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;

    db.execute("DELETE FROM folders WHERE id = ?1", params![id])
        .map_err(|e| e.to_string())?;

    Ok(())
}

#[tauri::command]
fn list_worktrees(folder_path: String) -> Result<Vec<Worktree>, String> {
    let output = run_git_command(&folder_path, &["worktree", "list", "--porcelain"])?;
    let worktrees = parse_worktree_list(&output, &folder_path);
    Ok(worktrees)
}

#[tauri::command]
fn add_worktree(
    folder_path: String,
    worktree_path: String,
    branch: String,
    base_branch: Option<String>,
) -> Result<(), String> {
    match base_branch {
        Some(base) => {
            // git worktree add -b <branch> <path> <base-branch>
            run_git_command(&folder_path, &["worktree", "add", "-b", &branch, &worktree_path, &base])?;
        }
        None => {
            // git worktree add <path> <branch>
            run_git_command(&folder_path, &["worktree", "add", &worktree_path, &branch])?;
        }
    }
    Ok(())
}

#[tauri::command]
fn remove_worktree(folder_path: String, worktree_path: String) -> Result<(), String> {
    run_git_command(&folder_path, &["worktree", "remove", &worktree_path])?;
    Ok(())
}

#[tauri::command]
fn force_remove_worktree(folder_path: String, worktree_path: String) -> Result<(), String> {
    run_git_command(&folder_path, &["worktree", "remove", "--force", &worktree_path])?;
    Ok(())
}

#[tauri::command]
fn check_branch_exists(folder_path: String, branch: String) -> Result<bool, String> {
    let output = run_git_command(&folder_path, &["branch", "--list", &branch])?;
    Ok(!output.trim().is_empty())
}

#[tauri::command]
fn delete_branch(folder_path: String, branch: String) -> Result<(), String> {
    run_git_command(&folder_path, &["branch", "-D", &branch])?;
    Ok(())
}

#[tauri::command]
fn get_folder_settings(state: State<AppState>, folder_id: i64) -> Result<FolderSettings, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;

    let result = db.query_row(
        "SELECT folder_id, branch_format, base_branch, path_format, ide_path FROM folder_settings WHERE folder_id = ?1",
        params![folder_id],
        |row| {
            Ok(FolderSettings {
                folder_id: row.get(0)?,
                branch_format: row.get(1)?,
                base_branch: row.get(2)?,
                path_format: row.get(3)?,
                ide_path: row.get(4)?,
            })
        },
    );

    match result {
        Ok(settings) => Ok(settings),
        Err(rusqlite::Error::QueryReturnedNoRows) => {
            Ok(FolderSettings {
                folder_id,
                branch_format: "feature/{name}".to_string(),
                base_branch: "origin/develop".to_string(),
                path_format: "../{folder}_{name}".to_string(),
                ide_path: None,
            })
        }
        Err(e) => Err(e.to_string()),
    }
}

#[tauri::command]
fn save_folder_settings(
    state: State<AppState>,
    folder_id: i64,
    branch_format: String,
    base_branch: String,
    path_format: String,
    ide_path: Option<String>,
) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;

    db.execute(
        "INSERT OR REPLACE INTO folder_settings (folder_id, branch_format, base_branch, path_format, ide_path) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![folder_id, branch_format, base_branch, path_format, ide_path],
    )
    .map_err(|e| e.to_string())?;

    Ok(())
}

#[tauri::command]
fn get_global_setting(state: State<AppState>, key: String) -> Result<Option<String>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let result = db.query_row(
        "SELECT value FROM global_settings WHERE key = ?1",
        params![key],
        |row| row.get::<_, String>(0),
    );
    match result {
        Ok(value) => Ok(Some(value)),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

#[tauri::command]
fn save_global_setting(state: State<AppState>, key: String, value: String) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.execute(
        "INSERT OR REPLACE INTO global_settings (key, value) VALUES (?1, ?2)",
        params![key, value],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
fn open_in_ide(ide_path: String, folder_path: String) -> Result<(), String> {
    Command::new(&ide_path)
        .arg(&folder_path)
        .spawn()
        .map_err(|e| format!("Failed to open '{}' in IDE: {}", folder_path, e))?;
    Ok(())
}

#[tauri::command]
fn try_open_with_code(folder_path: String) -> Result<(), String> {
    Command::new("code")
        .arg(&folder_path)
        .spawn()
        .map_err(|e| format!("Failed to open with code: {}", e))?;
    Ok(())
}

#[cfg(target_os = "windows")]
#[tauri::command]
fn open_with_dialog(folder_path: String) -> Result<(), String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::{SHOpenWithDialog, OPENASINFO, OAIF_EXEC};

    let wide_path: Vec<u16> = OsStr::new(&folder_path)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    let info = OPENASINFO {
        pcszFile: wide_path.as_ptr(),
        pcszClass: std::ptr::null(),
        oaifInFlags: OAIF_EXEC,
    };

    let result = unsafe { SHOpenWithDialog(std::ptr::null_mut(), &info) };

    if result == 0 {
        Ok(())
    } else {
        Err(format!("Failed to open dialog: 0x{:08X}", result))
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Initialize database
    let app_dir = dirs::data_local_dir()
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join("gitworktreectrl");

    std::fs::create_dir_all(&app_dir).expect("Failed to create app directory");

    let db_path = app_dir.join("data.db");
    let conn = Connection::open(&db_path).expect("Failed to open database");
    init_db(&conn).expect("Failed to initialize database");

    let state = AppState {
        db: Mutex::new(conn),
    };

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            add_folder,
            list_folders,
            remove_folder,
            list_worktrees,
            add_worktree,
            remove_worktree,
            force_remove_worktree,
            check_branch_exists,
            delete_branch,
            get_folder_settings,
            save_folder_settings,
            get_global_setting,
            save_global_setting,
            open_in_ide,
            open_with_dialog,
            try_open_with_code,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
