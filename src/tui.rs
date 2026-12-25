use crate::manager::Mngr;
use crate::task::{Priority, Status, Task, sort_tasks};
use crossterm::{
    event::{
        self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEvent, KeyEventKind,
        KeyModifiers,
    },
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use ratatui::{
    Frame, Terminal,
    backend::CrosstermBackend,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph, Wrap},
};
use std::collections::HashMap;
use std::io;
use std::time::{Duration, Instant};

const COLUMNS: [Status; 3] = [Status::NotStarted, Status::InProgress, Status::Done];
const PENDING_KEY_TIMEOUT: Duration = Duration::from_millis(1000);

pub struct App {
    manager: Mngr,
    tasks: Vec<Task>,
    selected_column: usize, // 0 = NotStarted, 1 = InProgress, 2 = Done
    selected_row: usize,    // Index within the selected column
    list_states: [ListState; 3],
    mode: AppMode,
    input: String,
    draft_title: String,
    draft_description: String,
    search_query: String,
    pending_key: Option<(KeyCode, Instant)>,
    undo_stack: Vec<UndoAction>,
    error_message: Option<String>,
}

#[derive(PartialEq, Debug)]
enum AppMode {
    Normal,
    AddingTitle,
    AddingDescription,
    EditingTitle { id: i32 },
    EditingDescription { id: i32 },
    ConfirmDelete,
    Searching,
    Command,
    Help,
}

enum UndoAction {
    Added {
        id: i32,
    },
    Updated {
        id: i32,
        status: Status,
        title: String,
        description: String,
    },
    Deleted {
        task: Task,
        index: usize,
    },
}

impl App {
    pub fn new(manager: Mngr) -> io::Result<App> {
        let mut tasks = manager.get_tasks()?;
        sort_tasks(&mut tasks);
        let mut app = App {
            manager,
            tasks,
            selected_column: 0,
            selected_row: 0,
            list_states: std::array::from_fn(|_| ListState::default()),
            mode: AppMode::Normal,
            input: String::new(),
            draft_title: String::new(),
            draft_description: String::new(),
            search_query: String::new(),
            pending_key: None,
            undo_stack: Vec::new(),
            error_message: None,
        };
        app.ensure_valid_selection();
        Ok(app)
    }

    fn reload_tasks(&mut self) -> io::Result<()> {
        let old_task_id = self.get_selected_task().map(|t| t.id);
        self.tasks = self.manager.get_tasks()?;
        sort_tasks(&mut self.tasks);
        if let Some(task_id) = old_task_id
            && self.select_task_by_id(task_id)
        {
            return Ok(());
        }
        self.ensure_valid_selection();
        Ok(())
    }

    fn select_task_by_id(&mut self, task_id: i32) -> bool {
        let grouped = self.get_grouped_tasks();
        for (col_idx, status) in COLUMNS.iter().enumerate() {
            if let Some(tasks) = grouped.get(status)
                && let Some(row_idx) = tasks.iter().position(|t| t.id == task_id)
            {
                self.selected_column = col_idx;
                self.selected_row = row_idx;
                return true;
            }
        }
        false
    }

    fn get_grouped_tasks(&self) -> HashMap<Status, Vec<&Task>> {
        let mut grouped: HashMap<Status, Vec<&Task>> = HashMap::new();
        for task in &self.tasks {
            grouped.entry(task.status).or_default().push(task);
        }
        grouped
    }

    fn get_selected_task(&self) -> Option<&Task> {
        let status = *COLUMNS.get(self.selected_column)?;
        self.get_grouped_tasks()
            .get(&status)
            .and_then(|tasks| tasks.get(self.selected_row).copied())
    }

    fn ensure_valid_selection(&mut self) {
        let grouped = self.get_grouped_tasks();
        let current_column = if self.selected_column < COLUMNS.len() {
            self.selected_column
        } else {
            0
        };

        let status = COLUMNS[current_column];
        let column_len = grouped.get(&status).map(|v| v.len()).unwrap_or(0);

        if column_len == 0 {
            for (idx, col_status) in COLUMNS.iter().enumerate() {
                if grouped.get(col_status).is_some_and(|v| !v.is_empty()) {
                    self.selected_column = idx;
                    self.selected_row = 0;
                    return;
                }
            }
            self.selected_column = current_column;
            self.selected_row = 0;
        } else {
            self.selected_column = current_column;
            if self.selected_row >= column_len {
                self.selected_row = column_len - 1;
            }
        }
    }

    fn next_in_column(&mut self) {
        let grouped = self.get_grouped_tasks();
        let status = COLUMNS[self.selected_column];
        if let Some(tasks) = grouped.get(&status)
            && !tasks.is_empty()
        {
            self.selected_row = (self.selected_row + 1) % tasks.len();
        }
    }

    fn previous_in_column(&mut self) {
        let grouped = self.get_grouped_tasks();
        let status = COLUMNS[self.selected_column];
        if let Some(tasks) = grouped.get(&status)
            && !tasks.is_empty()
        {
            if self.selected_row == 0 {
                self.selected_row = tasks.len() - 1;
            } else {
                self.selected_row -= 1;
            }
        }
    }

    fn go_top(&mut self) {
        let grouped = self.get_grouped_tasks();
        let status = COLUMNS[self.selected_column];
        if grouped.get(&status).is_some_and(|tasks| !tasks.is_empty()) {
            self.selected_row = 0;
        }
    }

