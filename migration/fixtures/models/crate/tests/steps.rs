//! The steps in Rust; those in PHP are in app/steps.php, by the same names.
use app::connections;
use app::models::*;
use laravel::model::create;
use laravel::testing::prelude::*;
use std::collections::BTreeMap;

fn postgres() -> bool {
    std::env::var("DATABASE_URL").is_ok_and(|url| url.starts_with("postgres"))
}

async fn schemas() -> laravel::Result<()> {
    let user = User::factory().create().name("Ana").email("ana@example.org").await?;
    Invoice::factory().for_(Invoice::user, &user).create().await?;
    BillingInvoice::factory().for_(BillingInvoice::user, &user).create().number("B-2").total("99.95".parse::<laravel::numeric::Decimal>().unwrap()).await?;
    BillingInvoice::factory().settled().create().await?;
    assert_eq!((1, 1), (user.invoices().count().await?, user.bills().count().await?));
    Ok(())
}

async fn connections() -> laravel::Result<()> {
    let member = TenantUser::factory().create().nick("leo").await?;
    Project::factory().named("Roof").for_(Project::owner, &member).create().await?;
    let mut project = Project::factory().create().await?;
    project.update().title("Another").await?;
    let roof = Project::query().filter(Project::title.eq("Roof")).with(Project::owner).first_or_fail().await?;
    assert_eq!("leo", roof.owner.nick);
    Ok(())
}

async fn tenants() -> laravel::Result<()> {
    if !postgres() {
        return Ok(());
    }
    let url = std::env::var("TENANT_URL").unwrap();
    connections::choose(connections::TENANT, &url, &["tenant_b"]);
    Project::factory().named("Of b").create().await?;
    assert_eq!(1, Project::query().count().await?);
    connections::choose(connections::TENANT, &url, &["tenant_a"]);
    assert_eq!(2, Project::query().count().await?);
    Ok(())
}

async fn folders() -> laravel::Result<()> {
    Post::factory().titled("Long").create().await?;
    Parcel::factory().create().weight(9).await?;
    Ok(())
}

async fn morphs() -> laravel::Result<()> {
    let user = User::factory().create().name("Eva").email("eva@example.org").await?;
    let bill = BillingInvoice::factory().for_(BillingInvoice::user, &user).create().number("B-3").await?;
    user.comments().create().body("on a user").await?;
    let on = bill.comments().create().body("on a bill").await?;
    user.reactions().create().kind("like").await?;
    let Some(Morphable::BillingInvoice(found)) = on.commentable().await? else { panic!("a bill") };
    assert_eq!("B-3", found.number);
    let Some(Morphable::User(found)) = Reaction::query().first_or_fail().await?.subject().await? else { panic!("a user") };
    assert_eq!("Eva", found.name);
    assert_eq!(2, Comment::query().count().await?);
    Ok(())
}

async fn events() -> laravel::Result<()> {
    let order = Order::factory().create().await?;
    OrderLine::factory().count(2).for_(OrderLine::order, &order).create().await?;
    let mut order = order.fresh().await?.expect("it is there");
    order.update().state("paid").await?;
    let child = Order::factory().create().parent_id(order.id).state("child").code("C-1").await?;
    order.trash().await?;
    let trashed = || Order::query().filter(!Order::deleted_at.is_null()).count();
    assert_eq!(2, trashed().await?);
    order.restore().await?;
    assert_eq!(0, trashed().await?);
    OrderLine::query().first_or_fail().await?.delete().await?;
    child.fresh().await?.expect("it is back").delete().await?;
    order.fresh().await?.expect("it is back").delete().await?;
    Ok(())
}

async fn casts() -> laravel::Result<()> {
    Listing::factory().create().await?;
    Listing::factory().cheap().create().await?;
    Ok(())
}

async fn methods() -> laravel::Result<()> {
    let mut ticket = Ticket::factory().create().await?;
    assert_eq!((false, false, "#1 a-broken-lamp"), (ticket.is_closed(), ticket.urgent(), ticket.summary("#").as_str()));
    ticket.close("Ana").await?;
    assert_eq!((true, true, "T1 closed by Ana"), (ticket.is_closed(), ticket.urgent(), ticket.summary("T").as_str()));
    assert_eq!(1, ticket.history().await?);
    ticket.update().title("Two Lamps").code("y-1").await?;
    ticket.claim("Eva").await?;
    Ticket::factory().create().await?.claim("Eva").await?;
    Ok(())
}

