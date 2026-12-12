use std::{collections::BTreeSet, sync::LazyLock};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use url::Url;

use crate::{
    coverage::valid_id,
    http::{Response, error},
};

const CURATED: &str = include_str!("../../../config/companies.toml");

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Exchange,
    StablecoinIssuer,
    Custodian,
    Miner,
    ProtocolOrFoundation,
    MarketMaker,
    FundOrTreasuryCompany,
    Infrastructure,
    Other,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Fact<T> {
    value: T,
    source: String,
    checked: String,
}

impl<T> Fact<T> {
    fn validate(&self) -> Result<(), &'static str> {
        if !https(&self.source) || crate::coverage::date(&self.checked).is_err() {
            return Err("facts require an HTTPS source and a valid YYYY-MM-DD check date");
        }
        Ok(())
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Market {
    pair: String,
    venue: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Company {
    pub(crate) id: String,
    class: AssetClass,
    name: Fact<String>,
    #[serde(rename = "type")]
    kind: Fact<Kind>,
    jurisdiction: Fact<String>,
    website: Fact<String>,
    tokens: Vec<Fact<String>>,
    aliases: Vec<Fact<String>>,
    equity_identifier: Option<Fact<String>>,
    notes: Fact<String>,
    related_markets: Vec<Fact<Market>>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum AssetClass {
    Crypto,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Registry {
    companies: Vec<Company>,
}

fn https(value: &str) -> bool {
    Url::parse(value).is_ok_and(|url| {
        url.scheme() == "https"
            && url.has_host()
            && url.username().is_empty()
            && url.password().is_none()
    })
}

fn plain(value: &str) -> bool {
    !value.is_empty() && value.trim() == value && !value.chars().any(char::is_control)
}

impl Registry {
    fn parse(raw: &str) -> Result<Self, String> {
        let mut registry: Self = toml::from_str(raw).map_err(|error| error.to_string())?;
        let mut keys = BTreeSet::new();
        for company in &registry.companies {
            company
                .validate(&mut keys)
                .map_err(|error| format!("{}: {error}", company.id))?;
        }
        registry
            .companies
            .sort_by(|left, right| left.name.value.cmp(&right.name.value));
        Ok(registry)
    }
}

impl Company {
    pub(crate) fn news_names(&self) -> impl Iterator<Item = &str> {
        [&self.id, &self.name.value]
            .into_iter()
            .chain(self.aliases.iter().map(|alias| &alias.value))
            .map(String::as_str)
    }

    fn validate(&self, keys: &mut BTreeSet<String>) -> Result<(), &'static str> {
        if !valid_id(&self.id) || !keys.insert(self.id.clone()) {
            return Err("invalid or duplicate company ID");
        }
        self.kind.validate()?;
        for fact in [&self.name, &self.jurisdiction, &self.website, &self.notes]
            .into_iter()
            .chain(&self.tokens)
            .chain(&self.aliases)
            .chain(&self.equity_identifier)
        {
            fact.validate()?;
            if !plain(&fact.value) {
                return Err("facts require a nonempty plain-text value");
            }
        }
        if self.website.value != "unknown" && !https(&self.website.value) {
            return Err("website must be HTTPS or unknown");
        }
        for alias in &self.aliases {
            if !keys.insert(alias.value.to_lowercase()) {
                return Err("duplicate company alias");
            }
        }
        for link in &self.related_markets {
            link.validate()?;
            if !crate::markets::company_market(&link.value.pair, &link.value.venue) {
                return Err("unknown crypto venue page");
            }
        }
        Ok(())
    }

    fn matches(&self, kind: Option<Kind>, search: &str) -> bool {
        kind.is_none_or(|kind| self.kind.value == kind)
            && (self.id.contains(search)
                || [&self.name]
                    .into_iter()
                    .chain(&self.tokens)
                    .chain(&self.aliases)
                    .chain(&self.equity_identifier)
                    .any(|fact| fact.value.to_lowercase().contains(search)))
    }
}

static CATALOG: LazyLock<Result<Registry, String>> = LazyLock::new(|| Registry::parse(CURATED));

static LIVE: LazyLock<Result<Option<&'static Registry>, &'static str>> =
    LazyLock::new(
        || match std::env::var("GLITCH_COMPANIES_ENABLED").as_deref() {
            Ok("1") => CATALOG.as_ref().map(Some).map_err(String::as_str),
            Ok("0") | Err(std::env::VarError::NotPresent) => Ok(None),
            _ => Err("GLITCH_COMPANIES_ENABLED must be 0 or 1"),
        },
    );

fn registry() -> Result<Option<&'static Registry>, &'static str> {
    *LIVE
}

pub(crate) fn catalog() -> Result<&'static [Company], &'static str> {
    CATALOG
        .as_ref()
        .map(|registry| registry.companies.as_slice())
        .map_err(String::as_str)
}

pub(crate) fn validate_configuration() -> Result<(), &'static str> {
    registry()?;
    catalog().map(|_| ())
}

pub(crate) fn route(path: &str, query: &str, recent_news: impl FnOnce(&str) -> Value) -> Response {
    match registry() {
        Ok(registry) => respond(registry, path, query, recent_news),
        Err(_) => error(500, "invalid Companies registry"),
    }
}

fn respond(
    registry: Option<&Registry>,
    path: &str,
    query: &str,
    recent_news: impl FnOnce(&str) -> Value,
) -> Response {
    if path == "/api/companies" {
        return list(registry, query);
    }
    let Some(id) = path
        .strip_prefix("/api/companies/")
        .filter(|id| valid_id(id))
    else {
        return error(404, "company not found");
    };
    if !query.is_empty() {
        return error(400, "company profiles do not accept query parameters");
    }
    let company = registry.and_then(|registry| registry.companies.iter().find(|row| row.id == id));
    match company {
        Some(company) => (
            200,
            json!({"company": company, "recent_news": recent_news(id)}),
        ),
        None => error(404, "company not found"),
    }
}

fn list(registry: Option<&Registry>, query: &str) -> Response {
    let mut kind = None;
    let mut search = None;
    for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
        match key.as_ref() {
            "type" if kind.is_none() => {
                let Ok(parsed) = serde_json::from_value::<Kind>(json!(value)) else {
                    return error(400, "unknown company type");
                };
                kind = Some(parsed);
            }
            "q" if search.is_none() && value.len() <= 120 => {
                search = Some(value.trim().to_lowercase());
            }
            _ => return error(400, "invalid Companies query"),
        }
    }
    let search = search.as_deref().unwrap_or_default();
    let companies: Vec<_> = registry
        .into_iter()
        .flat_map(|registry| &registry.companies)
        .filter(|company| company.matches(kind, search))
        .map(|company| json!({"id": company.id, "name": company.name, "type": company.kind, "notes": company.notes}))
        .collect();
    (
        200,
        json!({"companies": companies, "enabled": registry.is_some()}),
    )
}

#[cfg(test)]
#[path = "companies_test.rs"]
mod tests;