    fn go_btm(&mut self) {
        let grouped = self.get_grouped_tasks();
        let status = COLUMNS[self.selected_column];
        if let Some(tasks) = grouped.get(&status)
            && !tasks.is_empty()
        {
            self.selected_row = tasks.len() - 1;
        }
    }

    fn next_column(&mut self) {
        self.move_column(1);
    }

    fn previous_column(&mut self) {
        self.move_column(COLUMNS.len() - 1);
    }

    fn move_column(&mut self, step: usize) {
        let target = {
            let grouped = self.get_grouped_tasks();
            (1..=COLUMNS.len()).find_map(|offset| {
                let candidate = (self.selected_column + offset * step) % COLUMNS.len();
                let len = grouped.get(&COLUMNS[candidate]).map(Vec::len).unwrap_or(0);
                (len > 0).then_some((candidate, len))
            })
        };
        if let Some((candidate, len)) = target {
            self.selected_column = candidate;
            if self.selected_row >= len {
                self.selected_row = len - 1;
            }
        } else {
            self.selected_column = (self.selected_column + step) % COLUMNS.len();
            self.selected_row = 0;
        }
    }

    fn move_selected_task_column(&mut self, delta: isize) -> io::Result<()> {
        let Some(task) = self.get_selected_task() else {
            return Ok(());
        };
        let Some(current_idx) = COLUMNS.iter().position(|&s| s == task.status) else {
            return Ok(());
        };
        let target_idx = current_idx as isize + delta;
        if target_idx < 0 || target_idx >= COLUMNS.len() as isize {
            return Ok(());
        }
        self.update_task_status(COLUMNS[target_idx as usize])
    }

    fn update_task_status(&mut self, status: Status) -> io::Result<()> {
        let Some(task) = self.get_selected_task().cloned() else {
            return Ok(());
        };
        if task.status == status {
            return Ok(());
        }
        self.manager
            .update_task(task.id, Some(status), None, None, None)
            .map_err(io::Error::other)?;
        self.undo_stack.push(UndoAction::Updated {
            id: task.id,
            status: task.status,
            title: task.title,
            description: task.description,
        });
        self.reload_tasks()
    }

    fn delete_current_task(&mut self) -> io::Result<()> {
        let Some(task) = self.get_selected_task().cloned() else {
            return Ok(());
        };
        let index = self
            .tasks
            .iter()
            .position(|t| t.id == task.id)
            .unwrap_or(self.tasks.len());
        let deleted = self
            .manager
            .delete_task(task.id)
            .map_err(io::Error::other)?;
        self.undo_stack.push(UndoAction::Deleted {
            task: deleted,
            index,
        });
        self.reload_tasks()
    }

    fn add_task(&mut self) -> io::Result<()> {
        let created = self
            .manager
            .add_task(self.draft_title.clone(), self.input.clone(), Priority::None)
            .map_err(io::Error::other)?;
        self.undo_stack.push(UndoAction::Added { id: created.id });
        self.reset_editor();
        self.reload_tasks()?;
        if !self.select_task_by_id(created.id) {
            self.ensure_valid_selection();
        }
        Ok(())
    }

    fn save_edited_task(&mut self, id: i32) -> io::Result<()> {
        let previous = self.tasks.iter().find(|t| t.id == id).cloned();
        self.manager
            .update_task(
                id,
                None,
                Some(self.draft_title.clone()),
                Some(self.input.clone()),
                None,
            )
            .map_err(io::Error::other)?;
        if let Some(prev) = previous {
            self.undo_stack.push(UndoAction::Updated {
                id,
                status: prev.status,
                title: prev.title,
                description: prev.description,
            });
        }
        self.reset_editor();
        self.reload_tasks()
    }

    fn undo(&mut self) -> io::Result<()> {
        let Some(action) = self.undo_stack.pop() else {
            return Ok(());
        };
        let result = match &action {
            UndoAction::Added { id } => self
                .manager
                .delete_task(*id)
                .map(|_| None)
                .map_err(io::Error::other),
            UndoAction::Updated {
                id,
                status,
                title,
                description,
            } => self
                .manager
                .update_task(
                    *id,
                    Some(*status),
                    Some(title.clone()),
                    Some(description.clone()),
                    None,
                )
                .map(|t| Some(t.id))
                .map_err(io::Error::other),
            UndoAction::Deleted { task, index } => self
                .manager
                .restore_task(task.clone(), *index)
                .map(|t| Some(t.id))
                .map_err(io::Error::other),
        };
        match result {
            Ok(select_id) => {
                self.reload_tasks()?;
                if let Some(id) = select_id {
                    self.select_task_by_id(id);
                }
                Ok(())
            },
            Err(e) => {
                self.undo_stack.push(action);
                Err(e)
            },
        }
    }

    fn task_matches_query(task: &Task, needle: &str) -> bool {
        task.title.to_lowercase().contains(needle)
            || task.description.to_lowercase().contains(needle)
    }

