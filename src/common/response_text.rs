/// Read only a small prefix, including for responses without a Content-Length.
/// Reuse reqwest's charset handling (e.g. GBK) on those bounded bytes.
pub(crate) async fn read_prefix(
    mut response: reqwest::Response,
    limit: usize,
) -> reqwest::Result<(String, bool)> {
    let mut bytes = Vec::new();
    let mut truncated = false;
    while let Some(chunk) = response.chunk().await? {
        let n = chunk.len().min(limit - bytes.len());
        bytes.extend_from_slice(&chunk[..n]);
        if n < chunk.len() {
            truncated = true;
            break;
        }
    }
    let mut prefix = axum::http::Response::new(bytes);
    if let Some(value) = response.headers().get(reqwest::header::CONTENT_TYPE) {
        prefix
            .headers_mut()
            .insert(reqwest::header::CONTENT_TYPE, value.clone());
    }
    let text = reqwest::Response::from(prefix)
        .text_with_charset("utf-8")
        .await?;
    Ok((text, truncated))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn limits_streamed_bodies_and_honors_charset() {
        let parts = [
            Ok::<_, std::io::Error>(vec![0xd6, 0xd0]),
            Ok(vec![0xce, 0xc4, 0x21]),
        ];
        let response = axum::http::Response::builder()
            .header("content-type", "text/plain; charset=gbk")
            .body(reqwest::Body::wrap_stream(futures::stream::iter(parts)))
            .unwrap();
        let (text, truncated) = read_prefix(response.into(), 4).await.unwrap();
        assert_eq!(text, "中文");
        assert!(truncated);
    }
}
