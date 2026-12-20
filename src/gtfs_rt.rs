//! The parts of the GTFS-realtime format that arrivals need.
//!
//! The MTA publishes realtime train positions as [GTFS-realtime] protocol buffers. A
//! feed is a [`FeedMessage`]: a header with the time it was generated, and entities,
//! some of which are [`TripUpdate`]s. A trip update names the trip (its trip ID and
//! route) and lists the stops still ahead of it, each with a predicted arrival or
//! departure time.
//!
//! Only the fields the board reads are declared here (ARR-8): the trip ID, the route
//! ID, the stop time updates and the header timestamp, and of the MTA's own
//! extensions, whether a train has been assigned to the trip ([`NyctTripDescriptor`]).
//! Protocol buffer decoders skip fields a message doesn't declare, so everything else
//! in the feed is ignored. Field numbers are those of the official
//! `gtfs-realtime.proto` (package `transit_realtime`, proto2), and for the extension,
//! of the MTA's `nyct-subway.proto`.
//!
//! These types are written by hand with `prost`'s derive macros instead of generated
//! from the `.proto` file: that's what the generator would produce for these fields,
//! and it keeps the build free of `protoc` and of generated code.
//!
//! [GTFS-realtime]: https://gtfs.org/documentation/realtime/reference/

use prost::Message as _;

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
    /// The MTA's extension of the trip descriptor, a [`NyctTripDescriptor`], still
    /// encoded: [`is_assigned`](TripDescriptor::is_assigned) reads it. `None` if the
    /// feed doesn't give it.
    ///
    /// GTFS-realtime reserves field numbers from 1000 for extensions, and the MTA's is
    /// 1001. A proto2 extension is encoded like an ordinary field with its number, so
    /// declaring it as one decodes it. It's declared as bytes, and decoded only when
    /// it's read, so an extension that isn't a `NyctTripDescriptor` the decoder can
    /// read doesn't fail the whole feed: it counts as none. Only a field 1001 that
    /// isn't length-delimited at all still fails it, as any declared field with the
    /// wrong wire type does.
    #[prost(bytes = "vec", optional, tag = "1001")]
    pub nyct: Option<Vec<u8>>,
}

impl TripDescriptor {
    /// Whether a train has been assigned to the trip, as the MTA's extension says
    /// ([`NyctTripDescriptor::is_assigned`]): `None` if the feed doesn't say, or says
    /// it in a form that can't be read.
    #[must_use]
    pub fn is_assigned(&self) -> Option<bool> {
        NyctTripDescriptor::decode(self.nyct.as_deref()?)
            .ok()?
            .is_assigned
    }
}

/// What the MTA adds to a trip descriptor (`NyctTripDescriptor` in its
/// `nyct-subway.proto`).
///
/// Only `is_assigned` is declared. The message also has the train's ID (field 1, a
/// string) and its direction (field 3), which nothing here reads; left undeclared,
/// they're skipped, so a train ID that isn't valid UTF-8 can't make the whole feed
/// fail to decode, as a declared string field would.
#[derive(Clone, Copy, PartialEq, prost::Message)]
pub struct NyctTripDescriptor {
    /// Whether a train has been assigned to the trip. The 1 to 7 and A C E feeds give
    /// it only once one has, and the L's gives `false` until then, so `None` means not
    /// yet, as `Some(false)` does. A trip no train is assigned to is only a schedule:
    /// it may never run ([`likely_ghost`](crate::arrivals::likely_ghost)).
    #[prost(bool, optional, tag = "2")]
    pub is_assigned: Option<bool>,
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

    /// ARR-8: the MTA's `is_assigned` extension comes through, set on assigned trips
    /// and absent on the others, as the MTA gives it.
    #[test]
    fn assigned_extension() {
        let feed = fixture(include_bytes!("../tests/fixtures/gtfs.pb"));
        let trip = |trip_id: &str| {
            feed.entity
                .iter()
                .filter_map(|e| e.trip_update.as_ref())
                .find(|t| t.trip.trip_id.as_deref() == Some(trip_id))
                .map(|t| &t.trip)
                .unwrap()
        };
        assert_eq!(trip("045350_7..N").is_assigned(), Some(true));
        let unassigned = trip("065350_7..N");
        assert!(unassigned.nyct.is_some());
        assert_eq!(unassigned.is_assigned(), None);
    }