    fn jump_to_match(&mut self, forward: bool, include_current: bool) {
        if self.search_query.is_empty() {
            return;
        }
        let needle = self.search_query.to_lowercase();
        let grouped = self.get_grouped_tasks();
        let mut ordered: Vec<(usize, usize, bool)> = Vec::new();
        for (col_idx, status) in COLUMNS.iter().enumerate() {
            if let Some(tasks) = grouped.get(status) {
                for (row_idx, task) in tasks.iter().enumerate() {
                    ordered.push((col_idx, row_idx, Self::task_matches_query(task, &needle)));
                }
            }
        }
        let total = ordered.len();
        if total == 0 {
            self.error_message = Some(format!("No match for: {}", self.search_query));
            return;
        }
        let current = ordered
            .iter()
            .position(|&(c, r, _)| c == self.selected_column && r == self.selected_row)
            .unwrap_or(0);

        let target = if forward {
            let start = if include_current { 0 } else { 1 };
            (start..=total)
                .map(|offset| (current + offset) % total)
                .find(|&idx| ordered[idx].2)
        } else {
            (1..=total)
                .map(|offset| (current + total - offset) % total)
                .find(|&idx| ordered[idx].2)
        };

        match target {
            Some(idx) => {
                self.selected_column = ordered[idx].0;
                self.selected_row = ordered[idx].1;
                self.error_message = None;
            },
            None => {
                self.error_message = Some(format!("No match for: {}", self.search_query));
            },
        }
    }

    // On failure the mode and the draft stay, so the user can retry or copy it.
    fn save_draft(&mut self) {
        let result = match self.mode {
            AppMode::AddingDescription => self.add_task(),
            AppMode::EditingDescription { id } => self.save_edited_task(id),
            _ => return,
        };
        self.error_message = result.err().map(|e| format!("Error: {}", e));
    }

    fn reset_editor(&mut self) {
        self.input.clear();
        self.draft_title.clear();
        self.draft_description.clear();
        self.mode = AppMode::Normal;
    }

    fn start_add(&mut self) {
        self.mode = AppMode::AddingTitle;
        self.input.clear();
        self.draft_title.clear();
        self.draft_description.clear();
        self.error_message = None;
    }

    fn start_edit(&mut self) {
        if let Some((id, title, description)) = self
            .get_selected_task()
            .map(|task| (task.id, task.title.clone(), task.description.clone()))
        {
            self.input = title;
            self.draft_description = description;
            self.mode = AppMode::EditingTitle { id };
            self.error_message = None;
        }
    }

    fn start_delete(&mut self) {
        if self.get_selected_task().is_some() {
            self.mode = AppMode::ConfirmDelete;
            self.error_message = None;
        }
    }

    fn set_result(&mut self, res: io::Result<()>, prefix: &str) {
        match res {
            Ok(()) => self.error_message = None,
            Err(e) => self.error_message = Some(format!("{}: {}", prefix, e)),
        }
    }

    fn is_plain_char(key: &KeyEvent) -> bool {
        !key.modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
    }

