use crate::client::*;

#[test]
fn it_reloads_a_model_and_checks_the_response() -> Result<()> {
    let mut app = App::open()?;
    let user = app.call("factory", &[text("Alice")])?;
    let _ = app.call("acting_as", &[user.at("id")?])?;
    let _ = app.call("update", &[user.at("id")?, text("Bob")])?;
    let response = app.call("get_json", &[text("/me")])?;
    assert_eq!(response.at("status")?, Int(200));
    assert_eq!(response.at("json")?.at("name")?, text("Bob"));
    assert_eq!(app.call("count", &[])?, Int(1));
    Ok(())
}

#[test]
fn it_presses_a_button() -> Result<()> {
    let mut app = App::open()?;
    let _ = app.call("visit", &[text("/")])?;
    assert_eq!(app.call("text", &[text("#result")])?, text(""));
    let _ = app.call("press", &[text("Submit")])?;
    assert_eq!(app.call("text", &[text("#result")])?, text("Button Pressed"));
    Ok(())
}

#[test]
fn mistake__it_expects_the_old_name() -> Result<()> {
    let mut app = App::open()?;
    let user = app.call("factory", &[text("Alice")])?;
    let _ = app.call("update", &[user.at("id")?, text("Bob")])?;
    let fresh = app.call("fresh", &[user.at("id")?])?;
    assert_eq!(fresh.at("name")?, text("Alice"));
    Ok(())
}
