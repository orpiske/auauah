//! The links to the bots' own pages.

use super::Fleet;
use anyhow::{Context, Result};
use reqwest::Url;

impl Fleet {
    /// The address of `page` of the bot that the view calls `bot`, with its
    /// token, for a browser that opened Auauah at `here`, the `Host` it sent.
    pub async fn open(&self, bot: &str, page: &str, here: Option<&str>) -> Result<String> {
        let url = self.lock().bots.get(bot).map(|b| b.found.url.clone());
        let url = url.with_context(|| format!("No bot is called {bot}"))?;
        let url = url.with_context(|| format!("{bot} has no address now"))?;
        // Without a token the bot's page asks for it.
        let token = self.token(bot).await.ok();
        link(&url, page, token.as_deref(), here)
    }
}

/// The token goes after the `#`: a browser sends that part to no server.
fn link(url: &str, page: &str, token: Option<&str>, here: Option<&str>) -> Result<String> {
    let mut url = Url::parse(url).context("the bot has no valid address")?;
    // 127.0.0.1 is this machine, and not the one of the browser.
    let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    let here = here.and_then(|h| Url::parse(&format!("http://{h}")).ok());
    if let Some(here) = here.as_ref().and_then(Url::host_str).filter(|_| local) {
        url.set_host(Some(here))?;
    }
    let base = url.as_str().trim_end_matches('/');
    let page = page.trim_start_matches('/');
    let token = match token {
        Some(token) => {
            let with = Url::parse_with_params("http://a", [("token", token)])?;
            format!("?{}", with.query().unwrap_or_default())
        }
        None => String::new(),
    };
    Ok(format!("{base}/#/{page}{token}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_signs_in_and_works_from_another_machine() {
        let at = |url, page, token, here| link(url, page, token, here).unwrap();
        assert_eq!(
            at(
                "http://127.0.0.1:8766",
                "/tickets/7",
                Some("a+b"),
                Some("mini.local:8700")
            ),
            "http://mini.local:8766/#/tickets/7?token=a%2Bb"
        );
        assert_eq!(
            at("http://localhost:8766/", "", None, Some("[fd00::2]:8700")),
            "http://[fd00::2]:8766/#/"
        );
        // A bot of another machine, and a browser that sent no host.
        assert_eq!(
            at("http://10.0.0.5:8766", "", Some("t"), Some("mini.local")),
            "http://10.0.0.5:8766/#/?token=t"
        );
        assert_eq!(
            at("http://127.0.0.1:1", "", None, None),
            "http://127.0.0.1:1/#/"
        );
    }
}