    fn handle_key(&mut self, key: KeyEvent, now: Instant) -> bool {
        match self.mode {
            AppMode::Normal => self.handle_normal_key(key, now),
            AppMode::AddingTitle => {
                match key.code {
                    KeyCode::Enter => {
                        if !self.input.trim().is_empty() {
                            self.draft_title = std::mem::take(&mut self.input);
                            self.mode = AppMode::AddingDescription;
                        }
                    },
                    KeyCode::Esc => {
                        self.reset_editor();
                        self.error_message = None;
                    },
                    KeyCode::Char(c) if Self::is_plain_char(&key) => {
                        self.input.push(c);
                    },
                    KeyCode::Backspace => {
                        self.input.pop();
                    },
                    _ => {},
                }
                false
            },
            AppMode::AddingDescription => {
                match key.code {
                    KeyCode::Char('s') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                        self.save_draft();
                    },
                    KeyCode::Enter => self.input.push('\n'),
                    KeyCode::Esc => {
                        self.reset_editor();
                        self.error_message = None;
                    },
                    KeyCode::Char(c) if Self::is_plain_char(&key) => self.input.push(c),
                    KeyCode::Backspace => {
                        self.input.pop();
                    },
                    _ => {},
                }
                false
            },
            AppMode::EditingTitle { id } => {
                match key.code {
                    KeyCode::Enter => {
                        if !self.input.trim().is_empty() {
                            self.draft_title = std::mem::take(&mut self.input);
                            self.input = std::mem::take(&mut self.draft_description);
                            self.mode = AppMode::EditingDescription { id };
                        }
                    },
                    KeyCode::Esc => {
                        self.reset_editor();
                        self.error_message = None;
                    },
                    KeyCode::Char(c) if Self::is_plain_char(&key) => {
                        self.input.push(c);
                    },
                    KeyCode::Backspace => {
                        self.input.pop();
                    },
                    _ => {},
                }
                false
            },
            AppMode::EditingDescription { .. } => {
                match key.code {
                    KeyCode::Char('s') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                        self.save_draft();
                    },
                    KeyCode::Enter => self.input.push('\n'),
                    KeyCode::Esc => {
                        self.reset_editor();
                        self.error_message = None;
                    },
                    KeyCode::Char(c) if Self::is_plain_char(&key) => self.input.push(c),
                    KeyCode::Backspace => {
                        self.input.pop();
                    },
                    _ => {},
                }
                false
            },
            AppMode::ConfirmDelete => {
                match key.code {
                    KeyCode::Char('y') | KeyCode::Char('Y') => {
                        let res = self.delete_current_task();
                        self.set_result(res, "Error");
                        self.mode = AppMode::Normal;
                    },
                    KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => {
                        self.mode = AppMode::Normal;
                        self.error_message = None;
                    },
                    _ => {},
                }
                false
            },
            AppMode::Searching => {
                match key.code {
                    KeyCode::Enter => {
                        self.search_query = std::mem::take(&mut self.input);
                        self.mode = AppMode::Normal;
                        if self.search_query.is_empty() {
                            self.error_message = None;
                        } else {
                            self.jump_to_match(true, true);
                        }
                    },
                    KeyCode::Esc => {
                        self.input.clear();
                        self.mode = AppMode::Normal;
                    },
                    KeyCode::Backspace => {
                        if self.input.is_empty() {
                            self.mode = AppMode::Normal;
                        } else {
                            self.input.pop();
                        }
                    },
                    KeyCode::Char(c) if Self::is_plain_char(&key) => self.input.push(c),
                    _ => {},
                }
                false
            },
            AppMode::Command => {
                match key.code {
                    KeyCode::Enter => {
                        let cmd = std::mem::take(&mut self.input);
                        self.mode = AppMode::Normal;
                        match cmd.trim() {
                            "q" | "q!" | "quit" => return true,
                            "" => self.error_message = None,
                            other => {
                                self.error_message = Some(format!("Unknown command: :{}", other));
                            },
                        }
                    },
                    KeyCode::Esc => {
                        self.input.clear();
                        self.mode = AppMode::Normal;
                    },
                    KeyCode::Backspace => {
                        if self.input.is_empty() {
                            self.mode = AppMode::Normal;
                        } else {
                            self.input.pop();
                        }
                    },
                    KeyCode::Char(c) if Self::is_plain_char(&key) => self.input.push(c),
                    _ => {},
                }
                false
            },
            AppMode::Help => {
                match key.code {
                    KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                        return true;
                    },
                    KeyCode::Char('?') | KeyCode::Char('q') | KeyCode::Esc => {
                        self.mode = AppMode::Normal;
                    },
                    _ => {},
                }
                false
            },
        }
    }

    fn handle_normal_key(&mut self, key: KeyEvent, now: Instant) -> bool {
        let pending = self
            .pending_key
            .take()
            .filter(|(_, started)| now.saturating_duration_since(*started) <= PENDING_KEY_TIMEOUT);

        match key.code {
            KeyCode::Char('q') => return true,
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => return true,
            KeyCode::Esc => {
                self.search_query.clear();
                self.error_message = None;
            },
            KeyCode::Char('g') if Self::is_plain_char(&key) => {
                if matches!(pending, Some((KeyCode::Char('g'), _))) {
                    self.go_top();
                } else {
                    self.pending_key = Some((KeyCode::Char('g'), now));
                }
            },
            KeyCode::Char('G') => self.go_btm(),
            KeyCode::Char('d') if Self::is_plain_char(&key) => {
                if matches!(pending, Some((KeyCode::Char('d'), _))) {
                    self.start_delete();
                } else {
                    self.pending_key = Some((KeyCode::Char('d'), now));
                }
            },
            KeyCode::Char('x') => self.start_delete(),
            KeyCode::Down | KeyCode::Char('j') => self.next_in_column(),
            KeyCode::Up | KeyCode::Char('k') => self.previous_in_column(),
            KeyCode::Right | KeyCode::Char('l') => self.next_column(),
            KeyCode::Left | KeyCode::Char('h') => self.previous_column(),
            KeyCode::Char('H') => {
                let res = self.move_selected_task_column(-1);
                self.set_result(res, "Error");
            },
            KeyCode::Char('L') => {
                let res = self.move_selected_task_column(1);
                self.set_result(res, "Error");
            },
            KeyCode::Char('o') => self.start_add(),
            KeyCode::Char('i') | KeyCode::Char('e') => self.start_edit(),
            KeyCode::Char('u') => {
                let res = self.undo();
                self.set_result(res, "Error");
            },
            KeyCode::Char('/') => {
                self.input.clear();
                self.mode = AppMode::Searching;
                self.error_message = None;
            },
            KeyCode::Char('n') => self.jump_to_match(true, false),
            KeyCode::Char('N') => self.jump_to_match(false, false),
            KeyCode::Char(':') => {
                self.input.clear();
                self.mode = AppMode::Command;
                self.error_message = None;
            },
            KeyCode::Char('?') => {
                self.mode = AppMode::Help;
                self.error_message = None;
            },
            KeyCode::Char('1') => {
                let res = self.update_task_status(Status::NotStarted);
                self.set_result(res, "Error");
            },
            KeyCode::Char('2') => {
                let res = self.update_task_status(Status::InProgress);
                self.set_result(res, "Error");
            },
            KeyCode::Char('3') => {
                let res = self.update_task_status(Status::Done);
                self.set_result(res, "Error");
            },
            KeyCode::Char('r') => {
                let res = self.reload_tasks();
                self.set_result(res, "Error reloading");
            },
            _ => {},
        }
        false
    }
}

pub fn run(manager: Mngr) -> io::Result<()> {
    // Create the app before touching the terminal so a failure here
    // can't leave the terminal in raw mode
    let app = App::new(manager)?;

    // Setup terminal
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let res = run_app(&mut terminal, app);

    // Restore terminal
    disable_raw_mode()?;
    execute!(
        terminal.backend_mut(),
        LeaveAlternateScreen,
        DisableMouseCapture
    )?;
    terminal.show_cursor()?;

    res
}

fn run_app(terminal: &mut Terminal<CrosstermBackend<io::Stdout>>, mut app: App) -> io::Result<()> {
    loop {
        terminal.draw(|f| ui(f, &mut app))?;

        if let Some((_, started)) = app.pending_key {
            let remaining = PENDING_KEY_TIMEOUT.saturating_sub(started.elapsed());
            if remaining.is_zero() || !event::poll(remaining)? {
                app.pending_key = None;
                continue;
            }
        }

        if let Event::Key(key) = event::read()?
            && key.kind == KeyEventKind::Press
            && app.handle_key(key, Instant::now())
        {
            return Ok(());
        }
    }
}

