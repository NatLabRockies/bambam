use chrono::NaiveTime;

use crate::util::zone::ZoneSchedule;

use super::{ZonalRelationRecord, ZoneError, ZoneId};

/// A directed travel relation between GTFS-Flex zones.
///
/// # Date invariant
///
/// All `ZonalRelation` values are constructed from records that have already been
/// filtered to a single service date by the GTFS-Flex preprocessor
/// (`flex_processor::process_gtfs_flex_bundle`). That step joins `calendar.txt`
/// and `calendar_dates.txt` against the requested date and writes only the
/// active trips to the `valid-zones.csv` output. By the time a `ZonalRelation`
/// is built, the date-of-service question is fully resolved.
///
/// The only remaining time variability is the intra-day pickup/drop-off window
/// stored in `ToZoneScheduled`. `valid_time` checks that window against the
/// wall-clock component of the current datetime; the date component is ignored.
#[derive(Debug)]
pub enum ZonalRelation {
    /// relation to a zone (possibly a self-loop) where time is ignored.
    ToZone { dst_zone_id: ZoneId },
    /// relation to a zone (possibly a self-loop) with a time window constraint.
    ToZoneScheduled {
        dst_zone_id: ZoneId,
        schedule: ZoneSchedule,
    },
    /// relation to a zone (possibly a self-loop) with multiple time window constraints,
    /// stored in sorted order.
    ToZoneMultipleSchedules {
        dst_zone_id: ZoneId,
        schedules: Vec<ZoneSchedule>,
    },
}

impl ZonalRelation {
    /// the id to lookup when considering the vehicle's current location and whether it is a
    /// valid relation for this agency. this may be the zone id of a self-loop or the dst zone
    /// id of some zone-to-zone relation.
    pub fn lookup_id(&self) -> &ZoneId {
        match self {
            Self::ToZone { dst_zone_id } => dst_zone_id,
            Self::ToZoneScheduled { dst_zone_id, .. } => dst_zone_id,
            Self::ToZoneMultipleSchedules { dst_zone_id, .. } => dst_zone_id,
        }
    }

    /// tests if the provided datetime is valid for this particular [ZonalRelation].
    pub fn valid_time(&self, current_time: &NaiveTime) -> bool {
        match self {
            Self::ToZone { .. } => true,
            Self::ToZoneScheduled { schedule, .. } => schedule.contains(current_time),
            Self::ToZoneMultipleSchedules { schedules, .. } => {
                let idx = schedules.partition_point(|s| s.end_time <= *current_time);
                schedules
                    .get(idx)
                    .is_some_and(|schedule| schedule.contains(current_time))
            }
        }
    }

    /// append a time range to an already-existing [ZonalRelation]. may upscale the
    /// variant to accomodate the additional time range.
    pub fn add_schedule(&mut self, schedule: ZoneSchedule) {
        match self {
            ZonalRelation::ToZone { dst_zone_id } => {
                *self = Self::ToZoneScheduled {
                    dst_zone_id: dst_zone_id.clone(),
                    schedule,
                }
            }
            ZonalRelation::ToZoneScheduled {
                dst_zone_id,
                schedule: prev_schedule,
            } => {
                let mut schedules = vec![prev_schedule.clone(), schedule];
                schedules.sort();
                schedules.dedup();
                *self = Self::ToZoneMultipleSchedules {
                    dst_zone_id: dst_zone_id.clone(),
                    schedules,
                };
            }
            ZonalRelation::ToZoneMultipleSchedules { schedules, .. } => {
                if let Err(idx) = schedules.binary_search(&schedule) {
                    schedules.insert(idx, schedule);
                }
            }
        }
    }
}

impl TryFrom<&ZonalRelationRecord> for ZonalRelation {
    type Error = ZoneError;

    fn try_from(record: &ZonalRelationRecord) -> Result<Self, Self::Error> {
        // depending on the presence of fields on the incoming record we build
        // a different kind of relation
        let dst_zone_id = record.dst_zone_id.as_ref();
        let start_time = record.start_time.as_ref();
        let end_time = record.end_time.as_ref();

        match (dst_zone_id, start_time, end_time) {
            (None, None, None) => Ok(Self::ToZone {
                dst_zone_id: record.src_zone_id.clone(),
            }),
            (Some(d_id), None, None) => Ok(Self::ToZone {
                dst_zone_id: d_id.clone(),
            }),
            (Some(d_id), Some(s_t), Some(e_t)) => Ok(Self::ToZoneScheduled {
                dst_zone_id: d_id.clone(),
                schedule: ZoneSchedule::new(*s_t, *e_t),
            }),
            _ => {
                let msg = format!(
                    "GTFS-Flex record for pair {} -> {} has invalid combination of optional fields. all 3 may be omitted, dst_zone_id may be by itself, or all 3 must be present. found dst_zone_id: {dst_zone_id:?} start_time: {start_time:?} end_time: {end_time:?}",
                    record.src_zone_id,
                    record.dst_zone_id.clone().unwrap_or_default()
                );
                Err(ZoneError::Build(msg))
            }
        }
    }
}

impl std::fmt::Display for ZonalRelation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // use the debug implementation
        let s = format!("{self:?}");
        write!(f, "{s}")
    }
}

#[cfg(test)]
mod tests {
    use chrono::NaiveTime;

    use super::*;

    fn hms(h: u32, m: u32, s: u32) -> NaiveTime {
        NaiveTime::from_hms_opt(h, m, s).unwrap()
    }

    #[test]
    fn test_multiple_schedules_valid_time() {
        let dst = ZoneId::try_from("agency-feed-date-zone_a").unwrap();
        let mut rel = ZonalRelation::ToZoneScheduled {
            dst_zone_id: dst,
            schedule: ZoneSchedule::new(hms(12, 0, 0), hms(14, 0, 0)),
        };
        // Insert an earlier schedule out of order and a later schedule
        rel.add_schedule(ZoneSchedule::new(hms(8, 0, 0), hms(10, 0, 0)));
        rel.add_schedule(ZoneSchedule::new(hms(16, 0, 0), hms(18, 0, 0)));

        // Before all windows
        assert!(!rel.valid_time(&hms(7, 59, 59)));
        // First window [08:00, 10:00)
        assert!(rel.valid_time(&hms(8, 0, 0)));
        assert!(rel.valid_time(&hms(9, 30, 0)));
        assert!(!rel.valid_time(&hms(10, 0, 0)));
        // Gap between windows
        assert!(!rel.valid_time(&hms(11, 0, 0)));
        // Second window [12:00, 14:00)
        assert!(rel.valid_time(&hms(12, 0, 0)));
        assert!(!rel.valid_time(&hms(14, 0, 0)));
        // Third window [16:00, 18:00)
        assert!(rel.valid_time(&hms(17, 0, 0)));
        // After all windows
        assert!(!rel.valid_time(&hms(18, 0, 0)));
        assert!(!rel.valid_time(&hms(20, 0, 0)));
    }
}
