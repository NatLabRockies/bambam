#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Grouping {
    pub identifier: String,
    pub values: Vec<String>,
}

impl Grouping {
    pub fn new(identifier: String, values: Vec<String>) -> Grouping {
        Grouping { identifier, values }
    }

    pub fn sanitized_filename(&self) -> String {
        let stem = std::iter::once(self.identifier.as_str())
            .chain(self.values.iter().map(String::as_str))
            .map(sanitize_component)
            .collect::<Vec<_>>()
            .join("-");
        format!("{stem}.csv")
    }
}

/// Sanitizes a filename component using `sanitize_filename::sanitize` and replaces
/// any remaining whitespace characters with underscores.
pub fn sanitize_component(value: &str) -> String {
    sanitize_filename::sanitize(value)
        .chars()
        .map(|c| if c.is_whitespace() { '_' } else { c })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitized_filename_no_extra_columns() {
        let g = Grouping::new("08013".to_string(), vec![]);
        assert_eq!(g.sanitized_filename(), "08013.csv");
    }

    #[test]
    fn sanitized_filename_strips_slashes_and_replaces_whitespace() {
        let g = Grouping::new(
            "tract 1/a".to_string(),
            vec!["light rail".to_string(), "grid 42".to_string()],
        );
        let name = g.sanitized_filename();
        assert_eq!(name, "tract_1a-light_rail-grid_42.csv");
        assert!(!name.chars().any(char::is_whitespace));
    }
}
