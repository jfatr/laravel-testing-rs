//! The steps in Rust; those in PHP are in app/steps.php, by the same names.
use app::connections;
use app::enums::*;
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

async fn strays() -> laravel::Result<()> {
    let mut here = Plot::create().name("one").await?;
    Plot::create().name("two").await?;
    let mark = Mark::create().name("mark").await?;
    let mut site = Site::create().name("site").await?;
    let mut one = site.plots().create().name("one").await?;
    let mut two = site.plots().create().name("two").await?;
    one.tend().await?;
    one.join(mark.id, 5).await?;
    here.join(mark.id, 6).await?;
    assert_eq!((1, 1), (one.mixed_pivot().count().await?, here.mixed_pivot().count().await?));
    site.close().await?;
    two.plants().first_or_fail().await?.rename().await?;
    let mut gone = site.plots().order_by(Plot::id.desc()).first_or_fail().await?;
    gone.trash().await?;
    two.trash().await?;
    two.restore().await?;
    assert_eq!((2, 2), (Plot::query().filter(Plot::not_deleted()).count().await?, Plant::query().filter(Plant::plot_id.lt(3)).count().await?));
    Ok(())
}

async fn chosen() -> laravel::Result<()> {
    Basket::create().name("here").await?;
    let basket = Basket::query().connection(connections::TENANT).create().name("there").await?;
    let eggs = laravel::db::table("eggs").connection(connections::TENANT);
    assert_eq!((1, 1), (basket.eggs().count().await?, eggs.count().await?));
    Near::create().name("here").await?;
    let there = || Near::query().connection(connections::TENANT).filter(Near::not_deleted());
    let mut near = Near::query().connection(connections::TENANT).create().name("there").await?;
    near.trash().await?;
    let here = Near::query().filter(Near::not_deleted() & Near::name.eq("here"));
    assert_eq!((1, 0), (here.count().await?, there().count().await?));
    near.restore().await?;
    assert_eq!(1, there().count().await?);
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

async fn listeners() -> laravel::Result<()> {
    let basket = Basket::create().name("b").await?;
    assert_eq!(basket.id, Egg::query().first_or_fail().await?.basket_id);
    Door::create().label("old").locked(1).await?;
    Knob::create().name("k").await?;
    Stone::create().name("s").await?.delete().await?;
    let pa = Pa::create().name("p").await?;
    for keep in [1, 0, 0] {
        Kid::create().pa_id(pa.id).keep(keep).await?;
    }
    pa.delete().await?;
    Rock::create().name("r").await?.delete().await?;
    let mut near = Near::create().name("n").await?;
    near.trash().await?;
    near.restore().await?;
    Slugged::create().slug("s").await?;
    Coin::create().name("c").await?;
    let mut leaf = Leaf::create().hits(1).await?;
    leaf.remove().await?;
    assert_eq!(0, Leaf::query().count().await?);
    Ok(())
}

async fn mutators() -> laravel::Result<()> {
    ProbeOrder::create().code("x-9").await?;
    ProbeCached::create().name("Ana").await?;
    ProbeNewAttribute::create().name("  hi ").await?;
    let listing = Listing::factory().create().await?;
    ProbeCastWrite::create().size(listing.id).await?;
    ProbeCastCreate::create().name("cast").await?;
    Ticket::factory().create().slug("my-slug").await?;
    ProbeOrder::create().code("ñandú-é").await?;
    for name in ["x<!-- a > b -->y", "<!-- don't --> text", "a<b <c> d>e", "x<!-->y-->z", "ends<", "x<(a>b)>y", "<a title=\"1>2\">link</a>", "1 < 2", "open <b"] {
        Stripped::create().name(name).await?;
    }
    Ok(())
}

async fn values() -> laravel::Result<()> {
    ProbeFlat::factory().create().await?;
    ProbeUniqid::factory().create().await?;
    ProbeNumber::factory().create().await?;
    ProbeNumerify::factory().create().await?;
    ProbeNull::create().name("null").await?;
    for name in [String::new(), "ñandú".into(), "a".repeat(55), "b".repeat(64), "c".repeat(200)] {
        ProbeHash::create().name(name).await?;
    }
    ProbeRound::create().rate(1.4999999999).await?;
    Rooted::create().name("rooted").await?;
    Ok(())
}

async fn conditions() -> laravel::Result<()> {
    for (name, label) in [("a", None), ("b", None), ("b", Some("c".to_owned()))] {
        ProbeScopes::create().name(name).label(label).size(1).total(0.0).active(true).await?;
    }
    let last = ProbeScopes::create().name("z").size(2).total(-1.0).active(false).await?;
    let mine = || ProbeScopes::query().filter(ProbeScopes::id.gt(last.id - 4));
    let flagged = async |flag| ProbeScopes::flagged(mine(), flag).count().await;
    assert_eq!((4, 1, 4), (flagged(None).await?, flagged(Some(false)).await?, flagged(Some(true)).await?));
    let picky = async |a, b| ProbeScopes::picky(mine(), a, b).count().await;
    assert_eq!((3, 1, 4), (picky(true, true).await?, picky(true, false).await?, picky(false, true).await?));
    let over = async |min| ProbeScopes::over(mine(), min).count().await;
    assert_eq!((4, 4, 3), (over(None).await?, over(Some(0.0)).await?, over(Some(-0.5)).await?));
    assert_eq!(2, ProbeScopes::query().filter(ProbeScopes::mix()).count().await?);
    for (many, found) in [(2, 2), (0, 0), (-1, 4)] {
        assert_eq!(found, ProbeScopes::top(mine(), many).get().await?.len());
    }
    assert_eq!(3, ProbeScopes::few(mine()).get().await?.len());
    assert_eq!(4, mine().filter(ProbeScopes::sized()).count().await?);
    for (event, about) in [("a", "b"), ("a", "c"), ("d", "c")] {
        Trail::create().event(event).about(about).order_id(last.id).await?;
    }
    assert_eq!(1, last.logs().count().await?);
    Order::factory().create().code("T-1").await?.trash().await?;
    Order::factory().create().code("T-2").await?;
    ProbeTrashed::create().name("trashed").await?;
    Ok(())
}

async fn rewrites() -> laravel::Result<()> {
    NullGiver::create().await?;
    ShoutConstant::create().await?;
    HalvedGiver::create().await?;
    NullCasted::factory().create().await?;
    Binned::create().name("gone").await?.trash().await?;
    Binned::create().name("kept").await?;
    BinnedAsker::create().await?;
    Coded::factory().create().await?;
    EmptyId::create().uid("").await?;
    TwiceMutated::create().name("A B").await?;
    UniqueShape::factory().create().await?;
    Preset::factory().create().await?;
    let mut back = Returned::create().await?;
    back.trash().await?;
    back.restore().await?;
    LoadEnds::create().await?.delete().await?;
    UnsetEnds::create().await?.delete().await?;
    Ok(())
}

async fn changed_values() -> laravel::Result<()> {
    let mut row = Tally::create().name("tally").size(1).await?;
    row.plus(1).await?;
    row.next(1).await?;
    row.maybe(None).await?;
    row.maybe(Some(1)).await?;
    row.or_else(None).await?;
    row.or_else(Some(1)).await?;
    row.gives(1).await?;
    row.catches(4, Some(7)).await?;
    row.catches(4, None).await?;
    row.twice().await?;
    for does in [true, false] {
        row.in_if(1, does).await?;
        row.set_if(1, does).await?;
        row.local(does).await?;
        row.word("w", does).await?;
    }
    row.named().await?;
    let say = |n: i64| Tally::create().name("says").size(n);
    say(row.sum(1)).await?;
    say(row.asks(1)).await?;
    say(row.asks_caught(4)).await?;
    say(row.swap(1, 2)).await?;
    for does in [true, false] {
        say(row.sum_if(1, does)).await?;
        say(row.local_if(does)).await?;
        say(row.sum_maybe(Some(1), does)).await?;
        Tally::create().name(row.word_if("w", does)).await?;
    }
    say(row.less(None, Some(1))).await?;
    say(row.less(Some(5), None)).await?;
    say(row.less(Some(5), Some(3))).await?;
    Undead::create().name("tale").await?;
    row.defaults().await?;
    row.row_given().await?;
    row.fills(None, true).await?;
    row.fills(None, false).await?;
    row.fills(Some(1), false).await?;
    let all = Tally::query;
    for found in [
        Tally::capped(all(), 7),
        Tally::capped(all(), 2),
        Tally::five(all(), None),
        Tally::five(all(), Some(2)),
        Tally::more(all(), Some(3)),
        Tally::more(all(), None),
        Tally::deep(all(), Some(7)),
        Tally::deep(all(), None),
        Tally::using(all(), 3),
        Tally::using(all(), 1),
        Tally::early(all(), Some(4)),
        Tally::early(all(), None),
        Tally::refs(all(), 3),
        Tally::refs(all(), 1),
        Tally::numeric(all(), Some(2)),
        Tally::numeric(all(), None),
        Tally::tested(all(), 1),
        Tally::tested(all(), 2),
        Tally::retold(all(), 1),
        Tally::retold(all(), 2),
        Tally::search(all(), Some("in".into())),
        Tally::search(all(), None),
    ] {
        say(i64::try_from(found.count().await?).unwrap()).await?;
    }
    for does in [true, false] {
        row.tiers(Tier::Free, Tier::Paid, does).await?;
    }
    let mut gone = Binned::create().name("gone").await?;
    gone.trash().await?;
    row.among(gone.id).await?;
    row.among(0).await?;
    Knob::create().name("more").await?;
    row.turns(50, 4).await?;
    AOwner::factory().create().await?;
    AOwner::factory().by(None).await?.create().await?;
    ZPet::factory().loud().create().await?;
    ZPet::factory().renamed().create().await?;
    ZPet::factory().twin(None).await?.create().await?;
    ZPet::factory().counted(3).await?.create().await?;
    ZPet::factory().apart(3).await?.create().await?;
    ZPet::factory().named("Rex").create().await?;
    ZPet::factory().given().create().await?;
    ZPet::factory().given().loud().create().await?;
    ZPet::factory().loud().create().await?;
    let other = ZPet::factory().create().await?;
    ZPet::factory().telling(&other).await?.create().await?;
    ABag::factory().packed().create().await?;
    ZPet::factory().longer().longer().create().await?;
    ZPet::factory().busy().plain().create().await?;
    let other = ZPet::factory().create().await?;
    ZPet::factory().naming(&other).create().await?;
    let other = ZPet::factory().create().await?;
    ZPet::factory().counting(&other).count(2).create().await?;
    let leader = ZPet::factory().create().await?;
    ZPet::factory().counting(&leader).following(&leader).create().await?;
    ZPet::factory().counting(&leader).perhaps(Some(&leader)).create().await?;
    ZPet::factory().perhaps(None).create().await?;
    let first = ZPet::factory().create().await?;
    ZPet::factory().led(&first).create().await?;
    ATag::factory().slipped().create().await?;
    ABadge::factory().slipped().create().await?;
    AUnit::factory().slipped().create().await?;
    AChild::factory().slipped().create().await?;
    AMarked::factory().yen().create().await?;
    AEarly::factory().create().await?;
    AEarly::factory().both().yen().create().await?;
    APriced::factory().create().await?;
    APriced::factory().priced().create().await?;
    ATwice::factory().near().create().await?;
    ASeam::factory().both().create().await?;
    ASeam::factory().both().dinar().beside().create().await?;
    ZPet::factory().trimmed().create().await?;
    ZPet::factory().sewing().create().await?;
    ABlank::factory().create().await?;
    ALooked::factory().create().await?;
    ATied::factory().create().await?;
    AGuest::factory().by(&ZPet::factory().create().await?).create().await?;
    AGuest::factory().by(&ZPet::factory().create().await?).firstly().create().await?;
    AGuest::factory().both(&ZPet::factory().create().await?).create().await?;
    AGuest::factory().called(&ZPet::factory().create().await?).create().await?;
    AHost::factory().by(&ZPet::factory().state(|row, _| row.label("of by")).create().await?).create().await?;
    AHost::factory().late(&ZPet::factory().state(|row, _| row.label("of late")).create().await?).create().await?;
    AHost::factory().plainly(&ZPet::factory().state(|row, _| row.label("of plainly")).create().await?).create().await?;
    AHost::factory().plainly(&ZPet::factory().create().await?).seconded().create().await?;
    let (one, two) = (ZPet::factory().state(|row, _| row.label("one")).create().await?, ZPet::factory().state(|row, _| row.label("two")).create().await?);
    AHost::factory().moved(&one, &two).create().await?;
    ALodger::factory().create().await?;
    ALodger::factory().by(&ARenamed::factory().state(|row, _| row.refresh_("far")).create().await?).create().await?;
    APaired::factory().by(&ZPet::factory().create().await?).create().await?;
    APaired::factory().both(&ZPet::factory().create().await?, &ZPet::factory().create().await?).create().await?;
    AHost::factory().owned().await?.create().await?;
    AHost::factory().kept().await?.create().await?;
    AHost::factory().worded(&ZPet::factory().state(|row, _| row.label("of worded")).create().await?).create().await?;
    AShout::factory().create().await?;
    AShout::factory().echoed().create().await?;
    ATagged::factory().create().await?;
    AKin::factory().create().await?;
    AHeed::factory().create().await?;
    ADue::factory().create().await?;
    ADue::factory().kinded().create().await?;
    APair::factory().create().await?;
    APair::factory().labelled().create().await?;
    APair::factory().both().born().create().await?;
    ABorn::factory().create().await?;
    ABorn::factory().kinded().create().await?;
    let kept = ZPet::factory().create().label("old").await?;
    ZPet::query().filter(ZPet::id.eq(kept.id)).update().label("new").await?;
    ZPet::factory().following(&kept).create().await?;
    ASum::factory().create().await?;
    ASum::factory().dear().named().create().await?;
    ZPet::factory().leading(vec![leader.clone()]).following(&leader).create().await?;
    Ok(())
}

async fn deleted_rows() -> laravel::Result<()> {
    let new = || Undead::create().size(1);
    new().await?.delete().await?;
    new().await?.close().await?;
    Undead::create().name("again").await?;
    new().await?.again().await?;
    new().await?.tell(Some(&new().await?)).await?;
    new().await?.tell(None).await?;
    for n in [None, Some(2), Some(3)] {
        new().await?.number(n).await?;
    }
    new().await?.grown().await?;
    Undead::create().name("grows").await?;
    new().await?.grown().await?;
    let mut order = Order::factory().create().await?;
    Order::factory().create().parent_id(order.id).await?.trash().await?;
    order.count_children().await?;
    for ends in [true, false] {
        new().await?.choose(ends).await?;
        new().await?.leave(ends).await?;
    }
    Ok(())
}

async fn key_refused() -> laravel::Result<()> {
    let mut seat = Seat::query().first_or_fail().await?;
    let error = seat.update().passenger("Nobody").await.expect_err("its key is two columns");
    assert!(error.to_string().contains("this_row()"), "{error}");
    assert!(seat.delete().await.is_err());
    Ok(())
}

async fn texts() -> laravel::Result<()> {
    for (name, copy, size) in [
        ("short".to_owned(), "INV-12abc", None),
        ("b".repeat(60), "INV- 7", Some(3)),
        ("xéyz".to_owned(), "INV-2.1", Some(-4)),
        ("ab".to_owned(), "INV-1e3x", Some(123_456)),
        ("abc".to_owned(), "INV-.5", Some(0)),
        ("abc".to_owned(), "INV-99999999999999999999", None),
        ("abc".to_owned(), "", None),
    ] {
        TextCut::create().name(name).copy(copy).size(size).await?;
    }
    for label in [Some(""), Some("0"), None, Some("there")] {
        EmptyLabel::create().label(label.map(str::to_owned)).await?;
    }
    Configured::factory().create().await?;
    Shaped::create().state(Tier::Paid).label("some").await?;
    Shaped::create().await?;
    Ok(())
}

fn at(text: &str) -> laravel::time::Timestamp {
    text.parse().unwrap()
}

async fn dates() -> laravel::Result<()> {
    let day = at("2026-02-01T15:20:00Z");
    let (first, second) = (at("2026-01-01T00:00:00Z"), at("2026-01-02T00:00:00Z"));
    let mut one = Dated::create().name("one").due_on(day).seen_on(day).published_at(second).created_at(first).await?;
    let mut two = Dated::create().name("two").published_at(first).created_at(second).await?;
    assert_eq!("one", Dated::newest(Dated::query()).first_or_fail().await?.name);
    one.copy_day().await?;
    two.ends().await?;
    Ok(())
}

async fn clocks() -> laravel::Result<()> {
    for text in ["2026-10-25 02:30:00", "2026-03-29 02:30:00", "2026-07-01 12:00:00"] {
        Clocked::create().name("clock").text(text).await?;
    }
    let madrid = std::env::var("APP_TIMEZONE").is_ok_and(|zone| zone == "Europe/Madrid");
    for (stored, there) in [("2026-10-25T02:30:00Z", "2026-10-25T01:30:00Z"), ("2026-07-01T12:00:00Z", "2026-07-01T10:00:00Z")] {
        assert_eq!(Some(at(if madrid { there } else { stored })), app::dates::moment_of(at(stored)));
    }
    let (before, after) = if madrid { ("2026-03-31T11:20:30Z", "2026-03-31T13:20:30Z") } else { ("2026-03-31T09:20:30Z", "2026-03-31T11:20:30Z") };
    let mut before = Ticking::create().name("before").starts_at(at(before)).await?;
    Ticking::factory().tagged().create().name("after").starts_at(at(after)).await?;
    assert_eq!(1, Ticking::query().filter(Ticking::late()).count().await?);
    before.turn().await?;
    before.see().await?;
    Ok(())
}

async fn chores() -> laravel::Result<()> {
    Pairing::create().name("pair").await?;
    let new = |name: &'static str, code: Option<&'static str>| Chore::create().name(name).code(code.map(str::to_owned)).copy("chore");
    new("a", None).await?;
    new("c", Some("a")).await?;
    let mut last = new("c", None).await?;
    last.turns().await?;
    new("gone", None).await?.trash().await?;
    new("here", None).await?;
    last.purge().await?;
    let all = || Chore::query().filter(Chore::copy.eq("chore")).count();
    assert_eq!(3, all().await?);
    new("late", None).await?.trash().await?;
    new("late", None).await?;
    last.purge_trashed().await?;
    assert_eq!(4, all().await?);
    new("held", None).await?;
    last.forget().await?;
    last.hold().await?;
    let basket = Basket::create().name("shelter").await?;
    assert!(Sheltered::create().basket_id(basket.id).note("in").await?.real().await?);
    assert!(!Sheltered::create().basket_id(0).note("out").await?.real().await?);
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
        "schemas" => schemas, "connections" => connections, "strays" => strays, "tenants" => tenants, "folders" => folders,
        "morphs" => morphs, "events" => events, "casts" => casts, "methods" => methods, "factories" => factories, "queries" => queries, "keys" => keys, "listeners" => listeners, "mutators" => mutators,
        "values" => values, "conditions" => conditions, "rewrites" => rewrites, "deleted rows" => deleted_rows, "changed values" => changed_values, "chosen" => chosen, "key refused" => key_refused,
        "texts" => texts, "dates" => dates, "clocks" => clocks, "chores" => chores,
    }
    if let Ok(path) = std::env::var("STEPS_OUT") {
        std::fs::write(path, serde_json::to_string_pretty(&ended).unwrap()).unwrap();
    }
}
