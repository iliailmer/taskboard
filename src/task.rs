use clap::ValueEnum;
use serde::Serialize;
use std::fmt;
use std::io::{self, Write};

#[derive(Debug, Clone, Copy, ValueEnum, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    #[value(name = "not_started", alias = "ns", alias = "todo", alias = "td")]
    NotStarted,
    #[value(name = "in_progress", alias = "ip")]
    InProgress,
    #[value(name = "done", alias = "d")]
    Done,
}

#[derive(
    Debug, Clone, Copy, Default, ValueEnum, Eq, Hash, PartialEq, PartialOrd, Ord, Serialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Priority {
    #[value(name = "p0", alias = "urgent")]
    P0,
    #[value(name = "p1", alias = "high")]
    P1,
    #[value(name = "p2", alias = "medium", alias = "normal")]
    P2,
    #[value(name = "p3", alias = "low")]
    P3,
    #[default]
    #[value(name = "none")]
    None,
}

pub const SEP: &str = "\t";

#[allow(dead_code)]
impl Status {
    pub const DONE_LABEL: &'static str = "✅ Done";
    pub const IN_PROGRESS_LABEL: &'static str = "⏳ In Progress";
    pub const NOT_STARTED_LABEL: &'static str = "🚀 Not Started";

    pub fn from_str(s: &str) -> Self {
        match s {
            Self::DONE_LABEL => Status::Done,
            Self::IN_PROGRESS_LABEL => Status::InProgress,
            Self::NOT_STARTED_LABEL => Status::NotStarted,
            _ => Status::NotStarted,
        }
    }

    pub fn as_label(&self) -> &'static str {
        match self {
            Status::Done => Self::DONE_LABEL,
            Status::InProgress => Status::IN_PROGRESS_LABEL,
            Status::NotStarted => Status::NOT_STARTED_LABEL,
        }
    }
}

impl fmt::Display for Status {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}", self.as_label())
    }
}

impl Priority {
    pub fn as_file_str(&self) -> &'static str {
        match self {
            Priority::P0 => "p0",
            Priority::P1 => "p1",
            Priority::P2 => "p2",
            Priority::P3 => "p3",
            Priority::None => "",
        }
    }

    pub fn as_label(&self) -> &'static str {
        match self {
            Priority::P0 => "P0",
            Priority::P1 => "P1",
            Priority::P2 => "P2",
            Priority::P3 => "P3",
            Priority::None => "",
        }
    }

    /// Parse a priority value stored in `.tasklist`.
    ///
    /// - `"p0"` -> `Some(Priority::P0)`
    /// - `"p1"` -> `Some(Priority::P1)`
    /// - `"p2"` -> `Some(Priority::P2)`
    /// - `"p3"` -> `Some(Priority::P3)`
    /// - `""` or `"none"` -> `Some(Priority::None)`
    /// - anything else -> `None`
    pub fn from_file_str(s: &str) -> Option<Self> {
        match s {
            "p0" => Some(Priority::P0),
            "p1" => Some(Priority::P1),
            "p2" => Some(Priority::P2),
            "p3" => Some(Priority::P3),
            "" | "none" => Some(Priority::None),
            _ => None,
        }
    }
}

impl fmt::Display for Priority {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}", self.as_label())
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Task {
    pub id: i32,
    pub status: Status,
    pub title: String,
    pub description: String,
    pub date: String,
    pub priority: Priority,
}

impl fmt::Display for Task {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(
            f,
            "{} | {} | {} | {} | {} | {}",
            self.id,
            self.date,
            self.priority.as_label(),
            self.status.as_label(),
            self.title,
            self.description,
        )
    }
}

impl Task {
    pub fn new(
        id: i32,
        status: Status,
        title: String,
        description: String,
        date: String,
        priority: Priority,
    ) -> Task {
        Task {
            id,
            status,
            title,
            description,
            date,
            priority,
        }
    }

    pub fn to_file_string(&self) -> String {
        format!(
            "{}{SEP}{}{SEP}{}{SEP}{}{SEP}{}{SEP}{}",
            self.id,
            self.status.as_label(),
            self.title,
            Self::escape_description(&self.description),
            self.date,
            self.priority.as_file_str(),
        )
    }

