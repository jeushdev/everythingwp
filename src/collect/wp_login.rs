//! Reads facts through WordPress's own connection, using an application password.
//!
//! The password is only ever sent over HTTPS, to the exact address the site gave, and a
//! redirect is never followed with it.

use crate::facts::*;
use crate::net::{Client, Limits, NetError, Request, Response};
use crate::text::clean;
use base64::Engine;
use serde_json::Value;
use std::time::Duration;
use url::Url;

const SOURCE: Source = Source::Login;

/// Where to send requests, and the page where a person makes an application password.
pub struct Door {
    pub root: Url,
    pub approve: Url,
}

pub struct Login {
    pub user: String,
    pub password: String,
}

fn stop(e: NetError) -> String {
    e.to_string()
}

fn origin(u: &Url) -> (String, Option<&str>, Option<u16>) {
    (u.scheme().into(), u.host_str(), u.port_or_known_default())
}

/// Finds the site's connection without sending anything secret.
pub async fn find(client: &Client, site: Url) -> Result<Door, String> {
    if site.scheme() != "https" {
        return Err("This needs a site with HTTPS. Over plain HTTP, others could read the password.".into());
    }
    let page = client.follow(site, &[], Limits::default()).await.map_err(stop)?.response;
    if page.url.scheme() != "https" {
        return Err(
            "The site moves visitors to plain HTTP, so the password wasn't asked for. Turn on HTTPS first.".into()
        );
    }
    if let Some(why) = super::cache::blocked(&page, "") {
        return Err(why);
    }
    let named = page.header("link").and_then(|l| {
        let part = l.split(',').find(|p| p.contains("https://api.w.org/"))?.to_string();
        Url::parse(part.split_once('<')?.1.split_once('>')?.0).ok()
    });
    let root = match named {
        Some(r) => r,
        None => page.url.join("/wp-json/").map_err(|e| e.to_string())?,
    };
    if origin(&root) != origin(&page.url) {
        return Err("The site's WordPress connection is at a different address, so the password wasn't asked for. Try the site's main address.".into());
    }
    let answer = client.send(Request::get(root.clone())).await.map_err(stop)?;
    let about: Value = serde_json::from_slice(&answer.body).unwrap_or_default();
    if answer.status != 200 || about.get("routes").is_none() {
        return Err("This doesn't look like a WordPress site, or its connection (the REST API) is switched off. A security plugin may do that. The Site Health pages work without it.".into());
    }
    let approve = about["authentication"]["application-passwords"]["endpoints"]["authorization"].as_str();
    let Some(mut approve) = approve.and_then(|a| Url::parse(a).ok()) else {
        return Err("Application passwords are switched off on this site. Security plugins such as Wordfence often do that. You can switch them back on in the plugin's settings, or use the two Site Health pages instead.".into());
    };
    if approve.scheme() != "https" || approve.host_str() != root.host_str() {
        return Err("The site's approval page is at a different address, so it wasn't opened.".into());
    }
    approve.query_pairs_mut().append_pair("app_name", "everythingwp");
    Ok(Door { root, approve })
}

fn route(root: &Url, path: &str) -> Url {
    let mut u = root.clone();
    let (path, query) = path.split_once('?').unwrap_or((path, ""));
    if u.query_pairs().any(|(k, _)| k == "rest_route") {
        u.query_pairs_mut().clear().append_pair("rest_route", &format!("/{path}"));
        for (k, v) in url::form_urlencoded::parse(query.as_bytes()) {
            u.query_pairs_mut().append_pair(&k, &v);
        }
        u
    } else {
        let base = u.path().trim_end_matches('/').to_string();
        u.set_path(&format!("{base}/{path}"));
        u.set_query((!query.is_empty()).then_some(query));
        u
    }
}

async fn ask(client: &Client, door: &Door, login: &Login, method: &str, path: &str) -> Result<Response, String> {
    let url = route(&door.root, path);
    // Checked again here, right beside the password.
    if url.scheme() != "https" || origin(&url) != origin(&door.root) {
        return Err("The password was not sent, because the address wasn't the one you approved.".into());
    }
    let pair = format!("{}:{}", login.user, login.password);
    let header = format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(pair));
    let request = Request {
        method,
        headers: vec![("authorization", header), ("accept", "application/json".into())],
        limits: Limits { time: Duration::from_secs(60), body: 10 << 20 },
        ..Request::get(url)
    };
    let r = client.send(request).await.map_err(stop)?;
    if (300..400).contains(&r.status) {
        return Err("The site tried to send us to another address. The password was not sent there.".into());
    }
    Ok(r)
}

async fn json(client: &Client, door: &Door, login: &Login, path: &str) -> Option<Value> {
    let r = ask(client, door, login, "GET", path).await.ok().filter(|r| r.status == 200)?;
    serde_json::from_slice(&r.body).ok()
}

