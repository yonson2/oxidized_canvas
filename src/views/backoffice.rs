use axum::http::StatusCode;
use loco_rs::prelude::*;

use crate::models::{
    arts::{BackofficeArt, BackofficeArtList, BackofficeStats, image_version},
    mixes::{BackofficeMix, BackofficeMixList},
};

/// renders the backoffice login page
///
/// # Errors
///
/// If the template cannot be rendered.
pub fn login(v: &impl ViewRenderer, error: Option<&str>) -> Result<Response> {
    let status = if error.is_some() {
        StatusCode::UNAUTHORIZED
    } else {
        StatusCode::OK
    };
    format::render().status(status).view(
        v,
        "backoffice/login.html",
        serde_json::json!({"error": error, "hide_nav": true}),
    )
}

/// renders the backoffice dashboard
///
/// # Errors
///
/// If the template cannot be rendered.
pub fn dashboard(
    v: &impl ViewRenderer,
    stats: &BackofficeStats,
    recent_arts: &[BackofficeArt],
    recent_mixes: &[BackofficeMix],
) -> Result<Response> {
    format::render().view(
        v,
        "backoffice/dashboard.html",
        serde_json::json!({
            "nav": "dashboard",
            "stats": stats,
            "recent_arts": recent_arts,
            "recent_mixes": recent_mixes,
        }),
    )
}

/// renders the paginated arts list for the backoffice. `list_query` is the
/// query string that brings a detail page back to this page of the list.
///
/// # Errors
///
/// If the template cannot be rendered.
pub fn art_index(
    v: &impl ViewRenderer,
    page: &BackofficeArtList,
    list_query: &str,
    notice: Option<&str>,
) -> Result<Response> {
    format::render().view(
        v,
        "backoffice/arts.html",
        serde_json::json!({
            "nav": "arts",
            "page": page,
            "page_links": page_links(page.page, page.total_pages),
            "list_query": list_query,
            "notice": notice,
        }),
    )
}

/// `RegenPools` carries the Model Pools offered on a backoffice detail page:
/// the optional explicit choices for regeneration flows.
pub struct RegenPools<'a> {
    pub text_models: &'a [String],
    pub image_models: &'a [String],
}

/// `DetailPage` carries what the art and mix detail pages share: the
/// response status, the messages, the regeneration state and the query
/// string that leads back to the list.
pub struct DetailPage<'a> {
    pub status: StatusCode,
    pub notice: Option<&'a str>,
    pub error: Option<&'a str>,
    pub regenerating: bool,
    pub list_query: &'a str,
    pub pools: RegenPools<'a>,
}

/// renders one art's backoffice detail page
///
/// # Errors
///
/// If the template cannot be rendered.
pub fn art_detail(
    v: &impl ViewRenderer,
    item: &BackofficeArt,
    previous_id: Option<i32>,
    next_id: Option<i32>,
    page: &DetailPage<'_>,
) -> Result<Response> {
    format::render().status(page.status).view(
        v,
        "backoffice/art.html",
        serde_json::json!({
            "nav": "arts",
            "item": item,
            "version": image_version(&item.updated_at),
            "previous_id": previous_id,
            "next_id": next_id,
            "notice": page.notice,
            "error": page.error,
            "regenerating": page.regenerating,
            "list_query": page.list_query,
            "text_models": page.pools.text_models,
            "image_models": page.pools.image_models,
        }),
    )
}

/// renders the paginated mixes list for the backoffice
///
/// # Errors
///
/// If the template cannot be rendered.
pub fn mix_index(
    v: &impl ViewRenderer,
    page: &BackofficeMixList,
    list_query: &str,
    notice: Option<&str>,
) -> Result<Response> {
    format::render().view(
        v,
        "backoffice/mixes.html",
        serde_json::json!({
            "nav": "mixes",
            "page": page,
            "page_links": page_links(page.page, page.total_pages),
            "list_query": list_query,
            "notice": notice,
        }),
    )
}

/// renders one mix's backoffice detail page
///
/// # Errors
///
/// If the template cannot be rendered.
pub fn mix_detail(
    v: &impl ViewRenderer,
    item: &BackofficeMix,
    art_ids: &[i32],
    page: &DetailPage<'_>,
) -> Result<Response> {
    format::render().status(page.status).view(
        v,
        "backoffice/mix.html",
        serde_json::json!({
            "nav": "mixes",
            "item": item,
            "version": image_version(&item.updated_at),
            "art_ids": art_ids,
            "notice": page.notice,
            "error": page.error,
            "regenerating": page.regenerating,
            "list_query": page.list_query,
            "text_models": page.pools.text_models,
            "image_models": page.pools.image_models,
        }),
    )
}

/// renders the backoffice page for an art or a mix that does not exist.
/// `nav` is the section it belongs to: `arts` or `mixes`.
///
/// # Errors
///
/// If the template cannot be rendered.
pub fn not_found(v: &impl ViewRenderer, nav: &str) -> Result<Response> {
    format::render().status(StatusCode::NOT_FOUND).view(
        v,
        "backoffice/not_found.html",
        serde_json::json!({"nav": nav}),
    )
}

/// `page_links` lists the page numbers a pager shows: the first, the last,
/// the current one and its neighbours. `None` marks a gap.
fn page_links(current: u64, total: u64) -> Vec<Option<u64>> {
    let mut links = Vec::new();
    let mut last = 0;
    for page in 1..=total {
        if page == 1 || page == total || page.abs_diff(current) <= 1 {
            if page - last > 1 {
                links.push(None);
            }
            links.push(Some(page));
            last = page;
        }
    }
    links
}

#[cfg(test)]
mod tests {
    use super::page_links;

    #[test]
    fn page_links_keep_first_last_and_neighbours() {
        assert_eq!(page_links(1, 0), vec![]);
        assert_eq!(page_links(1, 1), vec![Some(1)]);
        assert_eq!(page_links(2, 3), vec![Some(1), Some(2), Some(3)]);
        assert_eq!(
            page_links(6, 120),
            vec![Some(1), None, Some(5), Some(6), Some(7), None, Some(120)]
        );
        assert_eq!(page_links(1, 9), vec![Some(1), Some(2), None, Some(9)]);
    }
}