    /// Parse a single non-comment `.tasklist` row (tab-separated via `SEP`).
    ///
    /// Must stay backward-compatible with older file formats:
    /// - 4 fields: `id \t status \t title \t date` (empty description, `Priority::None`)
    /// - 5 fields: `id \t status \t title \t description \t date` (unescape description, `Priority::None`)
    /// - 6 fields: `id \t status \t title \t description \t date \t priority` (unescape description, parse priority with `Priority::from_file_str`)
    /// - Any other field count, invalid integer `id`, or invalid `priority` -> `None`
    pub fn from_file_line(line: &str) -> Option<Task> {
        let parts: Vec<&str> = line.split(SEP).collect();
        let id = parts.first()?.parse().ok()?;
        let status = Status::from_str(parts.get(1)?);

        match parts.as_slice() {
            [_, _, title, date] => Some(Task::new(
                id,
                status,
                (*title).to_string(),
                String::new(),
                (*date).to_string(),
                Priority::None,
            )),
            [_, _, title, description, date] => Some(Task::new(
                id,
                status,
                (*title).to_string(),
                Self::unescape_description(description),
                (*date).to_string(),
                Priority::None,
            )),
            [_, _, title, description, date, priority] => {
                let priority = Priority::from_file_str(priority)?;
                Some(Task::new(
                    id,
                    status,
                    (*title).to_string(),
                    Self::unescape_description(description),
                    (*date).to_string(),
                    priority,
                ))
            },
            _ => None,
        }
    }

    pub fn write_to<W: Write>(&self, writer: &mut W) -> io::Result<()> {
        writeln!(writer, "{}", self.to_file_string())
    }

    fn escape_description(description: &str) -> String {
        description.replace('\\', "\\\\").replace('\n', "\\n")
    }

    fn unescape_description(description: &str) -> String {
        let mut result = String::with_capacity(description.len());
        let mut chars = description.chars();

        while let Some(ch) = chars.next() {
            if ch != '\\' {
                result.push(ch);
                continue;
            }

            match chars.next() {
                Some('n') => result.push('\n'),
                Some('\\') => result.push('\\'),
                Some(other) => {
                    result.push('\\');
                    result.push(other);
                },
                None => result.push('\\'),
            }
        }

        result
    }
}

/// Sort tasks by highest priority first (`P0`, `P1`, `P2`, `P3`, then `None`),
/// breaking ties by ascending `id`.
pub fn sort_tasks(tasks: &mut [Task]) {
    tasks.sort_by_key(|t| (t.priority, t.id));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn priority_parses_stored_values_and_rejects_invalid() {
        assert_eq!(Priority::from_file_str("p0"), Some(Priority::P0));
        assert_eq!(Priority::from_file_str("p1"), Some(Priority::P1));
        assert_eq!(Priority::from_file_str("p2"), Some(Priority::P2));
        assert_eq!(Priority::from_file_str("p3"), Some(Priority::P3));
        assert_eq!(Priority::from_file_str("none"), Some(Priority::None));
        assert_eq!(Priority::from_file_str(""), Some(Priority::None));
        assert_eq!(Priority::from_file_str("urgent"), None);
        assert_eq!(Priority::from_file_str("p9"), None);
    }

    #[test]
    fn from_file_line_parses_four_five_and_six_field_rows() {
        let four = Task::from_file_line("1\t🚀 Not Started\tOld\t2025-01-01 10:00").unwrap();
        assert_eq!(four.id, 1);
        assert_eq!(four.title, "Old");
        assert_eq!(four.description, "");
        assert_eq!(four.priority, Priority::None);

        let five = Task::from_file_line("2\t⏳ In Progress\tMid\ta\\nb\t2025-01-02 10:00").unwrap();
        assert_eq!(five.status, Status::InProgress);
        assert_eq!(five.description, "a\nb");
        assert_eq!(five.priority, Priority::None);

        let six = Task::from_file_line("3\t✅ Done\tNew\tBody\t2025-01-03 10:00\tp0").unwrap();
        assert_eq!(six.status, Status::Done);
        assert_eq!(six.priority, Priority::P0);

        assert!(Task::from_file_line("4\t✅ Done\tBad\t\t2025-01-03 10:00\tinvalid").is_none());
        assert!(Task::from_file_line("not_an_id\t✅ Done\tBad\t2025-01-03 10:00").is_none());
        assert!(Task::from_file_line("1\t✅ Done").is_none());
    }

    #[test]
    fn sort_tasks_orders_by_priority_then_id() {
        let mk = |id, priority| {
            Task::new(
                id,
                Status::NotStarted,
                format!("Task {id}"),
                String::new(),
                String::new(),
                priority,
            )
        };
        let mut tasks = vec![
            mk(1, Priority::None),
            mk(2, Priority::P2),
            mk(3, Priority::P0),
            mk(4, Priority::P1),
            mk(5, Priority::P0),
            mk(6, Priority::P3),
        ];

        sort_tasks(&mut tasks);

        let ids: Vec<i32> = tasks.iter().map(|t| t.id).collect();
        assert_eq!(ids, vec![3, 5, 4, 2, 6, 1]);
    }
}
