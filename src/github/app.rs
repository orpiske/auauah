//! The GitHub App that Auauah reads with, so that its many questions do not
//! use up the person's own limit. It never writes: what Auauah does on GitHub,
//! it does as the person.

use super::{Refusal, budget::Budget, send};
use crate::settings::AppSettings;
use anyhow::{Context, Result, anyhow};
use base64::{Engine, engine::general_purpose};
use chrono::Utc;
use reqwest::{Client, StatusCode};
use ring::{
    rand::SystemRandom,
    signature::{RSA_PKCS1_SHA256, RsaKeyPair},
};
use serde::Deserialize;
use std::{
    collections::HashMap,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::Mutex;

/// How long the list of installations counts, and that the app may not read
/// something.
const KEPT: Duration = Duration::from_hours(1);
/// GitHub's tokens for an app are good for an hour.
const TOKEN: Duration = Duration::from_mins(50);
/// Seconds that the app's own signature is good for. GitHub takes up to 600.
const SIGNED: i64 = 540;

/// What a request is sent with.
#[derive(Clone)]
pub struct Pass {
    pub token: String,
    /// Whose answers they are. An app's token changes each hour, this not.
    pub who: String,
    pub budget: Arc<Budget>,
}

#[derive(Deserialize)]
struct Installation {
    id: u64,
    account: Option<Account>,
    suspended_at: Option<String>,
}

#[derive(Deserialize)]
struct Account {
    login: String,
}

#[derive(Deserialize)]
struct Token {
    token: String,
}

/// Owners in lower case and their installations, the oldest first.
type Installations = Vec<(String, u64)>;

#[derive(Default)]
struct State {
    installations: Option<(Instant, Installations)>,
    tokens: HashMap<u64, (Instant, String)>,
    /// What only the person can read.
    closed: HashMap<String, Instant>,
}

pub struct App {
    client_id: String,
    key: RsaKeyPair,
    http: Client,
    api: String,
    state: Mutex<State>,
}

impl std::fmt::Debug for App {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "App({})", self.client_id)
    }
}

/// The key in a PEM file: GitHub gives PKCS#1, `openssl` often PKCS#8.
fn read_key(path: &Path) -> Result<RsaKeyPair> {
    let text = std::fs::read_to_string(path)?;
    let lines = text.lines().map(str::trim);
    let body: String = lines.filter(|l| !l.starts_with("-----")).collect();
    let der = general_purpose::STANDARD.decode(body);
    let der = der.map_err(|_| anyhow!("it is not a PEM file"))?;
    let key = RsaKeyPair::from_der(&der).or_else(|_| RsaKeyPair::from_pkcs8(&der));
    key.map_err(|e| anyhow!("it has no usable RSA key: {e}"))
}

/// The repository, and what is read of it, without what names one thing:
/// `None` for all but the parts of a repository. The repository itself says
/// what the one who asks may do there, so the person has to ask for that.
fn part(path: &str) -> Option<(String, String)> {
    let mut parts = path.strip_prefix("/repos/")?.split('/');
    let owner = parts.next()?.to_ascii_lowercase();
    let name = parts.next()?.to_ascii_lowercase();
    let one = |p: &&str| p.len() < 40 && !p.bytes().all(|b| b.is_ascii_digit());
    let kinds: Vec<_> = parts.filter(one).collect();
    (!kinds.is_empty()).then(|| (owner.clone(), format!("{owner}/{name} {}", kinds.join("/"))))
}

impl App {
    pub fn new(settings: &AppSettings, http: Client, api: &str) -> Result<Self> {
        let key = read_key(&settings.key);
        let key = key.with_context(|| {
            format!("cannot use the GitHub App's key {}", settings.key.display())
        })?;
        Ok(Self {
            client_id: settings.client_id.clone(),
            key,
            http,
            api: api.trim_end_matches('/').to_owned(),
            state: Mutex::default(),
        })
    }

