# taskboard

[![CI](https://github.com/iliailmer/taskboard/actions/workflows/ci.yml/badge.svg)](https://github.com/iliailmer/taskboard/actions/workflows/ci.yml)
[![Crates.io](https://img.shields.io/crates/v/taskboard.svg)](https://crates.io/crates/taskboard)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![codecov](https://codecov.io/gh/iliailmer/taskboard/branch/main/graph/badge.svg)](https://codecov.io/gh/iliailmer/taskboard)

<!-- > > [!WARNING] -->

<!-- > > This project is still in early development and mostly considered a learning experiment. -->

A fast, reliable command-line task manager written in Rust with atomic file
operations and file locking.

## Features

- Fast O(1) task ID allocation with metadata caching
- Atomic file operations prevent data corruption
- File locking prevents race conditions
- Kanban board view with terminal width auto-detection
- Interactive TUI mode
- Simple CLI with command aliases

## Installation

**Platform Support:** Linux and macOS (Windows is expected to work but is
untested)

### From crates.io

```bash
cargo install taskboard
```

### From Source

```bash
cargo install --path .
```

## Usage

### CLI Mode

```bash
# Create an empty tasklist (refuses to overwrite)
tsk init

# View tasks (default): ID, status, and title
tsk

# Also show descriptions and dates (tsk show <id> always shows them)
tsk show --full

# Add a titled task, optionally with a longer description and priority
tsk add "Task title"
tsk a "Task title" --description "Longer body" -p p0
tsk add --title "Task title" -d "Longer body" --priority urgent

# Update any combination of status, title, description, and priority
tsk update 1 --status in_progress
tsk u 1 --title "New title" --description "New body" -p high
tsk update 1 -p none  # clear priority

# Delete task
tsk delete 1
tsk rm 1  # short alias

# The ID can also be given as --id 1, for scripts

# Kanban view
tsk --kanban
tsk show --kanban

# Machine-readable view
tsk show --json

# Filter by ID, status, priority, or text in the title or description (case-insensitive);
# filters combine, and work with --kanban and --json
tsk show 3
tsk show --status ip --priority p0 --search docs

# add, update, and delete print the affected task ("Added #3: Task title");
# with --json they print it as one JSON object
tsk add "Task title" --json
```

### Status Aliases

Use shorter status values:

- `ip` = in_progress
- `d` = done
- `ns` = not_started

### Priority Aliases

Tasks sort by priority (`p0` first, `none` last), then by ID:

- `p0` = `urgent`
- `p1` = `high`
- `p2` = `medium` / `normal`
- `p3` = `low`
- `none` = default (no priority)

### Interactive TUI

Launch the interactive text-based interface:

```bash
tsk tui
```

**TUI Controls:**

- `h/j/k/l` or arrow keys - Navigate columns and tasks
- `gg` / `G` - Jump to first / last task in column
- `H` / `L` or `1/2/3` - Move task to previous / next status column (Not Started / In Progress / Done)
- `o` - Add a title, then an optional multiline description
- `i` or `e` - Edit the selected task's title, then its description
- `Enter` - Continue from title or insert a description newline
- `Ctrl+S` - Save while editing a description
- `dd` or `x` - Delete task (with confirmation)
- `u` - Undo last add, edit, move, or delete
- `/` then `n` / `N` - Search titles and descriptions, jump to next / previous match
- `r` - Reload tasks
- `?` - Toggle keybinding help overlay
- `Esc` - Cancel current mode or clear search
- `q`, `:q`, or `Ctrl+C` - Quit

### Global Flags

- `-f, --file <PATH>` - Use custom task file
- `-v, --verbose` - Show verbose output
- `-k, --kanban` - Display Kanban view

## File Format

Without `--file`, `tsk` uses the nearest `.tasklist` in the current directory or
a parent directory, as git finds `.git`. The search stops at the git repository
root; if no tasklist is found, a new one goes there (or in the current directory
outside a repository).

Tasks are stored in `.tasklist` as six tab-separated fields: ID, status, title,
escaped description, date, and priority. Embedded description newlines are
stored as `\n`; existing four- and five-field files still load and migrate on
their next mutation.

```
#max_id=3
1\t🚀 Not Started\tWrite documentation\tSee the install section\t2025-12-26 10:00\tp0
2\t⏳ In Progress\tImplement feature\tMultiline\nbody survives\t2025-12-26 11:30\t
```

## Development

```bash
# Build
cargo build

# Test
cargo test

# Format and lint
cargo fmt
cargo clippy
```

## License

MIT
