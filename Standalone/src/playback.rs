use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub struct Song {
    pub title: String,
    pub artist: String,
    pub spotify_id: Option<String>,
}

impl Song {
    pub fn from_spotify(track: &Value) -> Option<Self> {
        if track["type"] != "track" {
            return None;
        }
        let id = track["id"].as_str().filter(|id| {
            id.len() == 22
                && id.bytes().all(|b| b.is_ascii_alphanumeric())
                && track["is_local"] != true
                && track["is_playable"] != false
                && track["restrictions"].is_null()
        });
        Some(Self {
            title: track["name"].as_str()?.to_owned(),
            artist: track["artists"]
                .as_array()?
                .iter()
                .filter_map(|artist| artist["name"].as_str())
                .collect::<Vec<_>>()
                .join(", "),
            spotify_id: id.map(str::to_owned),
        })
    }
}

#[derive(Default)]
pub struct Queue {
    songs: Vec<Song>,
    selected: Option<usize>,
}

impl Queue {
    pub fn replace(&mut self, songs: Vec<Song>) {
        self.selected = None;
        self.songs = songs;
    }

    pub fn select(&mut self, index: usize) -> Option<&Song> {
        let song = self.songs.get(index)?;
        song.spotify_id.as_ref()?;
        self.selected = Some(index);
        Some(song)
    }

    pub fn upcoming(&self) -> impl Iterator<Item = &str> {
        self.songs
            .iter()
            .skip(self.selected.unwrap_or(self.songs.len()))
            .filter_map(|song| song.spotify_id.as_deref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn queue_starts_at_exact_occurrence_and_resets_on_reload() {
        let a = Song::from_spotify(
            &json!({"type":"track","id":"a".repeat(22),"name":"A","artists":[]}),
        )
        .unwrap();
        let mut unavailable = a.clone();
        unavailable.spotify_id = None;
        let mut queue = Queue::default();
        queue.replace(vec![a.clone(), unavailable, a.clone()]);
        assert_eq!(queue.upcoming().count(), 0);
        assert!(queue.select(0).is_some());
        assert_eq!(queue.upcoming().count(), 2);
        assert!(queue.select(1).is_none());
        assert!(queue.select(3).is_none());
        assert!(queue.select(2).is_some());
        assert_eq!(queue.upcoming().count(), 1);
        queue.replace(vec![a]);
        assert_eq!(queue.upcoming().count(), 0);
    }

    #[test]
    fn unavailable_tracks_remain_visible_but_cannot_be_queued() {
        for extra in [
            json!({"is_local":true}),
            json!({"is_playable":false}),
            json!({"restrictions":{"reason":"market"}}),
            json!({"id":"invalid"}),
        ] {
            let mut track = json!({"type":"track","id":"a".repeat(22),"name":"A","artists":[]});
            track
                .as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            assert!(Song::from_spotify(&track).unwrap().spotify_id.is_none());
        }
    }
}