async fn factories() -> laravel::Result<()> {
    let user = User::factory().create().await?;
    Booking::factory().create().await?;
    Booking::factory().enlarged(2).create().await?;
    Booking::factory().enlarged(2).enlarged(3).special().create().await?;
    Booking::factory().by(user.id).create().await?;
    let free = User::query().filter(User::tier.eq(app::enums::Tier::Free) & User::id.is_in([user.id, 1]));
    assert_eq!(2, free.count().await?);
    for one in Booking::query().get().await? {
        assert!(one.code.starts_with("BK-") && one.code.len() == 8, "{}", one.code);
    }
    Ok(())
}

async fn queries() -> laravel::Result<()> {
    let mut order = Order::factory().create().code("Q-1").await?;
    for note in ["a", "c", "b"] {
        OrderLine::factory().for_(OrderLine::order, &order).create().note(note).await?;
    }
    let notes: Vec<String> = order.sorted_lines_in_order().get().await?.into_iter().map(|line| line.note).collect();
    assert_eq!(vec!["c", "b", "a"], notes);
    let ranks: Vec<i64> = order.tags_pivot().pluck("rank").await?;
    assert_eq!(vec![5], ranks);
    let one = Ticket::factory().create().title("Red door").order_ref(order.id.to_string()).await?;
    let mut two = Ticket::factory().create().title("red Window").hits(4).await?;
    two.close("Leo").await?;
    assert_eq!("Q-1", one.order().first_or_fail().await?.code);
    assert!(two.order().first().await?.is_none());
    async fn ids(query: laravel::db::Builder<Ticket>) -> laravel::Result<Vec<i64>> {
        Ok(query.get().await?.into_iter().map(|ticket| ticket.id).collect())
    }
    assert_eq!(vec![two.id, one.id], ids(Ticket::search(Ticket::query(), None, 2)).await?);
    assert_eq!(vec![one.id], ids(Ticket::search(Ticket::query(), Some("door".into()), 10)).await?);
    assert_eq!(vec![two.id], ids(Ticket::query().filter(Ticket::noisy() & Ticket::id.ge(one.id))).await?);
    assert_eq!(two.id, ids(Ticket::logged(Ticket::query(), "closed")).await?[0]);
    assert!(ids(Ticket::logged(Ticket::query(), "opened")).await?.is_empty());
    let line = OrderLine::query().order_by(OrderLine::id.desc()).first_or_fail().await?;
    order.trash().await?;
    assert!(line.order_not_deleted().first().await?.is_none());
    Ok(())
}

async fn keys() -> laravel::Result<()> {
    create!(Seat { flight: 7, place: "1A", passenger: "Ana" }).await?;
    create!(Seat { flight: 7, place: "1B", passenger: "Leo" }).await?;
    let seat = create!(Seat { flight: 8, place: "1A" }).await?;
    seat.this_row().update().passenger("Eva").await?;
    Seat::query().filter(Seat::flight.eq(7) & Seat::place.eq("1B")).delete().await?;
    let membership = Membership::factory().create().level("owner").await?;
    membership.this_row().update().level("admin").await?;
    Ok(())
}

async fn key_refused() -> laravel::Result<()> {
    let mut seat = Seat::query().first_or_fail().await?;
    let error = seat.update().passenger("Nobody").await.expect_err("its key is two columns");
    assert!(error.to_string().contains("this_row()"), "{error}");
    assert!(seat.delete().await.is_err());
    Ok(())
}

#[laravel::test]
async fn steps(app: Application) {
    app.travel_to("2026-03-31T10:20:30Z".parse::<laravel::time::Timestamp>().unwrap());
    let only: Vec<String> = std::env::var("STEPS").map(|names| names.split(',').map(String::from).collect()).unwrap_or_default();
    let mut ended = BTreeMap::new();
    macro_rules! steps {
        ($($name:literal => $step:ident),* $(,)?) => { $(
            if only.is_empty() || only.iter().any(|one| one == $name) {
                let found = $step().await;
                if let Err(error) = &found { eprintln!("{}: {error}", $name); }
                ended.insert($name, if found.is_ok() { "ok" } else { "fails" });
            }
        )* };
    }
    steps! {
        "schemas" => schemas, "connections" => connections, "tenants" => tenants, "folders" => folders,
        "morphs" => morphs, "events" => events, "casts" => casts, "methods" => methods, "factories" => factories, "queries" => queries, "keys" => keys, "key refused" => key_refused,
    }
    if let Ok(path) = std::env::var("STEPS_OUT") {
        std::fs::write(path, serde_json::to_string_pretty(&ended).unwrap()).unwrap();
    }
}
