use super::context::{build_tera_context, field_to_json, FieldValidation};
use super::locale::generate_locale_snippet;
use super::parser::{scan_entities, EntityInfo, FieldConfig};
use super::render::{render_file_template, render_frontend_template, render_template};
use super::templates::*;
use crate::common::error::Result;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashMap;
use validator::Validate;

#[derive(Debug, Clone, Serialize, Deserialize, Validate)]
pub struct CodeGenRequest {
    pub module_name: String,
    pub table_name: String,
    pub field_config: Option<Vec<crate::common::codegen::parser::FieldConfig>>,
    pub enable_data_scope: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeneratedFile {
    pub path: String,
    pub content: String,
    pub file_type: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CodeGenResult {
    pub entity_info: EntityInfo,
    pub files: Vec<GeneratedFile>,
    pub mod_updates: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanResult {
    pub module_name: String,
    pub entities: Vec<EntityInfo>,
}

pub fn scan_all_entities_json(model_base_path: &str) -> serde_json::Value {
    let results = scan_all_entities(model_base_path);
    let json_results: Vec<serde_json::Value> = results
        .into_iter()
        .map(|sr| {
            let entities_json: Vec<serde_json::Value> = sr
                .entities
                .into_iter()
                .map(|e| entity_to_json(&e))
                .collect();
            json!({
                "module_name": sr.module_name,
                "entities": entities_json,
            })
        })
        .collect();
    json!(json_results)
}

fn entity_to_json(e: &EntityInfo) -> serde_json::Value {
    let fields_json: Vec<serde_json::Value> = e.fields.iter().map(field_to_json).collect();
    let searchable_json: Vec<serde_json::Value> =
        e.searchable_fields.iter().map(field_to_json).collect();
    let list_json: Vec<serde_json::Value> = e.list_fields.iter().map(field_to_json).collect();
    let form_json: Vec<serde_json::Value> = e.form_fields.iter().map(field_to_json).collect();
    let detail_json: Vec<serde_json::Value> = e.detail_fields.iter().map(field_to_json).collect();
    let belongs_to_json: Vec<serde_json::Value> =
        e.belongs_to_fields.iter().map(field_to_json).collect();
    let relations_json: Vec<serde_json::Value> = e
        .relations
        .iter()
        .map(|r| {
            json!({
                "kind": format!("{:?}", r.kind),
                "variant_name": r.variant_name,
                "target_module": r.target_module,
                "target_entity": r.target_entity,
                "target_model": r.target_model,
                "display_field": r.display_field,
                "fk_field": r.fk_field,
                "fk_in_target": r.fk_in_target,
            })
        })
        .collect();

    json!({
        "table_name": e.table_name,
        "module_name": e.module_name,
        "model_name": e.model_name,
        "primary_key": e.primary_key,
        "primary_key_pascal": e.primary_key_pascal,
        "fields": fields_json,
        "searchable_fields": searchable_json,
        "list_fields": list_json,
        "form_fields": form_json,
        "detail_fields": detail_json,
        "relations": relations_json,
        "belongs_to_fields": belongs_to_json,
    })
}

pub fn scan_all_entities(model_base_path: &str) -> Vec<ScanResult> {
    let mut results = Vec::new();

    if let Ok(entries) = std::fs::read_dir(model_base_path) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                let module_name = path.file_name().unwrap().to_string_lossy().to_string();
                if module_name == "prelude.rs" || module_name.starts_with('.') {
                    continue;
                }
                let entity_dir = path.join("entity");
                if entity_dir.exists() {
                    let entities = scan_entities(model_base_path, &module_name);
                    if !entities.is_empty() {
                        results.push(ScanResult {
                            module_name,
                            entities,
                        });
                    }
                }
            }
        }
    }

    results
}

