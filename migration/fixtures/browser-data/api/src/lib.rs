//! The port to Rust of the PHP application beside it: the same pages over the same tables.
pub mod dates;
pub mod enums;
pub mod fake;
pub mod models;
pub mod testing;

use laravel::auth::{Auth, Authenticate};
use laravel::foundation::ApplicationBuilder;
use laravel::hash::Password;
use laravel::prelude::*;
use laravel::routing::Router;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use laravel::view::{View, view};
use serde::Serialize;

use enums::Status;
use models::{Project, Task, User};

/// A date of the database, which holds the time of the application's timezone.
fn shown(date: Option<Timestamp>, format: &str) -> String {
    date.map(|date| date.strftime(format).to_string())
        .unwrap_or_default()
}

#[derive(Serialize)]
struct Listed {
    id: Uuid,
    name: String,
    workspace: String,
    tasks: usize,
}

async fn index() -> laravel::Result<View> {
    let projects = Project::query()
        .filter(Project::not_deleted())
        .order_by(Project::name.asc())
        .with((Project::workspace, Project::tasks))
        .get()
        .await?;
    let projects: Vec<Listed> = projects
        .iter()
        .map(|project| Listed {
            id: project.id,
            name: project.name.clone(),
            workspace: project.workspace.name.clone(),
            tasks: project.tasks.len(),
        })
        .collect();

    Ok(view("projects", data! { projects }))
}

#[derive(Serialize)]
struct Item {
    id: i64,
    title: String,
    due: String,
    estimate: String,
    state: &'static str,
}

async fn show(Params(id): Params<Uuid>, session: Session) -> laravel::Result<View> {
    let mut project = found(id).await?;
    project
        .load((
            Project::workspace,
            Project::owner,
            Project::tags,
            Project::tasks,
        ))
        .await?;
    let mut tasks: Vec<&Task> = project.tasks.iter().collect();
    tasks.sort_by_key(|task| task.id);
    let tasks: Vec<Item> = tasks
        .into_iter()
        .map(|task| Item {
            id: task.id,
            title: task.title.clone(),
            due: shown(task.due_at, "%d/%m/%Y %H:%M"),
            estimate: task
                .estimate
                .as_ref()
                .map(|estimate| format!("{estimate:.2}"))
                .unwrap_or_default(),
            state: if task.done { "done" } else { "open" },
        })
        .collect();
    let mut tags: Vec<&str> = project.tags.iter().map(|tag| tag.name.as_str()).collect();
    tags.sort_unstable();
    let locale = project
        .workspace
        .settings
        .as_ref()
        .and_then(|settings| settings.0["locale"].as_str())
        .unwrap_or_default()
        .to_owned();
    let flash: Option<String> = session.get("status");

    Ok(view(
        "project",
        data! {
            id => project.id,
            name => project.name,
            reference => project.reference,
            status => project.status,
            workspace => project.workspace.name,
            plan => project.workspace.plan,
            token => project.workspace.api_token.as_deref().map(String::as_str),
            locale,
            owner => project.owner.name,
            starts => project.starts_on.map(|date| date.strftime("%d/%m/%Y").to_string()),
            trial => shown(project.workspace.trial_ends_at, "%d/%m/%Y %H:%M"),
            created => shown(project.created_at, "%d/%m/%Y"),
            tags => tags.join(", "),
            flash,
            tasks,
        },
    ))
}

async fn found(id: Uuid) -> laravel::Result<Project> {
    Project::query()
        .filter(Project::id.eq(id) & Project::not_deleted())
        .first_or_fail()
        .await
}

#[laravel::input]
#[validate(anyone)]
pub struct NewTask {
    #[validate(required)]
    title: String,
}

async fn add_task(
    Params(id): Params<Uuid>,
    Valid(input): Valid<NewTask>,
) -> laravel::Result<Redirect> {
    let project = found(id).await?;
    laravel::model::create!(Task {
        project_id: project.id,
        title: input.title,
        ..
    })
    .await?;

    Ok(Redirect::to(format!("/projects/{id}")).with("status", "Task added"))
}

#[laravel::input]
#[validate(anyone)]
pub struct Rename {
    #[validate(required)]
    name: String,
}

async fn rename(
    Params(id): Params<Uuid>,
    Valid(input): Valid<Rename>,
) -> laravel::Result<Redirect> {
    let mut project = found(id).await?;
    project
        .update()
        .name(input.name)
        .status(Status::Active)
        .await?;

    Ok(Redirect::to(format!("/projects/{id}")))
}

async fn archive(Params(id): Params<Uuid>) -> laravel::Result<Redirect> {
    let mut project = found(id).await?;
    project
        .update()
        .deleted_at(dates::now_as_stored())
        .await?;

    Ok(Redirect::to("/"))
}

async fn finish(Params(id): Params<i64>) -> laravel::Result<Redirect> {
    let mut task = Task::find_or_fail(id).await?;
    task.update().done(true).await?;

    Ok(Redirect::to(format!("/projects/{}", task.project_id)))
}

async fn clock() -> View {
    let micros = laravel::now().timestamp().subsec_microsecond();

    view("clock", data! { micros => format!("{micros:06}") })
}

async fn me(user: Auth<User>) -> laravel::Result<View> {
    Ok(view("me", data! { name => user.user().await?.map(|user| user.name) }))
}

#[laravel::auth::page(login)]
async fn login() -> View {
    view("login", ())
}

#[laravel::input]
#[validate(anyone)]
pub struct Login {
    #[validate(required)]
    email: String,
    #[validate(required)]
    password: Password,
}

async fn enter(auth: Auth<User>, form: Valid<Login>) -> laravel::Result<Redirect> {
    auth.attempt(&form.email, &form.password).await?;

    Ok(Redirect::to("/me"))
}

async fn leave(auth: Auth<User>) -> laravel::Result<Redirect> {
    auth.logout().await?;

    Ok(Redirect::to("/login"))
}

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_auth(|auth, _| {
            auth.session::<laravel::model::Users<User>>();
        })
        .with_routing(|routing, _| {
            routing.web(|route: &mut Router| {
                route.get("/", index);
                route.get("/projects/{project}", show);
                route.post("/projects/{project}/tasks", add_task);
                route.post("/projects/{project}/rename", rename);
                route.post("/projects/{project}/archive", archive);
                route.post("/tasks/{task}/done", finish);
                route.get("/clock", clock);
                route.get("/me", me).middleware(Authenticate);
                route.get("/login", login);
                route.post("/login", enter);
                route.post("/logout", leave);
            });
        })
}
