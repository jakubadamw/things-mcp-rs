//! Tools that read from the Things database.

use std::{collections::HashSet, sync::LazyLock};

use itertools::Itertools;
use jiff::{SignedDuration, ZonedDateTime, civil::DateTime};
use regex::Regex;
use rmcp::{handler::server::wrapper::Parameters, tool, tool_router};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{
    ThingsServer, ToolResult, given,
    pagination::{Pagination, paginate},
    rejected, text,
};
use crate::{
    formatters::{
        format_area, format_heading, format_project, format_tag, format_todo, parse_local_datetime,
    },
    things::{
        self, Database, Period, Start, Status, Task, TaskQuery, TaskType, parse_argument,
        parse_variant,
    },
};

/// Entries `get_logbook` returns unless told otherwise.
const DEFAULT_LOGBOOK_LIMIT: usize = 50;

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct GetLogbook {
    /// Time period to look back (e.g., '3d', '1w', '2m', '1y'). Defaults to '7d'
    pub period: Option<String>,
    /// Maximum number of entries to return. Defaults to 50
    pub limit: Option<i64>,
    /// Number of entries to skip from the start (default: 0)
    pub offset: Option<i64>,
    /// Optional UUID of a project to filter by; includes items under the project's headings
    pub project_uuid: Option<String>,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct GetTodos {
    /// Optional UUID of a specific project to get todos from
    pub project_uuid: Option<String>,
    /// Include checklist items (default: true)
    pub include_items: Option<bool>,
    #[serde(flatten)]
    pub page: Pagination,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct GetProjects {
    /// Include tasks within projects (default: false)
    pub include_items: Option<bool>,
    #[serde(flatten)]
    pub page: Pagination,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct GetAreas {
    /// Include projects and tasks within areas (default: false)
    pub include_items: Option<bool>,
    #[serde(flatten)]
    pub page: Pagination,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct GetTags {
    /// Include items tagged with each tag (default: false)
    pub include_items: Option<bool>,
    #[serde(flatten)]
    pub page: Pagination,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct GetTaggedItems {
    /// Tag title to filter by
    pub tag: String,
    #[serde(flatten)]
    pub page: Pagination,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct GetTagUsage {
    /// If true, return only tags with zero items (default: false)
    pub only_unused: Option<bool>,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct GetHeadings {
    /// Optional UUID of a specific project to get headings from
    pub project_uuid: Option<String>,
    #[serde(flatten)]
    pub page: Pagination,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct SearchTodos {
    /// Search term to look for in todo titles and notes
    pub query: String,
    #[serde(flatten)]
    pub page: Pagination,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct SearchAdvanced {
    /// Filter by todo status (incomplete, completed, canceled)
    pub status: Option<String>,
    /// Filter by start date (YYYY-MM-DD)
    pub start_date: Option<String>,
    /// Filter by completion/cancellation date (YYYY-MM-DD with optional operator,
    /// e.g. '>=2024-01-01', or 'past'/'future')
    pub stop_date: Option<String>,
    /// Filter by deadline (YYYY-MM-DD)
    pub deadline: Option<String>,
    /// Filter by tag
    pub tag: Option<String>,
    /// Filter by area UUID
    pub area: Option<String>,
    /// Filter by project UUID (includes items under the project's headings)
    pub project: Option<String>,
    /// Filter by item type (to-do, project, heading)
    #[serde(rename = "type")]
    pub kind: Option<String>,
    /// Filter by creation date (e.g., '3d' for last 3 days, '1w' for last week, '1y' for last year)
    pub last: Option<String>,
    #[serde(flatten)]
    pub page: Pagination,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct GetRecent {
    /// How far back from now to look (e.g., '1d' = the last 24 hours, '1w', '2m', '1y')
    pub period: String,
    #[serde(flatten)]
    pub page: Pagination,
}

#[tool_router(router = read_router, vis = "pub(super)")]
impl ThingsServer {
    /// Get todos from Inbox
    #[tool]
    async fn get_inbox(&self, Parameters(page): Parameters<Pagination>) -> ToolResult {
        self.list(
            page,
            "No items found",
            |database| database.inbox(),
            format_todo,
        )
        .await
    }

    /// Get todos due today
    #[tool]
    async fn get_today(&self, Parameters(page): Parameters<Pagination>) -> ToolResult {
        self.list(
            page,
            "No items found",
            |database| without_someday_projects(database, database.today()?),
            format_todo,
        )
        .await
    }

    /// Get upcoming todos
    #[tool]
    async fn get_upcoming(&self, Parameters(page): Parameters<Pagination>) -> ToolResult {
        self.list(
            page,
            "No items found",
            |database| without_someday_projects(database, database.upcoming()?),
            format_todo,
        )
        .await
    }

    /// Get todos from Anytime list
    #[tool]
    async fn get_anytime(&self, Parameters(page): Parameters<Pagination>) -> ToolResult {
        self.list(
            page,
            "No items found",
            |database| without_someday_projects(database, database.anytime()?),
            format_todo,
        )
        .await
    }

    /// Get todos from Someday list, including tasks in Someday projects
    #[tool]
    async fn get_someday(&self, Parameters(page): Parameters<Pagination>) -> ToolResult {
        self.list(
            page,
            "No items found",
            |database| {
                let mut todos = database.someday()?;
                // Things lists the to-dos of a Someday project under Someday,
                // yet leaves them marked Anytime in the database.
                let someday = SomedayProjects::load(database)?;
                if !someday.is_empty() {
                    let listed: HashSet<_> = todos.iter().map(|todo| todo.uuid.clone()).collect();
                    todos.extend(
                        database
                            .anytime()?
                            .into_iter()
                            .filter(|todo| someday.contains(todo) && !listed.contains(&todo.uuid)),
                    );
                }
                Ok(todos)
            },
            format_todo,
        )
        .await
    }

    /// Get completed and canceled todos from Logbook, defaults to last 7 days, optionally filtered by project
    #[tool]
    async fn get_logbook(&self, Parameters(arguments): Parameters<GetLogbook>) -> ToolResult {
        let GetLogbook {
            period,
            limit,
            offset,
            project_uuid,
        } = arguments;
        let page = match (Pagination { limit, offset })
            .validate_with_default_limit(Some(DEFAULT_LOGBOOK_LIMIT))
        {
            Ok(page) => page,
            Err(message) => return Ok(rejected(message)),
        };
        let period = period.unwrap_or_else(|| "7d".to_owned());
        let Some(window) = Window::parse(&period) else {
            return Ok(rejected(invalid_period(&period, "7d")));
        };

        self.run(move |backend| {
            let database = backend.database()?;
            let cutoff = window.start();
            // The Logbook holds canceled to-dos as well as completed ones.
            // Filtering is on when a to-do was logged, not when it was
            // created: most are created long before they are completed.
            let todos = [Status::Completed, Status::Canceled]
                .into_iter()
                .map(|status| {
                    database.tasks(&TaskQuery {
                        status: Some(status),
                        project: given(&project_uuid).map(str::to_owned),
                        include_items: true,
                        ..TaskQuery::default()
                    })
                })
                .flatten_ok()
                .filter_map_ok(|todo| {
                    let stopped = todo.stop_date.as_deref().and_then(parse_local_datetime)?;
                    (stopped >= cutoff).then_some((stopped, todo))
                })
                .try_collect::<_, Vec<_>, _>()?
                .into_iter()
                .sorted_by(|(a, _), (b, _)| b.cmp(a))
                .map(|(_, todo)| todo)
                .collect_vec();

            Ok(paginate(&todos, page, "No items found", |todo| {
                format_todo(&database, todo)
            })?)
        })
        .await
    }

    /// Get trashed todos
    #[tool]
    async fn get_trash(&self, Parameters(page): Parameters<Pagination>) -> ToolResult {
        self.list(
            page,
            "No items found",
            |database| database.trash(),
            format_todo,
        )
        .await
    }

    /// Get todos from Things, optionally filtered by project.
    ///
    /// Returns both human-readable text and structured JSON (the raw todos
    /// plus pagination metadata) so MCP clients can consume either form.
    #[tool]
    async fn get_todos(&self, Parameters(arguments): Parameters<GetTodos>) -> ToolResult {
        let GetTodos {
            project_uuid,
            include_items,
            page,
        } = arguments;
        let page = match page.validate() {
            Ok(page) => page,
            Err(message) => return Ok(rejected(message)),
        };

        self.run(move |backend| {
            let database = backend.database()?;
            let project = given(&project_uuid);
            if let Some(uuid) = project
                && !is_project(&database, uuid)?
            {
                return Ok(rejected(format!("Error: Invalid project UUID '{uuid}'")));
            }

            let todos = database.tasks(&TaskQuery {
                project: project.map(str::to_owned),
                include_items: include_items.unwrap_or(true),
                ..TaskQuery::todos()
            })?;
            Ok(paginate(&todos, page, "No todos found", |todo| {
                format_todo(&database, todo)
            })?)
        })
        .await
    }

    /// Get all projects from Things
    #[tool]
    async fn get_projects(&self, Parameters(arguments): Parameters<GetProjects>) -> ToolResult {
        let include_items = arguments.include_items.unwrap_or(false);
        self.list(
            arguments.page,
            "No projects found",
            |database| database.tasks(&TaskQuery::projects()),
            move |database, project| format_project(database, project, include_items),
        )
        .await
    }

    /// Get all areas from Things
    #[tool]
    async fn get_areas(&self, Parameters(arguments): Parameters<GetAreas>) -> ToolResult {
        let include_items = arguments.include_items.unwrap_or(false);
        self.list(
            arguments.page,
            "No areas found",
            |database| database.areas(),
            move |database, area| format_area(database, area, include_items),
        )
        .await
    }

    /// Get all tags
    #[tool]
    async fn get_tags(&self, Parameters(arguments): Parameters<GetTags>) -> ToolResult {
        let include_items = arguments.include_items.unwrap_or(false);
        self.list(
            arguments.page,
            "No tags found",
            |database| database.tags(),
            move |database, tag| format_tag(database, tag, include_items),
        )
        .await
    }

    /// Get items with a specific tag
    #[tool]
    async fn get_tagged_items(
        &self,
        Parameters(arguments): Parameters<GetTaggedItems>,
    ) -> ToolResult {
        let GetTaggedItems { tag, page } = arguments;
        self.list(
            page,
            format!("No items found with tag '{tag}'"),
            move |database| {
                database.tasks(&TaskQuery {
                    tag: Some(tag),
                    include_items: true,
                    ..TaskQuery::todos()
                })
            },
            format_todo,
        )
        .await
    }

    /// Report how many items use each tag, sorted by usage (highest first).
    ///
    /// Useful for cleaning up tags that accumulate over time. Identify
    /// rarely-used or unused tags first; then either remove them from any
    /// remaining items (via update_todo's tags parameter) or delete the tag
    /// manually in Things — the URL scheme does not support tag deletion or
    /// renaming.
    #[tool]
    async fn get_tag_usage(&self, Parameters(arguments): Parameters<GetTagUsage>) -> ToolResult {
        let only_unused = arguments.only_unused.unwrap_or(false);

        self.run(move |backend| {
            let database = backend.database()?;
            let tags = database.tags()?;
            if tags.is_empty() {
                return Ok(text("No tags found"));
            }

            let usage: Vec<TagUsage> = tags
                .into_iter()
                .map(|tag| {
                    let tagged = |status| TaskQuery {
                        tag: Some(tag.title.clone()),
                        status,
                        ..TaskQuery::default()
                    };
                    Ok::<_, things::Error>(TagUsage {
                        open: database.count_tasks(&TaskQuery {
                            kind: Some(TaskType::ToDo),
                            ..tagged(Some(Status::Incomplete))
                        })?,
                        total: database.count_tasks(&tagged(None))?,
                        title: tag.title,
                    })
                })
                .try_collect()?;

            let alphabetical = |usage: &TagUsage| usage.title.to_lowercase();
            let usage = if only_unused {
                let unused = usage
                    .into_iter()
                    .filter(|usage| usage.total == 0)
                    .sorted_by_cached_key(alphabetical)
                    .collect_vec();
                if unused.is_empty() {
                    return Ok(text("No unused tags"));
                }
                unused
            } else {
                usage
                    .into_iter()
                    .sorted_by_cached_key(|usage| {
                        (std::cmp::Reverse(usage.total), alphabetical(usage))
                    })
                    .collect_vec()
            };

            Ok(text(
                usage
                    .iter()
                    .format_with("\n", |usage, f| {
                        f(&format_args!(
                            "{}: {} open, {} total",
                            usage.title, usage.open, usage.total
                        ))
                    })
                    .to_string(),
            ))
        })
        .await
    }

    /// Get headings from Things
    #[tool]
    async fn get_headings(&self, Parameters(arguments): Parameters<GetHeadings>) -> ToolResult {
        let GetHeadings { project_uuid, page } = arguments;
        let page = match page.validate() {
            Ok(page) => page,
            Err(message) => return Ok(rejected(message)),
        };

        self.run(move |backend| {
            let database = backend.database()?;
            let project = given(&project_uuid);
            if let Some(uuid) = project
                && !is_project(&database, uuid)?
            {
                return Ok(rejected(format!("Error: Invalid project UUID '{uuid}'")));
            }

            let headings = database.tasks(&TaskQuery {
                project: project.map(str::to_owned),
                ..TaskQuery::headings()
            })?;
            Ok(paginate(&headings, page, "No headings found", |heading| {
                Ok::<_, things::Error>(format_heading(heading))
            })?)
        })
        .await
    }

    /// Search todos by title or notes
    #[tool]
    async fn search_todos(&self, Parameters(arguments): Parameters<SearchTodos>) -> ToolResult {
        let SearchTodos { query, page } = arguments;
        self.list(
            page,
            format!("No todos found matching '{query}'"),
            move |database| {
                database.tasks(&TaskQuery {
                    search: Some(query),
                    include_items: true,
                    ..TaskQuery::default()
                })
            },
            format_todo,
        )
        .await
    }

    /// Advanced todo search with multiple filters
    #[tool]
    async fn search_advanced(
        &self,
        Parameters(arguments): Parameters<SearchAdvanced>,
    ) -> ToolResult {
        let page = arguments.page;
        self.list(
            page,
            "No matching todos found",
            move |database| database.tasks(&arguments.query()?),
            format_todo,
        )
        .await
    }

    /// Get open (incomplete) items created within a rolling time window, newest first
    #[tool]
    async fn get_recent(&self, Parameters(arguments): Parameters<GetRecent>) -> ToolResult {
        let GetRecent { period, page } = arguments;
        let Some(window) = Window::parse(&period) else {
            return Ok(match page.validate() {
                Ok(_) => rejected(invalid_period(&period, "1d")),
                Err(message) => rejected(message),
            });
        };

        self.list(
            page,
            format!("No items found in the last {period}"),
            move |database| {
                // The database filters by whole days, so fetch a day more
                // than asked for and trim to the exact window here.
                let cutoff = window.start();
                let fetched = Period::days(u32::try_from(window.days + 1).unwrap_or(u32::MAX));
                Ok(database
                    .last(fetched)?
                    .into_iter()
                    .filter(|todo| {
                        todo.created
                            .as_deref()
                            .and_then(parse_local_datetime)
                            .is_some_and(|created| created >= cutoff)
                    })
                    .collect())
            },
            format_todo,
        )
        .await
    }
}

impl ThingsServer {
    /// Runs a paged read tool: validates the paging arguments, fetches every
    /// matching item, and renders the requested page.
    async fn list<T, F, R>(
        &self,
        page: Pagination,
        empty_message: impl Into<String>,
        fetch: F,
        render: R,
    ) -> ToolResult
    where
        T: Serialize,
        F: FnOnce(&Database) -> things::Result<Vec<T>> + Send + 'static,
        R: Fn(&Database, &T) -> things::Result<String> + Send + 'static,
    {
        // Checked before touching the database, so that a bad argument is
        // reported as such even when the database is unavailable.
        let page = match page.validate() {
            Ok(page) => page,
            Err(message) => return Ok(rejected(message)),
        };
        let empty_message = empty_message.into();

        self.run(move |backend| {
            let database = backend.database()?;
            let items = fetch(&database)?;
            Ok(paginate(&items, page, &empty_message, |item| {
                render(&database, item)
            })?)
        })
        .await
    }
}

impl SearchAdvanced {
    /// Translates the tool's string arguments into a query. Blank arguments
    /// are ignored.
    fn query(&self) -> things::Result<TaskQuery> {
        let mut query = TaskQuery {
            kind: Some(match given(&self.kind) {
                Some(kind) => parse_variant("type", kind)?,
                None => TaskType::ToDo,
            }),
            area: given(&self.area).map(str::to_owned),
            project: given(&self.project).map(str::to_owned),
            tag: given(&self.tag).map(str::to_owned),
            include_items: true,
            ..TaskQuery::default()
        };
        if let Some(status) = given(&self.status) {
            query.status = Some(parse_variant("status", status)?);
        }
        if let Some(start_date) = given(&self.start_date) {
            query.start_date = Some(parse_argument("start_date", start_date)?);
        }
        if let Some(stop_date) = given(&self.stop_date) {
            query.stop_date = Some(parse_argument("stop_date", stop_date)?);
        }
        if let Some(deadline) = given(&self.deadline) {
            query.deadline = Some(parse_argument("deadline", deadline)?);
        }
        if let Some(last) = given(&self.last) {
            query.last = Some(parse_argument("last", last)?);
        }
        Ok(query)
    }
}

struct TagUsage {
    title: String,
    open: usize,
    total: usize,
}

/// Whether `uuid` identifies a project.
fn is_project(database: &Database, uuid: &str) -> things::Result<bool> {
    Ok(database
        .get(uuid)?
        .and_then(|item| item.into_project())
        .is_some())
}

/// The Someday projects, whose to-dos Things hides from Today, Upcoming and
/// Anytime although the to-dos themselves are not marked Someday.
struct SomedayProjects {
    projects: HashSet<String>,
    /// Headings inside those projects. A to-do under a heading refers to the
    /// heading rather than to the project.
    headings: HashSet<String>,
}

impl SomedayProjects {
    fn load(database: &Database) -> things::Result<Self> {
        let projects: HashSet<String> = database
            .tasks(&TaskQuery {
                start: Some(Start::Someday),
                ..TaskQuery::projects()
            })?
            .into_iter()
            .map(|project| project.uuid)
            .collect();
        let headings = projects
            .iter()
            .map(|project| {
                database.tasks(&TaskQuery {
                    project: Some(project.clone()),
                    ..TaskQuery::headings()
                })
            })
            .flatten_ok()
            .map_ok(|heading| heading.uuid)
            .try_collect()?;
        Ok(Self { projects, headings })
    }

    fn is_empty(&self) -> bool {
        self.projects.is_empty()
    }

    fn contains(&self, todo: &Task) -> bool {
        match (&todo.project, &todo.heading) {
            (Some(project), _) => self.projects.contains(project),
            (None, Some(heading)) => self.headings.contains(heading),
            (None, None) => false,
        }
    }
}

/// Drops the to-dos that belong to Someday projects, as the Things app does
/// in its Today, Upcoming and Anytime lists.
fn without_someday_projects(database: &Database, todos: Vec<Task>) -> things::Result<Vec<Task>> {
    let someday = SomedayProjects::load(database)?;
    Ok(todos
        .into_iter()
        .filter(|todo| !someday.contains(todo))
        .collect())
}

/// A rolling look-back window such as `7d`, `2w`, `3m` or `1y`, counting a
/// month as 30 days and a year as 365.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Window {
    days: i64,
}

impl Window {
    fn parse(period: &str) -> Option<Self> {
        static PERIOD: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"^(\d+)([dwmy])$").expect("valid regex"));

        let period = period.trim().to_lowercase();
        let captures = PERIOD.captures(&period)?;
        let count: u32 = captures[1].parse().ok()?;
        let days_per_unit = match &captures[2] {
            "d" => 1,
            "w" => 7,
            "m" => 30,
            "y" => 365,
            _ => unreachable!("the regex only admits d, w, m and y"),
        };
        Some(Self {
            days: i64::from(count) * days_per_unit,
        })
    }

    /// The local time at which the window opens, counting back from now.
    fn start(self) -> DateTime {
        ZonedDateTime::now()
            .datetime()
            .checked_sub(SignedDuration::from_hours(24 * self.days))
            .unwrap_or(DateTime::MIN)
    }
}

fn invalid_period(period: &str, example: &str) -> String {
    format!(
        "Invalid period '{period}'. Use a number followed by d/w/m/y, \
         e.g. '{example}', '2w', '3m', '1y'."
    )
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case("7d", 7)]
    #[case("2w", 14)]
    #[case("3m", 90)]
    #[case("1y", 365)]
    #[case(" 2W ", 14)]
    #[case("0d", 0)]
    fn window_accepts_days_weeks_months_and_years(#[case] period: &str, #[case] days: i64) {
        assert_eq!(Window::parse(period), Some(Window { days }));
    }

    #[rstest]
    #[case("")]
    #[case("7")]
    #[case("d")]
    #[case("7x")]
    #[case("-7d")]
    #[case("1.5d")]
    #[case("seven days")]
    #[case("99999999999999999999d")]
    fn window_rejects_garbage(#[case] period: &str) {
        assert_eq!(Window::parse(period), None);
    }
}
