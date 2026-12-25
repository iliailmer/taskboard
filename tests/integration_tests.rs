use serde_json::Value;
use std::env;
use std::fs;
use std::path::PathBuf;
use tempfile::TempDir;

// Helper to run a tsk command with a specific file
fn run_command(temp_dir: &PathBuf, args: &[&str]) -> std::process::Output {
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    let binary_path = format!("{}/target/debug/tsk", manifest_dir);

    std::process::Command::new(&binary_path)
        .args(args)
        .current_dir(temp_dir)
        .output()
        .expect("Failed to run command")
}

fn read_json(temp_dir: &PathBuf) -> Value {
    let output = run_command(temp_dir, &["--file", ".tasklist", "show", "--json"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn ok(temp_dir: &PathBuf, args: &[&str]) {
    let mut full = vec!["--file", ".tasklist"];
    full.extend_from_slice(args);
    let output = run_command(temp_dir, &full);
    assert!(
        output.status.success(),
        "{:?}: {}",
        args,
        String::from_utf8_lossy(&output.stderr)
    );
}

fn fails(temp_dir: &PathBuf, args: &[&str], expected_stderr: &str) {
    let mut full = vec!["--file", ".tasklist"];
    full.extend_from_slice(args);
    let output = run_command(temp_dir, &full);
    assert!(!output.status.success(), "{:?} should fail", args);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains(expected_stderr), "stderr: {}", stderr);
}

#[test]
fn test_task_lifecycle() {
    let temp_dir = TempDir::new().unwrap();
    let dir = temp_dir.path().to_path_buf();
    let title = "Quote \" and 🎉";
    let description = "first\nsecond \\ \"quoted\"";

    ok(&dir, &["add", title, "--description", description]);
    ok(&dir, &["add", "Second"]);
    let tasks = read_json(&dir);
    assert_eq!(tasks[0]["id"], 1);
    assert_eq!(tasks[0]["title"], title);
    assert_eq!(tasks[0]["description"], description);
    assert_eq!(tasks[0]["status"], "not_started");
    assert_eq!(tasks[1]["id"], 2);

    ok(&dir, &["update", "--id", "1", "--title", "Renamed"]);
    ok(&dir, &["update", "--id", "1", "--status", "done"]);
    let tasks = read_json(&dir);
    assert_eq!(tasks[0]["title"], "Renamed");
    assert_eq!(tasks[0]["description"], description);
    assert_eq!(tasks[0]["status"], "done");

    fails(&dir, &["update", "--id", "1"], "Nothing to update");
    fails(
        &dir,
        &["update", "--id", "999", "--status", "done"],
        "not found",
    );
    fails(&dir, &["delete", "--id", "999"], "not found");
    fails(&dir, &["add", "--title", "\t\n"], "title cannot be empty");

    ok(&dir, &["delete", "--id", "1"]);
    let tasks = read_json(&dir);
    assert_eq!(tasks.as_array().unwrap().len(), 1);
    assert_eq!(tasks[0]["id"], 2);
}

#[test]
fn test_deleted_id_is_not_reused() {
    let temp_dir = TempDir::new().unwrap();
    let dir = temp_dir.path().to_path_buf();

    ok(&dir, &["add", "First"]);
    ok(&dir, &["add", "Second"]);
    ok(&dir, &["delete", "--id", "2"]);
    ok(&dir, &["add", "Third"]);

    let tasks = read_json(&dir);
    assert_eq!(tasks[1]["id"], 3);
}

#[test]
fn test_separators_in_title_do_not_corrupt_row() {
    let temp_dir = TempDir::new().unwrap();
    let dir = temp_dir.path().to_path_buf();

    ok(&dir, &["add", "part1\tpart2\npart3"]);

    let content = fs::read_to_string(dir.join(".tasklist")).unwrap();
    let row = content.lines().find(|l| !l.starts_with('#')).unwrap();
    assert_eq!(row.split('\t').count(), 6, "row: {:?}", row);
    assert!(row.contains("part1 part2 part3"));
}

#[test]
fn test_legacy_format_is_read_and_migrated() {
    let temp_dir = TempDir::new().unwrap();
    let dir = temp_dir.path().to_path_buf();
    fs::write(
        dir.join(".tasklist"),
        "1\t🚀 Not Started\tOld 1\t2025-01-01 10:00\n2\t✅ Done\tOld 2\t2025-01-01 11:00\n",
    )
    .unwrap();

    let tasks = read_json(&dir);
    assert_eq!(tasks[0]["title"], "Old 1");
    assert_eq!(tasks[0]["priority"], "none");

    ok(&dir, &["add", "New"]);
    let content = fs::read_to_string(dir.join(".tasklist")).unwrap();
    assert!(content.starts_with("#max_id=3"), "content: {content}");
    assert!(
        content
            .lines()
            .filter(|l| !l.starts_with('#'))
            .all(|l| l.split('\t').count() == 6),
        "content: {content}"
    );
}

#[test]
fn test_concurrent_adds_do_not_lose_tasks() {
    let temp_dir = TempDir::new().unwrap();
    let dir = temp_dir.path().to_path_buf();
    let binary_path = format!("{}/target/debug/tsk", env!("CARGO_MANIFEST_DIR"));

    let children: Vec<_> = (1..=8)
        .map(|i| {
            std::process::Command::new(&binary_path)
                .args(["--file", ".tasklist", "add", &format!("Concurrent {}", i)])
                .current_dir(&dir)
                .spawn()
                .expect("Failed to spawn command")
        })
        .collect();
    for mut child in children {
        assert!(child.wait().unwrap().success());
    }

    let tasks = read_json(&dir);
    assert_eq!(tasks.as_array().unwrap().len(), 8);
    let content = fs::read_to_string(dir.join(".tasklist")).unwrap();
    assert!(content.starts_with("#max_id=8"), "content: {content}");
}

#[test]
fn test_lockfile() {
    let temp_dir = TempDir::new().unwrap();
    let temp_path = temp_dir.path().to_path_buf();
    let args = ["add", "Task"];
    let _ = run_command(&temp_path, &args);

    let list_exists = temp_path.join(".tasklist").exists();
    let lock_exists = temp_path.join(".tasklist.lock").exists();

    assert!(list_exists);
    assert!(!lock_exists);
}

// Runs a command on a tasklist with the given content. The command must fail,
// name the file on stderr, print nothing on stdout, and leave the file as it was.
fn assert_rejected(content: &str, args: &[&str]) {
    let temp_dir = TempDir::new().unwrap();
    let dir = temp_dir.path().to_path_buf();
    let path = dir.join(".tasklist");
    fs::write(&path, content).unwrap();

    let mut full = vec!["--file", ".tasklist"];
    full.extend_from_slice(args);
    let output = run_command(&dir, &full);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(
        !output.status.success(),
        "{:?} should fail\nstdout: {}",
        args,
        stdout
    );
    assert!(stderr.contains(".tasklist"), "stderr: {}", stderr);
    assert!(stdout.is_empty(), "stdout: {}", stdout);
    assert_eq!(fs::read_to_string(&path).unwrap(), content);
}

const GOOD_ROW: &str = "1\t🚀 Not Started\tTask\t\t2025-01-01 10:00\n";

#[test]
fn test_bad_max_id_header_is_rejected() {
    let content = format!("#max_id=abc\n{GOOD_ROW}");
    assert_rejected(&content, &["show", "--json"]);
    assert_rejected(&content, &["add", "New"]);
}

#[test]
fn test_truncated_row_is_rejected() {
    let content = format!("#max_id=2\n{GOOD_ROW}2\t🚀 Not Started\n");
    assert_rejected(&content, &["show", "--json"]);
    assert_rejected(&content, &["add", "New"]);
    assert_rejected(&content, &["delete", "--id", "1"]);
}

#[cfg(unix)]
#[test]
fn test_unreadable_file_is_not_replaced() {
    use std::os::unix::fs::PermissionsExt;

    let temp_dir = TempDir::new().unwrap();
    let dir = temp_dir.path().to_path_buf();
    let path = dir.join(".tasklist");
    let content = format!("#max_id=1\n{GOOD_ROW}");
    fs::write(&path, &content).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();

    let output = run_command(&dir, &["--file", ".tasklist", "add", "New"]);

    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "add should fail");
    assert!(stderr.contains(".tasklist"), "stderr: {}", stderr);
    assert_eq!(fs::read_to_string(&path).unwrap(), content);
}

#[cfg(unix)]
#[test]
fn test_failed_write_keeps_old_file() {
    use std::os::unix::fs::PermissionsExt;

    let temp_dir = TempDir::new().unwrap();
    let dir = temp_dir.path().to_path_buf();
    let path = dir.join(".tasklist");
    let content = format!("#max_id=1\n{GOOD_ROW}");
    fs::write(&path, &content).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o555)).unwrap();

    let output = run_command(&dir, &["--file", ".tasklist", "add", "New"]);

    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(!output.status.success(), "add should fail");
    assert_eq!(fs::read_to_string(&path).unwrap(), content);
    let leftovers: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .filter(|n| n != ".tasklist")
        .collect();
    assert!(leftovers.is_empty(), "leftover files: {:?}", leftovers);
}

