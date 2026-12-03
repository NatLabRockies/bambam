use chrono::NaiveTime;

/// a time range of supported GTFS-Flex activity between two zones.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ZoneSchedule {
    pub start_time: NaiveTime,
    pub end_time: NaiveTime,
}

impl ZoneSchedule {
    pub fn new(start_time: NaiveTime, end_time: NaiveTime) -> Self {
        Self {
            start_time,
            end_time,
        }
    }

    /// tests if the provided [NaiveTime] value is contained within the
    /// exclusive time range [start, end).
    pub fn contains(&self, time: &NaiveTime) -> bool {
        &self.start_time <= time && time < &self.end_time
    }
}
