use crate::common::error::Result;
use tera::{Context, Tera};

/// 渲染 Tera 内联模板（用于后端 Rust 模板，不含 Vue {{ }} 冲突）
pub(super) fn render_template(template_str: &str, ctx: &serde_json::Value) -> Result<String> {
    let context = Context::from_serialize(ctx).map_err(|e| {
        tracing::error!("[CodeGen] Tera context 构建失败: {}", e);
        crate::common::error::Error::Message(format!("Tera context error: {}", e))
    })?;

    let result = Tera::one_off(template_str, &context, false)
        .map_err(|e| crate::common::error::Error::Message(format!("Tera render error: {}", e)))?;

    let cleaned = clean_output(&result);
    Ok(cleaned)
}

/// Render frontend templates using a single-pass `[[name]]` placeholder syntax.
/// Vue's own `{{ expression }}` interpolations remain untouched.
pub(super) fn render_file_template(template_name: &str, ctx: &serde_json::Value) -> Result<String> {
    let template_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("src/common/codegen/tera_templates");
    let template_path = template_dir.join(template_name);
    let template_root = template_dir.canonicalize().map_err(|error| {
        crate::common::error::Error::Message(format!(
            "Unable to locate codegen template directory: {error}"
        ))
    })?;
    let canonical_path = template_path.canonicalize().map_err(|error| {
        crate::common::error::Error::Message(format!(
            "Unable to read codegen template {}: {error}",
            template_path.display()
        ))
    })?;
    if !canonical_path.starts_with(&template_root) {
        return Err(crate::common::error::Error::bad_request(
            "template path must stay inside the codegen template directory",
        ));
    }
    let template_content = std::fs::read_to_string(&canonical_path).map_err(|error| {
        crate::common::error::Error::Message(format!(
            "Unable to read codegen template {}: {error}",
            canonical_path.display()
        ))
    })?;
    render_frontend_template(&template_content, ctx, template_name)
}

pub(super) fn render_frontend_template(
    template: &str,
    ctx: &serde_json::Value,
    template_name: &str,
) -> Result<String> {
    let values = ctx.as_object().ok_or_else(|| {
        crate::common::error::Error::Message("Codegen context must be an object".into())
    })?;
    let mut output = String::with_capacity(template.len());
    let mut remaining = template;
    while let Some(start) = remaining.find("[[") {
        output.push_str(&remaining[..start]);
        let value_start = start + 2;
        let Some(relative_end) = remaining[value_start..].find("]]") else {
            return Err(crate::common::error::Error::Message(format!(
                "Unclosed placeholder in codegen template {template_name}"
            )));
        };
        let value_end = value_start + relative_end;
        let key = &remaining[value_start..value_end];
        if !is_frontend_placeholder_name(key) {
            return Err(crate::common::error::Error::Message(format!(
                "Invalid placeholder [[{key}]] in codegen template {template_name}"
            )));
        }
        let value = values
            .get(key)
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| {
                crate::common::error::Error::Message(format!(
                    "Missing string value for placeholder [[{key}]] in codegen template {template_name}"
                ))
            })?;
        output.push_str(value);
        remaining = &remaining[value_end + 2..];
    }
    output.push_str(remaining);
    Ok(clean_output(&output))
}

fn is_frontend_placeholder_name(value: &str) -> bool {
    let mut chars = value.chars();
    matches!(chars.next(), Some(c) if c == '_' || c.is_ascii_alphabetic())
        && chars.all(|c| c == '_' || c.is_ascii_alphanumeric())
}

/// 清理模板输出中的多余空行
fn clean_output(s: &str) -> String {
    let lines: Vec<&str> = s.lines().collect();
    let mut result = Vec::new();
    let mut empty_count = 0;

    for line in lines {
        if line.trim().is_empty() {
            empty_count += 1;
            if empty_count <= 2 {
                result.push(line);
            }
        } else {
            empty_count = 0;
            result.push(line);
        }
    }

    result.join("\n")
}