#[test]
fn test_unknown_comment_line_is_ignored() {
    let temp_dir = TempDir::new().unwrap();
    let dir = temp_dir.path().to_path_buf();
    fs::write(
        dir.join(".tasklist"),
        format!("# my notes\n#max_id=1\n{GOOD_ROW}"),
    )
    .unwrap();

    assert_eq!(read_json(&dir)[0]["id"], 1);
}

#[test]
fn test_mutations_report_the_affected_task() {
    let temp_dir = TempDir::new().unwrap();
    let dir = temp_dir.path().to_path_buf();
    let stdout = |args: &[&str]| {
        let mut full = vec!["--file", ".tasklist"];
        full.extend_from_slice(args);
        let output = run_command(&dir, &full);
        assert!(output.status.success(), "{:?}", args);
        String::from_utf8(output.stdout).unwrap()
    };

    assert_eq!(stdout(&["add", "First"]), "Added #1: First\n");

    let added: Value = serde_json::from_str(&stdout(&["add", "Second", "--json"])).unwrap();
    assert_eq!(added, read_json(&dir)[1]);

    let updated: Value = serde_json::from_str(&stdout(&[
        "update", "--id", "2", "--status", "done", "--json",
    ]))
    .unwrap();
    assert_eq!(updated["status"], "done");
    assert_eq!(updated, read_json(&dir)[1]);

    let deleted: Value = serde_json::from_str(&stdout(&["delete", "--id", "2", "--json"])).unwrap();
    assert_eq!(deleted["id"], 2);
    assert_eq!(read_json(&dir).as_array().unwrap().len(), 1);
}

