//! Emby Connect: sign in with an emby.media account, pick one of the servers linked to it, and swap
//! the account's key for an ordinary access token on that server. Emby only.

use super::*;

const CONNECT: &str = "https://connect.emby.media/service";

/// A server linked to the signed-in account.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct ConnectServer {
    pub name: String,
    /// The address from outside, and on the server's own network.
    pub url: String,
    pub local_address: String,
    /// Exchanged on the server for an access token.
    pub access_key: String,
    /// "Guest" for a server shared with you.
    pub user_type: String,
    /// The server's own id.
    pub system_id: String,
}

/// A signed-in Emby Connect account.
#[derive(Debug, Clone)]
pub struct ConnectAccount {
    pub user_id: String,
    pub servers: Vec<ConnectServer>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Auth {
    access_token: String,
    user: AuthUser,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct AuthUser {
    #[serde(deserialize_with = "de_id")]
    id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Exchange {
    #[serde(deserialize_with = "de_id")]
    local_user_id: String,
    access_token: String,
}

fn application() -> String {
    format!("{CLIENT_NAME}/{CLIENT_VERSION}")
}

pub async fn connect_sign_in(name_or_email: &str, password: &str) -> Result<ConnectAccount> {
    let http = reqwest::Client::builder().timeout(Duration::from_secs(20)).build()?;
    let r = http
        .post(format!("{CONNECT}/user/authenticate"))
        .header("X-Application", application())
        .form(&[("nameOrEmail", name_or_email), ("rawpw", password)])
        .send()
        .await?;
    if matches!(r.status().as_u16(), 400 | 401 | 403) {
        return Err(Error::Other("Wrong Emby Connect user name or password.".into()));
    }
    let auth: Auth = r.error_for_status()?.json().await?;
    let servers: Vec<ConnectServer> = http
        .get(format!("{CONNECT}/servers"))
        .query(&[("userId", auth.user.id.as_str())])
        .header("X-Application", application())
        .header("X-Connect-UserToken", &auth.access_token)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(ConnectAccount { user_id: auth.user.id, servers })
}

/// Connects to a linked server, trying its local address first. Returns the signed-in client and user.
pub async fn connect_server(account_id: &str, server: &ConnectServer, device_id: &str) -> Result<(Client, User)> {
    let mut last = Error::Other("That server has no address.".into());
    for address in [&server.local_address, &server.url].into_iter().filter(|a| !a.is_empty()) {
        let client = Client::new(address, device_id);
        // On someone else's network the local address can belong to a different machine, which must not
        // be handed the key: ask who it is first.
        if !server.system_id.is_empty() {
            let who = client.req(reqwest::Method::GET, "/System/Info/Public").timeout(Duration::from_secs(8)).send().await;
            let id = match who {
                Ok(r) => r.json::<serde_json::Value>().await.ok().and_then(|v| v.get("Id").and_then(|i| i.as_str()).map(str::to_string)),
                Err(e) => {
                    last = e.into();
                    continue;
                }
            };
            if !id.is_some_and(|i| i.eq_ignore_ascii_case(&server.system_id)) {
                last = Error::Other("The server at that address isn't the one linked to your account.".into());
                continue;
            }
        }
        let sent = client
            .req(reqwest::Method::GET, "/Connect/Exchange")
            .query(&[("format", "json"), ("ConnectUserId", account_id)])
            .header("X-Emby-Token", &server.access_key)
            .header("X-MediaBrowser-Token", &server.access_key)
            // A server that isn't on this network must not hold up the next address for long.
            .timeout(Duration::from_secs(8))
            .send()
            .await;
        let swapped = match sent.and_then(|r| r.error_for_status()) {
            Ok(r) => r.json::<Exchange>().await,
            Err(e) => Err(e),
        };
        match swapped {
            Ok(x) => {
                let client = client.with_token(x.access_token);
                let user = client.validate(&x.local_user_id).await?;
                return Ok((client, user));
            }
            Err(e) => last = e.into(),
        }
    }
    Err(last)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_connect_replies() {
        let a: Auth = serde_json::from_str(r#"{"AccessToken":"t","User":{"Id":42,"Name":"n"}}"#).unwrap();
        assert_eq!((a.access_token.as_str(), a.user.id.as_str()), ("t", "42"));
        let s: Vec<ConnectServer> = serde_json::from_str(r#"[{"Name":"Home","Url":"https://x:8920","LocalAddress":"http://10.0.0.2:8096","AccessKey":"k","UserType":"Guest"}]"#).unwrap();
        assert_eq!((s[0].local_address.as_str(), s[0].user_type.as_str()), ("http://10.0.0.2:8096", "Guest"));
        let x: Exchange = serde_json::from_str(r#"{"LocalUserId":"u","AccessToken":"z"}"#).unwrap();
        assert_eq!((x.local_user_id.as_str(), x.access_token.as_str()), ("u", "z"));
    }
}
