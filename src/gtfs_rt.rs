//! The parts of the GTFS-realtime format that arrivals need.
//!
//! The MTA publishes realtime train positions as [GTFS-realtime] protocol buffers. A
//! feed is a [`FeedMessage`]: a header with the time it was generated, and entities,
//! some of which are [`TripUpdate`]s. A trip update names the trip (its trip ID and
//! route) and lists the stops still ahead of it, each with a predicted arrival or
//! departure time. Other entities are [`VehiclePosition`]s, which say where a trip's
//! train is.
//!
//! Only the fields `subway` reads are declared here (ARR-8): the trip ID, the route
//! ID, the stop time updates and the header timestamp; where a train is; and of the
//! MTA's own extensions, whether a train has been assigned to the trip
//! ([`NyctTripDescriptor`]). Protocol buffer decoders skip fields a message doesn't
//! declare, so everything else in the feed is ignored. Field numbers are those of the
//! official `gtfs-realtime.proto` (package `transit_realtime`, proto2), and for the
//! extension, of the MTA's `nyct-subway.proto`.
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
    /// alerts) have no `trip_update`; the MTA gives a trip's train an entity of its own.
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
    /// The [`VehiclePosition`], if this entity is one, still encoded:
    /// [`vehicle_position`](FeedEntity::vehicle_position) reads it.
    ///
    /// It's declared as bytes, and decoded only when it's read, for the same reasons as
    /// [`TripDescriptor::nyct`], and with the same limit: one that can't be read doesn't
    /// fail the whole feed. And a board, which doesn't need it, spends no time on it.
    #[prost(bytes = "vec", optional, tag = "4")]
    pub vehicle: Option<Vec<u8>>,
}

impl FeedEntity {
    /// Where a train is, if this entity says: `None` if it isn't a vehicle position, or
    /// is one that can't be read.
    #[must_use]
    pub fn vehicle_position(&self) -> Option<VehiclePosition> {
        VehiclePosition::decode(self.vehicle.as_deref()?).ok()
    }
}

/// Where a trip's train is: at a stop, or on its way to one.
///
/// The message also has the time of the position (field 5), which isn't declared: it's
/// no guide to when a train left a stop, since on the A, C and E it's in the future
/// while the train moves.
#[derive(Clone, PartialEq, prost::Message)]
pub struct VehiclePosition {
    /// The trip the train is running, by the same ID as its [`TripUpdate`]'s.
    #[prost(message, optional, tag = "1")]
    pub trip: Option<TripDescriptor>,
    /// Where [`stop_id`](VehiclePosition::stop_id) comes on the train's run, counted from
    /// 1 at its first stop on the 1 to 7, and from 0 on the other lines.
    ///
    /// The lettered lines but the L give a position even to a trip that hasn't started:
    /// on its way to its first stop, then stopped there, without this number until it has
    /// left there. If no train is assigned to the trip, they then play its schedule: the
    /// vehicle is "stopped" at each stop from the time it's due there, with this number.
    #[prost(uint32, optional, tag = "3")]
    pub current_stop_sequence: Option<u32>,
    /// What the train is doing at, or on its way to, [`stop_id`](VehiclePosition::stop_id):
    /// a [`VehicleStopStatus`]. As the format says, a feed that doesn't give it, or
    /// gives a value that isn't one, means [`InTransitTo`](VehicleStopStatus::InTransitTo),
    /// and the method of the same name reads it so.
    #[prost(
        enumeration = "VehicleStopStatus",
        optional,
        tag = "4",
        default = "InTransitTo"
    )]
    pub current_status: Option<i32>,
    /// The platform stop, with its direction, as [`StopTimeUpdate::stop_id`].
    #[prost(string, optional, tag = "7")]
    pub stop_id: Option<String>,
}

/// What a train is doing at the stop its [`VehiclePosition`] names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, prost::Enumeration)]
#[repr(i32)]
pub enum VehicleStopStatus {
    /// It's about to arrive there.
    IncomingAt = 0,
    /// It's standing there.
    StoppedAt = 1,
    /// It has left the stop before, and is on its way there.
    InTransitTo = 2,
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

