//! `limit`/`offset` paging shared by the read tools.

use itertools::Itertools;
use rmcp::model::CallToolResult;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::text;

/// Separates items in the text of a result.
const SEPARATOR: &str = "\n\n---\n\n";

/// The paging arguments accepted by the read tools.
#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize, JsonSchema)]
pub struct Pagination {
    /// Maximum number of items to return (default: all)
    pub limit: Option<i64>,
    /// Number of items to skip from the start (default: 0)
    pub offset: Option<i64>,
}

impl Pagination {
    /// Checks the arguments, returning the message to show the client if
    /// they are out of range.
    pub fn validate(self) -> Result<Page, &'static str> {
        self.validate_with_default_limit(None)
    }

    /// Like [`Self::validate`], for tools that limit their output even when
    /// the client does not ask them to.
    pub fn validate_with_default_limit(self, default: Option<usize>) -> Result<Page, &'static str> {
        let limit = match self.limit {
            None => default,
            Some(limit) => Some(
                usize::try_from(limit)
                    .ok()
                    .filter(|&limit| limit > 0)
                    .ok_or("Error: limit must be a positive integer")?,
            ),
        };
        let offset = usize::try_from(self.offset.unwrap_or_default())
            .map_err(|_| "Error: offset must be zero or a positive integer")?;
        Ok(Page { limit, offset })
    }
}

/// Validated paging arguments.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Page {
    pub limit: Option<usize>,
    pub offset: usize,
}

/// The machine-readable counterpart of a paged result's text.
#[derive(Serialize)]
struct Envelope<'a, T> {
    items: &'a [T],
    count: usize,
    total: usize,
    offset: usize,
    limit: Option<usize>,
}

/// Builds the result of a read tool from all matching `items`: the requested
/// page rendered as text, alongside the same items as structured content.
///
/// Without paging arguments the text is the bare list. With them, a
/// "Showing X-Y of Z items" header tells the client how much more there is.
pub fn paginate<T, E>(
    items: &[T],
    page: Page,
    empty_message: &str,
    render: impl Fn(&T) -> Result<String, E>,
) -> Result<CallToolResult, E>
where
    T: Serialize,
{
    let Page { limit, offset } = page;
    let total = items.len();
    let start = offset.min(total);
    let end = limit.map_or(total, |limit| start.saturating_add(limit).min(total));
    let shown = &items[start..end];

    let body = || -> Result<String, E> {
        shown
            .iter()
            .map(&render)
            .process_results(|mut rendered| rendered.join(SEPARATOR))
    };
    let message = if total == 0 {
        empty_message.to_owned()
    } else if limit.is_none() && offset == 0 {
        body()?
    } else if offset >= total {
        format!("Showing 0 of {total} items (offset {offset} is past the end)")
    } else {
        format!(
            "Showing {}-{} of {total} items\n\n{}",
            start + 1,
            end,
            body()?
        )
    };

    let mut result = text(message);
    result.structured_content = Some(
        serde_json::to_value(Envelope {
            items: shown,
            count: shown.len(),
            total,
            offset,
            limit,
        })
        .expect("items serialise to JSON"),
    );
    Ok(result)
}

#[cfg(test)]
mod tests {
    use std::convert::Infallible;

    use pretty_assertions::assert_eq;
    use rstest::rstest;
    use serde_json::json;

    use super::*;

    fn page(limit: Option<i64>, offset: Option<i64>) -> Result<Page, &'static str> {
        Pagination { limit, offset }.validate()
    }

    fn render(item: &u32) -> Result<String, Infallible> {
        Ok(format!("item {item}"))
    }

    fn text_of(result: &CallToolResult) -> &str {
        &result.content[0].as_text().expect("text content").text
    }

    #[test]
    fn validation_accepts_absent_arguments() {
        assert_eq!(page(None, None), Ok(Page::default()));
    }

    #[rstest]
    #[case(Some(0))]
    #[case(Some(-1))]
    fn validation_rejects_nonpositive_limit(#[case] limit: Option<i64>) {
        assert_eq!(
            page(limit, None),
            Err("Error: limit must be a positive integer")
        );
    }

    #[test]
    fn validation_rejects_negative_offset() {
        assert_eq!(
            page(None, Some(-1)),
            Err("Error: offset must be zero or a positive integer")
        );
    }

    #[test]
    fn default_limit_applies_only_when_none_is_given() {
        let limited = |limit| {
            Pagination {
                limit,
                offset: None,
            }
            .validate_with_default_limit(Some(50))
            .map(|page| page.limit)
        };

        assert_eq!(limited(None), Ok(Some(50)));
        assert_eq!(limited(Some(5)), Ok(Some(5)));
    }

    #[test]
    fn unpaginated_output_has_no_header() {
        let result = paginate(&[1, 2, 3], Page::default(), "none", render).unwrap();

        assert_eq!(text_of(&result), "item 1\n\n---\n\nitem 2\n\n---\n\nitem 3");
        assert_eq!(
            result.structured_content,
            Some(json!({"items": [1, 2, 3], "count": 3, "total": 3, "offset": 0, "limit": null}))
        );
    }

    #[test]
    fn limit_truncates_and_adds_header() {
        let page = Page {
            limit: Some(2),
            offset: 0,
        };

        let result = paginate(&[1, 2, 3, 4, 5], page, "none", render).unwrap();

        assert_eq!(
            text_of(&result),
            "Showing 1-2 of 5 items\n\nitem 1\n\n---\n\nitem 2"
        );
        assert_eq!(
            result.structured_content,
            Some(json!({"items": [1, 2], "count": 2, "total": 5, "offset": 0, "limit": 2}))
        );
    }

    #[test]
    fn offset_skips_and_limit_may_overshoot() {
        let page = Page {
            limit: Some(10),
            offset: 3,
        };

        let result = paginate(&[1, 2, 3, 4, 5], page, "none", render).unwrap();

        assert_eq!(
            text_of(&result),
            "Showing 4-5 of 5 items\n\nitem 4\n\n---\n\nitem 5"
        );
    }

    #[test]
    fn offset_alone_shows_the_rest() {
        let page = Page {
            limit: None,
            offset: 1,
        };

        let result = paginate(&[1, 2, 3], page, "none", render).unwrap();

        assert_eq!(
            text_of(&result),
            "Showing 2-3 of 3 items\n\nitem 2\n\n---\n\nitem 3"
        );
    }

    #[test]
    fn offset_past_the_end_is_distinct_from_empty() {
        let page = Page {
            limit: Some(2),
            offset: 7,
        };

        let result = paginate(&[1, 2, 3], page, "none", render).unwrap();

        assert_eq!(
            text_of(&result),
            "Showing 0 of 3 items (offset 7 is past the end)"
        );
        assert_eq!(
            result.structured_content,
            Some(json!({"items": [], "count": 0, "total": 3, "offset": 7, "limit": 2}))
        );
    }

    #[rstest]
    #[case(Page::default())]
    #[case(Page { limit: Some(2), offset: 4 })]
    fn nothing_to_show_yields_the_empty_message(#[case] page: Page) {
        let result = paginate(&[], page, "No items found", render).unwrap();

        assert_eq!(text_of(&result), "No items found");
    }
}