pub fn generate_code(
    entity: &EntityInfo,
    field_config: Option<&[FieldConfig]>,
    enable_data_scope: Option<bool>,
) -> Result<CodeGenResult> {
    let mut entity = entity.clone();
    let mut field_validation_map: HashMap<String, FieldValidation> = HashMap::new();
    if let Some(configs) = field_config {
        crate::common::codegen::parser::apply_field_config(&mut entity, configs);
        for c in configs {
            let v = FieldValidation {
                required: c.required,
                min_length: c.min_length,
                max_length: c.max_length,
                pattern: c.pattern.clone(),
                pattern_message: c.pattern_message.clone(),
            };
            field_validation_map.insert(c.field_name.clone(), v);
        }
    }

    validate_generated_identifiers(&entity)?;

    if let Some(ds) = enable_data_scope {
        entity.has_data_scope = ds;
    }
    let data_scope_enabled = entity.has_data_scope;

    let mut files = Vec::new();
    let mut mod_updates = HashMap::new();

    let ctx = build_tera_context(&entity, &field_validation_map, data_scope_enabled);

    let model_template = if data_scope_enabled {
        TEMPLATE_MODEL_DATA_SCOPE
    } else {
        TEMPLATE_MODEL
    };
    let service_template = if data_scope_enabled {
        TEMPLATE_SERVICE_DATA_SCOPE
    } else {
        TEMPLATE_SERVICE
    };

    // 1. 生成 args 文件
    let args_content = render_template(TEMPLATE_ARGS, &ctx)?;
    files.push(GeneratedFile {
        path: format!(
            "src/model/{}/args/{}.rs",
            entity.module_name,
            entity.args_file_name()
        ),
        content: args_content,
        file_type: "rust".to_string(),
        description: format!("{} 参数定义（Resp/Search/Add/Edit/Del）", entity.model_name),
    });

    // 2. 生成 model 文件
    let model_content = render_template(model_template, &ctx)?;
    files.push(GeneratedFile {
        path: format!(
            "src/model/{}/model/{}.rs",
            entity.module_name,
            entity.model_file_name()
        ),
        content: model_content,
        file_type: "rust".to_string(),
        description: format!("{} 数据库操作", entity.model_name),
    });

    // 3. 生成 service 文件
    let service_content = render_template(service_template, &ctx)?;
    files.push(GeneratedFile {
        path: format!(
            "src/service/{}/{}.rs",
            entity.module_name,
            entity.service_file_name()
        ),
        content: service_content,
        file_type: "rust".to_string(),
        description: format!("{} Service 层", entity.model_name),
    });

    // 4. 生成 API 路由片段
    let api_route_content = render_template(TEMPLATE_API_ROUTE_FN, &ctx)?;
    files.push(GeneratedFile {
        path: format!("src/api/{}_route_fragment.txt", entity.table_name),
        content: api_route_content,
        file_type: "rust".to_string(),
        description: format!(
            "{} API 路由函数片段（需手动合并到 api/{}.rs）",
            entity.model_name, entity.module_name
        ),
    });

    // 5. 生成 API nest 片段
    let api_nest_content = render_template(TEMPLATE_API_NEST, &ctx)?;
    mod_updates.insert("api_nest".to_string(), api_nest_content);

    // 6. 记录 mod.rs 需要的更新
    let model_mod = render_template(TEMPLATE_MODEL_MOD, &ctx)?;
    mod_updates.insert(
        format!("model/{}/model/mod.rs", entity.module_name),
        model_mod,
    );

    let args_mod = render_template(TEMPLATE_ARGS_MOD, &ctx)?;
    mod_updates.insert(
        format!("model/{}/args/mod.rs", entity.module_name),
        args_mod,
    );

    let service_mod = render_template(TEMPLATE_SERVICE_MOD, &ctx)?;
    mod_updates.insert(format!("service/{}.rs", entity.module_name), service_mod);

    // 7. 生成前端 API 文件
    let frontend_api_content = render_file_template("frontend_api.tera", &ctx)?;
    files.push(GeneratedFile {
        path: format!("src/api/{}.ts", entity.api_dir_name()),
        content: frontend_api_content,
        file_type: "typescript".to_string(),
        description: format!("{} 前端 API", entity.model_name),
    });

    // 8. 生成前端列表页
    let frontend_view_content = render_file_template("frontend_view.tera", &ctx)?;
    files.push(GeneratedFile {
        path: format!(
            "src/views/{}/{}/{}.vue",
            capitalize_first(&entity.module_name),
            entity.view_dir_name(),
            entity.view_dir_name()
        ),
        content: frontend_view_content,
        file_type: "vue".to_string(),
        description: format!("{} 列表页", entity.model_name),
    });

    // 9. 生成前端表单组件
    let frontend_write_content = render_file_template("frontend_write.tera", &ctx)?;
    files.push(GeneratedFile {
        path: format!(
            "src/views/{}/{}/components/Write.vue",
            capitalize_first(&entity.module_name),
            entity.view_dir_name()
        ),
        content: frontend_write_content,
        file_type: "vue".to_string(),
        description: format!("{} 表单组件", entity.model_name),
    });

    // 10. 生成前端详情组件
    let frontend_detail_content = render_file_template("frontend_detail.tera", &ctx)?;
    files.push(GeneratedFile {
        path: format!(
            "src/views/{}/{}/components/Detail.vue",
            capitalize_first(&entity.module_name),
            entity.view_dir_name()
        ),
        content: frontend_detail_content,
        file_type: "vue".to_string(),
        description: format!("{} 详情组件", entity.model_name),
    });

    // 11. 生成多语言翻译片段
    let (zh_locale, en_locale) = generate_locale_snippet(&entity);
    files.push(GeneratedFile {
        path: format!(
            "src/locales/snippets/{}/{}.zh-CN.txt",
            entity.module_name, entity.table_name
        ),
        content: zh_locale,
        file_type: "text".to_string(),
        description: format!(
            "{} 中文翻译片段（合并到 zh-CN.ts menuuser）",
            entity.model_name
        ),
    });
    files.push(GeneratedFile {
        path: format!(
            "src/locales/snippets/{}/{}.en.txt",
            entity.module_name, entity.table_name
        ),
        content: en_locale,
        file_type: "text".to_string(),
        description: format!(
            "{} English translation snippet (merge into en.ts menuuser)",
            entity.model_name
        ),
    });

    Ok(CodeGenResult {
        entity_info: entity.clone(),
        files,
        mod_updates,
    })
}

