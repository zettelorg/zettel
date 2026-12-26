//! The frames, byte for byte as `frames.json` has them. The browser's codec reads the same file.

#[cfg(test)]
mod tests {
    use bytes::Bytes;
    use serde::Deserialize;
    use serde_json::Value as Json;
    use zettel_api::{BodyPoint, PageServerMessage};
    use zettel_collab::frames::{ClientFrame, DocumentFrame, Join, LogFrame, Rescue, ServerFrame};
    use zettel_collab::{
        AfterClose, CloseReason, Difference, History, OriginalUpdate, StateVector, StoredUpdate,
    };
    use zettel_doc::engine::{AwarenessEntry, AwarenessUpdate, ClientId, MessageLimits};

    #[derive(Deserialize)]
    struct Table {
        from_client: Vec<Row>,
        from_client_broken: Vec<Row>,
        from_server: Vec<Row>,
        from_server_broken: Vec<Row>,
        closes: Vec<CloseRow>,
    }

    #[derive(Deserialize)]
    struct Row {
        name: String,
        hex: String,
        #[serde(default)]
        zeros: usize,
        #[serde(default)]
        close: Option<u16>,
        #[serde(default)]
        frame: Json,
    }

    #[derive(Deserialize)]
    struct CloseRow {
        name: String,
        code: u16,
        after: String,
    }

    impl Row {
        fn bytes(&self) -> Bytes {
            let mut bytes = hex::decode(&self.hex).unwrap();
            bytes.resize(bytes.len() + self.zeros, 0);
            bytes.into()
        }
    }

    fn table() -> Table {
        serde_json::from_str(include_str!("frames.json")).unwrap()
    }

    fn bytes(json: &Json) -> Bytes {
        hex::decode(json.as_str().unwrap()).unwrap().into()
    }

    fn number(json: &Json) -> u32 {
        json.as_u64().unwrap().try_into().unwrap()
    }

    fn point(json: &Json) -> BodyPoint {
        serde_json::from_value(json.clone()).unwrap()
    }

    fn awareness(json: &Json) -> AwarenessUpdate {
        let entries = json.as_array().unwrap().iter().map(|entry| {
            let client = ClientId::new(entry["client"].as_u64().unwrap()).unwrap();
            let state = entry["state"].as_str().map(str::to_owned);
            AwarenessEntry::new(client, entry["clock"].as_u64().unwrap(), state).unwrap()
        });
        AwarenessUpdate {
            entries: entries.collect(),
        }
    }

    /// The one field of the object, which is the type of the frame.
    fn typed(frame: &Json) -> (&str, &Json) {
        let (kind, content) = frame.as_object().unwrap().iter().next().unwrap();
        (kind, content)
    }

    fn client_frame(frame: &Json) -> ClientFrame {
        match typed(frame) {
            ("join", join) => ClientFrame::Join(Join {
                schema_version: number(&join["schema_version"]),
                client: ClientId::new(number(&join["client"]).into()).unwrap(),
                point: join["point"].is_string().then(|| point(&join["point"])),
                state_vector: StateVector::new(bytes(&join["state_vector"])),
            }),
            ("rescue", ranges) => {
                let ranges = ranges.as_array().unwrap().iter();
                let ranges = ranges.map(|range| {
                    let start = range[0].as_u64().unwrap();
                    start..start + range[1].as_u64().unwrap()
                });
                ClientFrame::Rescue(Rescue::new(ranges.collect()).unwrap())
            }
            ("update", update) => ClientFrame::Update(OriginalUpdate::new(bytes(update))),
            ("awareness", entries) => ClientFrame::Awareness(awareness(entries)),
            (kind, _) => panic!("{kind}?"),
        }
    }

    fn server_frame(frame: &Json) -> ServerFrame {
        match typed(frame) {
            ("log", log) => {
                let entries = log["entries"].as_array().unwrap().iter();
                ServerFrame::Log(LogFrame {
                    through: point(&log["through"]),
                    received: number(&log["received"]),
                    entries: entries.map(|e| StoredUpdate::from_log(bytes(e))).collect(),
                })
            }
            ("document", document) => {
                let history = [History::NothingToSay, History::Restored, History::NotKnown];
                ServerFrame::Document(DocumentFrame {
                    history: history[number(&document["history"]) as usize],
                    through: point(&document["through"]),
                    state_vector: StateVector::new(bytes(&document["state_vector"])),
                    update: Difference::new(bytes(&document["update"])),
                })
            }
            ("message", message) => {
                let message: PageServerMessage = serde_json::from_value(message.clone()).unwrap();
                ServerFrame::Message(message)
            }
            ("awareness", entries) => ServerFrame::Awareness(awareness(entries)),
            (kind, _) => panic!("{kind}?"),
        }
    }

    #[test]
    fn frames_of_a_browser_are_read_and_written() {
        for row in table().from_client {
            let frame = client_frame(&row.frame);
            let decoded = ClientFrame::decode(&row.bytes(), &MessageLimits::default());
            assert_eq!(decoded.as_ref(), Ok(&frame), "{}", row.name);
            assert_eq!(hex::encode(frame.encode()), row.hex, "{}", row.name);
        }
    }

    #[test]
    fn broken_frames_close_the_socket() {
        for row in table().from_client_broken {
            let decoded = ClientFrame::decode(&row.bytes(), &MessageLimits::default());
            let code = decoded.unwrap_err().close_reason().code();
            assert_eq!(Some(code), row.close, "{}", row.name);
        }
    }

    #[test]
    fn frames_of_the_server_are_written_and_read() {
        for row in table().from_server {
            let frame = server_frame(&row.frame);
            let decoded = ServerFrame::decode(&row.bytes());
            assert_eq!(decoded.as_ref(), Ok(&frame), "{}", row.name);
            if let ServerFrame::Message(message) = &frame {
                // The order of the fields in JSON means nothing.
                let json: Json = serde_json::from_slice(&frame.encode()[1..]).unwrap();
                assert_eq!(json, serde_json::to_value(message).unwrap());
            } else {
                assert_eq!(hex::encode(frame.encode()), row.hex, "{}", row.name);
            }
        }
        for row in table().from_server_broken {
            assert!(ServerFrame::decode(&row.bytes()).is_err(), "{}", row.name);
        }
    }

    #[test]
    fn every_reason_to_close_has_its_code_and_what_comes_after() {
        let table = table().closes;
        assert_eq!(table.len(), CloseReason::ALL.len());
        for (row, reason) in table.iter().zip(CloseReason::ALL) {
            let after = match reason.after() {
                AfterClose::Reconnect => "reconnect",
                AfterClose::StartFresh => "start_fresh",
                AfterClose::Stop => "stop",
            };
            let expected = (row.code, row.after.as_str());
            assert_eq!((reason.code(), after), expected, "{}", row.name);
        }
    }
}
