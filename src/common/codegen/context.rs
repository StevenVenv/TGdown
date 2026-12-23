use super::parser::{EntityInfo, FieldInfo};
use serde_json::json;
use std::collections::HashMap;

#[derive(Debug, Clone, Default)]
pub(super) struct FieldValidation {
    pub(super) required: Option<bool>,
    pub(super) min_length: Option<i32>,
    pub(super) max_length: Option<i32>,
    pub(super) pattern: Option<String>,
    pub(super) pattern_message: Option<String>,
}

pub(super) fn build_tera_context(
    entity: &EntityInfo,
    field_validation_map: &HashMap<String, FieldValidation>,
    data_scope_enabled: bool,
) -> serde_json::Value {
    let resp_fields: Vec<serde_json::Value> = entity.fields.iter().map(field_to_json).collect();

    // 搜索字段
    let search_fields: Vec<serde_json::Value> =
        entity.searchable_fields.iter().map(field_to_json).collect();

    // Add 字段（排除主键和时间）
    let add_fields: Vec<serde_json::Value> = entity
        .form_fields
        .iter()
        .filter(|f| !f.is_primary_key)
        .map(field_to_json)
        .collect();

    // Edit 字段（排除主键，模板已单独硬编码 primary_key）
    let edit_fields: Vec<serde_json::Value> = entity
        .form_fields
        .iter()
        .filter(|f| !f.is_primary_key)
        .map(field_to_json)
        .collect();

    // 列表展示字段（排除主键在 action 列展示）
    let list_fields: Vec<serde_json::Value> =
        entity.list_fields.iter().map(field_to_json).collect();

    let mut sort_fields: Vec<&FieldInfo> = entity
        .fields
        .iter()
        .filter(|f| f.sortable && f.sort_priority > 0)
        .collect();
    sort_fields.sort_by(|a, b| b.sort_priority.cmp(&a.sort_priority));

    let has_default_sort_field = !sort_fields.is_empty();

    // default_sort_chain: 生成的 Rust 默认排序代码块（支持每个字段独立 asc/desc）
    let default_sort_chain = if sort_fields.is_empty() {
        String::new()
    } else {
        sort_fields
            .iter()
            .map(|f| {
                let col = format!("{}::Column::{}", entity.entity_mod_name(), f.pascal_name);
                if f.sort_order == "asc" {
                    format!("rmodel = rmodel.order_by_asc({});", col)
                } else {
                    format!("rmodel = rmodel.order_by_desc({});", col)
                }
            })
            .collect::<Vec<_>>()
            .join("\n\t")
    };

    // 表单字段（前端 Write.vue）
    let form_fields: Vec<serde_json::Value> =
        entity.form_fields.iter().map(field_to_json).collect();

    let mut context = json!({
        "module_name": entity.module_name,
        "table_name": entity.table_name,
        "model_name": entity.model_name,
        "primary_key": entity.primary_key,
        "primary_key_pascal": entity.primary_key_pascal,
        "entity_mod_name": entity.entity_mod_name(),
        "args_file_name": entity.args_file_name(),
        "model_file_name": entity.model_file_name(),
        "service_file_name": entity.service_file_name(),
        "model_alias": entity.model_alias(),
        "resp_name": entity.resp_name(),
        "add_name": entity.add_name(),
        "edit_name": entity.edit_name(),
        "del_name": entity.del_name(),
        "search_name": entity.search_name(),
        "api_dir_name": entity.api_dir_name(),
        "view_dir_name": entity.view_dir_name(),
        "resp_fields": resp_fields,
        "search_fields": search_fields,
        "add_fields": add_fields,
        "edit_fields": edit_fields,
        "list_fields": list_fields,
        "form_fields": form_fields,
        "data_scope_enabled": data_scope_enabled,
        "has_updated_at": entity.has_updated_at,
        "is_updated_at_optional": entity.is_updated_at_optional,
        "has_default_sort_field": has_default_sort_field,
        "default_sort_chain": default_sort_chain,
    });
    let frontend_context =
        super::frontend_context::build_frontend_context(entity, field_validation_map);
    if let (Some(base), Some(frontend)) = (context.as_object_mut(), frontend_context.as_object()) {
        base.extend(
            frontend
                .iter()
                .map(|(key, value)| (key.clone(), value.clone())),
        );
    }
    context
}

pub(super) fn field_to_json(f: &FieldInfo) -> serde_json::Value {
    json!({
        "name": f.name,
        "rust_type": f.rust_type,
        "is_primary_key": f.is_primary_key,
        "is_optional": f.is_optional,
        "base_type": f.base_type,
        "pascal_name": f.pascal_name,
        "camel_name": f.camel_name,
        "is_id_field": f.is_id_field,
        "is_datetime": f.is_datetime,
        "frontend_component": f.frontend_component,
        "show_in_list": f.show_in_list,
        "show_in_search": f.show_in_search,
        "show_in_form": f.show_in_form,
        "show_in_detail": f.show_in_detail,
        "component_override": f.component_override,
        "sortable": f.sortable,
        "sort_priority": f.sort_priority,
        "sort_order": f.sort_order,
        "has_relation": f.relation.is_some(),
        "relation_kind": f.relation.as_ref().map(|r| format!("{:?}", r.kind)),
        "relation_target": f.relation.as_ref().map(|r| r.target_model.clone()),
        "relation_target_entity": f.relation.as_ref().map(|r| r.target_entity.clone()),
        "relation_display_field": f.relation.as_ref().and_then(|r| r.display_field.clone()),
        "fk_field": f.relation.as_ref().and_then(|r| r.fk_field.clone()),
    })
}