fn capitalize_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        None => String::new(),
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
    }
}

pub fn validate_entity_path_parts(module_name: &str, table_name: &str) -> Result<()> {
    for (label, value) in [("module name", module_name), ("table name", table_name)] {
        if !is_generated_identifier(value) {
            return Err(crate::common::error::Error::bad_request(format!(
                "invalid generated {label}: {value}"
            )));
        }
    }
    Ok(())
}

fn is_generated_identifier(value: &str) -> bool {
    let mut chars = value.chars();
    matches!(chars.next(), Some(c) if c == '_' || c.is_ascii_alphabetic())
        && chars.all(|c| c == '_' || c.is_ascii_alphanumeric())
}

fn validate_generated_identifiers(entity: &EntityInfo) -> Result<()> {
    validate_entity_path_parts(&entity.module_name, &entity.table_name)?;

    for (label, value) in [
        ("module name", entity.module_name.as_str()),
        ("table name", entity.table_name.as_str()),
        ("model name", entity.model_name.as_str()),
        ("primary key", entity.primary_key.as_str()),
    ] {
        if !is_generated_identifier(value) {
            return Err(crate::common::error::Error::bad_request(format!(
                "invalid generated {label}: {value}"
            )));
        }
    }
    for field in &entity.fields {
        if !is_generated_identifier(&field.name) {
            return Err(crate::common::error::Error::bad_request(format!(
                "invalid generated field name: {}",
                field.name
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::codegen::parser::parse_entity_content;
    use tera::Tera;

    #[test]
    fn test_field_to_json_fk_field() {
        let content = r#"
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "test_article")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: i64,
    pub category_id: i64,
    pub title: String,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {
    #[sea_orm(
        belongs_to = "super::test_category::Entity",
        from = "Column::CategoryId",
        to = "super::test_category::Column::Id"
    )]
    TestCategory,
}

impl ActiveModelBehavior for ActiveModel {}
"#;
        let entity = parse_entity_content(content, "test_article", "test");
        let cat_field = entity
            .fields
            .iter()
            .find(|f| f.name == "category_id")
            .unwrap();
        let json_val = field_to_json(cat_field);

        // 验证扁平字段
        assert_eq!(
            json_val["fk_field"].as_str(),
            Some("category_id"),
            "fk_field 应为 'category_id'，实际: {:?}",
            json_val["fk_field"]
        );
        assert_eq!(
            json_val["has_relation"].as_bool(),
            Some(true),
            "has_relation 应为 true"
        );
        assert_eq!(
            json_val["relation_target"].as_str(),
            Some("TestCategory"),
            "relation_target 应为 'TestCategory'"
        );
        // 确保不是嵌套的 relation 对象
        assert!(
            json_val.get("relation").is_none(),
            "不应存在嵌套的 'relation' 字段"
        );
    }

    #[test]
    fn frontend_template_replacement_is_single_pass() {
        let context = serde_json::json!({
            "first": "[[second]]",
            "second": "value"
        });
        let rendered =
            render_frontend_template("[[first]] / [[second]]", &context, "test").unwrap();
        assert_eq!(rendered, "[[second]] / value");
    }

    #[test]
    fn frontend_template_preserves_vue_interpolation() {
        let context = serde_json::json!({ "module_name": "test" });
        let rendered =
            render_frontend_template("{{ t('button.add') }} [[module_name]]", &context, "test")
                .unwrap();
        assert_eq!(rendered, "{{ t('button.add') }} test");
    }

    #[test]
    fn frontend_template_rejects_missing_placeholders() {
        let error = render_frontend_template("[[missing_name]]", &serde_json::json!({}), "test")
            .unwrap_err();
        assert!(error.to_string().contains("missing_name"));
    }

    #[test]
    fn generated_identifiers_are_validated_before_rendering() {
        let entity_source = r#"
use sea_orm::entity::prelude::*;
#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(table_name = "test_api")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: i64,
    pub name: String,
}
#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}
impl ActiveModelBehavior for ActiveModel {}
"#;
        let mut entity = parse_entity_content(entity_source, "test_api", "test");
        assert!(validate_generated_identifiers(&entity).is_ok());
        entity.fields[1].label = Some("Custom name".into());
        let generated = generate_code(&entity, None, None).unwrap();
        let zh_locale = generated
            .files
            .iter()
            .find(|file| file.path.ends_with("test_api.zh-CN.txt"))
            .unwrap();
        assert!(zh_locale.content.contains("name: \"Custom name\""));
        assert!(zh_locale.path.contains("snippets/test/"));
        assert!(generated
            .files
            .iter()
            .all(|file| !file.content.contains("[[")));

        entity.fields[1].name = "name'".into();
        assert!(validate_generated_identifiers(&entity).is_err());
    }

    #[test]
    fn entity_path_parts_reject_traversal_before_file_access() {
        assert!(validate_entity_path_parts("test", "test_api").is_ok());
        assert!(validate_entity_path_parts("../outside", "test_api").is_err());
        assert!(validate_entity_path_parts("test", "../../Cargo").is_err());
    }

    #[test]
    fn test_tera_render_inline_templates() {
        let content = r#"
//! `SeaORM` Entity, @generated by sea-orm-codegen 1.1.19

use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Eq, Serialize, Deserialize)]
#[sea_orm(table_name = "test_api")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: i64,
    pub name: String,
    pub age: i32,
    pub email: String,
    pub created_at: DateTime,
    pub updated_at: DateTime,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
"#;
        let entity = parse_entity_content(content, "test_api", "test");
        let empty_map = std::collections::HashMap::new();
        let ctx = build_tera_context(&entity, &empty_map, false);

        // Test inline (Rust) templates
        let templates = [
            ("TEMPLATE_ARGS", TEMPLATE_ARGS),
            ("TEMPLATE_MODEL", TEMPLATE_MODEL),
            ("TEMPLATE_MODEL_DATA_SCOPE", TEMPLATE_MODEL_DATA_SCOPE),
            ("TEMPLATE_SERVICE", TEMPLATE_SERVICE),
            ("TEMPLATE_API_ROUTE_FN", TEMPLATE_API_ROUTE_FN),
            ("TEMPLATE_API_NEST", TEMPLATE_API_NEST),
            ("TEMPLATE_MODEL_MOD", TEMPLATE_MODEL_MOD),
            ("TEMPLATE_ARGS_MOD", TEMPLATE_ARGS_MOD),
            ("TEMPLATE_SERVICE_MOD", TEMPLATE_SERVICE_MOD),
            ("TEMPLATE_MODULE_MOD", TEMPLATE_MODULE_MOD),
            ("TEMPLATE_ARGS_MOD_FULL", TEMPLATE_ARGS_MOD_FULL),
            ("TEMPLATE_MODEL_MOD_FULL", TEMPLATE_MODEL_MOD_FULL),
        ];

        for (name, tpl) in &templates {
            let context = tera::Context::from_serialize(&ctx)
                .unwrap_or_else(|e| panic!("Context error for {}: {}", name, e));
            let result = Tera::one_off(tpl, &context, false)
                .unwrap_or_else(|e| panic!("Render error for {}: {}", name, e));
            assert!(!result.is_empty(), "{name} rendered an empty template");
            if matches!(*name, "TEMPLATE_MODEL" | "TEMPLATE_MODEL_DATA_SCOPE") {
                assert!(!result.contains("let now ="));
                assert!(result.contains("active_model.updated_at = Set(Local::now()"));
            }
        }
    }

    #[test]
    fn test_tera_render_file_templates() {
        let content = r#"
//! `SeaORM` Entity, @generated by sea-orm-codegen 1.1.19

use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Eq, Serialize, Deserialize)]
#[sea_orm(table_name = "test_api")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: i64,
    pub name: String,
    pub age: i32,
    pub email: String,
    pub created_at: DateTime,
    pub updated_at: DateTime,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