fn ui(f: &mut Frame, app: &mut App) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .margin(1)
        .constraints([
            Constraint::Length(3), // Title
            Constraint::Min(10),   // Kanban board
            Constraint::Length(6), // Help / Input
        ])
        .split(f.area());

    // Title
    let title = Paragraph::new(vec![
        Line::from(vec![Span::styled(
            "TaskBoard - Kanban View",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )]),
        Line::from(vec![Span::styled(
            format!("Total tasks: {}", app.tasks.len()),
            Style::default().fg(Color::Gray),
        )]),
    ])
    .alignment(Alignment::Center)
    .block(Block::default().borders(Borders::ALL));
    f.render_widget(title, chunks[0]);

    // Kanban board (3 columns)
    render_kanban_board(f, app, chunks[1]);

    // Bottom bar: Confirm, Search, Command, or Help
    match app.mode {
        AppMode::ConfirmDelete => {
            let confirm = Paragraph::new("Delete this task? (y/n)")
                .style(Style::default().fg(Color::Red).add_modifier(Modifier::BOLD))
                .block(Block::default().borders(Borders::ALL).title("Confirm"));
            f.render_widget(confirm, chunks[2]);
        },
        AppMode::Searching => {
            let prompt = Paragraph::new(format!("/{}", app.input))
                .style(Style::default().fg(Color::Yellow))
                .block(
                    Block::default()
                        .borders(Borders::ALL)
                        .title("Search — Enter: find, Esc: cancel"),
                );
            f.render_widget(prompt, chunks[2]);
        },
        AppMode::Command => {
            let prompt = Paragraph::new(format!(":{}", app.input))
                .style(Style::default().fg(Color::Yellow))
                .block(
                    Block::default()
                        .borders(Borders::ALL)
                        .title("Command — :q to quit, Esc: cancel"),
                );
            f.render_widget(prompt, chunks[2]);
        },
        AppMode::Normal
        | AppMode::Help
        | AppMode::AddingTitle
        | AppMode::AddingDescription
        | AppMode::EditingTitle { .. }
        | AppMode::EditingDescription { .. } => {
            let help_lines = vec![
                Line::from(vec![
                    Span::styled("Move: ", Style::default().add_modifier(Modifier::BOLD)),
                    Span::raw("hjkl/arrows  gg/G (top/bottom) | "),
                    Span::styled("Task: ", Style::default().add_modifier(Modifier::BOLD)),
                    Span::raw("o (new)  i/e (edit)  dd/x (delete)  u (undo)  r (reload)"),
                ]),
                Line::from(vec![
                    Span::styled("Status: ", Style::default().add_modifier(Modifier::BOLD)),
                    Span::raw("H/L or "),
                    Span::styled("1", Style::default().fg(Color::Yellow)),
                    Span::raw(" Backlog "),
                    Span::styled("2", Style::default().fg(Color::Blue)),
                    Span::raw(" In Progress "),
                    Span::styled("3", Style::default().fg(Color::Green)),
                    Span::raw(" Done | "),
                    Span::styled("Find: ", Style::default().add_modifier(Modifier::BOLD)),
                    Span::raw("/ n N | "),
                    Span::styled("?: ", Style::default().add_modifier(Modifier::BOLD)),
                    Span::raw("help  q/:q quit"),
                ]),
            ];

            let mut title = String::from("Help");
            if let Some((KeyCode::Char(c), _)) = app.pending_key {
                title.push_str(&format!(" [pending: {}]", c));
            }
            if !app.search_query.is_empty() {
                title.push_str(&format!(" [/{} — Esc clears]", app.search_query));
            }

            let lines = if let Some(error) = &app.error_message {
                let mut lines = vec![Line::from(vec![Span::styled(
                    error,
                    Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
                )])];
                lines.extend(help_lines);
                lines
            } else {
                help_lines
            };

            let help_widget = Paragraph::new(lines)
                .block(Block::default().borders(Borders::ALL).title(title))
                .wrap(Wrap { trim: true });
            f.render_widget(help_widget, chunks[2]);
        },
    }

    match app.mode {
        AppMode::AddingTitle
        | AppMode::AddingDescription
        | AppMode::EditingTitle { .. }
        | AppMode::EditingDescription { .. } => render_editor_overlay(f, app, f.area()),
        AppMode::Help => render_help_overlay(f, f.area()),
        _ => {},
    }
}

fn editor_popup_rect(area: Rect, is_description: bool) -> Rect {
    let target_width = ((area.width as usize * 3) / 4).clamp(50, 88) as u16;
    let target_height = if is_description {
        ((area.height as usize * 3) / 5).max(14) as u16
    } else {
        7
    };
    centered_rect(target_width, target_height, area)
}

fn wrapped_line_count(text: &str, inner_width: u16) -> u16 {
    let width = inner_width.max(1) as usize;
    let mut lines: usize = 0;
    for raw_line in text.split('\n') {
        let chars = raw_line.chars().count();
        lines += chars.max(1).div_ceil(width);
    }
    lines.min(u16::MAX as usize) as u16
}