/// Signs in and collects what the login can show. It gives less than the Site Health pages.
pub async fn collect(client: &Client, door: &Door, login: &Login) -> Result<FactSet, String> {
    let me = ask(client, door, login, "GET", "wp/v2/users/me?context=edit").await?;
    if me.status != 200 {
        let code =
            serde_json::from_slice::<Value>(&me.body).unwrap_or_default()["code"].as_str().unwrap_or("").to_string();
        return Err(match (me.status, code.as_str()) {
            (_, "incorrect_password" | "invalid_username" | "invalid_email") => {
                "WordPress didn't accept that username and application password. The normal login password doesn't work here."
            }
            (401, "rest_not_logged_in") => {
                "WordPress didn't accept the login. Check the username and the application password, because the normal login password doesn't work here. If both are right, the host may be removing sign-in details from requests. The two Site Health pages work without a login."
            }
            (401 | 403, _) => {
                "The site refused the login. A security plugin or firewall may block application passwords. Use the two Site Health pages instead."
            }
            (429, _) => "The site said it was getting too many requests. Try again later.",
            _ => "The site didn't answer the login properly. Use the two Site Health pages instead.",
        }
        .into());
    }
    let mut f = FactSet::default();
    let not_admin = "This user can't see it. Use an administrator's application password.";

    match json(client, door, login, "wp/v2/plugins?context=edit&per_page=100").await.as_ref().and_then(Value::as_array)
    {
        Some(list) => {
            let plugins: Vec<Extension> = list
                .iter()
                .map(|p| Extension {
                    name: clean(p["name"].as_str().unwrap_or("Unnamed"), 80),
                    version: p["version"].as_str().map(|v| clean(v, 30)),
                    update: None,
                    active: matches!(p["status"].as_str(), Some("active" | "network-active")),
                })
                .collect();
            f.put(&PLUGINS_ACTIVE, plugins.iter().filter(|p| p.active).count() as u64, SOURCE);
            f.put(&PLUGINS_INACTIVE, plugins.iter().filter(|p| !p.active).count() as u64, SOURCE);
            f.put(&PLUGINS, plugins, SOURCE);
        }
        None => f.miss(&PLUGINS, not_admin),
    }
    match json(client, door, login, "wp/v2/themes?context=edit&per_page=100").await.as_ref().and_then(Value::as_array) {
        Some(list) => {
            // A child theme needs its parent, so the parent counts as used.
            let parent = list.iter().find(|t| t["status"] == "active").and_then(|t| t["template"].as_str());
            let themes: Vec<Extension> = list
                .iter()
                .map(|t| Extension {
                    name: clean(t["name"]["raw"].as_str().or(t["name"].as_str()).unwrap_or("Unnamed"), 80),
                    version: t["version"].as_str().map(|v| clean(v, 30)),
                    update: None,
                    active: t["status"] == "active" || (parent.is_some() && t["stylesheet"].as_str() == parent),
                })
                .collect();
            f.put(&THEMES_INACTIVE, themes.iter().filter(|t| !t.active).count() as u64, SOURCE);
            f.put(&THEMES, themes, SOURCE);
        }
        None => f.miss(&THEMES, not_admin),
    }
    match json(client, door, login, "wp-site-health/v1/directory-sizes").await {
        Some(v) => match v["database_size"]["raw"].as_u64() {
            Some(b) => f.put(&DB_BYTES, b, SOURCE),
            None => f.miss(&DB_BYTES, "WordPress couldn't work out the size."),
        },
        None => f.miss(&DB_BYTES, not_admin),
    }
    let mut security = vec![];
    for (test, name) in
        [("page-cache", "page_cache"), ("https-status", "https_status"), ("background-updates", "background_updates")]
    {
        let Some(v) = json(client, door, login, &format!("wp-site-health/v1/tests/{test}")).await else { continue };
        let Ok(status) = serde_json::from_value::<Health>(v["status"].clone()) else { continue };
        if name == "page_cache" {
            f.put(&CACHE_STATUS, status, SOURCE);
        } else {
            security.push(SecurityResult { test: name.into(), status });
        }
    }
    if !security.is_empty() {
        f.put(&SECURITY, security, SOURCE);
    }
    // WordPress 6.9 and newer can describe their own setup.
    match json(client, door, login, "wp-abilities/v1/abilities/core/get-environment-info/run").await {
        Some(v) => {
            let word = |k: &str| v[k].as_str().and_then(|s| s.split_whitespace().next()).map(|s| clean(s, 30));
            if let Some(p) = word("php_version") {
                f.put(&PHP_VERSION, p, SOURCE);
            }
            if let Some(w) = word("wp_version") {
                f.put(&WP_VERSION, w, SOURCE);
            }
        }
        None => {
            let why = "The WordPress login shows this only on WordPress 6.9 or newer. The Site Health pages show it on any version.";
            f.miss(&PHP_VERSION, why);
            f.miss(&WP_VERSION, why);
        }
    }
    Ok(f)
}

/// Deletes the application password that was just used, so it can't be used again.
pub async fn forget(client: &Client, door: &Door, login: &Login) -> bool {
    let Some(v) = json(client, door, login, "wp/v2/users/me/application-passwords/introspect").await else {
        return false;
    };
    let Some(id) = v["uuid"].as_str().filter(|u| u.chars().all(|c| c.is_ascii_hexdigit() || c == '-')) else {
        return false;
    };
    let path = format!("wp/v2/users/me/application-passwords/{id}");
    ask(client, door, login, "DELETE", &path).await.is_ok_and(|r| r.status == 200)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_work_with_both_kinds_of_address() {
        let pretty = Url::parse("https://x.test/blog/wp-json/").unwrap();
        assert_eq!(
            route(&pretty, "wp/v2/users/me?context=edit").as_str(),
            "https://x.test/blog/wp-json/wp/v2/users/me?context=edit"
        );
        let plain = Url::parse("https://x.test/index.php?rest_route=/").unwrap();
        assert_eq!(
            route(&plain, "wp/v2/plugins?per_page=100").as_str(),
            "https://x.test/index.php?rest_route=%2Fwp%2Fv2%2Fplugins&per_page=100"
        );
    }
}
