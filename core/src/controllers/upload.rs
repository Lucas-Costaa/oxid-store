//! Size limits of the multipart upload routes.
//!
//! A route without a limit of its own gets the global `limit_payload` of loco (2 MB). Each upload
//! route sets `body_limit` in `routes/api.rs` and reads the file with the same maximum, so a file
//! that is too big is answered with the maximum size instead of a parsing error.

use axum::{
    body::Bytes,
    extract::{
        multipart::{Field, MultipartError},
        DefaultBodyLimit,
    },
    http::StatusCode,
};
use loco_rs::{controller::ErrorDetail, prelude::*};

const MB: usize = 1024 * 1024;
/// Room for the multipart boundaries, the headers and the text fields sent with the file.
const ENVELOPE_BYTES: usize = 256 * 1024;

/// Body limit of a route that receives one file of up to `max_bytes`.
pub(crate) fn body_limit(max_bytes: usize) -> DefaultBodyLimit {
    DefaultBodyLimit::max(max_bytes.saturating_add(ENVELOPE_BYTES))
}

fn too_large(max_bytes: usize) -> Error {
    Error::CustomError(
        StatusCode::PAYLOAD_TOO_LARGE,
        ErrorDetail::new(
            "payload_too_large",
            format!("file is too large: the maximum is {} MB", max_bytes / MB),
        ),
    )
}

/// Error of reading a multipart body on a route that accepts files of up to `max_bytes`.
pub(crate) fn read_error(max_bytes: usize) -> impl Fn(MultipartError) -> Error + Copy {
    move |err| {
        if err.status() == StatusCode::PAYLOAD_TOO_LARGE {
            too_large(max_bytes)
        } else {
            Error::BadRequest(format!("invalid multipart payload: {err}"))
        }
    }
}

/// Reads a whole file field, refusing it when it is larger than `max_bytes`.
pub(crate) async fn file_bytes(field: Field<'_>, max_bytes: usize) -> Result<Bytes> {
    let data = field.bytes().await.map_err(read_error(max_bytes))?;
    if data.len() > max_bytes {
        return Err(too_large(max_bytes));
    }
    Ok(data)
}

#[cfg(test)]
mod tests {
    use axum::{
        body::Body,
        extract::Multipart,
        http::{header::CONTENT_TYPE, Request},
        routing::post,
        Router,
    };
    use tower::ServiceExt;

    use super::*;

    /// Sends a file of `size` bytes to a route limited to 3 MB, under the 2 MB global default.
    async fn upload(size: usize) -> (StatusCode, String) {
        async fn handler(mut multipart: Multipart) -> Result<Response> {
            let max = 3 * MB;
            while let Some(field) = multipart.next_field().await.map_err(read_error(max))? {
                return format::text(&file_bytes(field, max).await?.len().to_string());
            }
            format::empty()
        }

        let app = Router::new()
            .route("/", post(handler).layer(body_limit(3 * MB)))
            .layer(DefaultBodyLimit::max(2 * MB));
        let mut body = b"--x\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a\"\r\n\r\n".to_vec();
        body.resize(body.len() + size, b'a');
        body.extend_from_slice(b"\r\n--x--\r\n");
        let request = Request::post("/")
            .header(CONTENT_TYPE, "multipart/form-data; boundary=x")
            .body(Body::from(body))
            .unwrap();
        let response = app.oneshot(request).await.unwrap();
        let status = response.status();
        let body = axum::body::to_bytes(response.into_body(), MB).await.unwrap();
        (status, String::from_utf8_lossy(&body).into_owned())
    }

    #[tokio::test]
    async fn accepts_a_file_above_the_global_limit() {
        assert_eq!(upload(3 * MB).await, (StatusCode::OK, (3 * MB).to_string()));
    }

    #[tokio::test]
    async fn refuses_a_file_above_the_maximum_and_says_it() {
        // Just above the maximum (inside the envelope) and far above the body limit.
        for size in [3 * MB + 1, 5 * MB] {
            let (status, body) = upload(size).await;
            assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
            assert!(body.contains("the maximum is 3 MB"), "{body}");
        }
    }
}
