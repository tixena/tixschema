//! `HandbookService`, whose skills the application lists and serves while the server runs, beside a
//! skills folder and a skill an operation writes; `ShelfService`, which also declares a group; the
//! context that leads to the source; and the stand-in source, which keeps each account's skills,
//! writes down every call and fails the call a test asks it to.

use crate::{handbook_mcp, shelf_mcp};
use alloc::sync::Arc;
use core::future::{Future, ready};
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use tixschema::{model_schema, service_schema};

/// Writes the source of one dispatcher module for `SkillShelf`: each module declares its own
/// `McpSkillSource`, `McpSourcedSkill` and `McpSkillFile`.
macro_rules! shelf_source {
    ($module:ident) => {
        impl $module::McpSkilled for Account {
            type Skills = SkillShelf;

            fn skill_source(&self) -> &SkillShelf {
                &self.shelf
            }
        }

        impl $module::McpSkillSource<Account> for SkillShelf {
            fn listed(
                &self,
                ctx: &Account,
            ) -> impl Future<
                Output = Result<Vec<$module::McpSourcedSkill>, $module::McpSkillSourceFailed>,
            > + Send {
                ready(
                    self.listed_of(ctx.name)
                        .map(|listed| {
                            listed
                                .into_iter()
                                .map(|(name, description, files)| {
                                    $module::McpSourcedSkill::new(name, description, files)
                                })
                                .collect()
                        })
                        .map_err(|()| $module::McpSkillSourceFailed::new()),
                )
            }

            fn read(
                &self,
                ctx: &Account,
                name: &str,
                path: &str,
            ) -> impl Future<
                Output = Result<Option<$module::McpSkillFile>, $module::McpSkillSourceFailed>,
            > + Send {
                ready(
                    self.read_of(ctx.name, name, path)
                        .map(|file| {
                            file.map(|held| match held {
                                Shelved::Text(text) => $module::McpSkillFile::Text(text.to_owned()),
                                Shelved::Blob(bytes, content_type) => $module::McpSkillFile::Blob {
                                    bytes,
                                    content_type: content_type.to_owned(),
                                },
                            })
                        })
                        .map_err(|()| $module::McpSkillSourceFailed::new()),
                )
            }
        }
    };
}

#[model_schema(enable = ["jsonschema"])]
#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case", tag = "errorCode")]
pub enum HandbookError {
    NotFound,
}

#[model_schema(enable = ["jsonschema"])]
#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct PageRequest {
    pub title: String,
}

#[model_schema(enable = ["jsonschema"])]
#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Page {
    pub lines: u32,
}

/// The handbook of a workshop.
#[service_schema(transports = ["mcp"], mcp(skill_source, skills = "tests/mcp_skills"))]
pub trait HandbookService<Ctx> {
    /// Answers the page with this title.
    #[service_schema_op(mcp(name = "find-page", scopes = ["handbook:read"]))]
    async fn find_page(&self, ctx: &Ctx, req: PageRequest) -> Result<Page, HandbookError>;

    /// Writes the release notes of the workshop.
    #[service_schema_op(mcp(skill = "release-notes", files = ["references/changes.md"]))]
    async fn release_notes_skill(&self, ctx: &Ctx, path: String) -> Result<String, HandbookError>;
}

/// The shelves of a workshop, with its pages in a group.
#[service_schema(transports = ["mcp"], mcp(groups(pages = "Finds a page of the handbook."), skill_source))]
pub trait ShelfService<Ctx> {
    /// Answers the page with this title, from the shelf.
    #[service_schema_op(mcp(name = "find-shelf-page", group = "pages"))]
    async fn find_shelf_page(&self, ctx: &Ctx, req: PageRequest) -> Result<Page, HandbookError>;
}

/// Answers every operation of both services.
#[derive(Clone, Default)]
pub struct Workshop;

impl Workshop {
    fn page(req: &PageRequest) -> Result<Page, HandbookError> {
        if req.title == "brakes" {
            Ok(PageDraft { lines: 12 }.into())
        } else {
            Err(HandbookError::NotFound)
        }
    }
}

// Every method below is synchronous work wrapped in an already-ready `Future`.
impl HandbookService<Account> for Workshop {
    fn find_page(
        &self,
        _ctx: &Account,
        req: PageRequest,
    ) -> impl Future<Output = Result<Page, HandbookError>> {
        ready(Self::page(&req))
    }

    fn release_notes_skill(
        &self,
        _ctx: &Account,
        path: String,
    ) -> impl Future<Output = Result<String, HandbookError>> {
        ready(match path.as_str() {
            "SKILL.md" => Ok("# Release notes\n\nOne line per change.\n".to_owned()),
            "references/changes.md" => Ok("- a new wrench\n".to_owned()),
            _ => Err(HandbookError::NotFound),
        })
    }
}

impl ShelfService<Account> for Workshop {
    fn find_shelf_page(
        &self,
        _ctx: &Account,
        req: PageRequest,
    ) -> impl Future<Output = Result<Page, HandbookError>> {
        ready(Self::page(&req))
    }
}