fn render_editor_overlay(f: &mut Frame, app: &App, area: Rect) {
    let is_description = matches!(
        app.mode,
        AppMode::AddingDescription | AppMode::EditingDescription { .. }
    );
    let popup_area = editor_popup_rect(area, is_description);
    f.render_widget(Clear, popup_area);

    let header = match app.mode {
        AppMode::AddingTitle => "New Task Title — Enter: next, Esc: cancel",
        AppMode::AddingDescription => {
            "New Task Description — Enter: newline, Ctrl-S: save, Esc: cancel"
        },
        AppMode::EditingTitle { .. } => "Edit Task Title — Enter: next, Esc: cancel",
        AppMode::EditingDescription { .. } => {
            "Edit Task Description — Enter: newline, Ctrl-S: save, Esc: cancel"
        },
        _ => unreachable!(),
    };

    let mut outer_block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Yellow))
        .title(header);
    if let Some(error) = &app.error_message {
        outer_block = outer_block.title_bottom(Span::styled(
            error.as_str(),
            Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
        ));
    }

    if is_description {
        let inner = outer_block.inner(popup_area);
        f.render_widget(outer_block, popup_area);

        let sections = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Length(3), Constraint::Min(3)])
            .split(inner);

        let title_preview = Paragraph::new(app.draft_title.as_str())
            .style(Style::default().fg(Color::Gray))
            .block(Block::default().borders(Borders::ALL).title("Title"))
            .wrap(Wrap { trim: false });
        f.render_widget(title_preview, sections[0]);

        let desc_block = Block::default().borders(Borders::ALL).title("Description");
        let desc_inner = desc_block.inner(sections[1]);
        let total_lines = wrapped_line_count(&app.input, desc_inner.width);
        let scroll_y = total_lines.saturating_sub(desc_inner.height);
        let desc_input = Paragraph::new(app.input.as_str())
            .style(Style::default().fg(Color::Yellow))
            .block(desc_block)
            .wrap(Wrap { trim: false })
            .scroll((scroll_y, 0));
        f.render_widget(desc_input, sections[1]);
    } else {
        let inner = outer_block.inner(popup_area);
        let total_lines = wrapped_line_count(&app.input, inner.width);
        let scroll_y = total_lines.saturating_sub(inner.height);
        let input = Paragraph::new(app.input.as_str())
            .style(Style::default().fg(Color::Yellow))
            .block(outer_block)
            .wrap(Wrap { trim: false })
            .scroll((scroll_y, 0));
        f.render_widget(input, popup_area);
    }
}

fn render_help_overlay(f: &mut Frame, area: Rect) {
    let popup_area = centered_rect(64, 18, area);
    let rows = [
        ("h / j / k / l, Arrows", "Move between columns and tasks"),
        ("gg / G", "First / last task in column"),
        (
            "H / L  (or 1 / 2 / 3)",
            "Move task to previous / next column",
        ),
        ("o", "New task (title, then description)"),
        ("i  or  e", "Edit selected task"),
        ("dd  or  x", "Delete selected task (with confirm)"),
        ("u", "Undo last add, edit, move, or delete"),
        (
            "/  then  n / N",
            "Search titles & descriptions, next / prev",
        ),
        ("r", "Reload tasks from disk"),
        ("?", "Toggle this help overlay"),
        ("Esc", "Cancel current mode or clear search"),
        ("q, :q, Ctrl-c", "Quit"),
    ];
    let lines: Vec<Line> = rows
        .iter()
        .map(|(keys, desc)| {
            Line::from(vec![
                Span::styled(
                    format!("  {:<24}", keys),
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::raw(*desc),
            ])
        })
        .collect();

    let popup = Paragraph::new(lines)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::Cyan))
                .title("Keybindings — ? or Esc to close"),
        )
        .wrap(Wrap { trim: false });

    f.render_widget(Clear, popup_area);
    f.render_widget(popup, popup_area);
}

fn centered_rect(max_width: u16, max_height: u16, area: Rect) -> Rect {
    let width = max_width.min(area.width.saturating_sub(2)).max(1);
    let height = max_height.min(area.height.saturating_sub(2)).max(1);
    let x = area.x + area.width.saturating_sub(width) / 2;
    let y = area.y + area.height.saturating_sub(height) / 2;
    Rect::new(x, y, width, height)
}

