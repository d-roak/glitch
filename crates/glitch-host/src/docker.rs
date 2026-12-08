use std::io::{self, Read};
use std::path::Path;
use std::time::Duration;

use reqwest::blocking::{Client, Response};
use serde_json::{Value, json};

const OUTPUT_LIMIT: usize = 512 * 1024;
const API: &str = "http://docker/v1.44";

pub struct Docker {
    client: Client,
}

fn unavailable() -> io::Error {
    io::Error::other("Docker inventory unavailable")
}

pub fn valid_name(name: &str) -> bool {
    name.len() <= 128
        && name
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-'))
}

impl Docker {
    pub fn new(proxy: &str) -> io::Result<Self> {
        let proxy = Path::new(proxy);
        if proxy != Path::new("/run/glitch-docker/api.sock") {
            return Err(crate::invalid(
                "Docker proxy must be a dedicated Unix socket under /run",
            ));
        }
        let client = Client::builder()
            .unix_socket(proxy.to_owned())
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(3))
            .build()
            .map_err(|_| unavailable())?;
        Ok(Self { client })
    }

    fn list(&self) -> io::Result<Vec<Value>> {
        let response = self
            .client
            .get(format!("{API}/containers/json?all=1"))
            .timeout(Duration::from_secs(3))
            .send()
            .map_err(|_| unavailable())?;
        if response.status() != reqwest::StatusCode::OK {
            return Err(unavailable());
        }
        let mut body = Vec::new();
        response
            .take((OUTPUT_LIMIT + 1) as u64)
            .read_to_end(&mut body)?;
        if body.len() > OUTPUT_LIMIT {
            return Err(unavailable());
        }
        serde_json::from_slice(&body).map_err(|_| unavailable())
    }

    pub fn containers(&self) -> io::Result<Value> {
        let rows = self.list()?;
        let rows = rows
            .iter()
            .map(container_row)
            .collect::<io::Result<Vec<_>>>()?;
        Ok(json!(rows))
    }

    pub fn container_id(&self, name: &str) -> io::Result<Option<String>> {
        let rows = self.list()?;
        let full_name = format!("/{name}");
        let mut matching = rows.iter().filter(|row| {
            row["Names"]
                .as_array()
                .and_then(|names| names.first())
                .and_then(Value::as_str)
                == Some(full_name.as_str())
        });
        let Some(row) = matching.next() else {
            return Ok(None);
        };
        let id = row["Id"]
            .as_str()
            .filter(|id| {
                id.len() == 64
                    && id
                        .bytes()
                        .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
            })
            .ok_or_else(unavailable)?;
        if matching.next().is_some() {
            return Err(unavailable());
        }
        Ok(Some(id.to_owned()))
    }

    pub fn logs(&self, id: &str, query: &crate::logs::Query, until: u64) -> io::Result<Response> {
        let mut url = reqwest::Url::parse(&format!("{API}/containers/{id}/logs"))
            .map_err(|_| unavailable())?;
        url.query_pairs_mut().extend_pairs([
            ("stdout", "true".to_owned()),
            ("stderr", "true".to_owned()),
            ("timestamps", "true".to_owned()),
            ("tail", query.limit.to_string()),
            ("since", query.since.to_string()),
            ("until", until.to_string()),
            ("follow", query.follow.to_string()),
        ]);
        let response = self
            .client
            .get(url)
            .timeout(if query.follow {
                Duration::from_secs(12)
            } else {
                Duration::from_secs(3)
            })
            .send()
            .map_err(|_| unavailable())?;
        if response.status() != reqwest::StatusCode::OK
            || response
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .is_none_or(|value| {
                    value.as_bytes() != b"application/vnd.docker.multiplexed-stream"
                })
        {
            return Err(unavailable());
        }
        Ok(response)
    }
}

fn container_row(row: &Value) -> io::Result<Value> {
    let name = row["Names"]
        .as_array()
        .and_then(|names| names.first())
        .and_then(Value::as_str)
        .ok_or_else(unavailable)?;
    let ports = row["Ports"]
        .as_array()
        .ok_or_else(unavailable)?
        .iter()
        .map(|port| {
            json!({
                "ip": port["IP"].as_str(), "private": port["PrivatePort"].as_u64(),
                "public": port["PublicPort"].as_u64(), "protocol": port["Type"].as_str(),
            })
        })
        .collect::<Vec<_>>();
    let health = row["Status"].as_str().and_then(|status| {
        [
            (" (healthy)", "healthy"),
            (" (unhealthy)", "unhealthy"),
            (" (health: starting)", "starting"),
        ]
        .into_iter()
        .find_map(|(suffix, health)| status.ends_with(suffix).then_some(health))
    });
    Ok(json!({
        "name": name.trim_start_matches('/'),
        "image": row["Image"].as_str().ok_or_else(unavailable)?,
        "state": row["State"].as_str().ok_or_else(unavailable)?,
        "since": null, "created": row["Created"].as_i64(), "health": health, "restarts": null, "cpu": null, "memory": null,
        "ports": ports,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projects_only_container_inventory_fields() -> io::Result<()> {
        let row = container_row(&json!({
            "Names": ["/bridge"], "Image": "bridge:v1", "State": "running",
            "Status": "Up 3 hours (healthy)", "Created": 42,
            "Labels": {"secret": "private"}, "Mounts": [{"Source": "/private"}],
            "Ports": [{"IP": "127.0.0.1", "PrivatePort": 8080, "Type": "tcp"}],
        }))?;
        assert_eq!(row.get("name"), Some(&json!("bridge")));
        assert_eq!(row.get("health"), Some(&json!("healthy")));
        assert_eq!(row.get("created"), Some(&json!(42)));
        assert!(row.get("Labels").is_none());
        assert!(row.get("Mounts").is_none());
        Ok(())
    }
}
