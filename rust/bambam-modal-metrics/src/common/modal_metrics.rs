use crate::common::edge_rtree_entry::EdgeRTreeEntry;
use crate::lts::compute_lts::compute_lts;
use crate::lts::lts::Lts;
use crate::lts::lts::LtsError;
use crate::network_traits::{
    edge_for_modal_metric::EdgeForModalMetric, spatial_edge::SpatialEdge,
    vertex_for_modal_metric::VertexForModalMetric,
};
use crate::wci::compute_wci::{compute_wci, WciComponents};
use crate::wci::wci::Wci;
use crate::wci::wci::WciError;
use rstar::RTree;
use serde::Deserialize;
use serde::Serialize;
use std::{error::Error, io::Write, str::FromStr};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ModalMetricError {
    #[error(transparent)]
    Wci(#[from] WciError),

    #[error(transparent)]
    Lts(#[from] LtsError),

    #[error("Invalid modal metric name: {0}")]
    InvalidModalMetric(String),

    #[error("{0}")]
    Other(String),
}

/// Supported modal metric calculation options.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModalMetric {
    WalkingComfortIndex,
    LevelOfTrafficStress,
}

/// Actual computed values for a modal metric.
pub enum ModalMetricValue {
    Wci(WciComponents),
    Lts(Lts),
}

/// A CSV row containing WCI scores for one edge, in input edge order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WciFileRow {
    pub total: Wci,
    pub walkability: Option<Wci>,
    pub speed: Option<Wci>,
    pub cycleway: Option<Wci>,
    pub traffic_signal: Option<Wci>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LtsFileRow {
    pub lts: Lts,
}

impl From<&WciComponents> for WciFileRow {
    fn from(wci: &WciComponents) -> Self {
        Self {
            total: wci.total,
            walkability: wci.walkability,
            speed: wci.traffic_speed_comfort,
            cycleway: wci.cycleway_comfort,
            traffic_signal: wci.traffic_signal_comfort,
        }
    }
}

impl FromStr for ModalMetric {
    type Err = ModalMetricError;

    fn from_str(s: &str) -> Result<ModalMetric, ModalMetricError> {
        match s.to_ascii_uppercase().as_str() {
            "WCI" => Ok(ModalMetric::WalkingComfortIndex),
            "LTS" => Ok(ModalMetric::LevelOfTrafficStress),
            _ => Err(ModalMetricError::InvalidModalMetric(s.to_string())),
        }
    }
}

impl ModalMetric {
    /// Computes the specified modal metric for the given edge entry and source vertex.
    pub fn compute_metric<E, V>(
        &self,
        rtree: &RTree<EdgeRTreeEntry<E>>,
        edge_entry: &EdgeRTreeEntry<E>,
        src_vertex: Option<&V>,
    ) -> Result<ModalMetricValue, ModalMetricError>
    where
        E: SpatialEdge + EdgeForModalMetric,
        V: VertexForModalMetric,
    {
        match self {
            ModalMetric::WalkingComfortIndex => {
                let wci = compute_wci(rtree, edge_entry, src_vertex)?;
                Ok(ModalMetricValue::Wci(wci))
            }
            ModalMetric::LevelOfTrafficStress => {
                let lts = compute_lts(rtree, edge_entry)?;
                Ok(ModalMetricValue::Lts(lts))
            }
        }
    }
}

impl ModalMetricValue {
    pub fn write_csv_row(
        &self,
        writer: &mut csv::Writer<impl Write>,
    ) -> Result<(), Box<dyn Error>> {
        match self {
            ModalMetricValue::Wci(wci) => {
                writer.serialize(WciFileRow::from(wci))?;
            }
            ModalMetricValue::Lts(lts) => {
                writer.serialize(LtsFileRow { lts: *lts })?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        common::modal_metrics::WciFileRow,
        lts::lts::Lts,
        wci::{compute_wci::WciComponents, wci::Wci},
    };

    use super::ModalMetricValue;
    fn write_metrics(values: &[ModalMetricValue]) -> Vec<u8> {
        let mut writer = csv::Writer::from_writer(Vec::new());
        for value in values {
            value.write_csv_row(&mut writer).unwrap();
        }
        writer.into_inner().unwrap()
    }

    #[test]
    fn wci_csv_round_trip() {
        let values = [
            ModalMetricValue::Wci(WciComponents {
                total: Wci::new(4).unwrap(),
                walkability: Some(Wci::new(2).unwrap()),
                traffic_speed_comfort: Some(Wci::new(-1).unwrap()),
                cycleway_comfort: Some(Wci::new(1).unwrap()),
                traffic_signal_comfort: Some(Wci::new(2).unwrap()),
            }),
            ModalMetricValue::Wci(WciComponents::min_wci().unwrap()),
            ModalMetricValue::Wci(WciComponents::max_wci().unwrap()),
        ];
        let output = write_metrics(&values);
        assert_eq!(
            std::str::from_utf8(&output).unwrap(),
            "total,walkability,speed,cycleway,traffic_signal\n4,2,-1,1,2\n-6,,,,\n9,,,,\n"
        );
        let rows = csv::Reader::from_reader(output.as_slice())
            .deserialize::<WciFileRow>()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        for (row, value) in rows.iter().zip(&values) {
            let ModalMetricValue::Wci(wci) = value else {
                unreachable!()
            };
            assert_eq!(row, &WciFileRow::from(wci));
        }
        assert_eq!(rows.len(), values.len());
    }

    #[test]
    fn lts_csv_format_is_unchanged() {
        let output = write_metrics(&[
            ModalMetricValue::Lts(Lts::new(1).unwrap()),
            ModalMetricValue::Lts(Lts::new(4).unwrap()),
        ]);
        assert_eq!(output, b"lts\n1\n4\n");
    }

    #[test]
    fn wci_csv_rejects_invalid_scores() {
        for record in ["10,2,-1,1,2", "4,2,-7,1,2"] {
            let input = format!("total,walkability,speed,cycleway,traffic_signal\n{record}\n");
            let mut reader = csv::Reader::from_reader(input.as_bytes());
            assert!(reader.deserialize::<WciFileRow>().next().unwrap().is_err());
        }
    }
}