    /// What proves to GitHub that this is the app.
    fn sign(&self) -> Result<String> {
        let encode = |bytes: &[u8]| general_purpose::URL_SAFE_NO_PAD.encode(bytes);
        let now = Utc::now().timestamp();
        // The clocks may differ a little.
        let claims =
            serde_json::json!({ "iat": now - 30, "exp": now + SIGNED, "iss": self.client_id });
        let header = encode(br#"{"alg":"RS256","typ":"JWT"}"#);
        let text = format!("{header}.{}", encode(claims.to_string().as_bytes()));
        let mut signature = vec![0; self.key.public().modulus_len()];
        let random = SystemRandom::new();
        let signed = self
            .key
            .sign(&RSA_PKCS1_SHA256, &random, text.as_bytes(), &mut signature);
        signed.map_err(|_| anyhow!("cannot sign with the GitHub App's key"))?;
        Ok(format!("{text}.{}", encode(&signature)))
    }

    async fn find(&self) -> Result<Installations> {
        let path = "/app/installations?per_page=100";
        let request = self.http.get(format!("{}{path}", self.api));
        let answer = send(request, &self.sign()?, path).await?;
        let mut found: Vec<Installation> = answer.json().await?;
        found.sort_by_key(|i| i.id);
        let active = found.into_iter().filter(|i| i.suspended_at.is_none());
        let named = active.filter_map(|i| Some((i.account?.login.to_ascii_lowercase(), i.id)));
        Ok(named.collect())
    }

    async fn token(&self, id: u64) -> Result<String> {
        let path = format!("/app/installations/{id}/access_tokens");
        let request = self.http.post(format!("{}{path}", self.api));
        let answer = send(request, &self.sign()?, &path).await?;
        Ok(answer.json::<Token>().await?.token)
    }

    /// The installation to read what is of `owner` with, and its token.
    async fn sign_in(&self, state: &mut State, owner: &str) -> Result<(u64, String)> {
        let known = state.installations.take();
        let known = match known.filter(|(at, _)| at.elapsed() < KEPT) {
            Some(known) => known,
            None => (Instant::now(), self.find().await?),
        };
        let own = known.1.iter().find(|(login, _)| login == owner);
        let id = own.or_else(|| known.1.first()).map(|(_, id)| *id);
        state.installations = Some(known);
        let id = id.context("it is not installed anywhere")?;
        let token = state.tokens.get(&id);
        if let Some((_, token)) = token.filter(|(at, _)| at.elapsed() < TOKEN) {
            return Ok((id, token.clone()));
        }
        let token = self.token(id).await?;
        state.tokens.insert(id, (Instant::now(), token.clone()));
        Ok((id, token))
    }

    /// What to read `path` with: `None` when that is for the person. Public
    /// repositories of others are read with any of the installations.
    pub async fn pass(&self, path: &str) -> Result<Option<Pass>> {
        let Some((owner, part)) = part(path) else {
            return Ok(None);
        };
        // Those who come meanwhile wait, and find what this one got.
        let mut state = self.state.lock().await;
        if state
            .closed
            .get(&part)
            .is_some_and(|at| at.elapsed() < KEPT)
        {
            return Ok(None);
        }
        let signed_in = self.sign_in(&mut state, &owner).await;
        let (id, token) = signed_in.context("cannot sign in as the GitHub App")?;
        drop(state);
        let who = format!("installation {id}");
        let budget = Budget::of(&format!("{} {who}", self.api));
        Ok(Some(Pass { token, who, budget }))
    }

    /// The person could read `path`, and the app not: leave it to them.
    pub async fn close(&self, path: &str) {
        if let Some((_, part)) = part(path) {
            self.state.lock().await.closed.insert(part, Instant::now());
        }
    }

    /// GitHub does not take the app's tokens any more.
    pub async fn forget(&self) {
        let mut state = self.state.lock().await;
        state.installations = None;
        state.tokens.clear();
    }
}

/// Whether `error` says that the one who asked may not see something.
pub fn is_closed(error: &anyhow::Error) -> bool {
    error.downcast_ref::<Refusal>().is_some_and(|r| {
        matches!(
            r.status,
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN | StatusCode::NOT_FOUND
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_app_reads_the_parts_of_a_repository() {
        let kind = |path| part(path).map(|(_, part)| part);
        assert_eq!(
            kind("/repos/O/a/pulls/7/reviews").unwrap(),
            "o/a pulls/reviews"
        );
        let commit = format!("/repos/o/a/commits/{}/status", "a".repeat(40));
        assert_eq!(kind(&commit).unwrap(), "o/a commits/status");
        for person in ["/user", "/notifications", "/search/issues", "/repos/o/a"] {
            assert_eq!(kind(person), None, "{person}");
        }
    }

    /// A key made for the tests, which opens nothing.
    fn app() -> App {
        let key = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/github/testdata/not-a-secret.pem"
        );
        let settings = AppSettings {
            client_id: "Iv1".into(),
            key: key.into(),
        };
        App::new(&settings, Client::new(), "http://127.0.0.1:1").unwrap()
    }

    #[test]
    fn signs_as_github_asks() {
        let app = app();
        let signed = app.sign().unwrap();
        let (text, signature) = signed.rsplit_once('.').unwrap();
        let decode = |text| general_purpose::URL_SAFE_NO_PAD.decode(text).unwrap();
        let public = ring::signature::UnparsedPublicKey::new(
            &ring::signature::RSA_PKCS1_2048_8192_SHA256,
            app.key.public(),
        );
        public.verify(text.as_bytes(), &decode(signature)).unwrap();
        let claims: serde_json::Value =
            serde_json::from_slice(&decode(text.split_once('.').unwrap().1)).unwrap();
        assert_eq!(claims["iss"], "Iv1");
        let good = claims["exp"].as_i64().unwrap() - claims["iat"].as_i64().unwrap();
        assert!(good <= 600, "{good}");
    }

    #[test]
    fn a_file_without_a_key_says_so() {
        let settings = AppSettings {
            client_id: "Iv1".into(),
            key: concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml").into(),
        };
        let problem = App::new(&settings, Client::new(), "").unwrap_err();
        assert!(
            format!("{problem:#}").contains("not a PEM file"),
            "{problem:#}"
        );
    }
}