"#;
        let entity = parse_entity_content(content, "test_api", "test");
        let empty_map = std::collections::HashMap::new();
        let ctx = build_tera_context(&entity, &empty_map, false);

        // Test file-based (frontend) templates
        let file_templates = [
            "frontend_api.tera",
            "frontend_view.tera",
            "frontend_write.tera",
        ];

        for name in &file_templates {
            let result = render_file_template(name, &ctx)
                .unwrap_or_else(|e| panic!("Render error for {}: {}", name, e));
            println!("=== {} ===\n{}\n", name, result);
        }
    }

    #[test]
    fn test_tera_render_file_templates_with_upload() {
        let content = r#"
//! `SeaORM` Entity, @generated by sea-orm-codegen 1.1.19

use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Eq, Serialize, Deserialize)]
#[sea_orm(table_name = "test_photo")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: i64,
    pub name: String,
    pub cover: Option<String>,
    pub created_at: DateTime,
    pub updated_at: DateTime,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
"#;
        let entity = parse_entity_content(content, "test_photo", "test");
        let empty_map = std::collections::HashMap::new();
        let ctx = build_tera_context(&entity, &empty_map, false);

        let result = render_file_template("frontend_write.tera", &ctx)
            .unwrap_or_else(|e| panic!("Render error: {}", e));
        println!("=== frontend_write.tera (with upload) ===\n{}\n", result);

        // 验证没有残留 Tera 语法
        assert!(
            !result.contains("{% if"),
            "不应包含 Tera 条件语法: {}",
            result
        );
        assert!(
            !result.contains("{% endif"),
            "不应包含 Tera endif 语法: {}",
            result
        );
        // 验证 Upload 相关代码存在
        assert!(result.contains("ElMessage"), "应包含 ElMessage 导入");
        assert!(result.contains("useUserStore"), "应包含 useUserStore 导入");
        assert!(result.contains("userStore"), "应包含 userStore 变量");
        assert!(result.contains("component: 'Upload'"), "应包含 Upload 组件");
        // 验证逗号正确：不应出现 'Upload'componentProps（缺少逗号）
        assert!(
            !result.contains("'Upload'componentProps"),
            "Upload 后缺少逗号"
        );
    }

    /// 重新生成指定模块下所有实体的代码（用于模板变更后刷新生成文件）
    /// 运行: cargo test regenerate_test_entities -- --ignored --nocapture
    #[ignore = "rewrites checked-in generated files"]
    #[test]
    fn regenerate_test_entities() {
        let model_base = std::path::Path::new("src/model");
        let modules = ["test"];
        let entity_dirs = [
            "test_api",
            "test_article",
            "test_category",
            "test_data_scope",
        ];

        for module in &modules {
            for table in &entity_dirs {
                let entity_path = model_base
                    .join(module)
                    .join("entity")
                    .join(format!("{}.rs", table));
                if !entity_path.exists() {
                    println!("  [跳过] 实体文件不存在: {}", entity_path.display());
                    continue;
                }
                let content = std::fs::read_to_string(&entity_path)
                    .expect(&format!("读取失败: {}", entity_path.display()));
                let entity = parse_entity_content(&content, table, module);

                // 生成代码
                let result = generate_code(&entity, None, None)
                    .expect(&format!("生成失败: {}/{}", module, table));

                // 写入文件（service 文件如果已存在则跳过，避免覆盖手写代码）
                for file in &result.files {
                    let abs_path = std::path::Path::new(&file.path);
                    // service 文件可能包含手写路由函数，已存在时跳过
                    let is_service_file = file.path.contains("/service/");
                    if is_service_file && abs_path.exists() {
                        println!("  [跳过] service 文件已存在，不覆盖: {}", file.path);
                        continue;
                    }
                    if let Some(parent) = abs_path.parent() {
                        std::fs::create_dir_all(parent)
                            .expect(&format!("创建目录失败: {}", parent.display()));
                    }
                    std::fs::write(&abs_path, &file.content)
                        .expect(&format!("写入失败: {}", abs_path.display()));
                    println!("  [OK] {} ({})", file.path, file.description);
                }
                println!("  => {} 生成完成，共 {} 个文件", table, result.files.len());
            }
        }
    }
}