#[test]
fn test_show_filters() {
    let temp_dir = TempDir::new().unwrap();
    let dir = temp_dir.path().to_path_buf();
    let ids = |args: &[&str]| -> Vec<i64> {
        let mut full = vec!["--file", ".tasklist", "show", "--json"];
        full.extend_from_slice(args);
        let output = run_command(&dir, &full);
        assert!(output.status.success(), "{:?}", args);
        let tasks: Value = serde_json::from_slice(&output.stdout).unwrap();
        tasks
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["id"].as_i64().unwrap())
            .collect()
    };

    assert_eq!(ids(&[]), Vec::<i64>::new());

    ok(
        &dir,
        &["add", "Write docs", "--description", "README section"],
    );
    ok(&dir, &["add", "Fix bug"]);
    ok(&dir, &["add", "Fix docs typo"]);
    ok(&dir, &["update", "--id", "2", "--status", "ip"]);
    ok(&dir, &["update", "--id", "3", "--status", "ip"]);

    assert_eq!(ids(&[]), [1, 2, 3]);
    assert_eq!(ids(&["--id", "2"]), [2]);
    assert_eq!(ids(&["--status", "ip"]), [2, 3]);
    assert_eq!(ids(&["--status", "not_started"]), [1]);
    assert_eq!(ids(&["--status", "todo"]), [1]);
    assert_eq!(ids(&["--search", "readme"]), [1]);
    assert_eq!(ids(&["--status", "ip", "--search", "docs"]), [3]);
    assert_eq!(ids(&["--id", "9"]), Vec::<i64>::new());

    let table = |args: &[&str]| {
        let mut full = vec!["--file", ".tasklist", "show"];
        full.extend_from_slice(args);
        String::from_utf8(run_command(&dir, &full).stdout).unwrap()
    };
    assert!(!table(&[]).contains("README section"));
    assert!(table(&["--full"]).contains("README section"));
    assert!(table(&["1"]).contains("README section"));
}

#[test]
fn test_task_id_as_positional_argument() {
    let temp_dir = TempDir::new().unwrap();
    let dir = temp_dir.path().to_path_buf();
    ok(&dir, &["add", "First"]);
    ok(&dir, &["add", "Second"]);

    ok(&dir, &["update", "2", "--status", "done"]);
    assert_eq!(read_json(&dir)[1]["status"], "done");

    let output = run_command(&dir, &["--file", ".tasklist", "show", "2", "--json"]);
    let shown: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(shown.as_array().unwrap().len(), 1);
    assert_eq!(shown[0]["id"], 2);

    ok(&dir, &["rm", "1"]);
    assert_eq!(read_json(&dir).as_array().unwrap().len(), 1);

    fails(&dir, &["rm", "2", "--id", "2"], "cannot be used with");
    fails(&dir, &["update", "--status", "done"], "required");
}

#[test]
fn test_init_creates_empty_tasklist_once() {
    let temp_dir = TempDir::new().unwrap();
    let dir = temp_dir.path().to_path_buf();

    let output = run_command(&dir, &["init"]);
    assert!(output.status.success());
    assert_eq!(
        fs::read_to_string(dir.join(".tasklist")).unwrap(),
        "#max_id=0\n"
    );
    assert_eq!(read_json(&dir), serde_json::json!([]));

    ok(&dir, &["add", "Keep me"]);
    let before = fs::read_to_string(dir.join(".tasklist")).unwrap();
    fails(&dir, &["init"], "already exists");
    assert_eq!(fs::read_to_string(dir.join(".tasklist")).unwrap(), before);

    let output = run_command(&dir, &["--file", "other.tasklist", "init"]);
    assert!(output.status.success());
    assert!(dir.join("other.tasklist").exists());

    let output = run_command(&dir, &["--file", "missing/dir/.tasklist", "init"]);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("does not exist"));
}