    /// Whether it has the MTA's extension, in a form that can be read. Then a missing
    /// [`is_assigned`](TripDescriptor::is_assigned) says that no train is assigned.
    #[must_use]
    pub fn has_nyct(&self) -> bool {
        self.nyct
            .as_deref()
            .is_some_and(|nyct| NyctTripDescriptor::decode(nyct).is_ok())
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
    /// Whether a train has been assigned to the trip. The feeds give it only once one
    /// has, but for the L's, which gives `false` until then, so `None` means not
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

    /// Where trains are comes through, in each way the feeds have of saying it: the 1 to
    /// 7 and the A C E leave out the status of a train on its way, and the L gives it.
    #[test]
    fn vehicle_positions() {
        let ace = include_bytes!("../tests/fixtures/ghosts/gtfs-ace.pb");
        let l = include_bytes!("../tests/fixtures/ghosts/gtfs-l.pb");
        let numbered = include_bytes!("../tests/fixtures/follow/1/gtfs.pb");
        for (bytes, trip_id, stop_id, sequence, given, status) in [
            (
                &numbered[..],
                "023950_6..S01R",
                "621S",
                Some(19),
                None,
                VehicleStopStatus::InTransitTo,
            ),
            (
                numbered,
                "017350_2..N",
                "217N",
                Some(44),
                Some(0),
                VehicleStopStatus::IncomingAt,
            ),
            (
                l,
                "129450_L..S",
                "L12S",
                Some(8),
                Some(2),
                VehicleStopStatus::InTransitTo,
            ),
            (
                ace,
                "124700_A..S57R",
                "A51S",
                Some(21),
                Some(1),
                VehicleStopStatus::StoppedAt,
            ),
            // Not started yet.
            (
                ace,
                "132400_A..N54R",
                "A65N",
                None,
                None,
                VehicleStopStatus::InTransitTo,
            ),
        ] {
            let feed = fixture(bytes);
            let vehicle = feed
                .entity
                .iter()
                .filter_map(FeedEntity::vehicle_position)
                .find(|vehicle| vehicle.trip.as_ref().unwrap().trip_id() == trip_id)
                .unwrap();
            assert_eq!(vehicle.stop_id.as_deref(), Some(stop_id), "{trip_id}");
            assert_eq!(vehicle.current_stop_sequence, sequence, "{trip_id}");
            assert_eq!(vehicle.current_status, given, "{trip_id}");
            assert_eq!(vehicle.current_status(), status, "{trip_id}");
        }
    }

    /// A vehicle position that can't be read, such as garbage, a stop ID that isn't
    /// UTF-8 or a status that isn't a varint, doesn't fail the feed, and counts as none.
    /// A status that isn't one the format has reads as on its way, as the format says.
    #[test]
    fn malformed_vehicles_are_tolerated() {
        let decode = |vehicle: &[u8]| {
            let mut bytes = FeedMessage {
                header: FeedHeader {
                    gtfs_realtime_version: "1.0".to_owned(),
                    timestamp: None,
                },
                entity: Vec::new(),
            }
            .encode_to_vec();
            // FeedEntity.id is field 1 and FeedEntity.vehicle field 4.
            let entity = [field(0x0a, b"1"), field(0x22, vehicle)].concat();
            bytes.extend(field(0x12, &entity));
            let feed = FeedMessage::decode(&bytes[..]).unwrap();
            assert_eq!(feed.entity[0].vehicle.as_deref(), Some(vehicle));
            feed.entity[0].vehicle_position()
        };
        for garbage in [
            &[0xff][..],
            &[0x00, 0x01],
            &[0x3a, 0x05, 0x41],
            &[0x3a, 0x01, 0xff],
            &[0x22, 0x01, 0x01],
            &[0x0a, 0x01, 0xff],
        ] {
            assert_eq!(decode(garbage), None, "{garbage:?}");
        }
        let vehicle = decode(&[0x3a, 0x01, 0x41, 0x20, 0x01]).unwrap();
        assert_eq!(vehicle.stop_id.as_deref(), Some("A"));
        assert_eq!(vehicle.current_status(), VehicleStopStatus::StoppedAt);
        let unknown = decode(&[0x20, 0x63]).unwrap();
        assert_eq!(unknown.current_status(), VehicleStopStatus::InTransitTo);
        let entity = FeedEntity {
            id: "1".to_owned(),
            trip_update: None,
            vehicle: None,
        };
        assert_eq!(entity.vehicle_position(), None);
    }

    /// `bytes` as a length-delimited field, after its key, a single byte here.
    fn field(key: u8, bytes: &[u8]) -> Vec<u8> {
        let mut out = vec![key];
        prost::encode_length_delimiter(bytes.len(), &mut out).unwrap();
        out.extend_from_slice(bytes);
        out
    }

    /// A feed of one trip whose trip descriptor ends with `extension`, raw protocol
    /// buffer bytes, such as a field 1001 the MTA's extension shouldn't look like.
    fn feed_with(extension: &[u8]) -> Vec<u8> {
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
            vehicle: None,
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