fn render_kanban_board(f: &mut Frame, app: &mut App, area: Rect) {
    let columns_layout = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(33),
            Constraint::Percentage(33),
            Constraint::Percentage(34),
        ])
        .split(area);

    let mut grouped: HashMap<Status, Vec<&Task>> = HashMap::new();
    for task in &app.tasks {
        grouped.entry(task.status).or_default().push(task);
    }
    let needle = (!app.search_query.is_empty()).then(|| app.search_query.to_lowercase());
    let columns = [
        (Status::NotStarted, "🚀 BACKLOG", Color::Yellow, 0),
        (Status::InProgress, "⏳ IN PROGRESS", Color::Blue, 1),
        (Status::Done, "✅ DONE", Color::Green, 2),
    ];

    for (status, title, color, col_idx) in columns {
        let tasks = grouped.get(&status).cloned().unwrap_or_default();

        let items: Vec<ListItem> = tasks
            .iter()
            .enumerate()
            .map(|(idx, task)| {
                let is_selected = app.selected_column == col_idx && app.selected_row == idx;
                let is_match = needle
                    .as_deref()
                    .is_some_and(|n| App::task_matches_query(task, n));

                let id_text = format!("[{}]", task.id);
                let date_text = if !task.date.is_empty() {
                    format!(" {}", task.date)
                } else {
                    String::new()
                };

                let mut title_style = if is_selected {
                    Style::default()
                        .fg(Color::White)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default()
                };
                if is_match {
                    title_style = title_style.fg(Color::Yellow);
                }

                let meta_style = if is_selected {
                    Style::default().fg(Color::White)
                } else {
                    Style::default().fg(Color::Gray)
                };

                let mut header_spans = vec![Span::styled(id_text, meta_style), Span::raw(" ")];
                if task.priority != Priority::None {
                    let prio_color = match task.priority {
                        Priority::P0 => Color::Red,
                        Priority::P1 => Color::Yellow,
                        Priority::P2 => Color::Cyan,
                        Priority::P3 => Color::Gray,
                        Priority::None => Color::Gray,
                    };
                    header_spans.push(Span::styled(
                        format!("[{}]", task.priority.as_label()),
                        Style::default().fg(prio_color).add_modifier(Modifier::BOLD),
                    ));
                    header_spans.push(Span::raw(" "));
                }
                header_spans.push(Span::styled(task.title.clone(), title_style));

                let mut content = vec![Line::from(header_spans)];
                content.extend(
                    task.description
                        .lines()
                        .map(|line| Line::from(Span::styled(line.to_string(), meta_style))),
                );
                content.push(Line::from(vec![Span::styled(date_text, meta_style)]));

                let item = ListItem::new(content);
                if is_selected {
                    item.style(Style::default().bg(Color::DarkGray))
                } else {
                    item
                }
            })
            .collect();

        if app.selected_column == col_idx && !tasks.is_empty() {
            app.list_states[col_idx].select(Some(app.selected_row));
        } else {
            app.list_states[col_idx].select(None);
        }

        let is_active_column = app.selected_column == col_idx;
        let block = Block::default()
            .borders(Borders::ALL)
            .title(Span::styled(
                title,
                Style::default()
                    .fg(color)
                    .add_modifier(if is_active_column {
                        Modifier::BOLD | Modifier::UNDERLINED
                    } else {
                        Modifier::BOLD
                    }),
            ))
            .border_style(if is_active_column {
                Style::default().fg(color)
            } else {
                Style::default()
            });

        let list = List::new(items).block(block);
        f.render_stateful_widget(list, columns_layout[col_idx], &mut app.list_states[col_idx]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn test_app() -> (tempfile::TempDir, App) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".tasklist");
        let mngr = Mngr::new(path.to_string_lossy().into_owned(), None);
        let app = App::new(mngr).unwrap();
        (dir, app)
    }

    #[test]
    fn failed_save_keeps_the_draft_and_retry_saves_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".tasklist");
        let mngr = || Mngr::new(path.to_string_lossy().into_owned(), None);
        let mut app = App::new(mngr()).unwrap();
        app.mode = AppMode::AddingDescription;
        app.draft_title = "Title".into();
        app.input = "Body".into();

        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o555)).unwrap();
        app.save_draft();
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755)).unwrap();

        assert!(app.error_message.is_some());
        assert!(app.mode == AppMode::AddingDescription);
        assert_eq!(
            (app.draft_title.as_str(), app.input.as_str()),
            ("Title", "Body")
        );

        app.save_draft();

        assert!(app.error_message.is_none());
        assert!(app.mode == AppMode::Normal);
        let saved = mngr().get_tasks().unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(
            (saved[0].title.as_str(), saved[0].description.as_str()),
            ("Title", "Body")
        );
    }

    #[test]
    fn vim_navigation_and_pending_sequences() {
        let (_dir, mut app) = test_app();
        app.manager
            .add_task("One".into(), "".into(), Priority::None)
            .unwrap();
        app.manager
            .add_task("Two".into(), "".into(), Priority::None)
            .unwrap();
        let three = app
            .manager
            .add_task("Three".into(), "".into(), Priority::None)
            .unwrap();
        app.manager
            .update_task(three.id, Some(Status::Done), None, None, None)
            .unwrap();
        app.reload_tasks().unwrap();

        let t0 = Instant::now();
        // G jumps to last in column; gg jumps to first; timed-out g does not jump
        app.handle_key(key(KeyCode::Char('G')), t0);
        assert_eq!(app.selected_row, 1);

        app.handle_key(key(KeyCode::Char('g')), t0);
        app.handle_key(key(KeyCode::Char('g')), t0 + Duration::from_millis(2000));
        assert_eq!(app.selected_row, 1); // expired g restarted pending key

        app.handle_key(key(KeyCode::Char('g')), t0 + Duration::from_millis(2100));
        assert_eq!(app.selected_row, 0);

        // l skips empty middle column (InProgress) and lands on Done
        app.handle_key(key(KeyCode::Char('l')), t0);
        assert_eq!(app.selected_column, 2);
        app.handle_key(key(KeyCode::Char('h')), t0);
        assert_eq!(app.selected_column, 0);

        // Single d does not open delete; dd and x both do
        app.handle_key(key(KeyCode::Char('d')), t0);
        assert_eq!(app.mode, AppMode::Normal);
        app.handle_key(key(KeyCode::Char('d')), t0 + Duration::from_millis(100));
        assert_eq!(app.mode, AppMode::ConfirmDelete);
        app.handle_key(key(KeyCode::Esc), t0);
        assert_eq!(app.mode, AppMode::Normal);

        app.handle_key(key(KeyCode::Char('x')), t0);
        assert_eq!(app.mode, AppMode::ConfirmDelete);
        app.handle_key(key(KeyCode::Esc), t0);
    }

    #[test]
    fn vim_mutations_and_undo() {
        let (_dir, mut app) = test_app();
        let now = Instant::now();

        // o creates a task
        app.handle_key(key(KeyCode::Char('o')), now);
        assert_eq!(app.mode, AppMode::AddingTitle);
        for c in "Alpha".chars() {
            app.handle_key(key(KeyCode::Char(c)), now);
        }
        app.handle_key(key(KeyCode::Enter), now);
        app.handle_key(
            KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL),
            now,
        );
        assert_eq!(app.tasks.len(), 1);

        // L moves NotStarted -> InProgress -> Done; H moves back
        app.handle_key(key(KeyCode::Char('L')), now);
        assert_eq!(app.get_selected_task().unwrap().status, Status::InProgress);
        app.handle_key(key(KeyCode::Char('H')), now);
        assert_eq!(app.get_selected_task().unwrap().status, Status::NotStarted);

        // i edits title
        app.handle_key(key(KeyCode::Char('i')), now);
        assert!(matches!(app.mode, AppMode::EditingTitle { .. }));
        app.handle_key(key(KeyCode::Char('!')), now);
        app.handle_key(key(KeyCode::Enter), now);
        app.handle_key(
            KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL),
            now,
        );
        assert_eq!(app.get_selected_task().unwrap().title, "Alpha!");

        // x + y deletes, then u restores with original ID
        app.handle_key(key(KeyCode::Char('x')), now);
        app.handle_key(key(KeyCode::Char('y')), now);
        assert!(app.tasks.is_empty());

        app.handle_key(key(KeyCode::Char('u')), now); // undo delete
        assert_eq!(app.tasks.len(), 1);
        assert_eq!(app.tasks[0].id, 1);
        assert_eq!(app.tasks[0].title, "Alpha!");

        app.handle_key(key(KeyCode::Char('u')), now); // undo edit
        assert_eq!(app.tasks[0].title, "Alpha");

        app.handle_key(key(KeyCode::Char('u')), now); // undo H
        assert_eq!(app.tasks[0].status, Status::InProgress);

        app.handle_key(key(KeyCode::Char('u')), now); // undo L
        assert_eq!(app.tasks[0].status, Status::NotStarted);

        app.handle_key(key(KeyCode::Char('u')), now); // undo add
        assert!(app.tasks.is_empty());
    }

    #[test]
    fn vim_search_command_and_help() {
        let (_dir, mut app) = test_app();
        app.manager
            .add_task("Write docs".into(), "README".into(), Priority::None)
            .unwrap();
        let second = app
            .manager
            .add_task("Fix bug".into(), "docs typo".into(), Priority::None)
            .unwrap();
        app.manager
            .update_task(second.id, Some(Status::Done), None, None, None)
            .unwrap();
        app.reload_tasks().unwrap();

        let now = Instant::now();
        // /docs + Enter finds first match, n cycles across columns, N goes back
        app.handle_key(key(KeyCode::Char('/')), now);
        for c in "DOCS".chars() {
            app.handle_key(key(KeyCode::Char(c)), now);
        }
        app.handle_key(key(KeyCode::Enter), now);
        assert_eq!(app.get_selected_task().unwrap().id, 1);

        app.handle_key(key(KeyCode::Char('n')), now);
        assert_eq!(app.get_selected_task().unwrap().id, 2);

        app.handle_key(key(KeyCode::Char('N')), now);
        assert_eq!(app.get_selected_task().unwrap().id, 1);

        // ? toggles help overlay, Esc closes it
        app.handle_key(key(KeyCode::Char('?')), now);
        assert_eq!(app.mode, AppMode::Help);
        app.handle_key(key(KeyCode::Esc), now);
        assert_eq!(app.mode, AppMode::Normal);

        // :q returns true to quit
        app.handle_key(key(KeyCode::Char(':')), now);
        assert_eq!(app.mode, AppMode::Command);
        app.handle_key(key(KeyCode::Char('q')), now);
        assert!(app.handle_key(key(KeyCode::Enter), now));
    }

    #[test]
    fn selected_date_is_readable_and_editor_popup_is_spacious() {
        use ratatui::backend::TestBackend;

        let (_dir, mut app) = test_app();
        app.manager
            .add_task("Task A".into(), "".into(), Priority::None)
            .unwrap();
        app.reload_tasks().unwrap();
        let date_prefix = app.tasks[0].date.chars().take(4).collect::<String>();

        let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
        terminal.draw(|f| ui(f, &mut app)).unwrap();
        let buf = terminal.backend().buffer();
        let mut found_date = false;
        for y in 0..buf.area.height {
            let row: String = (0..buf.area.width).map(|x| buf[(x, y)].symbol()).collect();
            if let Some(col) = row.find(&date_prefix) {
                let cell = &buf[(col as u16, y)];
                assert_ne!(cell.fg, cell.bg, "selected date must contrast with bg");
                found_date = true;
                break;
            }
        }
        assert!(found_date, "date should render in TUI");

        // Description editor popup should be taller than the old 6-line bar and show latest line
        app.mode = AppMode::AddingDescription;
        app.draft_title = "Big task".into();
        app.input = (1..=20)
            .map(|i| format!("line-{i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let rect = editor_popup_rect(Rect::new(0, 0, 100, 30), true);
        assert!(rect.height >= 14);
        terminal.draw(|f| ui(f, &mut app)).unwrap();
        let rendered: String = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect();
        assert!(rendered.contains("Big task"));
        assert!(rendered.contains("line-20"));
    }
}