#[test]
fn test_tasklist_is_found_in_parent_directories() {
    let temp_dir = TempDir::new().unwrap();
    let root = temp_dir.path().to_path_buf();
    let deep = root.join("src").join("deep");
    fs::create_dir_all(&deep).unwrap();
    let json = |dir: &PathBuf| -> Value {
        let output = run_command(dir, &["show", "--json"]);
        assert!(output.status.success());
        serde_json::from_slice(&output.stdout).unwrap()
    };

    fs::create_dir(root.join(".git")).unwrap();
    assert!(run_command(&deep, &["add", "From deep"]).status.success());
    assert!(root.join(".tasklist").exists());
    assert!(!deep.join(".tasklist").exists());

    fs::write(deep.join(".tasklist"), "#max_id=0\n").unwrap();
    assert_eq!(json(&deep), serde_json::json!([]));
    assert_eq!(json(&root.join("src"))[0]["title"], "From deep");

    let output = run_command(&deep, &["--file", "../../.tasklist", "show", "--json"]);
    let tasks: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(tasks[0]["title"], "From deep");
}

// The workflow an agent or script relies on: every step is checked by exit
// code and parsed JSON only, with no --file and no rendered output.
#[test]
fn test_agent_lifecycle() {
    let temp_dir = TempDir::new().unwrap();
    let dir = temp_dir.path().to_path_buf();
    let run = |args: &[&str]| -> (i32, String) {
        let output = run_command(&dir, args);
        (
            output.status.code().unwrap(),
            String::from_utf8(output.stdout).unwrap(),
        )
    };
    let json = |args: &[&str]| -> Value {
        let (code, stdout) = run(args);
        assert_eq!(code, 0, "{:?}", args);
        serde_json::from_str(&stdout).unwrap()
    };

    assert_eq!(run(&["init"]).0, 0);
    assert_eq!(json(&["show", "--json"]), serde_json::json!([]));

    let first = json(&["add", "Ship it", "--description", "body", "--json"]);
    assert_eq!(first["id"], 1);
    assert_eq!(first["status"], "not_started");
    assert_eq!(json(&["add", "Second", "--json"])["id"], 2);

    let updated = json(&["update", "1", "--status", "done", "--json"]);
    assert_eq!(updated["status"], "done");
    assert_eq!(updated["description"], "body");
    assert_eq!(json(&["show", "1", "--json"]), serde_json::json!([updated]));

    assert_eq!(json(&["delete", "1", "--json"])["id"], 1);
    let remaining = json(&["show", "--json"]);
    assert_eq!(remaining.as_array().unwrap().len(), 1);
    assert_eq!(remaining[0]["id"], 2);

    assert_eq!(run(&["delete", "1", "--json"]), (1, String::new()));
    assert_eq!(run(&["init"]).0, 1);
}

#[test]
fn test_task_priority_sort_filter_and_legacy_compat() {
    let temp_dir = TempDir::new().unwrap();
    let dir = temp_dir.path().to_path_buf();

    // 5-field row from v0.3/v0.4 loads cleanly as priority = "none"
    fs::write(
        dir.join(".tasklist"),
        "#max_id=1\n1\t🚀 Not Started\tLegacy task\tbody\t2025-01-01 10:00\n",
    )
    .unwrap();
    assert_eq!(read_json(&dir)[0]["priority"], "none");

    ok(&dir, &["add", "Low item", "-p", "low"]);
    ok(&dir, &["add", "Urgent item", "-p", "urgent"]);
    ok(&dir, &["add", "High item", "-p", "p1"]);

    // Sorted by priority (p0, p1, p3, none) then by id
    let tasks = read_json(&dir);
    let ids: Vec<i64> = tasks
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].as_i64().unwrap())
        .collect();
    assert_eq!(ids, vec![3, 4, 2, 1]);
    assert_eq!(tasks[0]["priority"], "p0");

    // Update and clear priority, filter by priority, reject invalid priority
    ok(&dir, &["update", "1", "-p", "p0"]);
    ok(&dir, &["update", "3", "-p", "none"]);
    let filtered = run_command(&dir, &["--file", ".tasklist", "show", "-p", "p0", "--json"]);
    assert!(filtered.status.success());
    let p0: Value = serde_json::from_slice(&filtered.stdout).unwrap();
    assert_eq!(p0.as_array().unwrap().len(), 1);
    assert_eq!(p0[0]["id"], 1);

    fails(&dir, &["add", "Bad", "-p", "critical"], "invalid value");
}