/// One file of a skill on the shelf.
#[derive(Clone)]
pub enum Shelved {
    Blob(Vec<u8>, &'static str),
    Text(&'static str),
}

/// One skill on the shelf: its name, its description and its files, `SKILL.md` among them.
#[derive(Clone)]
pub struct ShelvedSkill {
    pub description: String,
    pub files: Vec<(&'static str, Shelved)>,
    pub listed_files: Vec<&'static str>,
    pub name: &'static str,
}

impl ShelvedSkill {
    /// The same skill, listing `listed` as its files.
    pub fn listing(mut self, listed: Vec<&'static str>) -> Self {
        self.listed_files = listed;
        self
    }

    /// A skill whose files are `files`, each listed but `SKILL.md`.
    pub fn new(name: &'static str, description: &str, files: Vec<(&'static str, Shelved)>) -> Self {
        let listed_files = files
            .iter()
            .map(|(path, _)| *path)
            .filter(|path| *path != "SKILL.md")
            .collect();
        Self {
            description: description.to_owned(),
            files,
            listed_files,
            name,
        }
    }
}

/// The skills of each account, kept outside the program.
#[derive(Default)]
pub struct SkillShelf {
    pub calls: Mutex<Vec<String>>,
    pub fails_listed: Mutex<bool>,
    pub fails_read: Mutex<bool>,
    pub skills: Mutex<Vec<(&'static str, ShelvedSkill)>>,
}

impl SkillShelf {
    pub fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }

    pub fn count(&self, prefix: &str) -> usize {
        self.calls()
            .iter()
            .filter(|call| call.starts_with(prefix))
            .count()
    }

    pub fn fail_listed(&self) {
        *self.fails_listed.lock().unwrap() = true;
    }

    pub fn fail_read(&self) {
        *self.fails_read.lock().unwrap() = true;
    }

    /// What `listed` answers for `account`: each skill's name, description and listed files.
    fn listed_of(&self, account: &str) -> Result<Vec<(String, String, Vec<String>)>, ()> {
        self.calls
            .lock()
            .map_err(|_poisoned| ())?
            .push(format!("listed {account}"));
        if *self.fails_listed.lock().map_err(|_poisoned| ())? {
            return Err(());
        }
        let held = self.skills.lock().map_err(|_poisoned| ())?;
        Ok(held
            .iter()
            .filter(|(owner, _)| *owner == account)
            .map(|(_, skill)| {
                (
                    skill.name.to_owned(),
                    skill.description.clone(),
                    skill
                        .listed_files
                        .iter()
                        .map(|path| (*path).to_owned())
                        .collect(),
                )
            })
            .collect())
    }

    /// What `read` answers for the file at `path` of `account`'s skill `name`.
    fn read_of(&self, account: &str, name: &str, path: &str) -> Result<Option<Shelved>, ()> {
        self.calls
            .lock()
            .map_err(|_poisoned| ())?
            .push(format!("read {account} {name} {path}"));
        if *self.fails_read.lock().map_err(|_poisoned| ())? {
            return Err(());
        }
        let held = self.skills.lock().map_err(|_poisoned| ())?;
        Ok(held
            .iter()
            .find(|(owner, skill)| *owner == account && skill.name == name)
            .and_then(|(_, skill)| {
                skill
                    .files
                    .iter()
                    .find(|(file, _)| *file == path)
                    .map(|(_, file)| file.clone())
            }))
    }

    pub fn shelve(&self, account: &'static str, skill: ShelvedSkill) {
        self.skills.lock().unwrap().push((account, skill));
    }
}

/// The groups of each account, kept in memory by the module's own state manager.
pub type ShelfGroups = shelf_mcp::McpMemoryGroupState<&'static str, fn(&Account) -> &'static str>;

/// The context of one request: the account that asks, and the shelf its skills are on.
#[derive(Clone)]
pub struct Account {
    pub groups: Arc<ShelfGroups>,
    pub name: &'static str,
    pub shelf: Arc<SkillShelf>,
}

impl Account {
    pub fn of(name: &'static str, shelf: &Arc<SkillShelf>) -> Self {
        Self {
            groups: Arc::new(shelf_groups()),
            name,
            shelf: Arc::clone(shelf),
        }
    }
}

impl Default for Account {
    fn default() -> Self {
        Self::of("ana", &Arc::default())
    }
}

shelf_source!(handbook_mcp);
shelf_source!(shelf_mcp);

impl shelf_mcp::McpGrouped for Account {
    type State = ShelfGroups;

    fn group_state(&self) -> &ShelfGroups {
        &self.groups
    }
}

/// The key the shelf's groups are kept under: the account's name.
fn account_name(account: &Account) -> &'static str {
    account.name
}

/// A state manager whose groups expire 30 minutes after the caller's last request.
pub fn shelf_groups() -> ShelfGroups {
    ShelfGroups::new(30, account_name)
}
