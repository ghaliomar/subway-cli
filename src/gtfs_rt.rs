//! The parts of the GTFS-realtime format that arrivals need.
//!
//! The MTA publishes realtime train positions as [GTFS-realtime] protocol buffers. A
//! feed is a [`FeedMessage`]: a header with the time it was generated, and entities,
//! some of which are [`TripUpdate`]s. A trip update names the trip (its trip ID and
//! route) and lists the stops still ahead of it, each with a predicted arrival or
//! departure time.
//!
//! Only the fields the board reads are declared here (ARR-8): the trip ID, the route
//! ID, the stop time updates and the header timestamp. Protocol buffer decoders skip
//! fields a message doesn't declare, so everything else in the feed, the NYCT
//! extensions included, is ignored. Field numbers are those of the official
//! `gtfs-realtime.proto` (package `transit_realtime`, proto2).
//!
//! These types are written by hand with `prost`'s derive macros instead of generated
//! from the `.proto` file: that's what the generator would produce for these fields,
//! and it keeps the build free of `protoc` and of generated code.
//!
//! [GTFS-realtime]: https://gtfs.org/documentation/realtime/reference/

/// A whole feed: its header and its entities.
#[derive(Clone, PartialEq, prost::Message)]
pub struct FeedMessage {
    /// Metadata about the feed, including when it was generated.
    #[prost(message, required, tag = "1")]
    pub header: FeedHeader,
    /// The feed's contents. Entities other than trip updates (vehicle positions,
    /// alerts) have no `trip_update`.
    #[prost(message, repeated, tag = "2")]
    pub entity: Vec<FeedEntity>,
}

/// Metadata about a feed.
#[derive(Clone, PartialEq, prost::Message)]
pub struct FeedHeader {
    /// The GTFS-realtime version, such as "1.0".
    #[prost(string, required, tag = "1")]
    pub gtfs_realtime_version: String,
    /// When the feed was generated, in seconds since the Unix epoch.
    #[prost(uint64, optional, tag = "3")]
    pub timestamp: Option<u64>,
}

/// One entity in a feed.
#[derive(Clone, PartialEq, prost::Message)]
pub struct FeedEntity {
    /// The entity's ID, unique within the feed.
    #[prost(string, required, tag = "1")]
    pub id: String,
    /// The trip update, if this entity is one.
    #[prost(message, optional, tag = "3")]
    pub trip_update: Option<TripUpdate>,
}

/// Predictions for one trip.
#[derive(Clone, PartialEq, prost::Message)]
pub struct TripUpdate {
    /// Which trip this is.
    #[prost(message, required, tag = "1")]
    pub trip: TripDescriptor,
    /// The stops ahead of the train, in the order it reaches them.
    #[prost(message, repeated, tag = "2")]
    pub stop_time_update: Vec<StopTimeUpdate>,
}

/// Identifies a trip.
#[derive(Clone, PartialEq, prost::Message)]
pub struct TripDescriptor {
    /// The trip ID, such as `000600_1..S03R`: the scheduled start time in hundredths of
    /// a minute after midnight, then the trip's shape (route, direction and stopping
    /// pattern).
    #[prost(string, optional, tag = "1")]
    pub trip_id: Option<String>,
    /// The route ID, such as `6`, `6X` (the 6 express) or `GS` (the 42 St shuttle).
    #[prost(string, optional, tag = "5")]
    pub route_id: Option<String>,
}

/// A prediction for one stop of a trip.
#[derive(Clone, PartialEq, prost::Message)]
pub struct StopTimeUpdate {
    /// The predicted arrival.
    #[prost(message, optional, tag = "2")]
    pub arrival: Option<StopTimeEvent>,
    /// The predicted departure.
    #[prost(message, optional, tag = "3")]
    pub departure: Option<StopTimeEvent>,
    /// The platform stop, with its direction: `635N` is stop `635`, northbound.
    #[prost(string, optional, tag = "4")]
    pub stop_id: Option<String>,
}

/// A predicted time.
#[derive(Clone, Copy, PartialEq, prost::Message)]
pub struct StopTimeEvent {
    /// The predicted time, in seconds since the Unix epoch.
    #[prost(int64, optional, tag = "2")]
    pub time: Option<i64>,
}

#[cfg(test)]
mod tests {
    use prost::Message as _;

    use super::*;

    /// Decodes a fixture feed.
    fn fixture(bytes: &[u8]) -> FeedMessage {
        FeedMessage::decode(bytes).unwrap()
    }

    /// ARR-8: the fixtures decode, with the header timestamps and entity counts that
    /// Google's own protobuf library reads from them.
    #[test]
    fn decodes_fixtures() {
        for (bytes, timestamp, entities, trip_updates) in [
            (
                &include_bytes!("../tests/fixtures/gtfs.pb")[..],
                1_794_673_434,
                257,
                160,
            ),
            (
                &include_bytes!("../tests/fixtures/gtfs-l.pb")[..],
                1_794_673_432,
                42,
                26,
            ),
            (
                &include_bytes!("../tests/fixtures/gtfs-nqrw.pb")[..],
                1_794_673_435,
                158,
                79,
            ),
        ] {
            let feed = fixture(bytes);
            assert_eq!(feed.header.timestamp, Some(timestamp));
            assert_eq!(feed.entity.len(), entities);
            let updates = feed
                .entity
                .iter()
                .filter(|e| e.trip_update.is_some())
                .count();
            assert_eq!(updates, trip_updates);
        }
    }

    /// ARR-8: trip IDs, routes, stops and times come through.
    #[test]
    fn trip_fields() {
        let feed = fixture(include_bytes!("../tests/fixtures/gtfs-l.pb"));
        let trip = feed
            .entity
            .iter()
            .find_map(|e| e.trip_update.as_ref())
            .unwrap();
        assert_eq!(trip.trip.trip_id.as_deref(), Some("065150_L..N"));
        assert_eq!(trip.trip.route_id.as_deref(), Some("L"));
        let first = &trip.stop_time_update[0];
        assert!(first.stop_id.as_deref().unwrap().ends_with('N'));
        let time = first
            .arrival
            .or(first.departure)
            .and_then(|e| e.time)
            .unwrap();
        assert!((1_794_670_000..1_794_690_000).contains(&time), "{time}");
    }

    /// Bytes that aren't a feed are an error, not a panic.
    #[test]
    fn rejects_garbage() {
        assert!(FeedMessage::decode(&b"<html>Service Unavailable</html>"[..]).is_err());
    }
}
