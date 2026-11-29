//! Live TV recording (Emby and Jellyfin): what is scheduled, what has been recorded, and making or
//! cancelling timers. Needs the user's "Live TV recording management" permission on the server.

use super::*;

/// A recording the server has scheduled (or is making now).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Timer {
    #[serde(deserialize_with = "de_id")]
    pub id: String,
    pub name: String,
    /// "New" while waiting, "InProgress" while recording.
    pub status: Option<String>,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub channel_name: Option<String>,
    #[serde(deserialize_with = "de_opt_id")]
    pub series_timer_id: Option<String>,
}

impl Timer {
    pub fn recording_now(&self) -> bool {
        self.status.as_deref() == Some("InProgress")
    }
}

/// "Record every episode".
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct SeriesTimer {
    #[serde(deserialize_with = "de_id")]
    pub id: String,
    pub name: String,
    pub channel_name: Option<String>,
    pub record_any_channel: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct List<T> {
    #[serde(default = "Vec::new")]
    items: Vec<T>,
}

impl Client {
    fn dvr(&self) -> Result<()> {
        if self.kind == Kind::Plex {
            return Err(Error::Other("Recording isn't supported on Plex.".into()));
        }
        Ok(())
    }

    pub async fn timers(&self) -> Result<Vec<Timer>> {
        self.dvr()?;
        Ok(self.get::<List<Timer>>("/LiveTv/Timers", &[]).await?.items)
    }

    pub async fn series_timers(&self) -> Result<Vec<SeriesTimer>> {
        self.dvr()?;
        Ok(self.get::<List<SeriesTimer>>("/LiveTv/SeriesTimers", &[]).await?.items)
    }

    /// Finished and in-progress recordings, newest first.
    pub async fn recordings(&self, uid: &str) -> Result<Vec<Item>> {
        self.dvr()?;
        Ok(self
            .get::<ItemList>("/LiveTv/Recordings", &[("UserId", uid), ("Limit", "200"), ("SortBy", "DateCreated"), ("SortOrder", "Descending"), ("Fields", "MediaSources")])
            .await?
            .items)
    }

    /// Schedules a recording of one programme, or of its whole series, with the server's defaults.
    pub async fn record(&self, program_id: &str, series: bool) -> Result<()> {
        self.dvr()?;
        let defaults: serde_json::Value = self.get("/LiveTv/Timers/Defaults", &[("programId", program_id)]).await?;
        let path = if series { "/LiveTv/SeriesTimers" } else { "/LiveTv/Timers" };
        self.req(reqwest::Method::POST, path).json(&defaults).send().await?.error_for_status()?;
        Ok(())
    }

    /// Cancels a scheduled recording (stopping it if it is running), or a series rule.
    pub async fn cancel_timer(&self, id: &str, series: bool) -> Result<()> {
        self.dvr()?;
        let kind = if series { "SeriesTimers" } else { "Timers" };
        self.req(reqwest::Method::DELETE, &format!("/LiveTv/{kind}/{id}")).send().await?.error_for_status()?;
        Ok(())
    }

    /// Deletes a recording's file from the server.
    pub async fn delete_recording(&self, item_id: &str) -> Result<()> {
        self.dvr()?;
        self.req(reqwest::Method::DELETE, &format!("/Items/{item_id}")).send().await?.error_for_status()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_timers() {
        let l: List<Timer> = serde_json::from_str(
            r#"{"Items":[{"Id":"a1","Name":"News","Status":"InProgress","ChannelName":"One","SeriesTimerId":"7"},{"Id":2,"Name":"Film","Status":"New"}]}"#,
        )
        .unwrap();
        assert!(l.items[0].recording_now() && !l.items[1].recording_now());
        assert_eq!((l.items[0].series_timer_id.as_deref(), l.items[1].id.as_str()), (Some("7"), "2"));
        let s: List<SeriesTimer> = serde_json::from_str(r#"{"Items":[{"Id":"s","Name":"Show","RecordAnyChannel":true}]}"#).unwrap();
        assert!(s.items[0].record_any_channel);
    }
}
