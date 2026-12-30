/// A lexical region for source presentation. Ranges count Unicode characters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceRegion {
    pub range: std::ops::Range<usize>,
    pub kind: SourceRegionKind,
    pub closed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceRegionKind {
    Literal,
    Comment,
}

/// Returns native comment and literal regions, including unfinished regions.
pub fn editor_regions(source: &str, cancelled: &dyn Fn() -> bool) -> Option<Vec<SourceRegion>> {
    let mut regions = Vec::new();
    let _ = super::syntax::scan_source_regions(
        source,
        |range, literal, closed| {
            regions.push(SourceRegion {
                range,
                kind: if literal {
                    SourceRegionKind::Literal
                } else {
                    SourceRegionKind::Comment
                },
                closed,
            });
        },
        cancelled,
    )?;
    Some(regions)
}
