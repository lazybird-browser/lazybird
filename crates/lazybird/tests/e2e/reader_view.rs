use serde_json::json;

use crate::support::{Browser, Pages};

const PARAGRAPH: &str = "<p>The drinking bird dips its beak into the glass of water, and the water that evaporates \
    from its head cools the vapor inside, so the liquid climbs up its neck until the bird tips forward again.</p>";

/// The page's Content Security Policy forbids any style or script that the page does not load itself. Reader view
/// still shows, and is still styled.
fn article() -> String {
    format!(
        "<!doctype html><html><head><title>How the Drinking Bird Works</title>\
        <meta http-equiv='Content-Security-Policy' content=\"default-src 'self'; style-src 'self'; script-src 'self'\">\
        </head><body><nav id='site-nav'><a href='/'>Home</a> <a href='/about'>About</a></nav>\
        <article><h1>How the Drinking Bird Works</h1>{}</article>\
        <footer>Copyright</footer></body></html>",
        PARAGRAPH.repeat(12)
    )
}

#[test]
#[ignore = "needs the Ladybird build and a window session"]
fn reader_view_shows_the_article_alone_and_closes_by_reloading_the_page() {
    let article = article();
    let pages = Pages::serve(&[("/article.html", &article)]);
    let mut browser = Browser::start(&[pages.url("/article.html")]);
    browser.wait_for("the page to have an article", |state| {
        state["reader_view"] == "Available"
    });

    browser.action("lazybird::ToggleReaderView");
    browser.wait_for("reader view to open", |state| {
        state["reader_view"] == "Open"
    });
    browser.wait_for_eval(
        "String(document.getElementById('site-nav') === null)",
        json!(true),
    );
    browser.wait_for_eval(
        "document.querySelector('main h1').textContent",
        json!("How the Drinking Bird Works"),
    );
    browser.wait_for_eval(
        "String(document.querySelector('main article').textContent.includes('drinking bird dips its beak'))",
        json!(true),
    );
    browser.wait_for_eval("getComputedStyle(document.body).fontSize", json!("20px"));

    browser.action("lazybird::ToggleReaderView");
    browser.wait_for_eval(
        "String(document.getElementById('site-nav') !== null)",
        json!(true),
    );
    browser.wait_for("the page to have an article again", |state| {
        state["reader_view"] == "Available"
    });

    // The toolbar in the page changes the text, and closes reader view too.
    browser.action("lazybird::ToggleReaderView");
    browser.wait_for("reader view to open", |state| {
        state["reader_view"] == "Open"
    });
    browser.click_page("button[title='Text and Layout']");
    browser.wait_for_eval(
        "String(document.querySelector('.panel').hidden)",
        json!(false),
    );
    browser.click_page("button[title='Larger Text']");
    browser.wait_for_eval("getComputedStyle(document.body).fontSize", json!("22px"));
    browser.click_page("button[title='Theme']");
    browser.wait_for_eval(
        "String(document.querySelector('.themes').offsetParent !== null)",
        json!(true),
    );
    browser.click_page("button[title='Sepia Theme']");
    browser.wait_for_eval(
        "getComputedStyle(document.documentElement).backgroundColor",
        json!("rgb(244, 236, 216)"),
    );
    browser.click_page("button[title='Close Reader View']");
    browser.wait_for_eval(
        "String(document.getElementById('site-nav') !== null)",
        json!(true),
    );
    browser.wait_for("the page to have an article again", |state| {
        state["reader_view"] == "Available"
    });
    browser.quit();
}