    /// A feed of one trip whose trip descriptor ends with `extension`, raw protocol
    /// buffer bytes, such as a field 1001 the MTA's extension shouldn't look like.
    fn feed_with(extension: &[u8]) -> Vec<u8> {
        /// `bytes` as a length-delimited field, after its key, a single byte here.
        fn field(key: u8, bytes: &[u8]) -> Vec<u8> {
            let mut out = vec![key];
            prost::encode_length_delimiter(bytes.len(), &mut out).unwrap();
            out.extend_from_slice(bytes);
            out
        }
        let mut descriptor = TripDescriptor {
            trip_id: Some("130000_6..N03R".to_owned()),
            route_id: Some("6".to_owned()),
            nyct: None,
        }
        .encode_to_vec();
        descriptor.extend_from_slice(extension);
        // TripUpdate.trip is field 1, FeedEntity.trip_update field 3 and
        // FeedMessage.entity field 2, all length-delimited.
        let update = field(0x0a, &descriptor);
        let mut entity = FeedEntity {
            id: "1".to_owned(),
            trip_update: None,
        }
        .encode_to_vec();
        entity.extend(field(0x1a, &update));
        let mut feed = FeedMessage {
            header: FeedHeader {
                gtfs_realtime_version: "1.0".to_owned(),
                timestamp: Some(1_797_648_452),
            },
            entity: Vec::new(),
        }
        .encode_to_vec();
        feed.extend(field(0x12, &entity));
        feed
    }

    /// The key of field 1001 with each wire type: 1001 × 8 + the type, as a varint.
    const KEY_1001_VARINT: [u8; 2] = [0xc8, 0x3e];
    /// Field 1001, length-delimited.
    const KEY_1001_LEN: [u8; 2] = [0xca, 0x3e];
    /// Field 1001, 32 bits.
    const KEY_1001_FIXED32: [u8; 2] = [0xcd, 0x3e];

    /// ARR-8: a field 1001 that's length-delimited but isn't a `NyctTripDescriptor`
    /// that can be read, such as garbage or an `is_assigned` that isn't a varint,
    /// doesn't fail the feed: the trip is there, and its `is_assigned` counts as
    /// unknown. A well-formed one still reads, through the same path.
    #[test]
    fn malformed_extension_is_tolerated() {
        let decode = |body: &[u8]| {
            let mut extension = KEY_1001_LEN.to_vec();
            extension.push(u8::try_from(body.len()).unwrap());
            extension.extend_from_slice(body);
            let feed = FeedMessage::decode(&feed_with(&extension)[..]).unwrap();
            let trip = feed.entity[0].trip_update.as_ref().unwrap().trip.clone();
            assert_eq!(trip.trip_id.as_deref(), Some("130000_6..N03R"));
            trip.is_assigned()
        };
        // A truncated key, a key of field 0, a length past the end.
        for garbage in [&[0xff][..], &[0x00, 0x01], &[0x0a, 0x05, 0x41]] {
            assert_eq!(decode(garbage), None, "{garbage:?}");
        }
        // is_assigned (field 2) length-delimited rather than a varint.
        assert_eq!(decode(&[0x12, 0x01, 0x01]), None);
        assert_eq!(decode(&[0x10, 0x01]), Some(true));
        assert_eq!(decode(&[0x10, 0x00]), Some(false));
        assert_eq!(decode(&[]), None);
    }

    /// ARR-8: a field 1001 that isn't length-delimited, a varint or 32 or 64 bits,
    /// still fails the whole feed, as a declared field with the wrong wire type does
    /// in `prost`; it would take a hand-written decoder to skip it. A feed without
    /// field 1001 decodes, as do unknown fields next to it.
    #[test]
    fn extension_with_wrong_wire_type_fails_the_feed() {
        let mut varint = KEY_1001_VARINT.to_vec();
        varint.push(0x01);
        let mut fixed32 = KEY_1001_FIXED32.to_vec();
        fixed32.extend_from_slice(&[0, 0, 0, 1]);
        let fixed64 = [0xc9, 0x3e, 0, 0, 0, 0, 0, 0, 0, 1];
        for extension in [&varint[..], &fixed32, &fixed64] {
            assert!(
                FeedMessage::decode(&feed_with(extension)[..]).is_err(),
                "{extension:?}"
            );
        }
        assert!(FeedMessage::decode(&feed_with(&[])[..]).is_ok());
        // Field 1002 as a varint: unknown, so skipped.
        assert!(FeedMessage::decode(&feed_with(&[0xd0, 0x3e, 0x01])[..]).is_ok());
    }

    /// Bytes that aren't a feed are an error, not a panic.
    #[test]
    fn rejects_garbage() {
        assert!(FeedMessage::decode(&b"<html>Service Unavailable</html>"[..]).is_err());
    }
}
