//! The routes of the release that this program was built from.

use zettel_ops::Catalog;

use crate::problem::Problem;

pub(crate) const DOCUMENT: &str = include_str!("../../../api/openapi.json");

pub(crate) fn catalog() -> Result<Catalog, Problem> {
    let broken =
        |why: String| Problem::Other(format!("this ztl was built from a broken document: {why}"));
    let document = serde_json::from_str(DOCUMENT).map_err(|error| broken(error.to_string()))?;
    Catalog::read(&document).map_err(|problems| broken(problems.to_string()))
}
